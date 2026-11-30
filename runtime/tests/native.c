#include "../runtime.h"
#include <assert.h>
#include <stdlib.h>
#include <string.h>

extern int rap_alloc_count;

static RAP_Status echo(RAP_Context *context, size_t argument_count,
                       const RAP_Value *arguments, RAP_Value *result) {
  (void)argument_count;
  char *encoded = NULL;
  size_t length;
  assert(RAP_native_copy_utf8(context, arguments[0], &encoded, &length) ==
         RAP_NATIVE_OK);
  assert(strcmp(encoded, "Привет 🌍") == 0);
  assert(length == strlen("Привет 🌍"));
  RAP_native_free_utf8(encoded);
  RAP_native_retain(arguments[0]);
  *result = arguments[0];
  return RAP_NATIVE_OK;
}

int main(void) {
  RAP_Value module = RAP_create_text_obj("libm");
  RAP_Value name = RAP_create_text_obj("hypot");
  RAP_Value callable = 0;
  char error[256] = {0};
  assert(RAP_bind_native(module, name, &callable, error, sizeof(error)) ==
         RAP_NATIVE_OK);
  assert(RAP_is_native_callable(callable));
  RAP_Value arguments[] = {RAP_create_float_obj(3), RAP_create_float_obj(4)};
  RAP_Value result = 0;
  assert(RAP_invoke_native(callable, 2, arguments, &result, error,
                           sizeof(error)) == RAP_NATIVE_OK);
  assert(RAP_GET_FLOAT_VAL(result) == 5);
  // Neither the bridge nor the wrapper consumes the caller's arguments.
  assert(RAP_PTR_VALUE(arguments[0])->refcount == 1);
  assert(RAP_GET_FLOAT_VAL(arguments[0]) == 3);
  RAP_dec_ref(result);
  RAP_dec_ref(arguments[0]);
  RAP_dec_ref(arguments[1]);

  int allocations_before_error = rap_alloc_count;
  arguments[0] = RAP_CREATE_BOOL(true);
  arguments[1] = RAP_CREATE_SMI(4);
  assert(RAP_invoke_native(callable, 2, arguments, &result, error,
                           sizeof(error)) == RAP_NATIVE_ERROR);
  assert(error[0] != '\0');
  assert(rap_alloc_count == allocations_before_error);
  assert(RAP_invoke_native(callable, 1, arguments, &result, error,
                           sizeof(error)) == RAP_NATIVE_ERROR);

  // Returning a borrowed argument requires retaining it before the caller
  // releases it.
  static const RAP_NativeFunction echo_function = {"echo", 1, echo};
  RAP_Value echo_callable = RAP_create_callable_obj(0, 1, NULL, 0);
  RAP_GET_CALLABLE_VAL(echo_callable)->kind = RAP_CALLABLE_NATIVE;
  RAP_GET_CALLABLE_VAL(echo_callable)->native_function = &echo_function;
  arguments[0] = RAP_create_text_obj("Привет 🌍");
  assert(RAP_invoke_native(echo_callable, 1, arguments, &result, error,
                           sizeof(error)) == RAP_NATIVE_OK);
  RAP_dec_ref(arguments[0]);
  assert(RAP_PTR_VALUE(result)->refcount == 1);
  RAP_dec_ref(result);
  RAP_dec_ref(echo_callable);

  // Embedded NULs must not silently bind a different symbol through strcmp.
  RAP_Value invalid_name = RAP_create_text_obj("libm!");
  RAP_set_tuple_item(invalid_name, 4, RAP_CREATE_SMI(0));
  assert(RAP_bind_native(invalid_name, name, &result, error, sizeof(error)) ==
         RAP_NATIVE_ERROR);
  assert(strstr(error, "NUL") != NULL);
  RAP_dec_ref(invalid_name);

  // A tiny error buffer remains terminated, including on Unicode diagnostics.
  char tiny_error[1] = {'x'};
  assert(RAP_bind_native(RAP_CREATE_BOOL(false), name, &result, tiny_error,
                         1) == RAP_NATIVE_ERROR);
  assert(tiny_error[0] == '\0');
  assert(RAP_bind_native(RAP_CREATE_BOOL(false), name, &result, NULL, 0) ==
         RAP_NATIVE_ERROR);

  RAP_dec_ref(callable);
  RAP_dec_ref(name);
  RAP_dec_ref(module);
  assert(rap_alloc_count == 0);
  return 0;
}
