#ifndef RAPIRA_FOREIGN_H
#define RAPIRA_FOREIGN_H

#include "rapvalue.h"
#include <stddef.h>
#include <stdint.h>

// Internal bridge for Rust-owned foreign values

// Transfers payload to an owned value, final release calls destroy if supplied
RAP_Value RAP_create_foreign_obj(void *payload, void (*destroy)(void *));

// Returns a borrowed payload, or NULL if value is not a foreign object
void *RAP_foreign_payload(RAP_Value value);

// Returns an owned callable with the same payload ownership as a foreign object
RAP_Value RAP_create_foreign_callable(uint32_t arity, void *payload,
                                     void (*destroy)(void *));

// Returns a borrowed payload, or NULL if value is not a foreign callable.
void *RAP_foreign_callable_payload(RAP_Value value);

// Borrows tuple items without retaining them. Sir, keep value alive while using them!
// Returns false for non-tuples and leaves the outputs unchanged
bool RAP_borrow_tuple_items(RAP_Value value, const RAP_Value **items,
                           size_t *count);

// Produces owned UTF-8 with a trailing NUL. Length excludes the terminator,
// and embedded NULs are preserved. Release with RAP_free_text_utf8.
// On failure, outputs are unchanged and error is terminated when capacity > 0
bool RAP_copy_text_utf8(RAP_Value value, char **result, size_t *length,
                       char *error, size_t error_capacity);

// Releases a UTF-8 copy; NULL is allowed.
void RAP_free_text_utf8(char *text);

#endif
