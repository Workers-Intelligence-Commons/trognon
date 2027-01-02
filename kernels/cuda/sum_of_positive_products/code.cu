// Each number of the result says how well a row goes with the heads of a token: each head gives the product of its numbers with
// those of the row, and only the products over 0 are added.
//
// A group gives one number. A crew of 32 threads takes one head out of `CREWS`, and its threads share the numbers of the row,
// `HELD` for each thread at most. They read the row once and keep it for all the heads.
struct given {
    const float *heads_of, *rows_of;
    float *result;
    unsigned tokens, heads, rows, width;
    unsigned first[3]; // Of the groups of this launch.
};
constexpr unsigned CREWS = 4;

template <unsigned HELD> __device__ void add(const given &all)
{
    __shared__ float sums[CREWS];
    unsigned lane = threadIdx.x % 32, crew = threadIdx.x / 32;
    unsigned row = all.first[0] + blockIdx.x, token = all.first[1] + blockIdx.y;
    unsigned count = lane < all.width ? (all.width - lane + 31) / 32 : 0;
    const float *mine = all.rows_of + (size_t)row * all.width + lane;
    float held[HELD], sum = 0;
    for (unsigned k = 0; k < HELD; k++) held[k] = k < count ? mine[k * 32] : 0;
    for (unsigned head = crew; head < all.heads; head += CREWS) {
        const float *numbers = all.heads_of + ((size_t)token * all.heads + head) * all.width + lane;
        float product = 0;
        for (unsigned k = 0; k < HELD; k++) if (k < count) product += held[k] * numbers[k * 32];
        for (unsigned far = 1; far < 32; far *= 2) product += __shfl_xor_sync(0xFFFFFFFF, product, far);
        sum += product > 0 ? product : 0;
    }
    if (lane == 0) sums[crew] = sum;
    __syncthreads();
    if (threadIdx.x > 0) return;
    float every = 0;
    for (unsigned c = 0; c < CREWS; c++) every += sums[c];
    all.result[(size_t)token * all.rows + row] = every;
}

extern "C" __global__ void sum_of_positive_products_4(given all) { add<4>(all); }
extern "C" __global__ void sum_of_positive_products_16(given all) { add<16>(all); }
