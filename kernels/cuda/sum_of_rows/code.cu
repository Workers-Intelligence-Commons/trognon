// Each number of the result is the sum of a row.
//
// A group gives one number. Its threads share the terms, then add what they have.
struct given {
    const float *input;
    float *result;
    unsigned rows, terms;
    unsigned first[3]; // Of the groups of this launch.
};

extern "C" __global__ void sum_of_rows(given all)
{
    __shared__ float sums[8];
    unsigned row = all.first[0] + blockIdx.x, thread = threadIdx.x;
    const float *input = all.input + (size_t)row * all.terms;
    float sum = 0;
    for (unsigned n = thread; n < all.terms; n += 256) sum += input[n];
    for (unsigned far = 1; far < 32; far *= 2) sum += __shfl_xor_sync(0xFFFFFFFF, sum, far);
    if (thread % 32 == 0) sums[thread / 32] = sum;
    __syncthreads();
    if (thread == 0) {
        sum = 0;
        for (unsigned k = 0; k < 8; k++) sum += sums[k];
        all.result[row] = sum;
    }
}
