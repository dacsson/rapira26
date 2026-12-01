//! VM Interpreter

use crate::object::{Object, ObjectError};
use crate::{
    RAP_IS_BOOL, RAP_IS_CALLABLE, RAP_IS_FLOAT, RAP_IS_NULL, RAP_IS_SLICE, RAP_IS_SMI, RAP_IS_TEXT,
    RAP_IS_TUPLE, RAP_IS_VARIANT, RAP_ObjectTag, RAP_abs, RAP_add, RAP_and,
    RAP_create_callable_obj, RAP_create_custom_typed_obj, RAP_create_slice, RAP_divide, RAP_equal,
    RAP_floor, RAP_floor_divide, RAP_get_callable_arity, RAP_get_callable_offset_or_ptr,
    RAP_get_tuple_item, RAP_get_variant_field_at, RAP_get_variant_tag, RAP_greater_or_equal,
    RAP_greater_than, RAP_input_text, RAP_input_value, RAP_length, RAP_less_or_equal,
    RAP_less_than, RAP_modulo, RAP_multiply, RAP_negate, RAP_not, RAP_not_equal, RAP_or, RAP_power,
    RAP_round, RAP_set_tuple_item, RAP_set_variant_field_at, RAP_slice_assign, RAP_sqrt,
    RAP_stringify_object, RAP_subtract, RAP_variant_matches, isSMI,
};
use core::ffi::{CStr, c_char};
use core::hint::unlikely;
use std::ffi::CString;
use vm_core::bytecode::{
    Builtin, CompareJumpKind, Instruction, LWRITE_NEWLINE_FLAG, LWRITE_NEWLINE_MASK, UnaryOp,
};
use vm_core::decoder::{Decoder, DecoderError};

#[cfg(test)]
const MAX_OPERAND_STACK_SIZE: usize = 64;

#[cfg(not(test))]
const MAX_OPERAND_STACK_SIZE: usize = 1024 * 64; // 0x7fffffff;

const INVALID_HANDLER: u8 = u8::MAX;

// TODO: look into `extern "rust-preserve-none"`
const DISPATCH_TABLE: [fn(&mut Interpreter) -> Result<(), InterpreterError>; 55] = [
    Interpreter::eval_nop,
    Interpreter::eval_end,
    Interpreter::eval_binop_add,
    Interpreter::eval_const,
    Interpreter::eval_string,
    Interpreter::eval_begin,
    Interpreter::eval_cbegin,
    Interpreter::eval_closure,
    // Despite LOAD/STOREs being a single opcode we split
    // on different functions to take advantage of branch prediction
    Interpreter::eval_store_global,
    Interpreter::eval_load_global,
    Interpreter::eval_call,
    Interpreter::eval_call_builtin,
    Interpreter::eval_callc,
    Interpreter::eval_line,
    Interpreter::eval_drop,
    Interpreter::eval_dup,
    Interpreter::eval_swap,
    Interpreter::eval_jmp,
    Interpreter::eval_cjmp,
    Interpreter::eval_elem,
    Interpreter::eval_sts,
    Interpreter::eval_sta,
    Interpreter::eval_array,
    Interpreter::eval_bool,
    Interpreter::eval_unary,
    Interpreter::eval_constf,
    Interpreter::eval_tuple,
    Interpreter::eval_null,
    Interpreter::eval_label,
    Interpreter::eval_slice,
    Interpreter::eval_load_local,
    Interpreter::eval_load_arg,
    Interpreter::eval_load_capture,
    Interpreter::eval_store_local,
    Interpreter::eval_store_arg,
    Interpreter::eval_store_capture,
    Interpreter::eval_variant,
    Interpreter::eval_variant_tag,
    Interpreter::eval_field,
    Interpreter::eval_set_field,
    Interpreter::eval_is_variant,
    Interpreter::eval_binop_subtract,
    Interpreter::eval_binop_multiply,
    Interpreter::eval_binop_divide,
    Interpreter::eval_binop_modulo,
    Interpreter::eval_binop_less_than,
    Interpreter::eval_binop_less_or_equal,
    Interpreter::eval_binop_greater_than,
    Interpreter::eval_binop_greater_or_equal,
    Interpreter::eval_binop_equal,
    Interpreter::eval_binop_not_equal,
    Interpreter::eval_binop_and,
    Interpreter::eval_binop_or,
    Interpreter::eval_binop_floor_divide,
    Interpreter::eval_binop_power,
];

const fn build_dispatch_indices() -> [u8; 256] {
    let mut table = [INVALID_HANDLER; 256];

    table[0x00] = 0;
    table[0x01] = 2;
    table[0x02] = 41;
    table[0x03] = 42;
    table[0x04] = 43;
    table[0x05] = 44;
    table[0x06] = 45;
    table[0x07] = 46;
    table[0x08] = 47;
    table[0x09] = 48;
    table[0x0a] = 49;
    table[0x0b] = 50;
    table[0x0c] = 51;
    table[0x0d] = 52;
    table[0x0e] = 53;
    table[0x0f] = 54;

    table[0x10] = 3;
    table[0x11] = 4;
    table[0x12] = 26;
    table[0x13] = 20;
    table[0x14] = 21;
    table[0x15] = 17;
    table[0x16] = 1;
    table[0x17] = 29;
    table[0x18] = 14;
    table[0x19] = 15;
    table[0x1a] = 16;
    table[0x1b] = 19;
    table[0x1c] = 25;

    table[0x21] = 9;
    table[0x22] = 30;
    table[0x23] = 31;
    table[0x24] = 32;
    table[0x30] = 24;
    table[0x31] = 24;
    table[0x41] = 8;
    table[0x42] = 33;
    table[0x43] = 34;
    table[0x44] = 35;

    table[0x50] = 18;
    table[0x51] = 18;
    table[0x52] = 5;
    table[0x53] = 6;
    table[0x54] = 7;
    table[0x55] = 12;
    table[0x56] = 10;
    table[0x58] = 22;
    table[0x59] = 36;
    table[0x5a] = 13;
    table[0x5b] = 37;
    table[0x5c] = 38;
    table[0x5d] = 39;
    table[0x5e] = 40;

    table[0x70] = 11;
    table[0x71] = 11;
    table[0x72] = 11;
    table[0x73] = 11;
    table[0x74] = 11;
    table[0x75] = 23;
    table[0x76] = 27;
    let mut foreign_opcode = 0x80;
    while foreign_opcode <= 0x86 {
        table[foreign_opcode] = 11;
        foreign_opcode += 1;
    }
    table[0x87] = 11; // Program arguments use the same counted builtin encoding
    let mut opcode = 0x77;
    while opcode <= 0x7f {
        table[opcode] = 11;
        opcode += 1;
    }

    table
}

const DISPATCH_INDICES: [u8; 256] = build_dispatch_indices();

pub struct Interpreter {
    operand_stack: Vec<Object>,
    frame_pointer: usize,
    frame_arg_count: usize,
    frame_local_count: usize,
    /// Bytefile decoder
    decoder: Decoder,
    current_opcode: u8,
    /// Globals length
    global_areas_size: usize,
    variant_schemas: Vec<RuntimeVariantSchema>,
    /// Owned program argument tuple, created lazily when no arguments are supplied
    arguments: Option<Object>,
    #[cfg(all(feature = "ffi", not(target_family = "wasm")))]
    foreign: crate::foreign::ForeignState,
}

struct RuntimeVariantSchema {
    name: *const c_char,
    tag: u16,
    field_names: Vec<*const c_char>,
}

impl Interpreter {
    /// Create a new interpreter with operand stack filled with
    /// emulated call to main
    pub fn new(decoder: Decoder) -> Self {
        let mut operand_stack: Vec<Object> = Vec::new();

        // Put globals at the start of operand stack
        let global_areas_size = decoder.bf.global_area_size as usize;
        for _ in 0..global_areas_size {
            operand_stack.push(Object::new_empty());
        }

        // Emulating call to main
        // TODO: is this needed?
        operand_stack.push(Object::new_empty()); // CLOSURE_OBJ
        operand_stack.push(Object::new_boxed(2)); // ARGS_COUNT
        operand_stack.push(Object::new_empty()); // LOCALS_COUNT
        operand_stack.push(Object::new_empty()); // OLD_FRAME_POINTER
        operand_stack.push(Object::new_empty()); // OLD_IP
        operand_stack.push(Object::new_empty()); // ARGV
        operand_stack.push(Object::new_empty()); // ARGC
        operand_stack.push(Object::new_empty()); // CURR_IP

        let global_areas_size = decoder.bf.global_area_size as usize;

        let variant_schemas = decoder
            .bf
            .variant_schemas
            .iter()
            .map(|schema| RuntimeVariantSchema {
                name: decoder.bf.string_table[schema.name_offset as usize..]
                    .as_ptr()
                    .cast(),
                tag: schema.tag,
                field_names: schema
                    .field_offsets
                    .iter()
                    .map(|offset| decoder.bf.string_table[*offset as usize..].as_ptr().cast())
                    .collect(),
            })
            .collect();

        Interpreter {
            operand_stack,
            frame_pointer: global_areas_size,
            frame_arg_count: 2,
            frame_local_count: 0,
            decoder,
            current_opcode: 0,
            global_areas_size,
            variant_schemas,
            arguments: None,
            #[cfg(all(feature = "ffi", not(target_family = "wasm")))]
            foreign: crate::foreign::ForeignState::default(),
        }
    }

