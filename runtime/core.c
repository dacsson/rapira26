#include "raperr/include/raperr.h"
#include "rapobject.h"
#include "rapvalue.h"
#include "runtime.h"
#include "runtime_internal.h"

#define likely(x) __builtin_expect(!!(x), 1)
#define unlikely(x) __builtin_expect(!!(x), 0)

#ifndef _SOURCE_
#define _SOURCE_ "не удалось получить исходный текст файла"
#endif

#ifndef MODULE_PATH
#define MODULE_PATH "не удалось получить путь к файлу модуля"
#endif

/// Read overriden `__FILE__` contents
static char *readcontent(const char *filename) {
  char *fcontent = NULL;
  int fsize = 0;
  FILE *fp;

  fp = fopen(filename, "r");
  if (fp) {
    fseek(fp, 0, SEEK_END);
    fsize = ftell(fp);
    rewind(fp);

    fcontent = (char *)malloc(sizeof(char) * fsize);
    fread(fcontent, 1, fsize, fp);

    fclose(fp);
  }
  return fcontent;
}

// Fatal error - print a message and exit.
void RAP_fatal_error(const char *message) {
  // char *cnts = readcontent(RAP_curret_module_path);
  // if (cnts == NULL) {
  //   fprintf(stderr, "Упс, ошибка, не нашёл исходный файл %s\n",
  //           RAP_curret_module_path);
  //   exit(1);
  // }

  // runtime_error_description(cnts, RAP_curret_module_path,
  // RAP_current_pos_start,
  //                           RAP_current_pos_end, message);

  // free(cnts);
  // exit(1);
  fprintf(stderr, "Fatal error: %s\n", message);
  exit(1);
}

// HELPERS

struct RAP_Tuple *rap_get_items(RAP_Object *obj) {
  if (obj->tag == RAP_OBJECT_TAG_TEXT)
    return obj->text_val;
  return obj->tuple_val;
}

size_t rap_utf8_decode_all(const char *s, int64_t **out_codepoints) {
  size_t count = 0, cap = 16;
  int64_t *cps = malloc(cap * sizeof(int64_t));
  const unsigned char *p = (const unsigned char *)s;
  while (*p) {
    int64_t cp;
    if (*p < 0x80) {
      cp = *p++;
    } else if (*p < 0xE0) {
      cp = (p[0] & 0x1F) << 6 | (p[1] & 0x3F);
      p += 2;
    } else if (*p < 0xF0) {
      cp = (p[0] & 0x0F) << 12 | (p[1] & 0x3F) << 6 | (p[2] & 0x3F);
      p += 3;
    } else {
      cp = (p[0] & 0x07) << 18 | (p[1] & 0x3F) << 12 | (p[2] & 0x3F) << 6 |
           (p[3] & 0x3F);
      p += 4;
    }
    if (count >= cap) {
      cap *= 2;
      cps = realloc(cps, cap * sizeof(int64_t));
    }
    cps[count++] = cp;
  }
  *out_codepoints = cps;
  return count;
}

size_t rap_utf8_encode_one(int64_t cp, char *buf, size_t pos) {
  if (cp < 0x80) {
    buf[pos++] = cp;
  } else if (cp < 0x800) {
    buf[pos++] = 0xC0 | (cp >> 6);
    buf[pos++] = 0x80 | (cp & 0x3F);
  } else if (cp < 0x10000) {
    buf[pos++] = 0xE0 | (cp >> 12);
    buf[pos++] = 0x80 | ((cp >> 6) & 0x3F);
    buf[pos++] = 0x80 | (cp & 0x3F);
  } else {
    buf[pos++] = 0xF0 | (cp >> 18);
    buf[pos++] = 0x80 | ((cp >> 12) & 0x3F);
    buf[pos++] = 0x80 | ((cp >> 6) & 0x3F);
    buf[pos++] = 0x80 | (cp & 0x3F);
  }
  return pos;
}

