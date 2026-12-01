//! C FFI: explicit C types, owned native storage, and dynamically bound calls
//!
//! This module trusts user-supplied C signatures, but validates all Rapira
//! conversions. A wrong declaration can still violate the actual library ABI.
//! Foreign values retain backing buffers and libraries, but DO NOT release
//! resources allocated by an external C library (TODO).

use crate::object::Object;
use crate::*;
use libffi::middle::{Arg, Cif, CodePtr, Ret, Type};
use libloading::Library;
use std::alloc::{Layout, alloc_zeroed, dealloc};
use std::collections::{HashMap, HashSet};
use std::ffi::{CStr, CString, c_char, c_void};
use std::ptr::NonNull;
use std::rc::Rc;
use vm_core::bytecode::Builtin;

type Result<T> = std::result::Result<T, String>;

/// Supported scalar representations
///
/// TODO: CString is an argument-only conversion.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Scalar {
    Void,
    Bool,
    Int,
    Uint,
    Float,
    Double,
    I32,
    U32,
    I64,
    U64,
    U8,
    Size,
    Pointer,
    CString,
}

/// A named struct field with its byte offset and C type
struct Field {
    name: String,
    ty: Rc<CType>,
    offset: usize,
}

/// Describes a scalar or struct using the layout supplied by libffi
struct CType {
    name: String,
    scalar: Option<Scalar>, // None denotes a struct
    fields: Vec<Field>,
    abi: Type,
    size: usize,
    alignment: usize,
}

impl CType {
    /// Builds a supported scalar descriptor using the platforms C layout
    fn scalar(name: &str) -> Result<Rc<Self>> {
        let (scalar, abi) = match name {
            "void" => (Scalar::Void, Type::void()),
            "bool" => (Scalar::Bool, Type::u8()),
            "int" => (Scalar::Int, Type::c_int()),
            "uint" => (Scalar::Uint, Type::c_uint()),
            "float" => (Scalar::Float, Type::f32()),
            "double" => (Scalar::Double, Type::f64()),
            "int32_t" => (Scalar::I32, Type::i32()),
            "uint32_t" => (Scalar::U32, Type::u32()),
            "int64_t" => (Scalar::I64, Type::i64()),
            "uint64_t" => (Scalar::U64, Type::u64()),
            "uint8_t" => (Scalar::U8, Type::u8()),
            "size_t" => (Scalar::Size, Type::usize()),
            "pointer" => (Scalar::Pointer, Type::pointer()),
            "cstring" => (Scalar::CString, Type::pointer()),
            _ => return Err(format!("Неизвестный тип C: {name}")),
        };
        let raw = unsafe { &*abi.as_raw_ptr() };
        Ok(Rc::new(Self {
            name: name.into(),
            scalar: Some(scalar),
            fields: vec![],
            size: raw.size,
            alignment: usize::from(raw.alignment).max(1),
            abi,
        }))
    }
}

/// Owned aligned storage with references keeping its dependencies alive.
// C may write through pointer arguments, so reads use raw pointers rather
// than shared Rust references to native values.
struct Buffer {
    pointer: NonNull<u8>,
    layout: Layout,
    // Storage referenced by copied pointer values
    _parents: Vec<Rc<Buffer>>,
    // Libraries whose code or data may still be used
    _libraries: Vec<Rc<Library>>,
}

impl Buffer {
    /// Allocates zeroed storage, reserving at least one byte for empty values
    fn new(
        size: usize,
        alignment: usize,
        parents: Vec<Rc<Buffer>>,
        libraries: Vec<Rc<Library>>,
    ) -> Result<Self> {
        let layout = Layout::from_size_align(size.max(1), alignment.max(1))
            .map_err(|_| "Недопустимый размер или выравнивание C-данных")?;
        let pointer = NonNull::new(unsafe { alloc_zeroed(layout) })
            .ok_or("Не удалось выделить память для C-данных")?;
        Ok(Self {
            pointer,
            layout,
            _parents: parents,
            _libraries: libraries,
        })
    }

