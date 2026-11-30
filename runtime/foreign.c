// Internal support for Rust-owned foreign values and argument conversion.
#include "foreign.h"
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

bool RAP_borrow_tuple_items(RAP_Value value, const RAP_Value **items,
                           size_t *count) {
  if (!RAP_IS_TUPLE(value))
    return false;
  *items = RAP_GET_TUPLE_VAL(value)->items;
  *count = RAP_GET_TUPLE_VAL(value)->count;
  return true;
}

// Writes a bounded error message, allowing a zero-capacity destination.
static bool text_error(char *error, size_t capacity, const char *message) {
  if (capacity > 0)
    snprintf(error, capacity, "%s", message);
  return false;
}

bool RAP_copy_text_utf8(RAP_Value value, char **result, size_t *length,
                       char *error, size_t error_capacity) {
  if (!RAP_IS_TEXT(value))
    return text_error(error, error_capacity,
                      "Ожидался текст для преобразования в UTF-8");

  struct RAP_Tuple *text = RAP_GET_TEXT_VAL(value);
#if SIZE_MAX <= UINT32_MAX
  if ((size_t)text->count > (SIZE_MAX - 1) / 4)
    return text_error(error, error_capacity, "Текст слишком велик для UTF-8");
#endif
  char *buffer = malloc((size_t)text->count * 4 + 1);
  if (!buffer)
    return text_error(error, error_capacity,
                      "Не удалось выделить память для UTF-8");
  size_t position = 0;
  for (uint32_t index = 0; index < text->count; index++) {
    RAP_Value character = text->items[index];
    if (!RAP_IS_SMI(character)) {
      free(buffer);
      return text_error(error, error_capacity, "Некорректный символ в тексте");
    }
    int64_t codepoint = RAP_SMI_VALUE(character);
    if (codepoint < 0 || codepoint > 0x10ffff ||
        (codepoint >= 0xd800 && codepoint <= 0xdfff)) {
      free(buffer);
      return text_error(error, error_capacity, "Некорректный символ Unicode");
    }
    position = rap_utf8_encode_one(codepoint, buffer, position);
  }
  buffer[position] = '\0';
  *result = buffer;
  *length = position;
  return true;
}

void RAP_free_text_utf8(char *text) {
  free(text);
}