char *rap_strbuf_append(char *buf, size_t *len, size_t *cap,
                        const char *append) {
  size_t append_len = strlen(append);
  while (*len + append_len + 1 > *cap) {
    *cap = (*cap == 0) ? 64 : *cap * 2;
    buf = realloc(buf, *cap);
  }
  memcpy(buf + *len, append, append_len + 1);
  *len += append_len;
  return buf;
}

// ALLOCATION TRACKING (test-only, compile with -DRAP_TEST_LEAKS)

#ifdef RAP_TEST_LEAKS
int rap_alloc_count = 0;

void RAP_check_leaks(void) {
  if (rap_alloc_count != 0) {
    fprintf(stderr, "LEAK: %d object(s) not freed\n", rap_alloc_count);
  }
}
#endif

// CHECKERS

bool RAP_IS_SMI(RAP_Value value) { return ((value)&RAP_TAG_MASK) == 0x0; }

bool RAP_IS_BOOL(RAP_Value value) { return ((value)&RAP_TAG_MASK) == 0x1; }

bool RAP_IS_PTR(RAP_Value value) { return ((value)&RAP_TAG_MASK) == 0x3; }

bool RAP_IS_FLOAT(RAP_Value value) {
  return RAP_IS_PTR(value) && RAP_PTR_VALUE(value)->tag == RAP_OBJECT_TAG_FLOAT;
}

bool RAP_IS_TEXT(RAP_Value value) {
  return RAP_IS_PTR(value) && RAP_PTR_VALUE(value)->tag == RAP_OBJECT_TAG_TEXT;
}

bool RAP_IS_TUPLE(RAP_Value value) {
  return RAP_IS_PTR(value) && RAP_PTR_VALUE(value)->tag == RAP_OBJECT_TAG_TUPLE;
}

bool RAP_IS_SLICE(RAP_Value value) {
  return RAP_IS_PTR(value) && RAP_PTR_VALUE(value)->tag == RAP_OBJECT_TAG_SLICE;
}

bool RAP_IS_NULL(RAP_Value value) {
  return RAP_IS_PTR(value) && RAP_PTR_VALUE(value)->tag == RAP_OBJECT_TAG_NULL;
}

bool RAP_IS_VARIANT(RAP_Value value) {
  return RAP_IS_PTR(value) &&
         RAP_PTR_VALUE(value)->tag == RAP_OBJECT_TAG_VARIANT;
}

bool RAP_IS_CALLABLE(RAP_Value value) {
  return RAP_IS_PTR(value) &&
         RAP_PTR_VALUE(value)->tag == RAP_OBJECT_TAG_CALLABLE;
}

// CONSTRUCTORS

// TODO: this should be a heap allocation
RAP_Value RAP_create_null_obj(void) {
  RAP_TRACK_ALLOC();
  RAP_Object *obj = malloc(sizeof(RAP_Object));
  obj->tag = RAP_OBJECT_TAG_NULL;
  obj->refcount = 1;
  return RAP_CREATE_PTR(obj);
}

RAP_Value RAP_create_int_obj(int64_t value) {
  // FIXME: remove when tagger ptr compression is implemented
  // TODO: BigInts heap alloc
  if (!RAP_SMI_FITS(value)) {
    RAP_fatal_error("Целое число вне допустимого диапазона");
  }
  return RAP_CREATE_SMI(value);
}

RAP_Value RAP_create_float_obj(double value) {
  RAP_TRACK_ALLOC();
  RAP_Object *obj = malloc(sizeof(RAP_Object));
  obj->tag = RAP_OBJECT_TAG_FLOAT;
  obj->float_val = value;
  obj->refcount = 1;
  return RAP_CREATE_PTR(obj);
}

RAP_Value RAP_create_logical_obj(bool value) { return RAP_CREATE_BOOL(value); }

// STRINGIFY