    /// Supplies program arguments (argc/argv alike) before any module initialization runs
    ///
    /// Work via `АРГИ()` builtin call returns a tuple (argv) and `#АРГИ()` (argc)
    pub fn with_arguments(
        decoder: Decoder,
        arguments: &[String],
    ) -> Result<Self, InterpreterError> {
        if arguments.is_empty() {
            return Ok(Self::new(decoder));
        }

        u32::try_from(arguments.len()).map_err(|_| InterpreterError::InvalidLengthForArray)?;

        // Validate all strings before allocating RC runtime values
        let strings = arguments
            .iter()
            .map(|argument| {
                CString::new(argument.as_str()).map_err(|_| InterpreterError::InvalidCString)
            })
            .collect::<Result<Vec<_>, _>>()?;

        let mut values: Vec<_> = strings
            .iter()
            .map(|value| Object::new_string(value))
            .collect();

        let tuple = Object::new_tuple(values.len(), &mut values);

        for value in values {
            Self::dec_ref_if_ptr(value);
        }

        let mut interpreter = Self::new(decoder);
        interpreter.arguments = Some(tuple);
        Ok(interpreter)
    }

    /// Main interpreter loop
    pub fn run(&mut self) -> Result<(), RunError> {
        self.decoder.ip = self.decoder.bf.main_offset as usize;

        self.dispatch().map_err(|e| -> RunError {
            let global_offset = core::mem::size_of::<i32>()
                + core::mem::size_of::<i32>()
                + core::mem::size_of::<i32>()
                + (core::mem::size_of::<i32>()
                    * 2
                    * self.decoder.bf.public_symbols_number as usize)
                + self.decoder.bf.stringtab_size as usize
                + self.decoder.ip;

            RunError::ErrorAtOffset(global_offset, e, Instruction::END)
        })?;

        // Release every remaining owned reference so the
        // run ends with a clean heap
        for obj in self.operand_stack.drain(..) {
            Self::dec_ref_if_ptr(obj);
        }

        Ok(())
    }

    #[cfg(test)]
    pub fn run_with_result(&mut self) -> Result<usize, RunError> {
        self.decoder.ip = self.decoder.bf.main_offset as usize;

        self.dispatch().map_err(|e| -> RunError {
            let global_offset = core::mem::size_of::<i32>()
                + core::mem::size_of::<i32>()
                + core::mem::size_of::<i32>()
                + (core::mem::size_of::<i32>()
                    * 2
                    * self.decoder.bf.public_symbols_number as usize)
                + self.decoder.bf.stringtab_size as usize
                + self.decoder.ip;

            RunError::ErrorAtOffset(global_offset, e, Instruction::END)
        })?;

        let result = self
            .operand_stack
            .last()
            .copied()
            .expect("completed program must leave a return value on the stack")
            .raw();

        for obj in self.operand_stack.drain(..) {
            Self::dec_ref_if_ptr(obj);
        }

        Ok(result)
    }

    #[inline(always)]
    fn dispatch(&mut self) -> Result<(), InterpreterError> {
        let opcode = self.decoder.next::<u8>()?;
        let index = DISPATCH_INDICES[opcode as usize];
        if index == INVALID_HANDLER {
            return Err(InterpreterError::InvalidOpcode(opcode));
        }
        self.current_opcode = opcode;
        become DISPATCH_TABLE[index as usize](self)
    }

    fn eval_bool(&mut self) -> Result<(), InterpreterError> {
        let index = self.decoder.next::<u8>()? != 0;

        self.push(Object::new_bool(index))?;

        become self.dispatch()
    }

    fn eval_line(&mut self) -> Result<(), InterpreterError> {
        let _ = self.decoder.next::<i32>()?;
        become self.dispatch()
    }

    fn eval_nop(&mut self) -> Result<(), InterpreterError> {
        become self.dispatch()
    }

    fn eval_closure(&mut self) -> Result<(), InterpreterError> {
        let offset = self.decoder.next::<i32>()?;
        let arity = self.decoder.next::<i32>()?;

        if offset < 0 || arity < 0 {
            return Err(InterpreterError::InvalidObjectPointer);
        }

        let callable =
            unsafe { RAP_create_callable_obj(offset as usize, arity as u32, std::ptr::null(), 0) };
        self.push(Object::new(callable))?;

        become self.dispatch()
    }

    /// Invokes a callable value, dispatching foreign calls through libffi
    fn eval_callc(&mut self) -> Result<(), InterpreterError> {
        let argument_count = self.decoder.next::<i32>()?;
        let argument_count = usize::try_from(argument_count)
            .map_err(|_| InterpreterError::NotEnoughArguments("CALLC"))?;
        let callable_index = self
            .operand_stack
            .len()
            .checked_sub(argument_count + 1)
            .ok_or(InterpreterError::NotEnoughArguments("CALLC"))?;
        let callable = self.operand_stack[callable_index];

        if !unsafe { RAP_IS_CALLABLE(callable.raw()) } {
            return Err(InterpreterError::InvalidType("expected callable"));
        }

        let expected_arity = unsafe { RAP_get_callable_arity(callable.raw()) } as usize;
        if expected_arity != argument_count {
            return Err(InterpreterError::CallableArityMismatch {
                expected: expected_arity,
                actual: argument_count,
            });
        }
        #[cfg(all(feature = "ffi", not(target_family = "wasm")))]
        if let Some(result) =
            crate::foreign::call(callable, &self.operand_stack[callable_index + 1..])
        {
            self.release_native_operands(callable_index);
            self.push_owned(result.map_err(InterpreterError::NativeError)?)?;
            become self.dispatch()
        }
        let entry = unsafe { RAP_get_callable_offset_or_ptr(callable.raw()) };

        // The callable sits directly below its args so we remove only that
        // owning reference the arguments stay in their original order for
        // BEGIN to frame them
        let callable = self.operand_stack.remove(callable_index);
        Self::dec_ref_if_ptr(callable);
        self.push(Object::new_boxed(self.decoder.ip as i64))?;
        self.decoder.ip = entry;

        become self.dispatch()
    }

    /// Drops stack-owned references consumed by a foreign operation
    fn release_native_operands(&mut self, start: usize) {
        for argument in self.operand_stack.drain(start..) {
            Self::dec_ref_if_ptr(argument);
        }
    }

    fn push_owned(&mut self, object: Object) -> Result<(), InterpreterError> {
        if let Err(error) = self.push(object) {
            Self::dec_ref_if_ptr(object);
            return Err(error);
        }
        Ok(())
    }

    fn eval_load_ref(&mut self) -> Result<(), InterpreterError> {
        panic!("You shouldn't be here")
    }

    fn eval_array(&mut self) -> Result<(), InterpreterError> {
        // let Instruction::ARRAY { n } = instr else {
        //     return Err(InterpreterError::InvalidObjectPointer);
        // };

        // let mut obj = self.pop()?;

        // let Some(lama_type) = obj.lama_type() else {
        //     self.push(Object::new_boxed(0))?;

        //     let encoding = self.decoder.next::<u8>()?;
        //     let instr = self.decoder.decode(encoding)?;

        //     become DISPATCH_TABLE[instr.discriminant() as usize](self, instr)
        // };

        // // check aggregate type
        // if lama_type != lama_type_ARRAY {
        //     self.push(Object::new_boxed(0))?;
        // } else {
        //     // get length of array
        //     let length = unsafe {
        //         Llength(
        //             obj.as_ptr_mut()
        //                 .ok_or(InterpreterError::InvalidObjectPointer)?,
        //         )
        //     };

        //     // check length
        //     if rtUnbox(length) as i32 == n {
        //         self.push(Object::new_boxed(1))?;
        //     } else {
        //         self.push(Object::new_boxed(0))?;
        //     }
        // }

        // let encoding = self.decoder.next::<u8>()?;
        // let instr = self.decoder.decode(encoding)?;

        todo!();

        unreachable!()
    }

    fn get_variant_schema(&self, id: i32) -> Result<&RuntimeVariantSchema, InterpreterError> {
        usize::try_from(id)
            .ok()
            .and_then(|id| self.variant_schemas.get(id))
            .ok_or(InterpreterError::InvalidVariantSchema(id))
    }

