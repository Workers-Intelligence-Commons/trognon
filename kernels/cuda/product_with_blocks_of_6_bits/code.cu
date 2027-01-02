// Each number of the result is the sum of the products of a row of `left` with a row of weights of 6 bits. `row` says which
// one it is.
//
// The weights are the blocks Q6_K of ggml: 210 bytes for 256 numbers in 8 parts of 32. 128 bytes have the 4 lowest bits of the
// numbers, 64 have the 2 others, 16 have a scale with a sign for 16 numbers, and the last two are the unit of the scales in
// binary16. A block can begin in the middle of a word. A group gives one number, and each thread takes one number of each part.
//
// The weights can be in the memory of the processor, where a read of 128 aligned bytes takes about as long as one of 32. So
// the threads read 8 blocks together, 128 bytes at a time, and share them.
struct given {
    const float *left;
    const unsigned *row, *weights, *powers, *twos; // The powers, the twos and the units are known, so nobody reads them.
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

extern "C" __global__ void product_with_blocks_of_6_bits(given all)
{
    __shared__ unsigned near[15 * 32];
    unsigned across = all.first[0] + blockIdx.x, down = all.first[1] + blockIdx.y, thread = threadIdx.x;
    const float *left = all.left + (size_t)down * all.blocks * 256 + thread;
    size_t from = (size_t)all.row[(size_t)down * all.rows + across] * all.blocks * 210;
    float sum = 0;
    for (unsigned first = 0; first < all.blocks; first += 8, from += 8 * 210) {
        unsigned count = min(all.blocks - first, 8u), skip = from % 128, lines = (skip + count * 210 + 127) / 128;
        for (unsigned l = 0; l < lines; l++) {
            size_t at = (from - skip) / 4 + l * 32 + thread;
            if (at < all.words) near[l * 32 + thread] = all.weights[at];
        }
        __syncthreads();
        const unsigned char *block = (const unsigned char *)near + skip;
        for (unsigned b = 0; b < count; b++, block += 210, left += 256) {
            float unit = half(block[208] | block[209] << 8);
            for (unsigned side = 0; side < 2; side++) {
                unsigned more = block[128 + side * 32 + thread];
                for (unsigned odd = 0; odd < 2; odd++) {
                    unsigned two = block[side * 64 + odd * 32 + thread];
                    for (unsigned upper = 0; upper < 2; upper++) {
                        unsigned part = upper * 2 + odd, g = side * 4 + part;
                        float digit = (float)((two >> upper * 4 & 15) + (more >> part * 2 & 3) * 16) - 32;
                        sum += left[g * 32] * (unit * (float)(signed char)block[192 + g * 2 + thread / 16] * digit);
                    }
                }
            }
        }
        __syncthreads();
    }
    for (unsigned far = 1; far < 32; far *= 2) sum += __shfl_xor_sync(0xFFFFFFFF, sum, far);
    if (thread == 0) all.result[(size_t)down * all.rows + across] = sum;
}