    /// Returns the allocation's base address, valid while this buffer is alive
    fn address(&self) -> *mut u8 {
        self.pointer.as_ptr()
    }
}

impl Drop for Buffer {
    fn drop(&mut self) {
        unsafe { dealloc(self.pointer.as_ptr(), self.layout) }
    }
}

/// A scalar, struct, or array view that retains its backing allocation
#[derive(Clone)]
struct Data {
    ty: Rc<CType>,
    buffer: Rc<Buffer>,
    offset: usize, // Byte offset within the backing buffer
    // None is a single scalar/struct; Some(n) is an array, including an empty one.
    length: Option<usize>,
}

impl Data {
    /// Returns the value's storage address
    //
    // Stored pointer must be read separately
    fn address(&self) -> *mut u8 {
        unsafe { self.buffer.address().add(self.offset) }
    }
}

/// Rust payload carried by a RC foreign runtime object
#[derive(Clone)]
enum ForeignObject {
    Type(Rc<CType>),
    Data(Data),
}

/// Releases an object payload when its last runtime reference is dropped
///
/// SAFETY: `payload` must come from `wrap` and must be destroyed exactly once.
unsafe extern "C" fn destroy_object(payload: *mut c_void) {
    unsafe { drop(Box::from_raw(payload.cast::<ForeignObject>())) }
}

/// Releases a callable payload when its last runtime reference is dropped
///
/// SAFETY: `payload` must come from `bind` and must be destroyed exactly once.
unsafe extern "C" fn destroy_function(payload: *mut c_void) {
    unsafe { drop(Box::from_raw(payload.cast::<Rc<Function>>())) }
}

/// Transfers a boxed payload into a new owned runtime ref
fn wrap(value: ForeignObject) -> Object {
    let payload = Box::into_raw(Box::new(value)).cast();
    Object::new(unsafe { RAP_create_foreign_obj(payload, Some(destroy_object)) })
}

/// Clones the retained Rust state without consuming the runtime ref
fn foreign(value: Object) -> Result<ForeignObject> {
    // Clone the Rc-backed state while the operand still owns the C payload.
    let payload = unsafe { RAP_foreign_payload(value.raw()) };
    if payload.is_null() {
        return Err("Ожидался объект C".into());
    }
    Ok(unsafe { &*payload.cast::<ForeignObject>() }.clone())
}

/// Extracts a shared type descriptor, rejecting FFI data values
fn descriptor(value: Object) -> Result<Rc<CType>> {
    match foreign(value)? {
        ForeignObject::Type(ty) => Ok(ty.clone()),
        _ => Err("Ожидалось описание типа C".into()),
    }
}

/// Extracts a retained data view, rejecting type descriptors
fn data(value: Object) -> Result<Data> {
    match foreign(value)? {
        ForeignObject::Data(data) => Ok(data.clone()),
        _ => Err("Ожидалось значение C".into()),
    }
}

/// Borrows tuple elements; the caller must keep the input tuple alive
fn tuple(value: Object) -> Result<Vec<Object>> {
    let mut items = std::ptr::null();
    let mut count = 0;

    if !unsafe { RAP_borrow_tuple_items(value.raw(), &mut items, &mut count) } {
        return Err("Ожидался кортеж".into());
    }

    // malloc(0) is allowed to return NULL
    if count == 0 {
        return Ok(vec![]);
    }

    Ok(unsafe { std::slice::from_raw_parts(items, count) }
        .iter()
        .map(|&v| Object::new(v))
        .collect())
}

