#ifndef RAPIRA_NATIVE_H
#define RAPIRA_NATIVE_H

#include "rapvalue.h"
#include <stddef.h>
#include <stdint.h>

#define RAP_NATIVE_ABI_VERSION 1
#define RAP_NATIVE_OK 0
#define RAP_NATIVE_ERROR 1

typedef struct RAP_Context RAP_Context;
typedef int32_t RAP_Status;

// Arguments are borrowed for the call. On success, *result is one owned value.
// On failure, the wrapper releases its temporaries and leaves *result
// untouched. Wrappers must not unwind, longjmp, or call back into the VM in ABI
// version 1.
typedef RAP_Status (*RAP_NativeFn)(RAP_Context *context, size_t argument_count,
                                   const RAP_Value *arguments,
                                   RAP_Value *result);

typedef struct RAP_NativeFunction {
  const char *name;
  uint32_t arity;
  RAP_NativeFn invoke;
} RAP_NativeFunction;

// Version 1 modules and their descriptors have static lifetime.
typedef struct RAP_NativeModule {
  uint32_t abi_version;
  const char *name;
  size_t function_count;
  const RAP_NativeFunction *functions;
} RAP_NativeModule;

// SDK helpers: extensions need not inspect RAP_Object or its tag layout.
RAP_Status RAP_native_error(RAP_Context *context, const char *message);
RAP_Status RAP_native_number(RAP_Context *context, RAP_Value value,
                             double *result);
RAP_Value RAP_native_float(double value);
void RAP_native_retain(RAP_Value value);
void RAP_native_release(RAP_Value value);
// Produces an owned UTF-8 buffer, including a trailing NUL. Length excludes
// NUL; embedded NULs are preserved. Release with RAP_native_free_utf8.
RAP_Status RAP_native_copy_utf8(RAP_Context *context, RAP_Value value,
                                char **result, size_t *length);
void RAP_native_free_utf8(char *text);

// Host bridge. Error buffers are caller-owned and NUL-terminated when capacity
// > 0.
RAP_Status RAP_bind_native(RAP_Value module_name, RAP_Value function_name,
                           RAP_Value *result, char *error,
                           size_t error_capacity);
RAP_Status RAP_invoke_native(RAP_Value callable, size_t argument_count,
                             const RAP_Value *arguments, RAP_Value *result,
                             char *error, size_t error_capacity);
bool RAP_is_native_callable(RAP_Value callable);

// Payload ownership transfers to the runtime until the last reference is
// released.
RAP_Value RAP_create_foreign_obj(void *payload, void (*destroy)(void *));
void *RAP_foreign_payload(RAP_Value value);
RAP_Value RAP_create_foreign_callable(uint32_t arity, void *payload,
                                      void (*destroy)(void *));
void *RAP_foreign_callable_payload(RAP_Value value);
bool RAP_borrow_tuple_items(RAP_Value value, const RAP_Value **items,
                            size_t *count);
RAP_Status RAP_copy_text_utf8(RAP_Value value, char **result, size_t *length,
                              char *error, size_t error_capacity);

#endif
