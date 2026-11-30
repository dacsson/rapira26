#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <string.h>

typedef struct { int x; double y; } Pair;
typedef struct { uint8_t tag; Pair pair; void *pointer; } Nested;

int ffi_add(int a, int b) { return a + b; }
int ffi_negative(void) { return -42; }
bool ffi_not(bool value) { return !value; }
uint8_t ffi_byte(uint8_t value) { return value; }
float ffi_float(float value) { return value + 0.5f; }
double ffi_double(double value) { return value + 0.25; }
int64_t ffi_wide(void) { return INT64_MAX; }
uint64_t ffi_unsigned(void) { return UINT64_MAX; }
size_t ffi_utf8(const char *value) { return strlen(value); }
int ffi_russian(const char *value) { return strcmp(value, "Привет!") == 0; }
Pair ffi_pair(int x, double y) { return (Pair){x, y}; }
double ffi_pair_sum(Pair value) { return value.x + value.y; }
Nested ffi_nested(Nested value) { value.pair.x++; value.tag++; return value; }
int ffi_sum(const int *items, size_t count) {
    int sum = 0;
    for (size_t index = 0; index < count; index++) sum += items[index];
    return sum;
}
void ffi_mutate(int *items) { items[0] = 42; }
const int *ffi_identity(const int *items) { return items; }
size_t ffi_pair_size(void) { return sizeof(Pair); }
size_t ffi_pair_y_offset(void) { return offsetof(Pair, y); }