    fn eval_variant(&mut self) -> Result<(), InterpreterError> {
        let id = self.decoder.next::<i32>()?;
        let count = self.get_variant_schema(id)?.field_names.len();
        if unlikely(self.operand_stack.len() < count) {
            return Err(InterpreterError::StackUnderflow);
        }

        if count == 0 {
            let schema = self.get_variant_schema(id)?;

            // fast path for zero field variants
            let value = unsafe {
                RAP_create_custom_typed_obj(
                    schema.name,
                    schema.field_names.as_ptr().cast_mut(),
                    count,
                    [schema.tag].as_ptr().cast_mut().cast(),
                )
            };
            self.push(Object::new(value))?;
            become self.dispatch()
        } else {
            let start = self.operand_stack.len() - count;
            let values = &self.operand_stack[start..(start + count)];
            let mut payload = vec![0u8; 2 + count * core::mem::size_of::<usize>()];
            let tag = self.get_variant_schema(id)?.tag;
            payload[..2].copy_from_slice(&tag.to_le_bytes());
            for (index, value) in values.iter().enumerate() {
                unsafe {
                    payload
                        .as_mut_ptr()
                        .add(2 + index * core::mem::size_of::<usize>())
                        .cast::<usize>()
                        .write_unaligned(value.raw());
                }
            }

            // Removing the arguments transfers their owning stack references to
            // the newly created variant so dont decrement them here
            for _ in 0..count {
                self.pop()?;
            }

            let schema = self.get_variant_schema(id)?;
            let value = unsafe {
                RAP_create_custom_typed_obj(
                    schema.name,
                    schema.field_names.as_ptr().cast_mut(),
                    count,
                    payload.as_ptr().cast_mut().cast(),
                )
            };
            self.push(Object::new(value))?;
            become self.dispatch()
        }
    }

    fn eval_variant_tag(&mut self) -> Result<(), InterpreterError> {
        let value = self.pop()?;
        if unlikely(!unsafe { RAP_IS_VARIANT(value.raw()) }) {
            return Err(InterpreterError::InvalidType("expected variant"));
        }
        let tag = unsafe { RAP_get_variant_tag(value.raw()) };
        Self::dec_ref_if_ptr(value);
        self.push(Object::new_boxed(tag as i64))?;
        become self.dispatch()
    }

    fn eval_is_variant(&mut self) -> Result<(), InterpreterError> {
        let id = self.decoder.next::<i32>()?;
        let schema = self.get_variant_schema(id)?;
        let (name, tag) = (schema.name, schema.tag);
        let value = self.pop()?;
        let matches = unsafe { RAP_variant_matches(value.raw(), name, tag) };
        Self::dec_ref_if_ptr(value);
        self.push(Object::new_bool(matches))?;
        become self.dispatch()
    }

    fn eval_field(&mut self) -> Result<(), InterpreterError> {
        let index = self.decoder.next::<i32>()?;
        let index = usize::try_from(index).map_err(|_| InterpreterError::InvalidFieldIndex)?;
        let value = self.pop()?;
        if unlikely(!unsafe { RAP_IS_VARIANT(value.raw()) }) {
            return Err(InterpreterError::InvalidType("expected variant"));
        }
        let field = unsafe { RAP_get_variant_field_at(value.raw(), index) };
        Self::inc_ref_if_ptr(Object::new(field));
        Self::dec_ref_if_ptr(value);
        self.push(Object::new(field))?;
        become self.dispatch()
    }

    fn eval_set_field(&mut self) -> Result<(), InterpreterError> {
        let index = self.decoder.next::<i32>()?;
        let index = usize::try_from(index).map_err(|_| InterpreterError::InvalidFieldIndex)?;
        // Code generation evaluates: replacement then target
        // object so the variant is at the top
        let variant_value = self.pop()?;
        let value = self.pop()?;
        if unlikely(!unsafe { RAP_IS_VARIANT(variant_value.raw()) }) {
            return Err(InterpreterError::InvalidType("expected variant"));
        }
        unsafe { RAP_set_variant_field_at(variant_value.raw(), index, value.raw()) };
        Self::dec_ref_if_ptr(value);
        Self::dec_ref_if_ptr(variant_value);
        become self.dispatch()
    }

    fn eval_elem(&mut self) -> Result<(), InterpreterError> {
        let index_obj = self.pop()?;
        let collection = self.pop()?;
        let index = index_obj.unbox();

        // Check bounds here because the runtime accepts an unsigned index and
        // text lookup otherwise reaches into its backing storage directly
        let length = Object::new(unsafe { RAP_length(collection.raw()) }).unbox();
        if index < 0 || index >= length {
            return Err(InterpreterError::OutOfBoundsAccess(
                index as usize,
                length as usize,
            ));
        }

        let element =
            unsafe { RAP_get_tuple_item(collection.raw(), u32::try_from(index).unwrap()) };
        self.push(Object::new(element))?;

        Self::dec_ref_if_ptr(collection);
        Self::dec_ref_if_ptr(index_obj);

        become self.dispatch()
    }

    fn eval_sts(&mut self) -> Result<(), InterpreterError> {
        // Stack: [value, slice] (bottom→top), so pop slice first (top),
        // then value (next down).
        let slice = self.pop()?;
        let value = self.pop()?;

        unsafe { RAP_slice_assign(slice.raw(), value.raw()) };

        // TODO: is this needed?
        Self::dec_ref_if_ptr(slice);
        Self::dec_ref_if_ptr(value);

        become self.dispatch()
    }

    fn eval_cjmp(&mut self) -> Result<(), InterpreterError> {
        let offset_at = self.decoder.next::<i32>()?;
        let kind = match self.current_opcode & 0x0f {
            0 => CompareJumpKind::ISZERO,
            1 => CompareJumpKind::ISNONZERO,
            _ => return Err(InterpreterError::InvalidOpcode(self.current_opcode)),
        };

        let obj = self.pop()?;
        let Some(value) = obj.get_bool() else {
            return Err(InterpreterError::InvalidType("expected Bool"));
        };

        match kind {
            CompareJumpKind::ISNONZERO => {
                if value {
                    self.decoder.ip = offset_at as usize;
                }
            }
            CompareJumpKind::ISZERO => {
                if !value {
                    self.decoder.ip = offset_at as usize;
                }
            }
        }

        // println!(
        //     "cjmp {:?} called to {} | {:x} | {}",
        //     kind, offset_at, self.decoder.bf.code_section[offset_at as usize], value
        // );

        become self.dispatch()
    }

    /// Runs a foreign builtin, consuming its operands and pushing an owned result
    fn eval_foreign_builtin(&mut self, name: Builtin, count: i32) -> Result<(), InterpreterError> {
        if name == Builtin::Native && count != 4 {
            return Err(InterpreterError::NativeError(
                "подкл_си ожидает четыре аргумента: библиотеку, символ, типы аргументов и тип результата".into(),
            ));
        }
        let count = usize::try_from(count).map_err(|_| InterpreterError::StackUnderflow)?;
        let start = self
            .operand_stack
            .len()
            .checked_sub(count)
            .filter(|&start| start >= self.global_areas_size)
            .ok_or(InterpreterError::StackUnderflow)?;
        #[cfg(all(feature = "ffi", not(target_family = "wasm")))]
        let result = self.foreign.builtin(name, &self.operand_stack[start..]);
        #[cfg(all(not(feature = "ffi"), not(target_family = "wasm")))]
        let result: Result<Object, String> = Err(
            "Поддержка C отключена в этой сборке; пересоберите с настройками по умолчанию".into(),
        );
        #[cfg(target_family = "wasm")]
        let result: Result<Object, String> =
            Err("Прямые вызовы C недоступны на платформе Wasm".into());
        self.release_native_operands(start);
        self.push_owned(result.map_err(InterpreterError::NativeError)?)
    }

