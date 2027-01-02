// Each number of the result is the sum of the products of a row of `left` with a row of weights of 8 bits. `row` says which
// one it is.
//
// The weights are the blocks Q8_0 of ggml: a unit in binary16, then 32 numbers of 8 bits with a sign. Two blocks fill 17
// words, so they are taken together. A group gives one number, and each thread takes one number of each block.
//
// The weights can be in the memory of the processor, where a read of 128 aligned bytes takes about as long as one of 32. So
// the threads read 32 pairs of blocks together, 128 bytes at a time, and share them.
struct given {
    const float *left;
    const unsigned *row, *weights, *powers; // The powers and the units are known, so nobody reads them.
    const float *units;
    float *result;
    unsigned tokens, rows, pairs, words;
    unsigned first[3]; // Of the groups of this launch.
};

__device__ float half(unsigned bits)
{
    unsigned power = bits >> 10 & 31, digits = bits & 1023;
    // 2 to the power e - 25, and that of e = 1 when e is 0. The largest e is a power like the others here.
    float size = (float)(power ? digits + 1024 : digits) * __uint_as_float((power ? power + 102 : 103) << 23);
    return bits & 32768 ? -size : size;
}

extern "C" __global__ void product_with_blocks_of_8_bits(given all)
{
    __shared__ unsigned near[18 * 32];
    unsigned across = all.first[0] + blockIdx.x, down = all.first[1] + blockIdx.y, thread = threadIdx.x;
    const float *left = all.left + (size_t)down * all.pairs * 64 + thread;
    size_t from = (size_t)all.row[(size_t)down * all.rows + across] * all.pairs * 17;
    unsigned lane = (thread + 2) / 4, shift = (thread + 2) % 4 * 8, next = 9 + thread / 4, turn = thread % 4 * 8;
    float sum = 0;
    for (unsigned first = 0; first < all.pairs; first += 32, from += 32 * 17) {
        unsigned count = min(all.pairs - first, 32u), skip = from % 32, lines = (skip + count * 17 + 31) / 32;
        for (unsigned l = 0; l < lines; l++) {
            size_t at = from - skip + l * 32 + thread;
            if (at < all.words) near[l * 32 + thread] = all.weights[at];
        }
        __syncthreads();
        const unsigned *pair = near + skip;
        for (unsigned b = 0; b < count; b++, pair += 17, left += 64) {
            sum += left[0] * (half(pair[0] & 65535) * (float)(signed char)(pair[lane] >> shift & 255));
            sum += left[32] * (half(pair[8] >> 16) * (float)(signed char)(pair[next] >> turn & 255));
        }
        __syncthreads();
    }
    for (unsigned far = 1; far < 32; far *= 2) sum += __shfl_xor_sync(0xFFFFFFFF, sum, far);
    if (thread == 0) all.result[(size_t)down * all.rows + across] = sum;
}
