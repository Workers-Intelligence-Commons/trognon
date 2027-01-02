// Each number of the result is the sum of the products of a row of `left` with a row of `right`. `row` says which one it is.
//
// A group gives one number. Its threads share the terms, then add what they have.
struct given {
    const float *left;
    const unsigned *row;
    const float *right;
    float *result;
    unsigned tokens, rows, terms, right_rows;
    unsigned first[3]; // Of the groups of this launch.
};

extern "C" __global__ void product_of_rows(given all)
{
    __shared__ float sums[8];
    unsigned across = all.first[0] + blockIdx.x, down = all.first[1] + blockIdx.y, thread = threadIdx.x;
    const float *left = all.left + (size_t)down * all.terms;
    const float *right = all.right + (size_t)all.row[(size_t)down * all.rows + across] * all.terms;
    float sum = 0;
    for (unsigned n = thread; n < all.terms; n += 256) sum += left[n] * right[n];
    for (unsigned far = 1; far < 32; far *= 2) sum += __shfl_xor_sync(0xFFFFFFFF, sum, far);
    if (thread % 32 == 0) sums[thread / 32] = sum;
    __syncthreads();
    if (thread == 0) {
        sum = 0;
        for (unsigned k = 0; k < 8; k++) sum += sums[k];
        all.result[(size_t)down * all.rows + across] = sum;
    }
}
