// The layout is the one that https://github.com/ggml-org/ggml/blob/master/docs/gguf.md describes.
#include "gguf.h"
#include "system.h"
#include <stdlib.h>
#include <string.h>

enum { TEXT = 8, LIST = 9, READERS = 8 };

typedef struct { const unsigned char *from; uint64_t bytes; } piece;
static piece ahead[4096];
static size_t count_ahead;

static void stop(const gguf *f, const char *why, const char *what) { fprintf(stderr, "%s: %s %s\n", f->path, why, what), exit(1); }
static const unsigned char *here(const gguf *f, uint64_t at, uint64_t bytes)
{
    if (at > f->size || bytes > f->size - at) stop(f, "the file is cut", "");
    return f->bytes + at;
}
static uint32_t four(const gguf *f, uint64_t *at) { uint32_t x; memcpy(&x, here(f, *at, 4), 4), *at += 4; return x; }
static uint64_t eight(const gguf *f, uint64_t *at) { uint64_t x; memcpy(&x, here(f, *at, 8), 8), *at += 8; return x; }
static const char *text(const gguf *f, uint64_t *at, uint64_t *length)
{
    *length = eight(f, at);
    const char *from = (const char *)here(f, *at, *length);
    *at += *length;
    return from;
}
static int is_named(const gguf *f, uint64_t *at, const char *name)
{
    uint64_t length; const char *found = text(f, at, &length);
    return length == strlen(name) && !memcmp(found, name, length);
}
static uint64_t bytes_of(const gguf *f, uint32_t kind)
{
    static const int all[] = {1, 1, 2, 2, 4, 4, 4, 1, 0, 0, 8, 8, 8};
    if (kind > 12 || !all[kind]) stop(f, "a key has an unknown kind", "");
    return all[kind];
}
static void pass(const gguf *f, uint64_t *at, uint32_t kind)
{
    uint64_t length;
    if (kind == TEXT) { text(f, at, &length); return; }
    if (kind != LIST) { *at += bytes_of(f, kind); return; }
    uint32_t inside = four(f, at);
    uint64_t count = eight(f, at);
    if (inside != TEXT) { *at += count * bytes_of(f, inside); return; }
    while (count--) text(f, at, &length);
}
// Goes to the value k of a key. Gives its kind, or -1 when the file does not have it.
static int find_key(const gguf *f, const char *key, uint64_t k, uint64_t *at)
{
    *at = f->first_key;
    for (uint64_t i = 0; i < f->count_keys; i++) {
        int is_it = is_named(f, at, key);
        uint32_t kind = four(f, at);
        if (!is_it) { pass(f, at, kind); continue; }
        if (kind != LIST) return k == 0 ? (int)kind : -1;
        kind = four(f, at);
        if (k >= eight(f, at)) return -1;
        uint64_t length;
        if (kind != TEXT) *at += k * bytes_of(f, kind);
        else while (k--) text(f, at, &length);
        return kind;
    }
    return -1;
}

gguf gguf_open(const char *path)
{
    gguf f = {0};
    snprintf(f.path, sizeof f.path, "%s", path);
    f.bytes = system_map(path, &f.size);
    if (!f.bytes) stop(&f, "cannot read the file", "");
    uint64_t at = 0, length;
    if (four(&f, &at) != 0x46554747 || four(&f, &at) != 3) stop(&f, "this is not a GGUF file of version 3", "");
    f.count_tables = eight(&f, &at), f.count_keys = eight(&f, &at), f.first_key = at;
    for (uint64_t i = 0; i < f.count_keys; i++) text(&f, &at, &length), pass(&f, &at, four(&f, &at));
    f.first_table = at;
    for (uint64_t i = 0; i < f.count_tables; i++) {
        text(&f, &at, &length);
        at += 8 * (uint64_t)four(&f, &at);
        at += 12;
    }
    uint64_t step = gguf_number(&f, "general.alignment", 0, 32);
    f.tables = f.bytes + (at + step - 1) / step * step;
    return f;
}

