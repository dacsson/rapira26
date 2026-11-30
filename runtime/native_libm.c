// This extension uses only the public SDK and the library it wraps.
#include "native.h"
#include <math.h>

// RAP_invoke_native checks the descriptor's arity before entering a wrapper.

static RAP_Status rap_sin(RAP_Context *context, size_t argument_count,
                          const RAP_Value *arguments, RAP_Value *result) {
  (void)argument_count;
  double value;
  if (RAP_native_number(context, arguments[0], &value) != RAP_NATIVE_OK)
    return RAP_NATIVE_ERROR;
  *result = RAP_native_float(sin(value));
  return RAP_NATIVE_OK;
}

static RAP_Status rap_cos(RAP_Context *context, size_t argument_count,
                          const RAP_Value *arguments, RAP_Value *result) {
  (void)argument_count;
  double value;
  if (RAP_native_number(context, arguments[0], &value) != RAP_NATIVE_OK)
    return RAP_NATIVE_ERROR;
  *result = RAP_native_float(cos(value));
  return RAP_NATIVE_OK;
}

static RAP_Status rap_hypot(RAP_Context *context, size_t argument_count,
                            const RAP_Value *arguments, RAP_Value *result) {
  (void)argument_count;
  double left, right;
  if (RAP_native_number(context, arguments[0], &left) != RAP_NATIVE_OK ||
      RAP_native_number(context, arguments[1], &right) != RAP_NATIVE_OK)
    return RAP_NATIVE_ERROR;
  *result = RAP_native_float(hypot(left, right));
  return RAP_NATIVE_OK;
}

static const RAP_NativeFunction functions[] = {
    {"sin", 1, rap_sin},
    {"cos", 1, rap_cos},
    {"hypot", 2, rap_hypot},
};

const RAP_NativeModule RAP_libm_module = {
    RAP_NATIVE_ABI_VERSION,
    "libm",
    sizeof(functions) / sizeof(functions[0]),
    functions,
};