char *RAP_stringify_object(RAP_Value obj) {
  if (RAP_IS_BOOL(obj)) {
    return strdup(RAP_BOOL_VALUE(obj) ? "да" : "нет");
  } else if (RAP_IS_SMI(obj)) {
    size_t needed_size = snprintf(NULL, 0, "%ld", (long)RAP_SMI_VALUE(obj));
    char *str = malloc(needed_size + 1);
    snprintf(str, needed_size + 1, "%ld", (long)RAP_SMI_VALUE(obj));
    return str;
  }

  RAP_Object *obj_ptr = RAP_PTR_VALUE(obj);

  switch (obj_ptr->tag) {
  case RAP_OBJECT_TAG_NULL: {
    return strdup("пусто");
  }
  // TODO: re-introduce when BigInt is supported
  // case RAP_OBJECT_TAG_INT: {
  //   size_t needed_size =
  //       snprintf(NULL, 0, "%ld", (long)RAP_get_int_val(obj_ptr));
  //   char *str = malloc(needed_size + 1);
  //   snprintf(str, needed_size + 1, "%ld", (long)RAP_get_int_val(obj_ptr));
  //   return str;
  // }
  case RAP_OBJECT_TAG_FLOAT: {
    double integral_part;
    double fractional_part = modf(obj_ptr->float_val, &integral_part);
    double abs_fractional_part = fabs(fractional_part);
    bool has_only_zeros = abs_fractional_part < DBL_EPSILON;
    if (has_only_zeros) {
      size_t needed_size = snprintf(NULL, 0, "%.1f", obj_ptr->float_val);
      char *str = malloc(needed_size + 1);
      snprintf(str, needed_size + 1, "%.1f", obj_ptr->float_val);
      return str;
    }
    char tmp[64];
    snprintf(tmp, sizeof(tmp), "%.16g", obj_ptr->float_val);
    return strdup(tmp);
  }
  case RAP_OBJECT_TAG_TEXT: {
    uint32_t count = obj_ptr->text_val->count;
    if (count == 0)
      return strdup("");
    char *buf = malloc(count * 4 + 1);
    size_t pos = 0;
    for (uint32_t i = 0; i < count; i++) {
      int64_t cp = RAP_SMI_VALUE(obj_ptr->text_val->items[i]);
      pos = rap_utf8_encode_one(cp, buf, pos);
    }
    buf[pos] = '\0';
    return buf;
  }
  case RAP_OBJECT_TAG_TUPLE: {
    if (obj_ptr->tuple_val->count == 0) {
      return strdup("( )");
    }
    size_t len = 0, cap = 0;
    char *buf = NULL;
    buf = rap_strbuf_append(buf, &len, &cap, "( ");
    for (uint32_t i = 0; i < obj_ptr->tuple_val->count; i++) {
      if (i > 0) {
        buf = rap_strbuf_append(buf, &len, &cap, ", ");
      }
      char *item_str = RAP_stringify_object(obj_ptr->tuple_val->items[i]);
      buf = rap_strbuf_append(buf, &len, &cap, item_str);
      free(item_str);
    }
    buf = rap_strbuf_append(buf, &len, &cap, " )");
    return buf;
  }
  case RAP_OBJECT_TAG_SLICE: {
    RAP_Value materialized = RAP_materialize_slice(obj_ptr);
    char *result = RAP_stringify_object(materialized);
    RAP_dec_ref(materialized);
    return result;
  }
  case RAP_OBJECT_TAG_CALLABLE: {
    return strdup("<функция>");
  }
  case RAP_OBJECT_TAG_FOREIGN:
    return strdup("<объект C>");
  default: {
    return strdup("<неизвестно>");
  }
  }
}

// REFERENCE COUNTING

void RAP_inc_ref(RAP_Value obj) {
  if (RAP_IS_PTR(obj))
    RAP_PTR_VALUE(obj)->refcount++;
}

void inline RAP_dec_ref(RAP_Value obj) {
  if (!RAP_IS_PTR(obj))
    return;

#ifdef RAP_DEBUG_LEAKS
  printf("dec_ref: %p\n - refcount: %d - string: %s\n", obj,
         RAP_PTR_VALUE(obj)->refcount, RAP_stringify_object(obj));
#endif

  RAP_Object *obj_ptr = RAP_PTR_VALUE(obj);
  if (obj_ptr == NULL)
    return;
  obj_ptr->refcount--;
  if (obj_ptr->refcount <= 0)
    RAP_free_object(obj_ptr);
}