/// Copies Rapira text into owned UTF-8, preserving embedded NULLs
fn text(value: Object) -> Result<String> {
    let mut pointer = std::ptr::null_mut();
    let mut length = 0;
    let mut error = [0 as c_char; 512];
    let success = unsafe {
        RAP_copy_text_utf8(
            value.raw(),
            &mut pointer,
            &mut length,
            error.as_mut_ptr(),
            error.len(),
        )
    };

    if !success {
        return Err(unsafe { CStr::from_ptr(error.as_ptr()) }
            .to_string_lossy()
            .into_owned());
    }

    let bytes = unsafe { std::slice::from_raw_parts(pointer.cast::<u8>(), length) }.to_vec();
    unsafe { RAP_free_text_utf8(pointer) };
    String::from_utf8(bytes).map_err(|_| "Некорректный UTF-8".into())
}

/// Reads a Rapira integer without accepting or rounding floating-point values
fn integer(value: Object) -> Result<i64> {
    if unsafe { RAP_IS_SMI(value.raw()) } {
        Ok(value.unbox())
    } else {
        Err("Ожидалось целое число".into())
    }
}

/// Reads a Rapira integer or float as f64
fn number(value: Object) -> Result<f64> {
    if unsafe { RAP_IS_SMI(value.raw()) } {
        Ok(value.unbox() as f64)
    } else {
        value.as_float().ok_or_else(|| "Ожидалось число".into())
    }
}

/// Converts a C integer result without truncating it to Rapira's integer range
fn rap_integer(value: i128) -> Result<Object> {
    #[cfg(target_pointer_width = "64")]
    let range = i32::MIN as i128..=i32::MAX as i128;
    #[cfg(target_pointer_width = "32")]
    let range = -536870912i128..=536870911i128;

    if !range.contains(&value) {
        return Err("Результат C не помещается в целое Рапиры".into());
    }

    Ok(Object::new_boxed(value as i64))
}

/// Writes one C value and appends the storage it references to `parents`.
/// `target` must be writable for `ty.size` bytes and aligned to `ty.alignment`
fn encode(
    ty: &Rc<CType>,
    value: Object,
    target: *mut u8,
    parents: &mut Vec<Rc<Buffer>>,
) -> Result<()> {
    // Checks int range before writing its C repr
    macro_rules! write_int {
        ($native:ty) => {{
            let converted = <$native>::try_from(integer(value)?)
                .map_err(|_| format!("Число вне диапазона {}", ty.name))?;
            unsafe { target.cast::<$native>().write(converted) };
        }};
    }

    match ty.scalar {
        Some(Scalar::Void) => return Err("void допустим только как тип результата".into()),
        Some(Scalar::Bool) => {
            let boolean = value.get_bool().ok_or("Ожидалось логическое значение")?;
            unsafe { target.write(u8::from(boolean)) };
        }
        Some(Scalar::Int) => write_int!(libc::c_int),
        Some(Scalar::Uint) => write_int!(libc::c_uint),
        Some(Scalar::I32) => write_int!(i32),
        Some(Scalar::U32) => write_int!(u32),
        Some(Scalar::I64) => write_int!(i64),
        Some(Scalar::U64) => write_int!(u64),
        Some(Scalar::U8) => write_int!(u8),
        Some(Scalar::Size) => write_int!(usize),
        Some(Scalar::Float) => {
            let number = number(value)?;
            let converted = number as f32;
            if number.is_finite() && !converted.is_finite() {
                return Err("Число вне диапазона float".into());
            }
            unsafe { target.cast::<f32>().write(converted) };
        }
        Some(Scalar::Double) => unsafe { target.cast::<f64>().write(number(value)?) },
        Some(Scalar::CString) => {
            // Copy UTF into storage retained alongside the encoded pointer
            let string = CString::new(text(value)?).map_err(|_| "C-строка содержит NUL")?;
            let buffer = Buffer::new(string.as_bytes_with_nul().len(), 1, vec![], vec![])?;
            unsafe {
                std::ptr::copy_nonoverlapping(
                    string.as_ptr().cast::<u8>(),
                    buffer.address(),
                    string.as_bytes_with_nul().len(),
                );
                target.cast::<*mut u8>().write(buffer.address());
            }
            parents.push(Rc::new(buffer));
        }
        Some(Scalar::Pointer) => {
            if unsafe { RAP_IS_NULL(value.raw()) } {
                unsafe { target.cast::<*mut u8>().write(std::ptr::null_mut()) };
            } else {
                let source = data(value)?;

                // Arrays supply their base address, ptr values supply the stored address
                let pointer = if source.length.is_some() {
                    source.address()
                } else if source.ty.scalar == Some(Scalar::Pointer) {
                    unsafe { source.address().cast::<*mut u8>().read() }
                } else {
                    return Err("Указатель C ожидает массив, указатель или пусто".into());
                };
                unsafe { target.cast::<*mut u8>().write(pointer) };
                parents.push(source.buffer);
            }
        }
        None => {
            // Require the struct type before copying its bytes
            let source = data(value)?;
            if source.length.is_some() || !Rc::ptr_eq(ty, &source.ty) {
                return Err(format!("Ожидалась структура C {}", ty.name));
            }

            unsafe { std::ptr::copy_nonoverlapping(source.address(), target, ty.size) };
            parents.push(source.buffer);
        }
    }
    Ok(())
}

