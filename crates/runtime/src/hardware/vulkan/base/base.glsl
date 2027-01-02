// The basic operations on graphics cards that speak Vulkan. The assembler calls them by their names.
#extension GL_EXT_buffer_reference : require
#extension GL_EXT_buffer_reference_uvec2 : require
#extension GL_EXT_shader_explicit_arithmetic_types_int16 : require
#extension GL_EXT_shader_16bit_storage : require
#extension GL_EXT_spirv_intrinsics : require
// Infinity, NaN and the sign of 0 follow IEEE 754 (ADR 0053).
spirv_execution_mode(extensions = ["SPV_KHR_float_controls"], capabilities = [4466], 4461, 32);
spirv_execution_mode(extensions = ["SPV_KHR_float_controls"], capabilities = [4466], 4461, 64);
// Numbers smaller than 2^-126 are kept, and not replaced by 0.
#ifndef DROPS_SMALL // Some cards do not promise it: see `wide_of_real`.
spirv_execution_mode(extensions = ["SPV_KHR_float_controls"], capabilities = [4464], 4459, 32);
#endif

// Naturals have 32 bits, or 64 bits when LARGE is there. Both have the same bits in what a launch gives.
#ifdef LARGE
#extension GL_EXT_shader_explicit_arithmetic_types_int64 : require
#define natural uint64_t
#define NATURAL_OF(two) packUint2x32(two)
#define AT(type, table, place) type(unpackUint2x32(packUint2x32(table) + (place) * type##_BYTES)).at[0]
#else
#define natural uint
#define NATURAL_OF(two) (two).x
#define AT(type, table, place) type(table).at[place]
#endif
#define Words_BYTES 4
#define Reals_BYTES 4
#define Halves_BYTES 2
#define Wides_BYTES 8
#define Pairs_BYTES 8

layout(buffer_reference, std430, buffer_reference_align = 4) buffer Words { uint at[]; };
layout(buffer_reference, std430, buffer_reference_align = 4) buffer Reals { float at[]; };
layout(buffer_reference, std430, buffer_reference_align = 2) buffer Halves { uint16_t at[]; };
layout(buffer_reference, std430, buffer_reference_align = 8) buffer Wides { double at[]; };
layout(buffer_reference, std430, buffer_reference_align = 8) buffer Pairs { uvec2 at[]; };
layout(buffer_reference, std430, buffer_reference_align = 8) buffer Mistake { double place, size; uint is_there, step, unfinished; };
#ifdef JOINED // After a kernel, the launch is that of the kernel, and this is in a record.
struct { uvec2 tables, sizes, mistake; } launch;
void take(const in uvec2 record) { launch.tables = Pairs(record).at[0]; launch.sizes = Pairs(record).at[1]; launch.mistake = Pairs(record).at[2]; }
#else
layout(push_constant) uniform Launch { uvec2 tables, sizes, mistake, first, how_many; } launch;
layout(local_size_x_id = 0) in;
#endif

#ifdef DROPS_SMALL
// These cards can take a number under 2^-126 for 0, so its bits are read and it is calculated in 64 bits. They can
// still give 0 for a result under 2^-126, and the error of each operation counts that.
bool is_small(const in float x) { uint size = floatBitsToUint(x) & 0x7FFFFFFFu; return size != 0 && size < 0x800000u; }
double wide_of_real(const in float x)
{
    if (!is_small(x)) return double(x);
    uint bits = floatBitsToUint(x);
    double size = double(bits & 0x7FFFFFu) * 1.40129846432481707092e-45lf; // 2^-149
    return (bits >> 31) == 0 ? size : -size;
}
#define IF_SMALL(is, instead) if (is) return instead;
#else
#define wide_of_real(x) double(x)
#define IF_SMALL(is, instead)
#endif

float add(const in float x, const in float y)
{
    IF_SMALL(is_small(x) || is_small(y), float(wide_of_real(x) + wide_of_real(y)))
    return x + y;
}
float subtract(const in float x, const in float y)
{
    IF_SMALL(is_small(x) || is_small(y), float(wide_of_real(x) - wide_of_real(y)))
    return x - y;
}
float multiply(const in float x, const in float y)
{
    IF_SMALL(is_small(x) || is_small(y), float(wide_of_real(x) * wide_of_real(y)))
    return x * y;
}
// Vulkan announces the error of a division only when y is from 2^-126 to 2^126. Both numbers times a power of 2
// have the same quotient, and these two powers bring every other y between these limits.
float divide(const in float x, const in float y)
{
    IF_SMALL(is_small(x) || is_small(y), float(wide_of_real(x) / wide_of_real(y)))
    const float scale = abs(y) > 8.507059173023462e37 ? 0.25 : abs(y) < 1.1754943508222875e-38 ? 16777216.0 : 1.0;
    return (x * scale) / (y * scale);
}
natural less(const in float x, const in float y)
{
    IF_SMALL(is_small(x) || is_small(y), natural(wide_of_real(x) < wide_of_real(y)))
    return natural(x < y);
}
natural equal(const in float x, const in float y)
{
    IF_SMALL(is_small(x) || is_small(y), natural(wide_of_real(x) == wide_of_real(y)))
    return natural(x == y);
}
natural is_not_zero(const in float x)
{
    IF_SMALL(is_small(x), natural(1))
    return natural(!(x == 0));
}
float exponential(const in float x) { return exp(x); }
// A driver can give anything for a number under 2^-126, so 2^64 times this number is given to it, and the
// logarithm of 2^64 is taken away. What is left of the 3 units that Vulkan announces is at most 58.9 / 103.2 of them,
// so with the last rounding the error stays under 3 units.
float logarithm(const in float x)
{
    IF_SMALL(is_small(x), float(double(log(float(wide_of_real(x) * 18446744073709551616.0lf))) - 44.361419555836499802lf))
    if (abs(x) >= 1.1754943508222875e-38) return log(x);
    return float(double(log(x * 18446744073709551616.0)) - 44.361419555836499802lf);
}

