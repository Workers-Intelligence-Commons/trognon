// A text is first cut into words by rules on its characters. Then the pairs of pieces that the file lists are joined, the
// first one of the list first, until no pair of the word is in the list.
#include "tokens.h"
#include "unicode.h"
#include <stdlib.h>
#include <string.h>

// Finds the number of a text.
typedef struct { const gguf_string *all; uint32_t *places; uint64_t size; } finder;

struct tokenizer {
    gguf_string *texts, *merges;
    uint64_t count, count_merges, count_special;
    finder tokens, pairs;
    uint32_t *special; // The longest ones first.
    const int32_t *kinds;
    uint32_t character[256]; // The file writes each byte as a character that can be printed.
    int byte[512];
};

enum { NONE = UINT32_MAX, SPECIAL = 3, ADDED = 4 };

static uint64_t mix(uint64_t hash, const char *from, uint64_t length)
{
    while (length--) hash = (hash ^ (unsigned char)*from++) * 1099511628211u;
    return hash;
}
static const uint64_t FIRST = 14695981039346656037u;
static finder new_finder(const gguf_string *all, uint64_t count)
{
    finder f = {.all = all, .size = 1};
    while (f.size < count * 2 + 1) f.size *= 2;
    f.places = malloc(sizeof *f.places * f.size);
    memset(f.places, 0xff, sizeof *f.places * f.size);
    for (uint64_t k = 0; k < count; k++) {
        uint64_t at = mix(FIRST, all[k].from, all[k].length) % f.size;
        while (f.places[at] != NONE) at = (at + 1) % f.size;
        f.places[at] = k;
    }
    return f;
}
// Finds a text made of `a`, then `between`, then `b`.
static uint32_t find(const finder *f, gguf_string a, const char *between, gguf_string b)
{
    uint64_t middle = strlen(between), at = mix(mix(mix(FIRST, a.from, a.length), between, middle), b.from, b.length) % f->size;
    for (; f->places[at] != NONE; at = (at + 1) % f->size) {
        gguf_string x = f->all[f->places[at]];
        if (x.length == a.length + middle + b.length && !memcmp(x.from, a.from, a.length) && !memcmp(x.from + a.length, between, middle) && !memcmp(x.from + a.length + middle, b.from, b.length)) return f->places[at];
    }
    return NONE;
}

static const tokenizer *sorted;
static int longest_first(const void *a, const void *b)
{
    uint64_t x = sorted->texts[*(const uint32_t *)a].length, y = sorted->texts[*(const uint32_t *)b].length;
    return (x < y) - (x > y);
}
tokenizer *tokenizer_open(const gguf *file)
{
    tokenizer *t = calloc(1, sizeof *t);
    uint64_t count;
    t->texts = gguf_texts(file, "tokenizer.ggml.tokens", &t->count), t->merges = gguf_texts(file, "tokenizer.ggml.merges", &t->count_merges);
    t->kinds = gguf_numbers(file, "tokenizer.ggml.token_type", &count);
    if (count != t->count) fprintf(stderr, "the tokens and their kinds do not match\n"), exit(1);
    t->tokens = new_finder(t->texts, t->count), t->pairs = new_finder(t->merges, t->count_merges);
    t->special = malloc(sizeof *t->special * t->count);
    for (uint64_t k = 0; k < t->count; k++) if ((t->kinds[k] == SPECIAL || t->kinds[k] == ADDED) && t->texts[k].length) t->special[t->count_special++] = k;
    sorted = t;
    qsort(t->special, t->count_special, sizeof *t->special, longest_first);
    memset(t->byte, 0xff, sizeof t->byte);
    for (int b = 0, more = 256; b < 256; b++) {
        int is_printed = (b > ' ' && b <= '~') || (b > 160 && b != 173);
        t->character[b] = is_printed ? b : more++;
        t->byte[t->character[b]] = b;
    }
    return t;
}
void tokenizer_close(tokenizer *t) { free(t->texts), free(t->merges), free(t->tokens.places), free(t->pairs.places), free(t->special), free(t); }

// Reads the character at this place, and gives its bytes. A byte that belongs to no character stands alone.
static int character_at(const char *from, size_t left, uint32_t *code)
{
    const unsigned char *b = (const unsigned char *)from;
    int bytes = b[0] < 0x80 ? 1 : b[0] >= 0xC2 && b[0] < 0xE0 ? 2 : b[0] >= 0xE0 && b[0] < 0xF0 ? 3 : b[0] >= 0xF0 && b[0] < 0xF5 ? 4 : 0;
    *code = bytes == 1 ? b[0] : b[0] & (0x7F >> bytes);
    if (!bytes || (size_t)bytes > left) return *code = 0xFFFD, 1;
    for (int k = 1; k < bytes; k++) {
        if ((b[k] & 0xC0) != 0x80) return *code = 0xFFFD, 1;
        *code = *code << 6 | (b[k] & 0x3F);
    }
    return bytes;
}
static int kind_of(uint32_t c)
{
    if ((c >= 9 && c <= 13) || c == ' ' || c == 0x85 || c == 0xA0 || c == 0x1680 || (c >= 0x2000 && c <= 0x200A) || c == 0x2028 || c == 0x2029 || c == 0x202F || c == 0x205F || c == 0x3000) return SPACE;
    size_t low = 0, high = sizeof UNICODE / sizeof *UNICODE;
    while (low < high) {
        size_t middle = (low + high) / 2;
        if (UNICODE[middle].last < c) low = middle + 1; else high = middle;
    }
    return low < sizeof UNICODE / sizeof *UNICODE && UNICODE[low].first <= c ? (int)UNICODE[low].kind : OTHER;
}
static int is_line(uint32_t c) { return c == '\r' || c == '\n'; }
static int is_word(int kind) { return kind == LETTER || kind == MARK; }

