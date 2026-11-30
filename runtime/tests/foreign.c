#include "../runtime.h"
#include <assert.h>
#include <stdlib.h>
#include <string.h>

extern int rap_alloc_count;
static int destroyed_payloads;

static void destroy_payload(void *payload) {
  destroyed_payloads++;
  free(payload);
}

static void *new_payload(void) {
  int *payload = malloc(sizeof(int));
  *payload = 42;
  return payload;
}

int main(void) {
  void *payload = new_payload();
  RAP_Value object = RAP_create_foreign_obj(payload, destroy_payload);
  assert(RAP_foreign_payload(object) == payload);
  assert(RAP_foreign_payload(RAP_CREATE_SMI(42)) == NULL);
  assert(RAP_foreign_callable_payload(object) == NULL);
  RAP_inc_ref(object);
  RAP_dec_ref(object);
  assert(destroyed_payloads == 0);
  RAP_dec_ref(object);
  assert(destroyed_payloads == 1);

  void *function_payload = new_payload();
  RAP_Value callable =
      RAP_create_foreign_callable(2, function_payload, destroy_payload);
  assert(RAP_IS_CALLABLE(callable));
  assert(RAP_get_callable_arity(callable) == 2);
  assert(RAP_foreign_callable_payload(callable) == function_payload);
  RAP_Value bytecode_callable = RAP_create_callable_obj(0, 0, NULL, 0);
  assert(RAP_foreign_callable_payload(bytecode_callable) == NULL);
  RAP_Value items[] = {callable, bytecode_callable};
  RAP_Value tuple = RAP_create_tuple_obj(2, items);
  RAP_dec_ref(callable);
  RAP_dec_ref(bytecode_callable);
  const RAP_Value *borrowed = NULL;
  size_t count = 0;
  assert(RAP_borrow_tuple_items(tuple, &borrowed, &count));
  assert(count == 2);
  assert(RAP_foreign_callable_payload(borrowed[0]) == function_payload);
  assert(RAP_PTR_VALUE(borrowed[0])->refcount == 1);
  RAP_dec_ref(tuple);
  assert(destroyed_payloads == 2);

  RAP_Value text = RAP_create_text_obj("Привет 🌍");
  char *encoded = NULL;
  size_t length = 0;
  char error[256] = {0};
  assert(RAP_copy_text_utf8(text, &encoded, &length, error, sizeof(error)));
  assert(length == strlen("Привет 🌍"));
  assert(strcmp(encoded, "Привет 🌍") == 0);
  RAP_free_text_utf8(encoded);
  RAP_dec_ref(text);

  text = RAP_create_text_obj("abc");
  RAP_set_tuple_item(text, 1, RAP_CREATE_SMI(0));
  assert(RAP_copy_text_utf8(text, &encoded, &length, error, sizeof(error)));
  assert(length == 3);
  assert(memcmp(encoded, "a\0c\0", 4) == 0);
  RAP_free_text_utf8(encoded);
  RAP_set_tuple_item(text, 0, RAP_CREATE_SMI(0xd800));
  int before_error = rap_alloc_count;
  assert(!RAP_copy_text_utf8(text, &encoded, &length, error, sizeof(error)));
  assert(rap_alloc_count == before_error);
  assert(error[0] != '\0');
  assert(!RAP_borrow_tuple_items(text, &borrowed, &count));
  RAP_dec_ref(text);

  char tiny_error[1] = {'x'};
  assert(!RAP_copy_text_utf8(RAP_CREATE_BOOL(false), &encoded, &length,
                             tiny_error, 1));
  assert(tiny_error[0] == '\0');
  assert(
      !RAP_copy_text_utf8(RAP_CREATE_BOOL(false), &encoded, &length, NULL, 0));
  assert(rap_alloc_count == 0);
  return 0;
}