    fn eval_call_builtin(&mut self) -> Result<(), InterpreterError> {
        // println!("in eval_call_builtin: {:?}", instr);

        let subopcode = self.current_opcode - 0x70;
        let name = Builtin::try_from(subopcode)
            .map_err(|_| InterpreterError::InvalidOpcode(self.current_opcode))?;

        let n = if name.has_argument_count() {
            self.decoder.next::<i32>()?
        } else {
            0
        };

        match name {
            Builtin::Arguments => {
                let arguments = *self
                    .arguments
                    .get_or_insert_with(|| Object::new_tuple(0, &mut []));

                // The stack gets its own reference, should release it if pushing fails
                Self::inc_ref_if_ptr(arguments);
                self.push_owned(arguments)?;
            }
            Builtin::Native
            | Builtin::CType
            | Builtin::CStruct
            | Builtin::CValue
            | Builtin::CArray
            | Builtin::CField
            | Builtin::CElement => {
                self.eval_foreign_builtin(name, n)?;
            }
            Builtin::Llength => {
                let obj = self.pop()?;

                // RAP_length returns RAP_Value (boxed SMI)
                let length = unsafe { RAP_length(obj.raw()) };
                // Consume the popped argument. If a result-style alias with the
                // same raw pointer is pushed below, its dec is guarded.
                Self::dec_ref_if_ptr(obj);

                self.push(Object::new(length))?;
            }
            Builtin::Lread => unsafe {
                // `n` packs the format flag (bit 30) with arg count
                // signaling whether we want typed or unptyed (text) input
                let typed_bit = n & LWRITE_NEWLINE_FLAG;
                let is_typed = typed_bit != 0;
                let n = n & LWRITE_NEWLINE_MASK;
                let arg_count = n as usize;

                let RAP_input_func = if is_typed {
                    RAP_input_value
                } else {
                    RAP_input_text
                };

                // Parses a line of stdin into a typed RAP_Value (int/float/text).
                for _ in 0..arg_count {
                    self.push(Object::new(RAP_input_func()))?;
                }
            },
            Builtin::Lwrite => unsafe {
                // `n` packs the newline flag (bit 30) with the real argument count
                let newline_bit = n & LWRITE_NEWLINE_FLAG;
                let n = n & LWRITE_NEWLINE_MASK;
                let len = self.operand_stack.len();

                if n != 0 {
                    let borrow_operand_stack_elements =
                        &mut self.operand_stack[len - (n as usize)..len];
                    for obj in borrow_operand_stack_elements {
                        let cstr = CString::from_raw(RAP_stringify_object(obj.raw()));
                        libc::printf(cstr.as_ptr());
                    }
                    if newline_bit != 0 {
                        libc::printf(c"\n".as_ptr());
                    }
                }
                for _ in 0..n {
                    let obj = self.pop()?;
                    // `printf` borrows the string only for the duration of the
                    // call
                    // once printed, the argument's owning reference must be released.
                    Self::dec_ref_if_ptr(obj);
                }
            },
            Builtin::Abs | Builtin::Sqrt | Builtin::Floor | Builtin::Round => {
                // These are always unary by construction
                let value = self.pop()?;
                let result = unsafe {
                    match name {
                        Builtin::Abs => RAP_abs(value.raw()),
                        Builtin::Sqrt => RAP_sqrt(value.raw()),
                        Builtin::Floor => RAP_floor(value.raw()),
                        Builtin::Round => RAP_round(value.raw()),
                        _ => unreachable!(),
                    }
                };
                // The operand was a reference onto the stack - release it once
                // the call has consumed it (unless the result aliases it?)
                Self::dec_ref_if_ptr(value);
                self.push(Object::new(result))?;
            }
            Builtin::Tint => {
                let value = self.pop()?;
                let result = unsafe { RAP_IS_SMI(value.raw()) };
                Self::dec_ref_if_ptr(value);
                self.push(Object::new_bool(result))?;
            }
            Builtin::Tbool => {
                let value = self.pop()?;
                let result = unsafe { RAP_IS_BOOL(value.raw()) };
                Self::dec_ref_if_ptr(value);
                self.push(Object::new_bool(result))?;
            }
            Builtin::Tfloat => {
                let value = self.pop()?;
                let result = unsafe { RAP_IS_FLOAT(value.raw()) };
                Self::dec_ref_if_ptr(value);
                self.push(Object::new_bool(result))?;
            }
            Builtin::Ttext => {
                let value = self.pop()?;
                let result = unsafe { RAP_IS_TEXT(value.raw()) };
                Self::dec_ref_if_ptr(value);
                self.push(Object::new_bool(result))?;
            }
            Builtin::Ttuple => {
                let value = self.pop()?;
                let result = unsafe { RAP_IS_TUPLE(value.raw()) };
                Self::dec_ref_if_ptr(value);
                self.push(Object::new_bool(result))?;
            }
            Builtin::Tslice => {
                let value = self.pop()?;
                let result = unsafe { RAP_IS_SLICE(value.raw()) };
                Self::dec_ref_if_ptr(value);
                self.push(Object::new_bool(result))?;
            }
            Builtin::Tnull => {
                let value = self.pop()?;
                let result = unsafe { RAP_IS_NULL(value.raw()) };
                Self::dec_ref_if_ptr(value);
                self.push(Object::new_bool(result))?;
            }
        }

        become self.dispatch()
    }

    fn eval_call(&mut self) -> Result<(), InterpreterError> {
        let offset = self.decoder.next::<i32>()?;
        let _n = self.decoder.next::<i32>()?;

        // Push old instruction pointer
        // `BEGIN` instruction will collect it
        self.push(Object::new_boxed(self.decoder.ip as i64))?;

        // // Push empty closure object
        // self.push(Object::new_empty())?;

        self.decoder.ip = offset as usize;

        become self.dispatch()
    }

    fn eval_swap(&mut self) -> Result<(), InterpreterError> {
        let value1 = self.pop()?;
        let value2 = self.pop()?;
        self.push(value1)?;
        self.push(value2)?;

        become self.dispatch()
    }

    fn eval_dup(&mut self) -> Result<(), InterpreterError> {
        let value = self.pop()?;
        self.push(value)?;
        self.push(value)?;

        Self::inc_ref_if_ptr(value);

        become self.dispatch()
    }

    fn eval_drop(&mut self) -> Result<(), InterpreterError> {
        let obj = self.pop()?;
        Self::dec_ref_if_ptr(obj);

        become self.dispatch()
    }

    fn eval_load_global(&mut self) -> Result<(), InterpreterError> {
        let index = self.decoder.next::<i32>()? as usize;
        let value = self.globals()[index];

        Self::inc_ref_if_ptr(value);
        self.push(value)?;

        become self.dispatch()
    }

    fn eval_load_local(&mut self) -> Result<(), InterpreterError> {
        let index = self.decoder.next::<i32>()? as usize;
        let value = self.load_local(index)?;

        Self::inc_ref_if_ptr(value);
        self.push(value)?;

        become self.dispatch()
    }

    fn eval_load_arg(&mut self) -> Result<(), InterpreterError> {
        let index = self.decoder.next::<i32>()? as usize;
        let value = self.load_arg(index)?;

        Self::inc_ref_if_ptr(value);
        self.push(value)?;

        become self.dispatch()
    }

    fn eval_load_capture(&mut self) -> Result<(), InterpreterError> {
        todo!("captured-variable loads are not implemented")
    }

    fn eval_store_global(&mut self) -> Result<(), InterpreterError> {
        let index = self.decoder.next::<i32>()? as usize;
        let value = self.pop()?;
        let old = self.globals()[index];
        self.globals_mut()[index] = value;

        // The popped value transfers one owning reference into the slot - so the
        // old slot reference must be released even when both values point to
        // the same object (e.g. `x = x`)
        Self::dec_ref_if_ptr(old);

        become self.dispatch()
    }

    fn eval_store_local(&mut self) -> Result<(), InterpreterError> {
        let index = self.decoder.next::<i32>()? as usize;
        let value = self.pop()?;
        let old = self.store_local(index, value)?;

        Self::dec_ref_if_ptr(old);

        become self.dispatch()
    }

    fn eval_store_arg(&mut self) -> Result<(), InterpreterError> {
        let index = self.decoder.next::<i32>()? as usize;
        let value = self.pop()?;
        let old = self.store_arg(index, value)?;

        Self::dec_ref_if_ptr(old);

        become self.dispatch()
    }

    fn eval_store_capture(&mut self) -> Result<(), InterpreterError> {
        todo!("captured-variable stores are not implemented")
    }

    fn eval_end(&mut self) -> Result<(), InterpreterError> {
        let return_value = self
            .pop()
            .map_err(|_| InterpreterError::NotEnoughArguments("END"))?;

        let argument_count = self.frame_arg_count;
        let local_count = self.frame_local_count;
        let return_frame_pointer = self.frame_return_pointer()?;
        let return_ip = self.frame_return_ip()?;
        let arguments_start = self
            .frame_pointer
            .checked_sub(argument_count)
            .ok_or(InterpreterError::NotEnoughArguments("END arguments"))?;
        let frame_end = self
            .frame_pointer
            .checked_add(5 + local_count)
            .ok_or(InterpreterError::StackOverflow)?;
        if self.operand_stack.len() < frame_end {
            return Err(InterpreterError::NotEnoughArguments("END frame"));
        }

        // Each argument, metadata, and local slot is an owning stack slot
        // The return value was popped above and retains its own reference
        for object in self.operand_stack[arguments_start..frame_end]
            .iter()
            .copied()
        {
            Self::dec_ref_if_ptr(object);
        }
        self.operand_stack.truncate(arguments_start);

        self.frame_pointer = return_frame_pointer;
        self.decoder.ip = return_ip;
        self.push(return_value)?;

        if self.frame_pointer == self.global_areas_size {
            return Ok(());
        }

        self.frame_arg_count =
            self.frame_stack_value(1, "caller frame arg count")?.unbox() as usize;
        self.frame_local_count = self
            .frame_stack_value(2, "caller frame local count")?
            .unbox() as usize;

        become self.dispatch()
    }