// Vulkan says nothing of the sine of a number outside of -pi to pi, so it is calculated here.
// A number is turned into a quarter of turn `k` and the angle that is left, at most pi / 4.
const uint TWO_OVER_PI[8] = {0xA2F9836Eu, 0x4E441529u, 0xFC2757D1u, 0xF534DDC0u, 0xDB629599u, 0x3C439041u, 0xFE5163ABu, 0xDEBBC561u};
double angle_left(const in float x, out uint k)
{
    float size = abs(x);
    if (size < 67108864.0) { // 2^26: k has at most 26 bits, and the first part of pi / 2 has 27 zeros at its end.
        double turns = roundEven(double(x) * 0.63661977236758134308lf);
        k = uint(int(turns));
        return (double(x) - turns * 1.57079631090164184570lf) - turns * 1.58932547735281966916e-8lf;
    }
    // Only the bits of 2 / pi that say something of the last turn are multiplied.
    uint bits = floatBitsToUint(size), m = (bits & 0x7FFFFFu) | 0x800000u, from = (bits >> 23) - 152u, word = from / 32, shift = from % 32;
    uint part[3];
    for (uint i = 0; i < 3; i++)
        part[i] = shift == 0 ? TWO_OVER_PI[word + i] : (TWO_OVER_PI[word + i] << shift) | (TWO_OVER_PI[word + i + 1] >> (32 - shift));
    uint low, middle, high, carried;
    umulExtended(m, part[2], carried, low);
    umulExtended(m, part[1], high, middle);
    middle = uaddCarry(middle, carried, carried);
    high += carried + m * part[0];
    k = (high + 0x20000000u) >> 30;
    double left = double(int(high - (k << 30))) * 9.31322574615478515625e-10lf + double(middle) * 2.16840434497100886801e-19lf + double(low) * 5.04870979341447555463e-29lf;
    if (x < 0) k = -k;
    return (x < 0 ? -left : left) * 1.57079632679489661923lf;
}
float turned(const in double a, const in uint k)
{
    double s = a * a, y;
    if ((k & 1) == 0)
        y = a * (1.0lf + s * (-1.0lf / 6.0lf + s * (1.0lf / 120.0lf + s * (-1.0lf / 5040.0lf + s * (1.0lf / 362880.0lf + s * (-1.0lf / 39916800.0lf + s / 6227020800.0lf))))));
    else
        y = 1.0lf + s * (-0.5lf + s * (1.0lf / 24.0lf + s * (-1.0lf / 720.0lf + s * (1.0lf / 40320.0lf + s * (-1.0lf / 3628800.0lf + s / 479001600.0lf)))));
    return float((k & 2) == 0 ? y : -y);
}
float sine(const in float x)
{
    if (isinf(x) || isnan(x)) return uintBitsToFloat(0x7FC00000u);
    if (abs(x) < 1e-4) return x; // The next term is smaller than what 32 bits can show.
    uint k; double a = angle_left(x, k);
    return turned(a, k);
}
float cosine(const in float x)
{
    if (isinf(x) || isnan(x)) return uintBitsToFloat(0x7FC00000u);
    uint k; double a = angle_left(x, k);
    return turned(a, k + 1);
}

natural add_natural(const in natural x, const in natural y) { return x + y; }
natural subtract_natural(const in natural x, const in natural y) { return x - y; }
natural multiply_natural(const in natural x, const in natural y) { return x * y; }
natural quotient_natural(const in natural x, const in natural y) { return x / y; }
natural remainder_natural(const in natural x, const in natural y) { return x % y; }
natural less_natural(const in natural x, const in natural y) { return natural(x < y); }
natural equal_natural(const in natural x, const in natural y) { return natural(x == y); }

double add_wide(const in double x, const in double y) { return x + y; }
double subtract_wide(const in double x, const in double y) { return x - y; }
double multiply_wide(const in double x, const in double y) { return x * y; }
double quotient_wide(const in double x, const in double y)
{
    double q = floor(x / y);
    if (isinf(q) || isnan(q)) return q;
    // The division is not exact, so its whole part can be one too far.
    double left = x - q * y;
    if (y > 0 ? left < 0 : left > 0) return q - 1;
    return (y > 0 ? left >= y : left <= y) ? q + 1 : q;
}
natural less_wide(const in double x, const in double y) { return natural(x < y); }
natural equal_wide(const in double x, const in double y) { return natural(x == y); }
natural is_not_zero_wide(const in double x) { return natural(!(x == 0)); }

