// The mathematical functions of the kernels. None of them comes from the compiler (ADR 0002).
float trognon_exp(float x) {
    precise float y = clamp(x, -104.0, 89.0);
    precise float n = roundEven(y * 1.44269504);
    precise float r = (y - n * 0.693359375) + n * 2.12194440e-4;
    precise float s = 1.9875691500e-4;
    s = s * r + 1.3981999507e-3;
    s = s * r + 8.3334519073e-3;
    s = s * r + 4.1665795894e-2;
    s = s * r + 1.6666665459e-1;
    s = s * r + 5.0000001201e-1;
    s = s * r * r + r + 1.0;
    // The result is multiplied by the power of two in two steps, because this power alone can be
    // too large or too small for a number of 32 bits.
    int half_n = int(n) >> 1;
    s = s * intBitsToFloat((half_n + 127) << 23) * intBitsToFloat((int(n) - half_n + 127) << 23);
    return isnan(x) ? x : s;
}
float trognon_log(float x) {
    bool small = x < 1.17549435e-38;
    int bits = floatBitsToInt(small ? x * 8388608.0 : x);
    int e = (bits >> 23) - (small ? 149 : 126);
    precise float m = intBitsToFloat(bits & 0x007fffff | 0x3f000000);
    if (m < 0.70710678) { e -= 1; m = m + m - 1.0; } else { m = m - 1.0; }
    precise float s = 7.0376836292e-2;
    s = s * m - 1.1514610310e-1;
    s = s * m + 1.1676998740e-1;
    s = s * m - 1.2420140846e-1;
    s = s * m + 1.4249322787e-1;
    s = s * m - 1.6668057665e-1;
    s = s * m + 2.0000714765e-1;
    s = s * m - 2.4999993993e-1;
    s = s * m + 3.3333331174e-1;
    precise float z = m * m;
    s = s * m * z - float(e) * 2.12194440e-4 - 0.5 * z;
    s = m + s + float(e) * 0.693359375;
    if (x == 0.0) return intBitsToFloat(0xff800000);
    if (x < 0.0) return intBitsToFloat(0x7fc00000);
    return isinf(x) || isnan(x) ? x : s;
}
float trognon_sqrt(float x) {
    bool small = x < 1e-30;
    precise float a = small ? x * 16777216.0 : x;
    precise float y = intBitsToFloat(0x5f375a86 - (floatBitsToInt(a) >> 1));
    y = y * (1.5 - 0.5 * a * y * y);
    y = y * (1.5 - 0.5 * a * y * y);
    y = y * (1.5 - 0.5 * a * y * y);
    precise float s = a * y;
    s = s + 0.5 * y * (a - s * s);
    if (small) s = s * 0.000244140625;
    if (x < 0.0) return intBitsToFloat(0x7fc00000);
    return x == 0.0 || isinf(x) || isnan(x) ? x : s;
}
float trognon_tanh(float x) {
    precise float z = x * x;
    precise float s = -5.70498872745e-3;
    s = s * z + 2.06390887954e-2;
    s = s * z - 5.37397155531e-2;
    s = s * z + 1.33314422036e-1;
    s = s * z - 3.33332819422e-1;
    s = s * z * x + x;
    float far = 1.0 - 2.0 / (trognon_exp(2.0 * abs(x)) + 1.0);
    return abs(x) < 0.625 ? s : x < 0.0 ? -far : far;
}
vec4 trognon_exp(vec4 x) { return vec4(trognon_exp(x.x), trognon_exp(x.y), trognon_exp(x.z), trognon_exp(x.w)); }
vec4 trognon_log(vec4 x) { return vec4(trognon_log(x.x), trognon_log(x.y), trognon_log(x.z), trognon_log(x.w)); }
vec4 trognon_sqrt(vec4 x) { return vec4(trognon_sqrt(x.x), trognon_sqrt(x.y), trognon_sqrt(x.z), trognon_sqrt(x.w)); }
vec4 trognon_tanh(vec4 x) { return vec4(trognon_tanh(x.x), trognon_tanh(x.y), trognon_tanh(x.z), trognon_tanh(x.w)); }
