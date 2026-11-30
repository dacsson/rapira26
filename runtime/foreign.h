#ifndef RAPIRA_FOREIGN_H
#define RAPIRA_FOREIGN_H

#include "rapvalue.h"
#include <stddef.h>
#include <stdint.h>

// Internal bridge for the Rust interpreter, not an extension registration API
// Payload ownership transfers until the last runtime ref is released
RAP_Value RAP_create_foreign_obj(void *payload, void (*destroy)(void *));

void *RAP_foreign_payload(RAP_Value value);

RAP_Value RAP_create_foreign_callable(uint32_t arity, void *payload,
                                      void (*destroy)(void *));
void *RAP_foreign_callable_payload(RAP_Value value);

// Items are borrowed caller must keep the tuple aliv
bool RAP_borrow_tuple_items(RAP_Value value, const RAP_Value **items,
                            size_t *count);

// Produces owned UTF-8 with a trailing NUL. Length excludes the terminator,
// and embedded NULs are preserved. Release with RAP_free_text_utf8
// On failure, the caller's error buffer is terminated when capacity > 0
bool RAP_copy_text_utf8(RAP_Value value, char **result, size_t *length,
                        char *error, size_t error_capacity);

void RAP_free_text_utf8(char *text);

#endif