float real_of_natural(const in natural x) { return float(x); }
float real_of_wide(const in double x) { return float(x); }
double wide_of_natural(const in natural x) { return double(x); }
double floor_of_real(const in float x)
{
    IF_SMALL(is_small(x), floor(wide_of_real(x)))
    return double(floor(x));
}
natural natural_of_wide(const in double x) { return natural(x); }

uvec2 table(const in natural k) { return Pairs(launch.tables).at[uint(k)]; }
natural size(const in natural k) { return NATURAL_OF(Pairs(launch.sizes).at[uint(k)]); }
#ifndef JOINED
natural thread() { return NATURAL_OF(launch.first) + natural(gl_GlobalInvocationID.y * gl_NumWorkGroups.x * gl_WorkGroupSize.x + gl_GlobalInvocationID.x); }
natural count() { return NATURAL_OF(launch.how_many); }
#endif

float read_real_4(const in uvec2 from, const in natural place)
{
    const float SIZES[8] = {0, 0.5, 1, 1.5, 2, 3, 4, 6};
    uint x = AT(Words, from, place / 8) >> (uint(place % 8) * 4);
    return (x & 8) == 0 ? SIZES[x & 7] : -SIZES[x & 7];
}
float read_real_8(const in uvec2 from, const in natural place)
{
    uint x = AT(Words, from, place / 4) >> (uint(place % 4) * 8), size = x & 0x7F;
    float y = size == 0x7F ? uintBitsToFloat(0x7FC00000u) : size < 8 ? float(size) * 0.001953125 : uintBitsToFloat((size << 20) + (120u << 23));
    return (x & 0x80) == 0 ? y : -y;
}
float read_real_16(const in uvec2 from, const in natural place) { return unpackHalf2x16(AT(Words, from, place / 2) >> (uint(place % 2) * 16)).x; }
float read_bfloat_16(const in uvec2 from, const in natural place) { return uintBitsToFloat(AT(Words, from, place / 2) >> (uint(place % 2) * 16) << 16); }
float read_real_32(const in uvec2 from, const in natural place) { return AT(Reals, from, place); }
natural read_natural(const in uvec2 from, const in natural place) { return natural(AT(Words, from, place)); }
double read_wide(const in uvec2 from, const in natural place) { return AT(Wides, from, place); }
void write_real_16(const in uvec2 to, const in natural place, const in float x)
{
    // Rounded here to the nearest one, because Vulkan leaves the choice of the rounding to the driver.
    float size = abs(x), y = x;
    if (size < 65520.0) {
        uint exponent = max(floatBitsToUint(size) >> 23, 113u);
        float unit = uintBitsToFloat((exponent - 10) << 23);
        y = roundEven(x / unit) * unit;
    } else if (!isnan(x)) y = x < 0 ? uintBitsToFloat(0xFF800000u) : uintBitsToFloat(0x7F800000u);
    AT(Halves, to, place) = uint16_t(packHalf2x16(vec2(y, 0)) & 0xFFFFu);
}
void write_bfloat_16(const in uvec2 to, const in natural place, const in float x)
{
    uint bits = floatBitsToUint(x), high = bits >> 16, low = bits & 0xFFFFu;
    if (isnan(x)) high = 0x7FC0u;
    else if (low > 0x8000u || (low == 0x8000u && (high & 1) == 1)) high++;
    AT(Halves, to, place) = uint16_t(high);
}
void write_real_32(const in uvec2 to, const in natural place, const in float x) { AT(Reals, to, place) = x; }
void write_natural(const in uvec2 to, const in natural place, const in natural x) { AT(Words, to, place) = uint(x); }
void write_wide(const in uvec2 to, const in natural place, const in double x) { AT(Wides, to, place) = x; }
#ifdef LARGE
natural read_held(const in uvec2 from, const in natural place) { return packUint2x32(AT(Pairs, from, place)); }
void write_held(const in uvec2 to, const in natural place, const in natural x) { AT(Pairs, to, place) = unpackUint2x32(x); }
#else
natural read_held(const in uvec2 from, const in natural place) { return read_natural(from, place); }
void write_held(const in uvec2 to, const in natural place, const in natural x) { write_natural(to, place, x); }
#endif
void outside(const in natural step, const in double place, const in natural size)
{
    Mistake to = Mistake(launch.mistake);
    if (atomicCompSwap(to.is_there, 0, 1) == 0) { to.step = uint(step); to.place = place; to.size = double(size); }
}
void unfinished() { Mistake(launch.mistake).unfinished = 1; }

// What the assembler keeps in the hands of a thread has one of these types.
void types() { float a = 0; natural b = natural(0); double c = 0; uvec2 d = uvec2(0); bool e = b < natural(1); }
void work() { } // The assembler fills it.
#ifdef JOINED
void main() { }
#else
void main() { work(); }
#endif