/// Returns an owned Rapira value, mapping NULL pointers to `пусто`
/// Struct and non-NULL pointer results retain the buffer
/// `offset` must locate a complete, correctly aligned value of `ty` in the buffer
fn decode(ty: Rc<CType>, buffer: Rc<Buffer>, offset: usize) -> Result<Object> {
    let pointer = unsafe { buffer.address().add(offset) };
    // Reject integer results that cannot fit
    // TODO: stash when tagged ptr is implemented
    macro_rules! read_int {
        ($native:ty) => {
            rap_integer(unsafe { pointer.cast::<$native>().read() } as i128)
        };
    }

    match ty.scalar {
        Some(Scalar::Void) => Ok(Object::new_null()),
        Some(Scalar::Bool) => Ok(Object::new_bool(unsafe { pointer.read() } != 0)),
        Some(Scalar::Int) => read_int!(libc::c_int),
        Some(Scalar::Uint) => read_int!(libc::c_uint),
        Some(Scalar::I32) => read_int!(i32),
        Some(Scalar::U32) => read_int!(u32),
        Some(Scalar::I64) => read_int!(i64),
        Some(Scalar::U64) => read_int!(u64),
        Some(Scalar::U8) => read_int!(u8),
        Some(Scalar::Size) => read_int!(usize),
        Some(Scalar::Float) => Ok(Object::new_float(
            unsafe { pointer.cast::<f32>().read() } as f64
        )),
        Some(Scalar::Double) => Ok(Object::new_float(unsafe { pointer.cast::<f64>().read() })),
        Some(Scalar::CString) => Err("cstring допустим только как тип аргумента".into()),
        Some(Scalar::Pointer) if unsafe { pointer.cast::<*mut c_void>().read().is_null() } => {
            Ok(Object::new_null())
        }

        // Keep structs and pointer storage shared instead of extracting a scalar
        Some(Scalar::Pointer) | None => Ok(wrap(ForeignObject::Data(Data {
            ty,
            buffer,
            offset,
            length: None,
        }))),
    }
}

/// A prepared C call retaining its signature types and shared library
struct Function {
    _library: Rc<Library>,
    address: CodePtr,
    signature: Cif,
    arguments: Vec<Rc<CType>>,
    result: Rc<CType>,
}

/// Per-interpreter caches for type identities, loaded libraries, and signatures
#[derive(Default)]
pub(crate) struct ForeignState {
    types: HashMap<String, Rc<CType>>,
    libraries: HashMap<String, Rc<Library>>,
    functions: HashMap<String, Rc<Function>>,
}

