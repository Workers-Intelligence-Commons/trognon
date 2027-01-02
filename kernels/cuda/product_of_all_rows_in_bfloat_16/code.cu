// Each number of the result is the sum of the products of a row of `left` with a row of `right`, for every row in its order.
//
// The numbers of `right` are in bfloat16, the first 16 bits of a real of 32 bits. A group gives one number. Its threads share
// the terms, then add what they have.
//
// `right` can be in the memory of the processor, where a read of 128 aligned bytes takes about as long as one of 64. So each
// thread reads two numbers at once, and 32 threads read 128 bytes together.
struct given {
    const float *left;
    const unsigned *right; // Two numbers in each, the first one in the low bits.
    float *result;
    unsigned tokens, rows, pairs;
    unsigned first[3]; // Of the groups of this launch.
};

extern "C" __global__ void product_of_all_rows_in_bfloat_16(given all)
{
    __shared__ float sums[8];
    unsigned across = all.first[0] + blockIdx.x, down = all.first[1] + blockIdx.y, thread = threadIdx.x;
    const float *left = all.left + (size_t)down * all.pairs * 2;
    const unsigned *right = all.right + (size_t)across * all.pairs;
    float sum = 0;
    for (unsigned k = thread; k < all.pairs; k += 256) {
        unsigned both = right[k];
        sum += left[(size_t)k * 2] * __uint_as_float(both << 16);
        sum += left[(size_t)k * 2 + 1] * __uint_as_float(both & 0xFFFF0000);
    }
    for (unsigned far = 1; far < 32; far *= 2) sum += __shfl_xor_sync(0xFFFFFFFF, sum, far);
    if (thread % 32 == 0) sums[thread / 32] = sum;
    __syncthreads();
    if (thread == 0) {
        sum = 0;
        for (unsigned k = 0; k < 8; k++) sum += sums[k];
        all.result[(size_t)down * all.rows + across] = sum;
    }
}
