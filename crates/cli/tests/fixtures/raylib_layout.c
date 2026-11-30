#include <stddef.h>
#include <stdio.h>
#include <raylib.h>
#define TYPE(T) printf("%zu %zu ", sizeof(T), _Alignof(T))
#define FIELD(T, F) printf("%zu ", offsetof(T, F))
int main(void) {
    TYPE(Color); FIELD(Color, r); FIELD(Color, g); FIELD(Color, b); FIELD(Color, a);
    TYPE(Vector2); FIELD(Vector2, x); FIELD(Vector2, y);
    TYPE(Texture); FIELD(Texture, id); FIELD(Texture, width); FIELD(Texture, height);
    FIELD(Texture, mipmaps); FIELD(Texture, format);
    TYPE(Font); FIELD(Font, baseSize); FIELD(Font, glyphCount); FIELD(Font, glyphPadding);
    FIELD(Font, texture); FIELD(Font, recs); FIELD(Font, glyphs);
    return 0;
}