impl ForeignState {
    /// Borrows builtin arguments and returns one owned value or a conversion error
    pub(crate) fn builtin(&mut self, name: Builtin, arguments: &[Object]) -> Result<Object> {
        let expected = if name == Builtin::CType {
            1
        } else if name == Builtin::Native {
            4 // library, symbol, args, result
        } else {
            2
        };
        if arguments.len() != expected {
            return Err(format!(
                "Операция C ожидает {expected} аргумента(ов), получено {}",
                arguments.len()
            ));
        }
        match name {
            Builtin::CType => {
                let name = text(arguments[0])?;

                let ty = if let Some(ty) = self.types.get(&name) {
                    ty.clone()
                } else {
                    let ty = CType::scalar(&name)?;
                    self.types.insert(name, ty.clone());
                    ty
                };

                Ok(wrap(ForeignObject::Type(ty)))
            }
            Builtin::CStruct => self.structure(arguments[0], arguments[1]),
            Builtin::CValue | Builtin::CArray => {
                self.construct(arguments[0], arguments[1], name == Builtin::CArray)
            }
            Builtin::CField => {
                let source = data(arguments[0])?;
                if source.length.is_some() || source.ty.scalar.is_some() {
                    return Err("Ожидалась структура C".into());
                }

                let name = text(arguments[1])?;

                let field = source
                    .ty
                    .fields
                    .iter()
                    .find(|field| field.name == name)
                    .ok_or_else(|| format!("Нет поля C: {name}"))?;

                decode(
                    field.ty.clone(),
                    source.buffer,
                    source.offset + field.offset,
                )
            }
            Builtin::CElement => {
                let source = data(arguments[0])?;
                let length = source.length.ok_or("Ожидался массив C")?;
                let index = usize::try_from(integer(arguments[1])?)
                    .map_err(|_| "Отрицательный индекс C")?;

                if index >= length {
                    return Err("Индекс за границей массива C".into());
                }

                decode(
                    source.ty.clone(),
                    source.buffer,
                    source.offset + index * source.ty.size,
                )
            }
            Builtin::Native => self.bind(arguments),
            _ => Err("Неизвестная операция C".into()),
        }
    }

    /// Interns a named struct layout
    ///
    /// Repeated declarations must match exactly
    fn structure(&mut self, name: Object, fields: Object) -> Result<Object> {
        let name = text(name)?;
        if name.is_empty() {
            return Err("Пустое имя структуры C".into());
        }

        let mut definitions = vec![];
        let mut names = HashSet::new();
        for field in tuple(fields)? {
            let pair = tuple(field)?;
            if pair.len() != 2 {
                return Err("Поле C задаётся парой (имя, тип)".into());
            }

            let field_name = text(pair[0])?;
            if field_name.is_empty() || !names.insert(field_name.clone()) {
                return Err("Пустое или повторное имя поля C".into());
            }

            let ty = descriptor(pair[1])?;
            if matches!(ty.scalar, Some(Scalar::Void | Scalar::CString)) {
                return Err("void и cstring недопустимы в полях C".into());
            }

            definitions.push((field_name, ty));
        }

        if definitions.is_empty() {
            return Err("Пустые структуры C не поддерживаются".into());
        }

        if let Some(previous) = self.types.get(&name) {
            if previous.scalar.is_some()
                || previous.fields.len() != definitions.len()
                || previous
                    .fields
                    .iter()
                    .zip(&definitions)
                    .any(|(old, (name, ty))| old.name != *name || !Rc::ptr_eq(&old.ty, ty))
            {
                return Err(format!("Противоречивое объявление типа C: {name}"));
            }

            return Ok(wrap(ForeignObject::Type(previous.clone())));
        }

        let mut abi = Type::structure(definitions.iter().map(|(_, ty)| ty.abi.clone()));
        let offsets = abi
            .struct_offsets(libffi::middle::ffi_abi_FFI_DEFAULT_ABI)
            .map_err(|error| {
                format!("Не удалось определить расположение структуры C: {error:?}")
            })?;

        let raw = unsafe { &*abi.as_raw_ptr() };
        let size = raw.size;
        let alignment = usize::from(raw.alignment);

        let fields = definitions
            .into_iter()
            .zip(offsets)
            .map(|((name, ty), offset)| Field { name, ty, offset })
            .collect();

        let ty = Rc::new(CType {
            name: name.clone(),
            scalar: None,
            fields,
            abi,
            size,
            alignment,
        });

        self.types.insert(name, ty.clone());
        Ok(wrap(ForeignObject::Type(ty)))
    }

