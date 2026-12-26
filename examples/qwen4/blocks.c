// The layouts are those of `ggml-common.h` in llama.cpp, and the meaning is that of its functions `dequantize_row_*`.
#include "blocks.h"

int block_numbers(block_format f) { return f == Q4_K || f == Q5_K || f == Q6_K ? 256 : f == Q8_0 || f == IQ4_NL ? 32 : 1; }
int block_bytes(block_format f)
{
    switch (f) {
    case REAL_32: return 4;
    case REAL_16: case BFLOAT_16: return 2;
    case Q8_0: return 34;
    case Q4_K: return 144;
    case Q5_K: return 176;
    case Q6_K: return 210;
    case IQ4_NL: return 18;
    }
    return 0;
}

weights_of_file weights_from(const void *data, block_format format, uint64_t rows, int width)
{
    weights_of_file w = {.format = format, .width = width};
    if (block_numbers(format) == 1) {
        trognon_set set = format == REAL_32 ? TROGNON_REAL_32 : format == REAL_16 ? TROGNON_REAL_16 : TROGNON_BFLOAT_16;
        w.numbers = trognon_constant(set, data, (double)rows, width);
    } else {
        uint64_t bytes = rows * (width / block_numbers(format)) * block_bytes(format);
        w.numbers = trognon_constant(TROGNON_NATURAL, data, (double)((bytes + 3) / 4));
    }
    return w;
}

// The value where i is 0, 1, 2, ... The tables have to stay there until trognon_end returns.
#define ONE_OF(set, i, all) trognon_at(trognon_constant(set, all, (int)(sizeof(all) / sizeof(*(all)))), i)
static const uint32_t FOR_BYTE[] = {1, 256, 65536, 16777216}, FOR_BIT[] = {1, 2, 4, 8, 16, 32, 64, 128}, FOR_TWO_BITS[] = {1, 4, 16, 64};
static const float OF_IQ4_NL[] = {-127, -104, -83, -65, -49, -35, -22, -10, 1, 13, 25, 38, 53, 69, 89, 113};
// 2 to the power e - 25, and that of e = 1 when e is 0.
static const float OF_HALF[] = {0x1p-24, 0x1p-24, 0x1p-23, 0x1p-22, 0x1p-21, 0x1p-20, 0x1p-19, 0x1p-18, 0x1p-17, 0x1p-16, 0x1p-15, 0x1p-14, 0x1p-13, 0x1p-12, 0x1p-11, 0x1p-10,
                                0x1p-9, 0x1p-8, 0x1p-7, 0x1p-6, 0x1p-5, 0x1p-4, 0x1p-3, 0x1p-2, 0x1p-1, 0x1p0, 0x1p1, 0x1p2, 0x1p3, 0x1p4, 0x1p5, 0x1p6};
#define ADD trognon_add
#define TIMES trognon_multiply

// `count` values from the bit `first` of a whole number.
static trognon_let bits(trognon_let x, trognon_let power, int count) { return REMAINDER(QUOTIENT(x, power), count); }
static trognon_let byte_at(trognon_let words, trognon_let place)
{
    trognon_let power = ONE_OF(TROGNON_NATURAL, REMAINDER(place, 4), FOR_BYTE);
    return bits(trognon_at(words, QUOTIENT(place, 4)), power, 256);
}
static trognon_let with_sign(trognon_let byte) { return trognon_if(trognon_less(byte, 128), byte, trognon_subtract(byte, 256)); }
// A binary16 number whose first byte is at this place.
static trognon_let half_at(trognon_let words, trognon_let place)
{
    trognon_let low = byte_at(words, place), high = byte_at(words, ADD(place, 1));
    trognon_let power = bits(high, trognon_number(4), 32), digits = ADD(TIMES(REMAINDER(high, 4), 256), low);
    trognon_let unit = ONE_OF(TROGNON_REAL_32, power, OF_HALF);
    trognon_let size = TIMES(trognon_if(trognon_equal(power, 0), digits, ADD(digits, 1024)), unit);
    return trognon_if(trognon_less(high, 128), size, trognon_subtract(0, size));
}

trognon_let weight_at(weights_of_file w, trognon_let row, trognon_let place)
{
    if (block_numbers(w.format) == 1) return trognon_at(w.numbers, row, place);
    int count = block_numbers(w.format);
    trognon_let block = ADD(TIMES(row, w.width / count), QUOTIENT(place, count)), i = REMAINDER(place, count);
    trognon_let start = TIMES(block, block_bytes(w.format)), words = w.numbers;
#define BYTE(k) byte_at(words, ADD(start, k))
#define HALF(k) half_at(words, ADD(start, k))
    switch (w.format) {
    case Q8_0: return TIMES(HALF(0), with_sign(BYTE(ADD(2, i))));
    case IQ4_NL: {
        trognon_let two = BYTE(ADD(2, REMAINDER(i, 16)));
        trognon_let digit = trognon_if(trognon_less(i, 16), REMAINDER(two, 16), QUOTIENT(two, 16));
        return TIMES(HALF(0), ONE_OF(TROGNON_REAL_32, digit, OF_IQ4_NL));
    }
    case Q4_K: case Q5_K: {
        // 8 groups of 32 numbers, with a scale and a minimum of 6 bits for each group.
        trognon_let group = QUOTIENT(i, 32), k = REMAINDER(i, 32), pair = QUOTIENT(i, 64), g = REMAINDER(group, 4);
        trognon_let is_low = trognon_less(group, 4), is_first = trognon_equal(REMAINDER(group, 2), 0);
        trognon_let a = BYTE(ADD(4, g)), b = BYTE(ADD(8, g)), c = BYTE(ADD(12, g));
        trognon_let scale = trognon_if(is_low, REMAINDER(a, 64), ADD(REMAINDER(c, 16), TIMES(QUOTIENT(a, 64), 16)));
        trognon_let least = trognon_if(is_low, REMAINDER(b, 64), ADD(QUOTIENT(c, 16), TIMES(QUOTIENT(b, 64), 16)));
        trognon_let two = BYTE(ADD(w.format == Q4_K ? 16 : 48, ADD(TIMES(pair, 32), k)));
        trognon_let digit = trognon_if(is_first, REMAINDER(two, 16), QUOTIENT(two, 16));
        if (w.format == Q5_K) digit = ADD(digit, TIMES(16, bits(BYTE(ADD(16, k)), ONE_OF(TROGNON_NATURAL, group, FOR_BIT), 2)));
        return trognon_subtract(TIMES(TIMES(HALF(0), scale), digit), TIMES(HALF(2), least));
    }
    case Q6_K: {
        // 2 halves of 128 numbers, with a scale for 16 numbers.
        trognon_let half = QUOTIENT(i, 128), inside = REMAINDER(i, 128), part = QUOTIENT(inside, 32), k = REMAINDER(i, 32);
        trognon_let two = BYTE(ADD(TIMES(half, 64), REMAINDER(inside, 64)));
        trognon_let digit = trognon_if(trognon_less(inside, 64), REMAINDER(two, 16), QUOTIENT(two, 16));
        trognon_let more = bits(BYTE(ADD(128, ADD(TIMES(half, 32), k))), ONE_OF(TROGNON_NATURAL, part, FOR_TWO_BITS), 4);
        trognon_let scale = with_sign(BYTE(ADD(192, QUOTIENT(i, 16))));
        return TIMES(TIMES(HALF(208), scale), trognon_subtract(ADD(digit, TIMES(16, more)), 32));
    }
    default: return trognon_number(0);
    }
}