// Where the word that begins here ends. These are the rules that the tokenizer of Qwen4 gives as
// (?i:'s|'t|'re|'ve|'m|'ll|'d)|[^\r\n\p{L}\p{N}]?[\p{L}\p{M}]+|\p{N}| ?[^\s\p{L}\p{M}\p{N}]+[\r\n]*|\s*[\r\n]+|\s+(?!\S)|\s+
static size_t end_of_word(const char *text, size_t from, size_t end)
{
    static const char *const SHORT[] = {"s", "t", "re", "ve", "m", "ll", "d"};
    uint32_t c = 0, next = 0;
    size_t second = from + character_at(text + from, end - from, &c), after = second;
    int kind = kind_of(c), next_kind = -1;
    if (second < end) after += character_at(text + second, end - second, &next), next_kind = kind_of(next);
    if (c == '\'')
        for (int k = 0; k < 7; k++) {
            size_t length = strlen(SHORT[k]), i = 0;
            while (i < length && second + i < end && (text[second + i] | 0x20) == SHORT[k][i]) i++;
            if (i == length) return second + length;
        }
    if (is_word(kind) || (is_word(next_kind) && !is_line(c) && kind != DIGIT)) {
        for (size_t at = second; at < end; at += second) {
            second = character_at(text + at, end - at, &c);
            if (!is_word(kind_of(c))) return at;
        }
        return end;
    }
    if (kind == DIGIT) return second;
    if (kind == OTHER || (c == ' ' && next_kind == OTHER)) {
        size_t at = kind == OTHER ? second : after;
        for (size_t bytes; at < end && (bytes = character_at(text + at, end - at, &c), kind_of(c) == OTHER); at += bytes) {}
        while (at < end && is_line(text[at])) at++;
        return at;
    }
    size_t line = 0, last = from, at = from;
    for (size_t bytes; at < end && (bytes = character_at(text + at, end - at, &c), kind_of(c) == SPACE); at += bytes) {
        last = at;
        if (is_line(c)) line = at + bytes;
    }
    // The space just before a word belongs to this word.
    return line ? line : at == end || last == from ? at : last;
}

static size_t read_word(const tokenizer *t, const char *word, size_t length, uint32_t *tokens)
{
    // Each byte becomes a character of one or two bytes, and each piece begins as one character.
    char *printed = malloc(length * 2);
    gguf_string *pieces = malloc(sizeof *pieces * length), nothing = {"", 0};
    uint32_t *ranks = malloc(sizeof *ranks * length);
    size_t bytes = 0, count = length, written = 0;
    for (size_t k = 0; k < length; k++) {
        uint32_t c = t->character[(unsigned char)word[k]];
        pieces[k] = (gguf_string){printed + bytes, c < 0x80 ? 1 : 2};
        if (c < 0x80) printed[bytes++] = c;
        else printed[bytes++] = 0xC0 | c >> 6, printed[bytes++] = 0x80 | (c & 0x3F);
    }
    uint32_t whole = find(&t->tokens, (gguf_string){printed, bytes}, "", nothing);
    if (whole != NONE) count = 0, tokens[written++] = whole;
    for (size_t k = 0; k + 1 < count; k++) ranks[k] = find(&t->pairs, pieces[k], " ", pieces[k + 1]);
    while (count > 1) {
        size_t best = 0;
        for (size_t k = 1; k + 1 < count; k++) if (ranks[k] < ranks[best]) best = k;
        if (ranks[best] == NONE) break;
        pieces[best].length += pieces[best + 1].length;
        count--;
        memmove(pieces + best + 1, pieces + best + 2, sizeof *pieces * (count - best - 1));
        memmove(ranks + best, ranks + best + 1, sizeof *ranks * (count - best - 1));
        if (best + 1 < count) ranks[best] = find(&t->pairs, pieces[best], " ", pieces[best + 1]);
        if (best) ranks[best - 1] = find(&t->pairs, pieces[best - 1], " ", pieces[best]);
    }
    for (size_t k = 0; k < count; k++) {
        tokens[written] = find(&t->tokens, pieces[k], "", nothing);
        if (tokens[written++] == NONE) fprintf(stderr, "no token for a part of the text\n"), exit(1);
    }
    free(printed), free(pieces), free(ranks);
    return written;
}

size_t tokenizer_read(const tokenizer *t, const char *text, size_t length, uint32_t *tokens)
{
    size_t written = 0, from = 0;
    while (from < length) {
        // The next special token, or the end.
        size_t end = from;
        uint32_t found = NONE;
        for (; end < length && found == NONE; end++)
            for (uint64_t k = 0; k < t->count_special && found == NONE; k++) {
                gguf_string x = t->texts[t->special[k]];
                if (x.length <= length - end && !memcmp(x.from, text + end, x.length)) found = t->special[k];
            }
        if (found != NONE) end--;
        while (from < end) {
            size_t word = end_of_word(text, from, end);
            written += read_word(t, text + from, word - from, tokens + written);
            from = word;
        }
        if (found != NONE) tokens[written++] = found, from += t->texts[found].length;
    }
    return written;
}

void tokenizer_write(const tokenizer *t, uint32_t token, FILE *to)
{
    if (token >= t->count) return;
    gguf_string x = t->texts[token];
    if (t->kinds[token] == SPECIAL || t->kinds[token] == ADDED) { fwrite(x.from, 1, x.length, to); return; }
    for (uint64_t at = 0; at < x.length;) {
        uint32_t c;
        int bytes = character_at(x.from + at, x.length - at, &c);
        if (c < 512 && t->byte[c] >= 0) fputc(t->byte[c], to);
        else fwrite(x.from + at, 1, bytes, to);
        at += bytes;
    }
}
