#include "native.h"
#include "runtime_internal.h"

RAP_Value RAP_create_foreign_obj(void *payload, void (*destroy)(void *)) {
  RAP_TRACK_ALLOC();
  RAP_Object *object = malloc(sizeof(RAP_Object));
  object->tag = RAP_OBJECT_TAG_FOREIGN;
  object->refcount = 1;
  object->foreign_val = malloc(sizeof(struct RAP_Foreign));
  object->foreign_val->payload = payload;
  object->foreign_val->destroy = destroy;
  return RAP_CREATE_PTR(object);
}

void *RAP_foreign_payload(RAP_Value value) {
  if (!RAP_IS_PTR(value) || RAP_PTR_VALUE(value)->tag != RAP_OBJECT_TAG_FOREIGN)
    return NULL;
  return RAP_PTR_VALUE(value)->foreign_val->payload;
}

struct RAP_Context {
  char *error;
  size_t error_capacity;
};

bool RAP_borrow_tuple_items(RAP_Value value, const RAP_Value **items,
                            size_t *count) {
  if (!RAP_IS_TUPLE(value))
    return false;
  *items = RAP_GET_TUPLE_VAL(value)->items;
  *count = RAP_GET_TUPLE_VAL(value)->count;
  return true;
}

RAP_Status RAP_copy_text_utf8(RAP_Value value, char **result, size_t *length,
                              char *error, size_t error_capacity) {
  RAP_Context context = {error, error_capacity};
  return RAP_native_copy_utf8(&context, value, result, length);
}

// Add statically linked extension modules here. No native addresses enter RBC.
extern const RAP_NativeModule RAP_libm_module;
static const RAP_NativeModule *const modules[] = {&RAP_libm_module};

RAP_Status RAP_native_error(RAP_Context *context, const char *message) {
  if (context->error_capacity > 0)
    snprintf(context->error, context->error_capacity, "%s", message);
  return RAP_NATIVE_ERROR;
}

RAP_Status RAP_native_number(RAP_Context *context, RAP_Value value,
                             double *result) {
  if (RAP_IS_SMI(value)) {
    *result = (double)RAP_SMI_VALUE(value);
  } else if (RAP_IS_FLOAT(value)) {
    *result = RAP_GET_FLOAT_VAL(value);
  } else {
    return RAP_native_error(context, "Ожидалось число в аргументе C-функции");
  }
  return RAP_NATIVE_OK;
}

RAP_Value RAP_native_float(double value) { return RAP_create_float_obj(value); }
void RAP_native_retain(RAP_Value value) { RAP_inc_ref(value); }
void RAP_native_release(RAP_Value value) { RAP_dec_ref(value); }

RAP_Status RAP_native_copy_utf8(RAP_Context *context, RAP_Value value,
                                char **result, size_t *length) {
  if (!RAP_IS_TEXT(value))
    return RAP_native_error(
        context, "Имя нативного модуля или функции должно быть текстом");

  struct RAP_Tuple *text = RAP_GET_TEXT_VAL(value);
#if SIZE_MAX <= UINT32_MAX
  if ((size_t)text->count > (SIZE_MAX - 1) / 4)
    return RAP_native_error(context, "Текст слишком велик для UTF-8");
#endif
  char *buffer = malloc((size_t)text->count * 4 + 1);
  if (!buffer)
    return RAP_native_error(context, "Не удалось выделить память для UTF-8");
  size_t position = 0;
  for (uint32_t index = 0; index < text->count; index++) {
    RAP_Value character = text->items[index];
    if (!RAP_IS_SMI(character)) {
      free(buffer);
      return RAP_native_error(context, "Некорректный символ в тексте");
    }
    int64_t codepoint = RAP_SMI_VALUE(character);
    if (codepoint < 0 || codepoint > 0x10ffff ||
        (codepoint >= 0xd800 && codepoint <= 0xdfff)) {
      free(buffer);
      return RAP_native_error(context, "Некорректный символ Unicode");
    }
    position = rap_utf8_encode_one(codepoint, buffer, position);
  }
  buffer[position] = '\0';
  *result = buffer;
  *length = position;
  return RAP_NATIVE_OK;
}

void RAP_native_free_utf8(char *text) { free(text); }

static RAP_Status bind_function(RAP_Context *context, const char *module_name,
                                const char *function_name, RAP_Value *result) {
  for (size_t index = 0; index < sizeof(modules) / sizeof(modules[0]);
       index++) {
    const RAP_NativeModule *module = modules[index];
    if (strcmp(module->name, module_name) != 0)
      continue;
    if (module->abi_version != RAP_NATIVE_ABI_VERSION)
      return RAP_native_error(context,
                              "Несовместимая версия ABI нативного модуля");
    for (size_t function_index = 0; function_index < module->function_count;
         function_index++) {
      const RAP_NativeFunction *function = &module->functions[function_index];
      if (strcmp(function->name, function_name) != 0)
        continue;
      RAP_Value callable = RAP_create_callable_obj(0, function->arity, NULL, 0);
      struct RAP_Callable *entry = RAP_GET_CALLABLE_VAL(callable);
      entry->kind = RAP_CALLABLE_NATIVE;
      entry->native_function = function;
      *result = callable;
      return RAP_NATIVE_OK;
    }
    return RAP_native_error(context, "Не найдена функция в нативном модуле");
  }
  return RAP_native_error(context, "Не найден нативный модуль");
}

RAP_Status RAP_bind_native(RAP_Value module_name, RAP_Value function_name,
                           RAP_Value *result, char *error,
                           size_t error_capacity) {
  RAP_Context context = {error, error_capacity};
  char *module_text = NULL;
  char *function_text = NULL;
  size_t module_length, function_length;
  RAP_Status status =
      RAP_native_copy_utf8(&context, module_name, &module_text, &module_length);
  if (status == RAP_NATIVE_OK)
    status = RAP_native_copy_utf8(&context, function_name, &function_text,
                                  &function_length);
  if (status == RAP_NATIVE_OK) {
    if (memchr(module_text, '\0', module_length) ||
        memchr(function_text, '\0', function_length))
      status = RAP_native_error(
          &context, "Имя нативного модуля или функции содержит NUL");
    else
      status = bind_function(&context, module_text, function_text, result);
  }
  free(function_text);
  free(module_text);
  return status;
}

bool RAP_is_native_callable(RAP_Value callable) {
  return RAP_IS_CALLABLE(callable) &&
         RAP_GET_CALLABLE_VAL(callable)->kind == RAP_CALLABLE_NATIVE;
}

RAP_Status RAP_invoke_native(RAP_Value callable, size_t argument_count,
                             const RAP_Value *arguments, RAP_Value *result,
                             char *error, size_t error_capacity) {
  RAP_Context context = {error, error_capacity};
  if (!RAP_is_native_callable(callable))
    return RAP_native_error(&context, "Ожидалась нативная функция");
  const RAP_NativeFunction *function =
      RAP_GET_CALLABLE_VAL(callable)->native_function;
  if (argument_count != function->arity)
    return RAP_native_error(&context, "Неверное число аргументов C-функции");
  return function->invoke(&context, argument_count, arguments, result);
}