    /// Copies tuple values into owned struct or array storage, retaining pointees
    fn construct(&self, ty: Object, values: Object, array: bool) -> Result<Object> {
        let ty = descriptor(ty)?;
        let values = tuple(values)?;

        if matches!(ty.scalar, Some(Scalar::Void | Scalar::CString)) {
            return Err("void и cstring нельзя хранить в C-данных".into());
        }
        if !array && (ty.scalar.is_some() || values.len() != ty.fields.len()) {
            return Err("Число значений не совпадает с числом полей структуры C".into());
        }

        let size = if array {
            ty.size
                .checked_mul(values.len())
                .ok_or("Массив C слишком велик")?
        } else {
            ty.size
        };

        let mut buffer = Buffer::new(size, ty.alignment, vec![], vec![])?;
        let mut parents = vec![];
        for (index, value) in values.iter().enumerate() {
            let (field_type, offset) = if array {
                (&ty, index * ty.size)
            } else {
                (&ty.fields[index].ty, ty.fields[index].offset)
            };
            encode(
                field_type,
                *value,
                unsafe { buffer.address().add(offset) },
                &mut parents,
            )?;
        }

        buffer._parents = parents;

        Ok(wrap(ForeignObject::Data(Data {
            ty,
            buffer: Rc::new(buffer),
            offset: 0,
            length: array.then_some(values.len()),
        })))
    }

    /// Resolves a library symbol and wraps its cached signature in an owned callable
    fn bind(&mut self, arguments: &[Object]) -> Result<Object> {
        // Read and validate the requested signature
        let library_name = text(arguments[0])?;
        let symbol_name = text(arguments[1])?;
        let types = tuple(arguments[2])?
            .into_iter()
            .map(descriptor)
            .collect::<Result<Vec<_>>>()?;
        let result = descriptor(arguments[3])?;

        if types.iter().any(|ty| ty.scalar == Some(Scalar::Void)) {
            return Err("void допустим только как тип результата".into());
        }

        if result.scalar == Some(Scalar::CString) {
            return Err("cstring допустим только как тип аргумента".into());
        }

        let symbol = CString::new(symbol_name.clone()).map_err(|_| "Имя символа C содержит NUL")?;
        if library_name.contains('\0') {
            return Err("Имя библиотеки C содержит NUL".into());
        }

        // Same symbol can have different declared signatures
        let key = format!(
            "{library_name:?}:{symbol_name:?}:{:?}:{:p}",
            types.iter().map(Rc::as_ptr).collect::<Vec<_>>(),
            Rc::as_ptr(&result)
        );

        let function = if let Some(function) = self.functions.get(&key) {
            function.clone()
        } else {
            // Reuse the library handle or load it once for this interpreter
            let library = if let Some(library) = self.libraries.get(&library_name) {
                library.clone()
            } else {
                let library = Rc::new(unsafe { Library::new(&library_name) }.map_err(|error| {
                    format!("Не удалось загрузить C-библиотеку {library_name}: {error}")
                })?);
                self.libraries.insert(library_name, library.clone());
                library
            };

            // Fetch the symbol address, libffi supplies the actual call signature
            let address =
                unsafe { library.get::<unsafe extern "C" fn()>(symbol.as_bytes_with_nul()) }
                    .map_err(|error| format!("Не найден символ C {symbol_name}: {error}"))?;
            let address = CodePtr::from_fun(*address);

            // Prepare the platforms default C calling convention
            let signature = Cif::try_new(types.iter().map(|ty| ty.abi.clone()), result.abi.clone())
                .map_err(|error| format!("Недопустимая сигнатура C: {error:?}"))?;

            let function = Rc::new(Function {
                _library: library,
                address,
                signature,
                arguments: types,
                result,
            });

            self.functions.insert(key, function.clone());
            function
        };

        // Give the runtime callable its own reference to the prepared func
        let arity =
            u32::try_from(function.arguments.len()).map_err(|_| "Слишком много аргументов C")?;
        let payload = Box::into_raw(Box::new(function)).cast();

        Ok(Object::new(unsafe {
            RAP_create_foreign_callable(arity, payload, Some(destroy_function))
        }))
    }
}

