# C FFI limitations and implementation priorities

Snapshot date: **2026-11-30**.

Rapira26 can call fixed-signature functions from shared libraries through
libffi, including functions that accept or return ordinary nested C structs
by value. Explicit type descriptors, contiguous arrays, UTF-8 text arguments,
and opaque pointer values are implemented. The raylib demo exercises these
features with a Cyrillic font. C interop is enabled by default in native builds
and uses the four-argument form of `подкл_си`. The former registered-wrapper
API and two-argument binding have been removed.

The next priorities are resource ownership, returned strings, and practical
pointer and buffer operations. Header import should follow these foundations:
generating a declaration does not solve the lifetime or conversion problems
of calling it.

The order below is a proposed implementation sequence, ranked by safety,
usefulness across libraries, and dependencies. It describes the current
implementation, rather than limitations inherent to libffi.

## Priority 1 Ownership and everyday data exchange

### 1 External resource cleanup

**Current limitation:** dropping a foreign-data object frees its storage, but
does not release the resource represented by that storage. Calls such as
`free`, `UnloadFont`, or a library-specific close function remain explicit.
Cleanup after an interpreter error is not guaranteed for these resources.

**Next step:** add explicit owned and borrowed resource handles, an associated
release function, and deterministic close with protection against double
release. Release owned resources on interpreter teardown while retaining the
library and any required parent resource until cleanup finishes. Preserve
dependency ordering, such as unloading a font before its graphics context.

**Acceptance:** normal close, repeated close, argument validation failure,
and interpreter failure do not leak or double-free an owned resource.
Borrowed resources never invoke an owning destructor.

### 2 Returned strings and persistent text buffers

**Current limitation:** `cstring` is argument-only. It creates a UTF-8 buffer
for the call and rejects embedded NULs. There is no operation to copy text
from a returned `char *`, even though that address can be returned as an
opaque `pointer`. There is also no explicit persistent C-string object for
libraries that retain a text argument after the call.

**Next step:** provide explicit pointer-to-text copying with a length or
documented terminator contract, plus owned persistent UTF-8 buffers. Distinguish
borrowed strings from strings requiring a library-specific release function.
Use byte buffers for binary data instead of treating it as terminated text.

**Acceptance:** borrowed and allocated returned strings, NULL, Unicode,
explicit lengths, and a library retaining an input buffer have defined
conversion and ownership behavior.

### 3 Typed pointers and writable buffers

**Current limitation:** `pointer` accepts an existing foreign pointer, a
C-array address, or `пусто`. There is no general dereference, pointer arithmetic,
cast, or address-of operation for a standalone struct or field. Rapira can
read fields and array elements, but cannot assign to them directly. C can
already modify array storage passed as a pointer; output parameters backed
by such arrays are therefore possible today.

**Next step:** add typed pointer descriptions, address-of for owned values,
field and element setters, and bounded views over known storage. Keep parent
storage alive through every derived view. Specify how pointers into externally
owned memory differ from views over Rapira-owned buffers.

**Acceptance:** a `T *` output parameter, a pointer to a struct, a binary output
buffer, and a view surviving removal of its original Rapira variable work
without losing their storage owner. Invalid indices and writes of incompatible
types fail before memory is accessed.

## Priority 2 Broader library coverage

### 4 Callbacks from C into Rapira

C cannot invoke a Rapira callable. This prevents direct use of comparator
callbacks, many event handlers, and libraries that deliver results through
callbacks. Add callback trampolines together with retained callable state,
explicit callback lifetime, and interpreter reentry rules. Start with
synchronous callbacks on the calling thread; asynchronous and foreign-thread
callbacks require a separate threading design. Errors must not unwind through C.

### 5 Additional C type representations

Unions, bitfields, packed structs, inline array fields, and flexible-array
members have no descriptors. Several scalar spellings and representations
are also absent, including `char`, `short`, `long`, and `long double`.
Enum declarations and constants are not imported, although a known numeric
enum value can be passed using its correctly matched integer representation.

Extend the type model with explicit ABI rules and C layout probes for each
new representation. Do not approximate a union or packed struct with an
ordinary struct. Constants can be exported before implementing header parsing.

### 6 Full-width integer values

The FFI recognizes `int64_t`, `uint64_t`, and `size_t`, but their numeric values
still have to fit Rapira's integer representation. On the current 64-bit
runtime that is a signed 32-bit SMI. Wider scalar results and field reads are
rejected rather than truncated; equally wide arguments cannot be expressed
as ordinary Rapira integers.

Choose a representation for full-width integers, either through language-level
integer expansion or explicit foreign scalar values. Test signed and unsigned
limits and exact round trips without converting through floating point.

### 7 Native error channels

Binding and conversion errors become interpreter errors. C function failures
reported through `errno` or platform-specific error state have no dedicated
capture API, and integer status codes have no automatic interpretation.
Status values and opaque pointer results can already be returned to Rapira.

Add explicit error-state capture immediately around the foreign call and
library-specific helpers for interpreting results. Avoid treating every NULL
or negative result as failure: that meaning belongs to the library contract.

## Priority 3 Convenience and additional targets

### 8 Header and declaration import

Every function signature and struct layout is currently written by hand.
There is no C declaration parser, header importer, typedef importer, or macro
constant extraction. Add binding generation from C compiler metadata after
the necessary value representations exist. Generated declarations still need
ownership and lifetime annotations that a C signature alone cannot supply.

### 9 Variadic calls and alternate calling conventions

Bindings describe fixed argument lists using the default platform C ABI.
There is no variadic-call interface or explicit calling-convention selection.
Functions such as `printf` require an appropriate fixed-signature wrapper.
Add variadic signatures with C default argument promotions and explicit ABI
selection only with target-specific tests. Libffi support alone does not
expose these capabilities to Rapira.

### 10 Global variables

The loader binds function symbols only. There is no typed access to exported
C global variables. Add variable bindings using the same conversion, mutability,
library lifetime, and pointer ownership rules as other foreign data.

### 11 Platforms beyond Linux desktop

Direct FFI has been validated on Linux desktop and is enabled by default.
Native builds can explicitly disable it with `--no-default-features`.
Windows and macOS are unvalidated; discovery of the right library, ABI details,
graphics thread requirements, and integration tests still need platform work.

Direct loading is deliberately disabled for Wasm targets. Browser or WASI
integration would need an appropriate host-import or static-linking design;
it is not achieved by making a desktop shared library available to the loader.

### 12 C++ interfaces

There is no direct support for C++ classes, overloads, virtual methods, name
mangling, or exceptions. Use a C-compatible wrapper API around C++ libraries.
A full C++ binding system is a separate project, rather than an incremental
extension to the current C signature interface.

## Trust boundary and current workarounds

Rapira validates argument counts, its own value conversions, array indices,
and declared struct identity. It cannot establish that a supplied signature
matches the actual library symbol or that an arbitrary C function obeys the
declared memory contract. Native code executes in the VM process; neither
libffi nor these checks provide isolation from invalid native memory accesses.

For unsupported signatures, complex conversions, and library-specific
ownership, write a C-compatible helper in an ordinary shared library and bind
it through libffi. Such a helper accepts and returns C values; it does not
register Rapira extensions or use a Rapira-specific wrapper ABI.

Implementation references:

- [Foreign types and calls](../crates/vm-interp/src/foreign.rs)
- [Internal foreign-value runtime bridge](../runtime/foreign.h)
- [Usage and raylib demo](../README.md)
- [FFI integration tests](../crates/cli/tests/ffi.rs)