    fn eval_begin(&mut self) -> Result<(), InterpreterError> {
        let payload = self.decoder.next::<i32>()?;
        let locals = usize::try_from(self.decoder.next::<i32>()?)
            .map_err(|_| InterpreterError::NotEnoughArguments("BEGIN locals"))?;
        let stack_size_for_function = payload >> 16;
        let args = (payload & 0xFFFF) as usize;

        if self.operand_stack.len() + stack_size_for_function as usize > MAX_OPERAND_STACK_SIZE {
            return Err(InterpreterError::StackOverflow);
        }

        // Top object is either return_ip or a closure obj
        let ret_ip = self
            .pop()
            .map_err(|_| InterpreterError::NotEnoughArguments("BEGIN"))?;

        // Save previous frame pointer
        let ret_frame_pointer = self.frame_pointer;

        if self.operand_stack.len() < args {
            return Err(InterpreterError::NotEnoughArguments("BEGIN arguments"));
        }

        self.frame_pointer = self.operand_stack.len();
        self.frame_arg_count = args;
        self.frame_local_count = locals;

        // the closure slot must still exist for the frame layout expected
        self.push(Object::new_empty())?;

        // Push arg and local count
        self.push(Object::new_boxed(args as i64))?;
        self.push(Object::new_boxed(locals as i64))?;

        // Push return frame pointer and ip
        // 1. Where to return in sack operand
        self.push(Object::new_boxed(ret_frame_pointer as i64))?;
        // 2. Where to return in the bytecode after this call
        self.push(ret_ip)?;

        // Initialize local variables with 0
        // We create them as boxed objects
        for _ in 0..locals {
            self.push(Object::new_boxed(0))?;
        }

        become self.dispatch()
    }

    fn eval_cbegin(&mut self) -> Result<(), InterpreterError> {
        // let Instruction::CBEGIN {
        //     args: payload,
        //     locals,
        //     ..
        // } = instr
        // else {
        //     return Err(InterpreterError::InvalidObjectPointer);
        // };

        // let stack_size_for_function = payload >> 16;
        // let args = (payload & 0xFFFF) as usize;

        // // Top object is a closure obj
        // let closure_obj = self
        //     .pop()
        //     .map_err(|_| InterpreterError::NotEnoughArguments("BEGIN"))?;

        // let ret_ip = self
        //     .pop()
        //     .map_err(|_| InterpreterError::NotEnoughArguments("BEGIN"))?;

        // let frame_closure_copy = closure_obj.clone();

        // // Save previous frame pointer
        // let ret_frame_pointer = self.frame_pointer;

        // // Set new frame pointer as index into operand stack
        // #[cfg(feature = "runtime_checks")]
        // if self.operand_stack.0.is_empty() {
        //     return Err(InterpreterError::NotEnoughArguments("BEGIN"));
        // }
        // self.frame_pointer = self.operand_stack_len + 1;

        // // Push closure object onto operand stack
        // self.push(closure_obj)?;

        // // Push arg and local count
        // self.push(Object::new_boxed(args as i64))?;
        // self.push(Object::new_boxed(locals as i64))?;

        // // Push return frame pointer and ip
        // // 1. Where to return in sack operand
        // self.push(Object::new_boxed(ret_frame_pointer as i64))?;
        // // 2. Where to return in the bytecode after this call
        // self.push(ret_ip)?;

        // // Initialize local variables with 0
        // // We create them as boxed objects
        // for _ in 0..locals {
        //     self.push(Object::new_boxed(0))?;
        // }

        // let mut frame = FrameMetadata::get_from_stack(&self.operand_stack.0, self.frame_pointer)
        //     .ok_or(InterpreterError::NotEnoughArguments(
        //         "trying to call closure frame",
        //     ))?;
        // frame.save_closure(&mut self.operand_stack.0, self.frame_pointer, closure_obj);

        // let encoding = self.decoder.next::<u8>()?;
        // let instr = self.decoder.decode(encoding)?;

        // become DISPATCH_TABLE[instr.discriminant() as usize](self, instr)

        todo!();
    }

    fn eval_sta(&mut self) -> Result<(), InterpreterError> {
        let aggregate = self.pop()?;
        let index = self.pop()?;
        let value = self.pop()?;

        let obj = unsafe { RAP_set_tuple_item(aggregate.raw(), index.unbox() as u32, value.raw()) };

        // RAP_set_tuple_item returns the same aggregate.
        self.push(Object::new(obj))?;

        Self::dec_ref_if_ptr(index);
        Self::dec_ref_if_ptr(value);

        become self.dispatch()
    }

    fn eval_jmp(&mut self) -> Result<(), InterpreterError> {
        let offset_at = self.decoder.next::<i32>()?;

        // NOTE: Frame shifting is delegated to `BEGIN` instruction

        // println!(
        //     "jmp called to {} | {:x}",
        //     offset_at, self.decoder.bf.code_section[offset_at as usize]
        // );

        self.decoder.ip = offset_at as usize;

        become self.dispatch()
    }

    fn eval_string(&mut self) -> Result<(), InterpreterError> {
        let index = self.decoder.next::<i32>()?;

        let string_bytes = self
            .decoder
            .bf
            .get_string_at_offset(index as usize)
            .map_err(|_| InterpreterError::StringIndexOutOfBounds)?;
        let string = CStr::from_bytes_with_nul(string_bytes)
            .map_err(|_| InterpreterError::InvalidCString)?;

        self.push(Object::new_string(string))?;

        become self.dispatch()
    }

    fn eval_const(&mut self) -> Result<(), InterpreterError> {
        let index = self.decoder.next::<i32>()?;

        self.push(Object::new_boxed(index as i64))?;

        become self.dispatch()
    }

    fn eval_binop_add(&mut self) -> Result<(), InterpreterError> {
        let right = self.pop()?;
        let left = self.pop()?;
        let result = if isSMI(left.raw()) && isSMI(right.raw()) {
            Object::new_boxed(left.unbox() + right.unbox())
        } else if let (Some(left_value), Some(right_value)) = (left.as_float(), right.as_float()) {
            Self::consume_float_binop(left, right, left_value + right_value)
        } else {
            let raw = unsafe { RAP_add(left.raw(), right.raw()) };
            Self::consume_runtime_binop(left, right, raw)
        };
        self.push(result)?;
        become self.dispatch()
    }

    fn eval_binop_subtract(&mut self) -> Result<(), InterpreterError> {
        let right = self.pop()?;
        let left = self.pop()?;
        let result = if isSMI(left.raw()) && isSMI(right.raw()) {
            Object::new_boxed(left.unbox() - right.unbox())
        } else if let (Some(left_value), Some(right_value)) = (left.as_float(), right.as_float()) {
            Self::consume_float_binop(left, right, left_value - right_value)
        } else {
            let raw = unsafe { RAP_subtract(left.raw(), right.raw()) };
            Self::consume_runtime_binop(left, right, raw)
        };
        self.push(result)?;
        become self.dispatch()
    }

    fn eval_binop_multiply(&mut self) -> Result<(), InterpreterError> {
        let right = self.pop()?;
        let left = self.pop()?;
        let result = if isSMI(left.raw()) && isSMI(right.raw()) {
            Object::new_boxed(left.unbox() * right.unbox())
        } else if let (Some(left_value), Some(right_value)) = (left.as_float(), right.as_float()) {
            Self::consume_float_binop(left, right, left_value * right_value)
        } else {
            let raw = unsafe { RAP_multiply(left.raw(), right.raw()) };
            Self::consume_runtime_binop(left, right, raw)
        };
        self.push(result)?;
        become self.dispatch()
    }

    fn eval_binop_divide(&mut self) -> Result<(), InterpreterError> {
        let right = self.pop()?;
        let left = self.pop()?;
        if isSMI(right.raw()) && right.unbox() == 0 {
            return Err(InterpreterError::DivisionByZero);
        }
        let result = if isSMI(left.raw()) && isSMI(right.raw()) && left.unbox() % right.unbox() == 0
        {
            Object::new_boxed(left.unbox() / right.unbox())
        } else {
            let raw = unsafe { RAP_divide(left.raw(), right.raw()) };
            Self::consume_runtime_binop(left, right, raw)
        };
        self.push(result)?;
        become self.dispatch()
    }

