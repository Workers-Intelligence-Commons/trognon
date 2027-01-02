// Each number of the result is the sum of the places of a row that hold one rank, so the place of this rank when one holds it.
//
// A group gives one number. Its threads share the places, then add what they have.
struct given {
    const unsigned *ranks;
    unsigned *result;
    unsigned rows, wanted, terms;
    unsigned first[3]; // Of the groups of this launch.
};

extern "C" __global__ void place_of_ranks(given all)
{
    __shared__ unsigned sums[8];
    unsigned rank = all.first[0] + blockIdx.x, row = all.first[1] + blockIdx.y, thread = threadIdx.x;
    const unsigned *ranks = all.ranks + (size_t)row * all.terms;
    unsigned sum = 0;
    for (unsigned n = thread; n < all.terms; n += 256) sum += ranks[n] == rank ? n : 0;
    for (unsigned far = 1; far < 32; far *= 2) sum += __shfl_xor_sync(0xFFFFFFFF, sum, far);
    if (thread % 32 == 0) sums[thread / 32] = sum;
    __syncthreads();
    if (thread == 0) {
        sum = 0;
        for (unsigned k = 0; k < 8; k++) sum += sums[k];
        all.result[(size_t)row * all.wanted + rank] = sum;
    }
}