/// Borrows a callable and its arguments
///
/// Returns None for a bytecode callable
/// Foreign calls return an owned result or a conversion error
pub(crate) fn call(callable: Object, arguments: &[Object]) -> Option<Result<Object>> {
    // Leave bytecode callables to the interpreters normal call path
    let payload = unsafe { RAP_foreign_callable_payload(callable.raw()) };
    if payload.is_null() {
        return None;
    }

    // Retain the prepared function for this call
    let function = unsafe { &*payload.cast::<Rc<Function>>() }.clone();
    Some(invoke(&function, arguments))
}

/// Encodes arguments, calls libffi, and decodes the result with its dependencies
fn invoke(function: &Function, arguments: &[Object]) -> Result<Object> {
    if arguments.len() != function.arguments.len() {
        return Err("Неверное число аргументов C".into());
    }

    // Convert arguments into aligned storage and retain their deps
    let mut parents = vec![];
    let mut buffers = Vec::with_capacity(arguments.len());
    for (ty, &value) in function.arguments.iter().zip(arguments) {
        let buffer = Buffer::new(ty.size, ty.alignment, vec![], vec![])?;
        encode(ty, value, buffer.address(), &mut parents)?;
        buffers.push(buffer);
    }

    // libffi may widen integral results to ffi_arg -> reserve a full machine word
    // and keep its alignment even when the declared result is bool or uint8_t
    let result = Buffer::new(
        function.result.size.max(std::mem::size_of::<usize>()),
        function.result.alignment.max(std::mem::align_of::<usize>()),
        parents,
        vec![function._library.clone()],
    )?;

    // Point libffi at each encoded argument
    let native_arguments = buffers
        .iter()
        .map(|buffer| Arg::new(unsafe { &*buffer.address() }))
        .collect::<Vec<_>>();

    // Execute the call using the prepared signature and result storage
    unsafe {
        let output = std::slice::from_raw_parts_mut(result.address(), result.layout.size());
        function
            .signature
            .call_return_into(function.address, &native_arguments, Ret::new(output));
    }

    // Preserve storage and library lifetimes when decoding pointers or structs
    decode(function.result.clone(), Rc::new(result), 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Owned(Object);

    impl Drop for Owned {
        fn drop(&mut self) {
            unsafe { RAP_dec_ref(self.0.raw()) }
        }
    }

    fn string(text: &str) -> Owned {
        Owned(Object::new_string(&CString::new(text).unwrap()))
    }

    fn tuple_value(items: &[Object]) -> Owned {
        Owned(Object::new_tuple(items.len(), &mut items.to_vec()))
    }

    #[test]
    fn callable_keeps_library_alive_after_state_is_dropped() {
        if !cfg!(target_os = "linux") {
            return;
        }
        let mut state = ForeignState::default();
        let double = Owned(wrap(ForeignObject::Type(CType::scalar("double").unwrap())));
        let arguments = tuple_value(&[double.0, double.0]);
        let library = string("libm.so.6");
        let symbol = string("hypot");
        let function = Owned(
            state
                .bind(&[library.0, symbol.0, arguments.0, double.0])
                .unwrap(),
        );
        drop(state);
        let result = Owned(
            call(function.0, &[Object::new_boxed(3), Object::new_boxed(4)])
                .unwrap()
                .unwrap(),
        );
        assert_eq!(result.0.as_float(), Some(5.0));
    }
}