    fn eval_binop_modulo(&mut self) -> Result<(), InterpreterError> {
        let right = self.pop()?;
        let left = self.pop()?;
        if isSMI(right.raw()) && right.unbox() == 0 {
            return Err(InterpreterError::DivisionByZero);
        }
        let result = if isSMI(left.raw()) && isSMI(right.raw()) {
            let right = right.unbox();
            let mut remainder = left.unbox() % right;
            if remainder != 0 && ((remainder < 0) != (right < 0)) {
                remainder += right;
            }
            Object::new_boxed(remainder)
        } else {
            let raw = unsafe { RAP_modulo(left.raw(), right.raw()) };
            Self::consume_runtime_binop(left, right, raw)
        };
        self.push(result)?;
        become self.dispatch()
    }

    fn eval_binop_less_than(&mut self) -> Result<(), InterpreterError> {
        let right = self.pop()?;
        let left = self.pop()?;
        let result = if isSMI(left.raw()) && isSMI(right.raw()) {
            Object::new_bool(left.unbox() < right.unbox())
        } else {
            let raw = unsafe { RAP_less_than(left.raw(), right.raw()) };
            Self::consume_runtime_binop(left, right, raw)
        };
        self.push(result)?;
        become self.dispatch()
    }

    fn eval_binop_less_or_equal(&mut self) -> Result<(), InterpreterError> {
        let right = self.pop()?;
        let left = self.pop()?;
        let result = if isSMI(left.raw()) && isSMI(right.raw()) {
            Object::new_bool(left.unbox() <= right.unbox())
        } else {
            let raw = unsafe { RAP_less_or_equal(left.raw(), right.raw()) };
            Self::consume_runtime_binop(left, right, raw)
        };
        self.push(result)?;
        become self.dispatch()
    }

    fn eval_binop_greater_than(&mut self) -> Result<(), InterpreterError> {
        let right = self.pop()?;
        let left = self.pop()?;
        let result = if isSMI(left.raw()) && isSMI(right.raw()) {
            Object::new_bool(left.unbox() > right.unbox())
        } else {
            let raw = unsafe { RAP_greater_than(left.raw(), right.raw()) };
            Self::consume_runtime_binop(left, right, raw)
        };
        self.push(result)?;
        become self.dispatch()
    }

    fn eval_binop_greater_or_equal(&mut self) -> Result<(), InterpreterError> {
        let right = self.pop()?;
        let left = self.pop()?;
        let result = if isSMI(left.raw()) && isSMI(right.raw()) {
            Object::new_bool(left.unbox() >= right.unbox())
        } else {
            let raw = unsafe { RAP_greater_or_equal(left.raw(), right.raw()) };
            Self::consume_runtime_binop(left, right, raw)
        };
        self.push(result)?;
        become self.dispatch()
    }

    fn eval_binop_equal(&mut self) -> Result<(), InterpreterError> {
        let right = self.pop()?;
        let left = self.pop()?;
        let result = if isSMI(left.raw()) && isSMI(right.raw()) {
            Object::new_bool(left.unbox() == right.unbox())
        } else if let (Some(left), Some(right)) = (left.get_bool(), right.get_bool()) {
            Object::new_bool(left == right)
        } else {
            let raw = unsafe { RAP_equal(left.raw(), right.raw()) };
            Self::consume_runtime_binop(left, right, raw)
        };
        self.push(result)?;
        become self.dispatch()
    }

    fn eval_binop_not_equal(&mut self) -> Result<(), InterpreterError> {
        let right = self.pop()?;
        let left = self.pop()?;
        let result = if isSMI(left.raw()) && isSMI(right.raw()) {
            Object::new_bool(left.unbox() != right.unbox())
        } else if let (Some(left), Some(right)) = (left.get_bool(), right.get_bool()) {
            Object::new_bool(left != right)
        } else {
            let raw = unsafe { RAP_not_equal(left.raw(), right.raw()) };
            Self::consume_runtime_binop(left, right, raw)
        };
        self.push(result)?;
        become self.dispatch()
    }

    fn eval_binop_and(&mut self) -> Result<(), InterpreterError> {
        let right = self.pop()?;
        let left = self.pop()?;
        let result = if let (Some(left), Some(right)) = (left.get_bool(), right.get_bool()) {
            Object::new_bool(left && right)
        } else {
            let raw = unsafe { RAP_and(left.raw(), right.raw()) };
            Self::consume_runtime_binop(left, right, raw)
        };
        self.push(result)?;
        become self.dispatch()
    }

    fn eval_binop_or(&mut self) -> Result<(), InterpreterError> {
        let right = self.pop()?;
        let left = self.pop()?;
        let result = if let (Some(left), Some(right)) = (left.get_bool(), right.get_bool()) {
            Object::new_bool(left || right)
        } else {
            let raw = unsafe { RAP_or(left.raw(), right.raw()) };
            Self::consume_runtime_binop(left, right, raw)
        };
        self.push(result)?;
        become self.dispatch()
    }

    fn eval_binop_floor_divide(&mut self) -> Result<(), InterpreterError> {
        let right = self.pop()?;
        let left = self.pop()?;
        if isSMI(right.raw()) && right.unbox() == 0 {
            return Err(InterpreterError::DivisionByZero);
        }
        let result = if isSMI(left.raw()) && isSMI(right.raw()) {
            let right = right.unbox();
            let left = left.unbox();
            let mut quotient = left / right;
            let remainder = left % right;
            if remainder != 0 && ((remainder < 0) != (right < 0)) {
                quotient -= 1;
            }
            Object::new_boxed(quotient)
        } else {
            let raw = unsafe { RAP_floor_divide(left.raw(), right.raw()) };
            Self::consume_runtime_binop(left, right, raw)
        };
        self.push(result)?;
        become self.dispatch()
    }

    fn eval_binop_power(&mut self) -> Result<(), InterpreterError> {
        let right = self.pop()?;
        let left = self.pop()?;
        let raw = unsafe { RAP_power(left.raw(), right.raw()) };
        let result = Self::consume_runtime_binop(left, right, raw);
        self.push(result)?;
        become self.dispatch()
    }

    /// Both operands are owned stack references to floats
    ///
    /// A uniquely owned operand (rc = 1) can hold the new result because
    /// no local, container, or other stack slot can observe its old value
    #[inline(always)]
    fn consume_float_binop(left: Object, right: Object, result: f64) -> Object {
        unsafe {
            let left_pointer = left.as_ptr_mut_unchecked::<crate::RAP_Object>();
            if (*left_pointer).refcount == 1 {
                (*left_pointer).__bindgen_anon_1.float_val = result;
                Self::dec_ref_if_ptr(right);
                return left;
            }
            let right_pointer = right.as_ptr_mut_unchecked::<crate::RAP_Object>();
            if (*right_pointer).refcount == 1 {
                (*right_pointer).__bindgen_anon_1.float_val = result;
                Self::dec_ref_if_ptr(left);
                return right;
            }
        }
        Self::dec_ref_if_ptr(right);
        Self::dec_ref_if_ptr(left);
        Object::new_float(result)
    }

    #[inline(always)]
    fn consume_runtime_binop(left: Object, right: Object, result: usize) -> Object {
        Self::dec_ref_if_ptr(right);
        Self::dec_ref_if_ptr(left);
        Object::new(result)
    }

    #[inline(always)]
    fn eval_unary(&mut self) -> Result<(), InterpreterError> {
        let op = UnaryOp::try_from(self.current_opcode & 0x0f)
            .map_err(|_| InterpreterError::InvalidOpcode(self.current_opcode))?;

        let value = self.pop()?;

        let result = unsafe {
            match op {
                UnaryOp::Negate => RAP_negate(value.raw()),
                UnaryOp::Not => RAP_not(value.raw()),
            }
        };

        self.push(Object::new(result))?;

        // Decref old value
        Self::dec_ref_if_ptr(value);

        become self.dispatch()
    }

    fn eval_constf(&mut self) -> Result<(), InterpreterError> {
        let value = self.decoder.next::<f64>()?;

        self.push(Object::new_float(value))?;

        become self.dispatch()
    }

    fn eval_tuple(&mut self) -> Result<(), InterpreterError> {
        let n = self.decoder.next::<i32>()?;

        if n == 0 {
            self.push(Object::new_tuple(0, &mut []))?;

            become self.dispatch()
        }

        // Take n elements from stack
        let len = self.operand_stack.len();
        let borrow_operand_stack_elements = &mut self.operand_stack[len - (n as usize)..len];

        let obj = Object::new_tuple(n as usize, borrow_operand_stack_elements);

        // RAP_create_tuple_obj retains every element. Remove and release the
        // original owning stack references now that the tuple owns copies.
        for _ in 0..n {
            let element = self.pop()?;
            Self::dec_ref_if_ptr(element);
        }

        self.push(obj)?;

        become self.dispatch()
    }