double gguf_number(const gguf *f, const char *key, uint64_t k, double otherwise)
{
    uint64_t at;
    int kind = find_key(f, key, k, &at);
    if (kind < 0) return otherwise;
    if (kind == TEXT) stop(f, "this key is a text:", key);
    const void *from = here(f, at, bytes_of(f, kind));
#define AS(type) { type x; memcpy(&x, from, sizeof x); return x; }
    switch (kind) {
    case 0: case 7: AS(uint8_t)
    case 1: AS(int8_t)
    case 2: AS(uint16_t)
    case 3: AS(int16_t)
    case 4: AS(uint32_t)
    case 5: AS(int32_t)
    case 6: AS(float)
    case 10: AS(uint64_t)
    case 11: AS(int64_t)
    default: AS(double)
    }
}
uint64_t gguf_whole(const gguf *f, const char *key, uint64_t k)
{
    uint64_t at;
    int kind = find_key(f, key, k, &at);
    if (kind == 10 || kind == 11) return eight(f, &at);
    if (kind == 4 || kind == 5) return four(f, &at);
    stop(f, "no whole number for the key", key);
    return 0;
}
const char *gguf_text(const gguf *f, const char *key, uint64_t k, uint64_t *length)
{
    uint64_t at;
    if (find_key(f, key, k, &at) != TEXT) stop(f, "no text for the key", key);
    return text(f, &at, length);
}

static uint64_t find_list(const gguf *f, const char *key, uint32_t *kind, uint64_t *count)
{
    uint64_t at = f->first_key;
    for (uint64_t i = 0; i < f->count_keys; i++) {
        int is_it = is_named(f, &at, key);
        *kind = four(f, &at);
        if (!is_it) { pass(f, &at, *kind); continue; }
        if (*kind != LIST) break;
        *kind = four(f, &at), *count = eight(f, &at);
        return at;
    }
    stop(f, "no list for the key", key);
    return 0;
}
const void *gguf_numbers(const gguf *f, const char *key, uint64_t *count)
{
    uint32_t kind;
    uint64_t at = find_list(f, key, &kind, count);
    return here(f, at, *count * bytes_of(f, kind));
}
gguf_string *gguf_texts(const gguf *f, const char *key, uint64_t *count)
{
    uint32_t kind;
    uint64_t at = find_list(f, key, &kind, count);
    if (kind != TEXT) stop(f, "these are not texts:", key);
    here(f, at, *count * 8); // Each text has its length before it, so a wrong count is seen here.
    gguf_string *all = malloc(sizeof *all * (*count + 1));
    for (uint64_t k = 0; k < *count; k++) all[k].from = text(f, &at, &all[k].length);
    return all;
}

static const unsigned char *find_table(const gguf *f, const char *name, block_format *format, uint64_t *rows, uint64_t *width)
{
    uint64_t at = f->first_table;
    for (uint64_t i = 0; i < f->count_tables; i++) {
        int is_it = is_named(f, &at, name);
        uint32_t count = four(f, &at);
        *width = eight(f, &at), *rows = 1;
        while (--count) *rows *= eight(f, &at);
        *format = four(f, &at);
        uint64_t place = eight(f, &at);
        if (!is_it) continue;
        if (!block_bytes(*format)) stop(f, "unknown format for the table", name);
        uint64_t bytes = *rows * (*width / block_numbers(*format)) * block_bytes(*format);
        return here(f, f->tables - f->bytes + place, (bytes + 3) / 4 * 4);
    }
    stop(f, "no table with the name", name);
    return 0;
}
weights_of_file gguf_table(const gguf *f, const char *name)
{
    block_format format;
    uint64_t rows, width;
    const unsigned char *from = find_table(f, name, &format, &rows, &width);
    if (count_ahead < sizeof ahead / sizeof *ahead) ahead[count_ahead++] = (piece){from, rows * (width / block_numbers(format)) * block_bytes(format)};
    return weights_from(from, format, rows, width);
}

// Each reader takes one piece out of READERS.
static void read_some(int rank)
{
    static const uint64_t AT_ONCE = 1 << 24;
    uint64_t k = 0;
    for (size_t i = 0; i < count_ahead; i++)
        for (uint64_t at = 0; at < ahead[i].bytes; at += AT_ONCE, k++)
            if (k % READERS == (uint64_t)rank) system_read_now(ahead[i].from + at, ahead[i].bytes - at < AT_ONCE ? ahead[i].bytes - at : AT_ONCE);
}
void gguf_read_ahead(void) { system_start(READERS, read_some); }
void gguf_read_end(void) { system_wait(); }
uint64_t gguf_place(const gguf *f, const char *name, uint64_t *row)
{
    block_format format;
    uint64_t rows, width;
    const unsigned char *from = find_table(f, name, &format, &rows, &width);
    if (format != IQ4_NL) stop(f, "this software reads only IQ4_NL from the file for", name);
    *row = width / block_numbers(format) * block_bytes(format);
    return from - f->bytes;
}