// OBJECT DESTRUCTOR

void RAP_free_object(RAP_Object *obj) {
#ifdef RAP_DEBUG_LEAKS
  printf("free_object: %p - refcount: %d - string: %s\n", obj, obj->refcount,
         RAP_stringify_object(RAP_CREATE_PTR(obj)));
#endif

  if (obj == NULL)
    return;
  RAP_TRACK_FREE();

  switch (obj->tag) {
  case RAP_OBJECT_TAG_TEXT: {
    for (uint32_t i = 0; i < obj->text_val->count; i++) {
      RAP_dec_ref(obj->text_val->items[i]);
    }
    free(obj->text_val->items);
    free(obj->text_val);
    break;
  }
  case RAP_OBJECT_TAG_TUPLE: {
    for (uint32_t i = 0; i < obj->tuple_val->count; i++) {
      RAP_dec_ref(obj->tuple_val->items[i]);
    }
    free(obj->tuple_val->items);
    free(obj->tuple_val);
    break;
  }
  // IMPORTANT: slice destructor must not free parent!!!
  case RAP_OBJECT_TAG_SLICE: {
    RAP_dec_ref(RAP_CREATE_PTR(obj->slice_val->parent));
    free(obj->slice_val);
    break;
  }
  case RAP_OBJECT_TAG_VARIANT: {
    struct RAP_Variant *v = obj->variant_val;
    size_t field_offset = sizeof(uint16_t);
    for (size_t i = 0; i < v->field_count; i++) {
      RAP_Value *field = (RAP_Value *)((char *)v->payload + field_offset);
      RAP_dec_ref(*field);
      field_offset += sizeof(RAP_Value);
    }
    free(v->payload);
    free(v);
    break;
  }
  case RAP_OBJECT_TAG_CALLABLE: {
    struct RAP_Callable *c = obj->callable_val;
    if (c->destroy_foreign)
      c->destroy_foreign(c->foreign_payload);
    for (uint32_t i = 0; i < c->capture_count; i++) {
      RAP_dec_ref(c->captures[i]);
    }
    free(c->captures);
    free(c);
    break;
  }
  case RAP_OBJECT_TAG_FOREIGN: {
    struct RAP_Foreign *foreign = obj->foreign_val;
    // We do not throwaway zeroes unlike the FFI callable objects
    // so we obliged to check it here
    // TODO: propogate errors in that case?
    if (foreign->destroy)
      foreign->destroy(foreign->payload);
    free(foreign);
    break;
  }
  default: {
    break;
  }
  }
  free(obj);
}

RAP_Value RAP_get_objects_refcount(RAP_Value obj) {
  if (!RAP_IS_PTR(obj))
    return 0;
  return RAP_create_int_obj(RAP_PTR_VALUE(obj)->refcount);
}

const char *RAP_type_to_string(RAP_ObjectTag tag) {
  switch (tag) {
  case RAP_OBJECT_TAG_SLICE:
    return "отрезок";
  case RAP_OBJECT_TAG_TUPLE:
    return "кортеж";
  case RAP_OBJECT_TAG_VARIANT:
    return "тип";
  case RAP_OBJECT_TAG_TEXT:
    return "текст";
  case RAP_OBJECT_TAG_CALLABLE:
    return "функция";
  case RAP_OBJECT_TAG_FOREIGN:
    return "объект C";
  case RAP_OBJECT_TAG_NULL:
    return "null";
  default:
    return "неизвестный тип";
  }
}

const char *RAP_get_type_name(RAP_Value val) {
  if (RAP_IS_SMI(val))
    return "число";
  else if (RAP_IS_BOOL(val))
    return "логическое значение";

  return RAP_type_to_string(RAP_PTR_VALUE(val)->tag);
}