    /// Push null value on the operand stack
    fn eval_null(&mut self) -> Result<(), InterpreterError> {
        self.push(Object::new_null())?;

        become self.dispatch()
    }

    /// Resolves a label to an offset
    ///
    /// FIXME: Can it appear here?
    fn eval_label(&mut self) -> Result<(), InterpreterError> {
        // let Instruction::LABEL { name } = instr else {
        //     return Err(InterpreterError::InvalidOpcode(instr.discriminant()));
        // };

        become self.dispatch()
    }

    fn eval_slice(&mut self) -> Result<(), InterpreterError> {
        let bounds = self.decoder.next::<u8>()?;

        // Unlike other builtins, n is not an argument count here:
        // bit 0 says `from` was pushed, and bit 1 says `to` was pushed.
        let to = if bounds & 2 != 0 {
            self.pop()?.unbox()
        } else {
            -1
        };
        let from = if bounds & 1 != 0 {
            self.pop()?.unbox()
        } else {
            0
        };
        let collection = self.pop()?;
        let to = if to < 0 {
            Object::new(unsafe { RAP_length(collection.raw()) }).unbox()
        } else {
            to
        };
        let result = unsafe { RAP_create_slice(collection.raw(), from, to) };
        // slice keeps the parent alive via its own reference
        // (`inc_ref` on the parent) and returns a fresh slice object,
        // the operand we popped is now consumed so release it
        Self::dec_ref_if_ptr(collection);

        self.push(Object::new(result))?;

        become self.dispatch()
    }

    /// Push to the operand stack
    #[inline(always)]
    fn push(&mut self, obj: Object) -> Result<(), InterpreterError> {
        if unlikely(self.operand_stack.len() >= MAX_OPERAND_STACK_SIZE) {
            return Err(InterpreterError::StackOverflow);
        }

        self.operand_stack.push(obj);

        Ok(())
    }

    /// Pop from the operand stack
    #[inline(always)]
    fn pop(&mut self) -> Result<Object, InterpreterError> {
        if unlikely(self.operand_stack.len() <= self.global_areas_size) {
            return Err(InterpreterError::StackUnderflow);
        }

        let obj = self.operand_stack.pop().unwrap();
        Ok(obj)
    }

    #[inline(always)]
    fn inc_ref_if_ptr(obj: Object) {
        if let Some(pointer) = obj.as_ptr_mut::<crate::RAP_Object>() {
            unsafe { (*pointer).refcount += 1 };
        }
    }

    #[inline(always)]
    fn dec_ref_if_ptr(obj: Object) {
        if let Some(pointer) = obj.as_ptr_mut::<crate::RAP_Object>() {
            // Mirror RAP_dec_ref, keeping recursive destruction in the runtime.
            unsafe {
                if !pointer.is_null() {
                    (*pointer).refcount -= 1;
                    if (*pointer).refcount <= 0 {
                        crate::RAP_free_object(pointer);
                    }
                }
            }
        }
    }

    #[inline(always)]
    fn frame_stack_value(
        &self,
        offset: usize,
        operation: &'static str,
    ) -> Result<Object, InterpreterError> {
        self.operand_stack
            .get(self.frame_pointer + offset)
            .copied()
            .ok_or(InterpreterError::NotEnoughArguments(operation))
    }

    #[inline(always)]
    fn frame_return_pointer(&self) -> Result<usize, InterpreterError> {
        Ok(self.frame_stack_value(3, "frame return pointer")?.unbox() as usize)
    }

    #[inline(always)]
    fn frame_return_ip(&self) -> Result<usize, InterpreterError> {
        Ok(self.frame_stack_value(4, "frame return ip")?.unbox() as usize)
    }

    #[inline(always)]
    fn arg_slot_index(&self, index: usize) -> Result<usize, InterpreterError> {
        if index >= self.frame_arg_count {
            return Err(InterpreterError::NotEnoughArguments("LOAD/STORE arg"));
        }

        Ok(self.frame_pointer - self.frame_arg_count + index)
    }

    #[inline(always)]
    fn local_slot_index(&self, index: usize) -> Result<usize, InterpreterError> {
        if index >= self.frame_local_count {
            return Err(InterpreterError::NotEnoughArguments("LOAD/STORE local"));
        }

        Ok(self.frame_pointer + 5 + index)
    }

    #[inline(always)]
    fn load_arg(&self, index: usize) -> Result<Object, InterpreterError> {
        let slot = self.arg_slot_index(index)?;
        self.operand_stack
            .get(slot)
            .copied()
            .ok_or(InterpreterError::NotEnoughArguments("LOAD arg"))
    }

    #[inline(always)]
    fn load_local(&self, index: usize) -> Result<Object, InterpreterError> {
        let slot = self.local_slot_index(index)?;
        self.operand_stack
            .get(slot)
            .copied()
            .ok_or(InterpreterError::NotEnoughArguments("LOAD local"))
    }

    #[inline(always)]
    fn store_arg(&mut self, index: usize, value: Object) -> Result<Object, InterpreterError> {
        let slot = self.arg_slot_index(index)?;
        let old = self.operand_stack[slot];
        self.operand_stack[slot] = value;
        Ok(old)
    }

    #[inline(always)]
    fn store_local(&mut self, index: usize, value: Object) -> Result<Object, InterpreterError> {
        let slot = self.local_slot_index(index)?;
        let old = self.operand_stack[slot];
        self.operand_stack[slot] = value;
        Ok(old)
    }

    /// Returns the current top object on the operand stack, if any
    pub fn peek(&self) -> Option<Object> {
        self.operand_stack.last().cloned()
    }

    /// Take from the operand stack at `index`, relative to the top of the stack
    /// removes the element and returns it
    fn take(&mut self, index: usize) -> Result<Object, InterpreterError> {
        if (self.operand_stack.len() - index - 1) <= self.global_areas_size {
            return Err(InterpreterError::StackUnderflow);
        }

        let relative_index = self.operand_stack.len() - index;
        let taken = self.operand_stack.remove(relative_index);

        // unsafe {
        //     // Move top pointer one object to the left
        //     __gc_stack_bottom = __gc_stack_bottom - core::mem::size_of::<Object>();
        // }
        // let relative_index = self.operand_stack_len - index;

        // let taken = self.operand_stack.0[relative_index].clone();

        // // Remove taken element and shift remaining elements down
        // if relative_index != self.operand_stack_len {
        //     self.operand_stack
        //         .0
        //         .copy_within(relative_index + 1..=self.operand_stack_len, relative_index);
        // }

        // self.operand_stack_len -= 1;

        Ok(taken)
    }

    /// Get global objects which occupy 0..global_size area in operand stack
    fn globals(&self) -> &[Object] {
        &self.operand_stack[0..self.global_areas_size]
    }

    fn globals_mut(&mut self) -> &mut [Object] {
        &mut self.operand_stack[0..self.global_areas_size]
    }
}

impl Drop for Interpreter {
    fn drop(&mut self) {
        // Object is a Copy wrapper around a manually reference-counted value,
        // so Vec's destructor cannot release references left behind by an
        // interpreter error.
        for object in self.operand_stack.drain(..) {
            Self::dec_ref_if_ptr(object);
        }

        if let Some(arguments) = self.arguments.take() {
            Self::dec_ref_if_ptr(arguments);
        }
    }
}

