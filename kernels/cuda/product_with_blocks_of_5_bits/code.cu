// Each number of the result is the sum of the products of a row of `left` with a row of weights of 5 bits. `row` says which
// one it is.
//
// The weights are the blocks Q5_K of ggml: 44 words for 256 numbers in 8 parts. The first word has the unit of the scales and
// that of the minimums in binary16, the next three have a scale and a minimum of 6 bits for each part. The next 32 bytes have
// the highest bit of a number of each part, then two parts share 32 bytes for the 4 others. A group gives one number, and each
// thread takes one number of each part.
//
// The weights can be in the memory of the processor, where a read of 128 aligned bytes takes about as long as one of 32. So
// the threads read 8 blocks together, 128 bytes at a time, and share them.
struct given {
    const float *left;
    const unsigned *row, *weights, *powers, *bits; // The powers, the bits and the units are known, so nobody reads them.
    const float *units;
    float *result;
    unsigned tokens, rows, blocks, words;
    unsigned first[3]; // Of the groups of this launch.
};

__device__ float half(unsigned bits)
{
    unsigned power = bits >> 10 & 31, digits = bits & 1023;
    // 2 to the power e - 25, and that of e = 1 when e is 0. The largest e is a power like the others here.
    float size = (float)(power ? digits + 1024 : digits) * __uint_as_float((power ? power + 102 : 103) << 23);
    return bits & 32768 ? -size : size;
}

extern "C" __global__ void product_with_blocks_of_5_bits(given all)
{
    __shared__ unsigned near[12 * 32];
    unsigned across = all.first[0] + blockIdx.x, down = all.first[1] + blockIdx.y, thread = threadIdx.x;
    const float *left = all.left + (size_t)down * all.blocks * 256 + thread;
    size_t from = (size_t)all.row[(size_t)down * all.rows + across] * all.blocks * 44;
    float sum = 0;
    for (unsigned first = 0; first < all.blocks; first += 8, from += 8 * 44) {
        unsigned count = min(all.blocks - first, 8u), skip = from % 32, lines = (skip + count * 44 + 31) / 32;
        for (unsigned l = 0; l < lines; l++) {
            size_t at = from - skip + l * 32 + thread;
            if (at < all.words) near[l * 32 + thread] = all.weights[at];
        }
        __syncthreads();
        const unsigned *block = near + skip;
        for (unsigned b = 0; b < count; b++, block += 44, left += 256) {
            unsigned units = block[0], scales = block[1], least = block[2], more = block[3];
            float of_scales = half(units & 65535), of_least = half(units >> 16);
            unsigned high = block[4 + thread / 4] >> thread % 4 * 8;
            for (unsigned g = 0; g < 8; g += 2) {
                unsigned two = block[12 + g * 4 + thread / 4] >> thread % 4 * 8;
                for (unsigned side = 0; side < 2; side++) {
                    unsigned far = (g + side) % 4 * 8, a = scales >> far & 255, b = least >> far & 255, c = more >> far & 255;
                    if (g >= 4) a = (c & 15) + (a >> 6) * 16, b = (c >> 4) + (b >> 6) * 16;
                    else a &= 63, b &= 63;
                    float digit = (float)((two >> side * 4 & 15) + (high >> (g + side) & 1) * 16);
                    sum += left[(g + side) * 32] * (of_scales * (float)a * digit - of_least * (float)b);
                }
            }
        }
        __syncthreads();
    }
    for (unsigned far = 1; far < 32; far *= 2) sum += __shfl_xor_sync(0xFFFFFFFF, sum, far);
    if (thread == 0) all.result[(size_t)down * all.rows + across] = sum;
}
