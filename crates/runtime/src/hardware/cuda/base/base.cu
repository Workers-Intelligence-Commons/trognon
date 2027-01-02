// The basic operations on graphics cards of NVIDIA. The assembler calls them by their names.
#define KIND extern "C" __device__
typedef unsigned long long address;
// This file is compiled twice: naturals have 32 bits, or 64 bits when LARGE is there.
#ifdef LARGE
typedef unsigned long long natural;
#else
typedef unsigned natural;
#endif
struct mistake { double place, size; unsigned is_there, step, unfinished; };
// What a launch gives to each thread. The assembler hands it to the pieces that take it.
#define LAUNCH address tables, address sizes, address mistake_at, unsigned long long first, unsigned long long how_many
#define AT(type, table, place) (((type *)(table))[place])
#define NOT_A_NUMBER __int_as_float(0x7FC00000)

KIND float add(float x, float y) { return x + y; }
KIND float subtract(float x, float y) { return x - y; }
KIND float multiply(float x, float y) { return x * y; }
KIND float divide(float x, float y) { return x / y; }
KIND natural less(float x, float y) { return x < y; }
KIND natural equal(float x, float y) { return x == y; }
KIND natural is_not_zero(float x) { return !(x == 0); }
KIND float exponential(float x) { return expf(x); }
KIND float logarithm(float x) { return logf(x); }
KIND float sine(float x) { return sinf(x); }
KIND float cosine(float x) { return cosf(x); }

KIND natural add_natural(natural x, natural y) { return x + y; }
KIND natural subtract_natural(natural x, natural y) { return x - y; }
KIND natural multiply_natural(natural x, natural y) { return x * y; }
KIND natural quotient_natural(natural x, natural y) { return x / y; }
KIND natural remainder_natural(natural x, natural y) { return x % y; }
KIND natural less_natural(natural x, natural y) { return x < y; }
KIND natural equal_natural(natural x, natural y) { return x == y; }

KIND double add_wide(double x, double y) { return x + y; }
KIND double subtract_wide(double x, double y) { return x - y; }
KIND double multiply_wide(double x, double y) { return x * y; }
KIND double quotient_wide(double x, double y)
{
    double q = floor(x / y);
    if (isinf(q) || isnan(q)) return q;
    // The division is not exact, so its whole part can be one too far.
    double left = x - q * y;
    if (y > 0 ? left < 0 : left > 0) return q - 1;
    return (y > 0 ? left >= y : left <= y) ? q + 1 : q;
}
KIND natural less_wide(double x, double y) { return x < y; }
KIND natural equal_wide(double x, double y) { return x == y; }
KIND natural is_not_zero_wide(double x) { return !(x == 0); }

KIND float real_of_natural(natural x) { return (float)x; }
KIND float real_of_wide(double x) { return (float)x; }
KIND double wide_of_natural(natural x) { return (double)x; }
KIND double floor_of_real(float x) { return (double)floorf(x); }
KIND natural natural_of_wide(double x) { return (natural)x; }

KIND address table(natural k, LAUNCH) { return AT(address, tables, k); }
KIND natural size(natural k, LAUNCH) { return (natural)AT(unsigned long long, sizes, k); }
KIND natural thread(LAUNCH) { return (natural)first + blockIdx.x * blockDim.x + threadIdx.x; }
KIND natural count(LAUNCH) { return (natural)how_many; }

KIND float read_real_4(address from, natural place)
{
    // 0, 0.5, 1, 1.5, 2, 3, 4 and 6: one bit of sign, two of exponent and one after the point.
    unsigned x = AT(unsigned char, from, place / 2) >> (place % 2 * 4), size = x & 7;
    float y = size < 2 ? 0.5f * size : __int_as_float((size << 22) + (126u << 23));
    return (x & 8) == 0 ? y : -y;
}
KIND float read_real_8(address from, natural place)
{
    unsigned x = AT(unsigned char, from, place), size = x & 0x7F;
    float y = size == 0x7F ? NOT_A_NUMBER : size < 8 ? size * 0.001953125f : __int_as_float((size << 20) + (120u << 23));
    return (x & 0x80) == 0 ? y : -y;
}
KIND float read_real_16(address from, natural place)
{
    float x;
    asm("cvt.f32.f16 %0, %1;" : "=f"(x) : "h"(AT(unsigned short, from, place)));
    return x;
}
KIND float read_bfloat_16(address from, natural place) { return __int_as_float((unsigned)AT(unsigned short, from, place) << 16); }
KIND float read_real_32(address from, natural place) { return AT(float, from, place); }
KIND natural read_natural(address from, natural place) { return AT(unsigned, from, place); }
KIND double read_wide(address from, natural place) { return AT(double, from, place); }
KIND void write_real_16(address to, natural place, float x)
{
    unsigned short y;
    asm("cvt.rn.f16.f32 %0, %1;" : "=h"(y) : "f"(x));
    AT(unsigned short, to, place) = y;
}
KIND void write_bfloat_16(address to, natural place, float x)
{
    unsigned bits = __float_as_int(x), high = bits >> 16, low = bits & 0xFFFFu;
    if (isnan(x)) high = 0x7FC0u;
    else if (low > 0x8000u || (low == 0x8000u && (high & 1) == 1)) high++;
    AT(unsigned short, to, place) = (unsigned short)high;
}
KIND void write_real_32(address to, natural place, float x) { AT(float, to, place) = x; }
KIND void write_natural(address to, natural place, natural x) { AT(unsigned, to, place) = (unsigned)x; }
KIND void write_wide(address to, natural place, double x) { AT(double, to, place) = x; }
KIND natural read_held(address from, natural place) { return AT(natural, from, place); }
KIND void write_held(address to, natural place, natural x) { AT(natural, to, place) = x; }
KIND void outside(natural step, double place, natural size, LAUNCH)
{
    mistake *to = (mistake *)mistake_at;
    if (atomicCAS(&to->is_there, 0u, 1u) == 0) { to->step = (unsigned)step; to->place = place; to->size = (double)size; }
}
KIND void unfinished(LAUNCH) { ((mistake *)mistake_at)->unfinished = 1; }