#[derive(Debug, PartialEq)]
pub enum InterpreterError {
    StackUnderflow,
    EndOfCodeSection,
    ReadingMoreThenCodeSection,
    InvalidOpcode(u8),
    InvalidType(&'static str),
    OutOfBoundsAccess(usize, usize),
    InvalidByteSequence(usize),
    StringIndexOutOfBounds,
    InvalidStringPointer,
    InvalidUtf8String,
    InvalidCString,
    InvalidObjectPointer,
    NotEnoughArguments(&'static str),
    InvalidLengthForArray,
    ObjectError(ObjectError),
    InvalidValueRel,
    DivisionByZero,
    DecoderError(DecoderError),
    StackOverflow,
    UnknownLabel(String),
    InvalidVariantSchema(i32),
    InvalidFieldIndex,
    CallableArityMismatch { expected: usize, actual: usize },
    NativeError(String),
}

/// Convert a byte, that couldnt be incoded into an interpreter error.
impl From<u8> for InterpreterError {
    fn from(opcode: u8) -> Self {
        InterpreterError::InvalidOpcode(opcode)
    }
}

impl From<ObjectError> for InterpreterError {
    fn from(err: ObjectError) -> Self {
        InterpreterError::ObjectError(err)
    }
}

impl From<DecoderError> for InterpreterError {
    fn from(err: DecoderError) -> Self {
        InterpreterError::DecoderError(err)
    }
}

impl core::fmt::Display for InterpreterError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            InterpreterError::NativeError(message) => write!(f, "Ошибка C-модуля: {message}"),
            InterpreterError::StackUnderflow => write!(f, "Stack underflow"),
            InterpreterError::EndOfCodeSection => write!(f, "End of code section"),
            InterpreterError::ReadingMoreThenCodeSection => {
                write!(f, "Reading more bytes than code section currently has")
            }
            InterpreterError::InvalidOpcode(opcode) => write!(f, "Invalid opcode: {:#x}", opcode),
            InterpreterError::InvalidType(name) => write!(f, "Invalid type: {}", name),
            InterpreterError::OutOfBoundsAccess(index, length) => write!(
                f,
                "Out of bounds access at index {} with length {}",
                index, length
            ),
            InterpreterError::InvalidByteSequence(ip) => {
                write!(f, "Invalid byte sequence at index {}", ip)
            }
            InterpreterError::StringIndexOutOfBounds => {
                write!(f, "String index out of bounds")
            }
            InterpreterError::InvalidStringPointer => {
                write!(f, "Invalid string pointer")
            }
            InterpreterError::InvalidUtf8String => {
                write!(f, "Invalid UTF-8 string")
            }
            InterpreterError::InvalidCString => {
                write!(f, "Invalid C string")
            }
            InterpreterError::InvalidObjectPointer => {
                write!(f, "Invalid object pointer")
            }
            InterpreterError::NotEnoughArguments(instr) => {
                write!(f, "Not enough arguments for instruction `{}`", instr)
            }
            InterpreterError::InvalidLengthForArray => {
                write!(f, "Invalid length for array")
            }
            InterpreterError::ObjectError(err) => {
                write!(f, "Object creation error: {}", err)
            }
            InterpreterError::InvalidValueRel => {
                write!(
                    f,
                    "Invalid value relation, there is only: Global(0), Local(1), Argument(2) and Captured(3), encountered something else"
                )
            }
            InterpreterError::DivisionByZero => {
                write!(f, "Division by zero")
            }
            InterpreterError::DecoderError(err) => {
                write!(f, "Decoder error: {}", err)
            }
            InterpreterError::StackOverflow => {
                write!(f, "Stack overflow")
            }
            InterpreterError::UnknownLabel(name) => {
                write!(f, "Unknown label: {}", name)
            }
            InterpreterError::InvalidVariantSchema(id) => {
                write!(f, "Invalid variant schema: {}", id)
            }
            InterpreterError::InvalidFieldIndex => write!(f, "Invalid variant field index"),
            InterpreterError::CallableArityMismatch { expected, actual } => write!(
                f,
                "Callable expects {} argument(s), received {}",
                expected, actual
            ),
        }
    }
}

impl core::error::Error for InterpreterError {}

#[derive(Debug)]
pub enum RunError {
    ErrorAtOffset(usize, InterpreterError, Instruction),
    DecoderError(DecoderError),
}

impl core::error::Error for RunError {}

impl core::fmt::Display for RunError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            RunError::ErrorAtOffset(offset, ie, instr) => write!(
                f,
                "Error at offset {}: {} \n  during evaluation of {:?}",
                offset, ie, instr
            ),
            RunError::DecoderError(err) => write!(f, "Decoder error: {}", err),
        }
    }
}

impl From<DecoderError> for RunError {
    fn from(err: DecoderError) -> Self {
        RunError::DecoderError(err)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arguments_stack_overflow_does_not_leak_a_reference() {
        let decoder = Decoder::new(vm_core::bytefile::Bytefile::new());
        let mut interpreter = Interpreter::with_arguments(decoder, &["пример".into()]).unwrap();
        let arguments = interpreter.arguments.unwrap();
        let object = arguments.as_ptr::<crate::RAP_Object>().unwrap();
        let original_refcount = unsafe { (*object).refcount };
        interpreter
            .operand_stack
            .resize(MAX_OPERAND_STACK_SIZE, Object::new_empty());
        interpreter.current_opcode = 0x87;

        assert_eq!(
            interpreter.eval_call_builtin(),
            Err(InterpreterError::StackOverflow)
        );
        assert_eq!(unsafe { (*object).refcount }, original_refcount);
        assert_eq!(interpreter.operand_stack.len(), MAX_OPERAND_STACK_SIZE);
    }

    #[test]
    fn program_arguments_are_shared_within_each_interpreter_only() {
        let decoder = || {
            let mut bytefile = vm_core::bytefile::Bytefile::new();
            for instruction in [
                Instruction::BEGIN { args: 0, locals: 0 },
                Instruction::CALLBUILTIN {
                    name: Builtin::Arguments,
                    n: 0,
                },
                Instruction::END,
            ] {
                bytefile.add_instruction(&instruction).unwrap();
            }
            Decoder::new(bytefile)
        };
        let mut first = Interpreter::with_arguments(decoder(), &["первый".into()]).unwrap();
        let mut second = Interpreter::with_arguments(decoder(), &["другой".into()]).unwrap();
        let mut empty = Interpreter::new(decoder());
        for interpreter in [&mut first, &mut second, &mut empty] {
            let result = interpreter.run_with_result().unwrap();
            assert_eq!(result, interpreter.arguments.unwrap().raw());
        }
        assert_ne!(
            first.arguments.unwrap().raw(),
            second.arguments.unwrap().raw()
        );
        assert_eq!(
            Object::new(unsafe { RAP_length(empty.arguments.unwrap().raw()) }).unbox(),
            0
        );
        assert!(matches!(
            Interpreter::with_arguments(decoder(), &["bad\0argument".into()]),
            Err(InterpreterError::InvalidCString)
        ));
    }

    #[test]
    fn foreign_builtins_cannot_consume_global_slots() {
        for (name, count) in [
            (Builtin::Native, 4),
            (Builtin::CType, 1),
            (Builtin::CStruct, 2),
            (Builtin::CValue, 2),
            (Builtin::CArray, 2),
            (Builtin::CField, 2),
            (Builtin::CElement, 2),
        ] {
            for available in 0..count {
                let mut bytefile = vm_core::bytefile::Bytefile::new();
                bytefile.global_area_size = 4;
                bytefile
                    .add_instruction(&Instruction::CALLBUILTIN { name, n: count })
                    .unwrap();
                let mut interpreter = Interpreter::new(Decoder::new(bytefile));
                interpreter.operand_stack = (0..4 + available)
                    .map(|value| Object::new_boxed(i64::from(value)))
                    .collect();
                let original_stack: Vec<_> = interpreter
                    .operand_stack
                    .iter()
                    .map(|value| value.raw())
                    .collect();
                interpreter.current_opcode = interpreter.decoder.next::<u8>().unwrap();

                assert_eq!(
                    interpreter.eval_call_builtin(),
                    Err(InterpreterError::StackUnderflow),
                    "{name:?}: {available} operands for {count} arguments"
                );
                assert_eq!(
                    interpreter
                        .operand_stack
                        .iter()
                        .map(|value| value.raw())
                        .collect::<Vec<_>>(),
                    original_stack,
                    "{name:?} must leave globals and operands intact"
                );
            }
        }
    }

    #[test]
    fn dispatch_table_specializes_variable_access() {
        assert_eq!(DISPATCH_INDICES[0x21], 9);
        assert_eq!(DISPATCH_INDICES[0x22], 30);
        assert_eq!(DISPATCH_INDICES[0x23], 31);
        assert_eq!(DISPATCH_INDICES[0x24], 32);
        assert_eq!(DISPATCH_INDICES[0x41], 8);
        assert_eq!(DISPATCH_INDICES[0x42], 33);
        assert_eq!(DISPATCH_INDICES[0x43], 34);
        assert_eq!(DISPATCH_INDICES[0x44], 35);
        assert_eq!(DISPATCH_INDICES[0x20], INVALID_HANDLER);
        assert_eq!(DISPATCH_INDICES[0x45], INVALID_HANDLER);
        assert_eq!(DISPATCH_INDICES[0x87], 11);
        assert_eq!(DISPATCH_INDICES[0x88], INVALID_HANDLER);
    }

    #[test]
    fn dispatch_table_specializes_binary_operations() {
        assert_eq!(DISPATCH_INDICES[0x01], 2);
        for opcode in 0x02..=0x0f {
            assert_eq!(DISPATCH_INDICES[opcode], (39 + opcode) as u8);
        }

        let mut handlers = Vec::with_capacity(15);
        for opcode in 0x01..=0x0f {
            handlers.push(DISPATCH_TABLE[DISPATCH_INDICES[opcode] as usize] as usize);
        }
        handlers.sort_unstable();
        handlers.dedup();
        assert_eq!(handlers.len(), 15);
    }
}
