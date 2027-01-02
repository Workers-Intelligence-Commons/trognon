// Attention: each row of the result is the mean of the rows of the values that are chosen for its token. The weight of a row is the
// exponential of the product of its keys with the queries.
//
// A group gives one head of one token. A crew of 32 threads takes one row out of `CREWS`, and its threads share the numbers of
// this row, `HELD` for each thread at most. The weights are divided by the largest one so far, so that none is too large.
struct given {
    const float *queries, *keys, *values;
    const unsigned *is_chosen;
    float *result;
    unsigned tokens, heads, rows, kept, width, readers;
    unsigned first[3]; // Of the groups of this launch.
};
constexpr unsigned CREWS = 8;

__device__ __forceinline__ float add_together(float x)
{
    for (unsigned far = 1; far < 32; far *= 2) x += __shfl_xor_sync(0xFFFFFFFF, x, far);
    return x;
}

template <unsigned HELD> __device__ void attention(const given &all)
{
    __shared__ float largest_of[CREWS], weights_of[CREWS], sums_of[CREWS][32 * HELD];
    unsigned lane = threadIdx.x % 32, crew = threadIdx.x / 32;
    unsigned head = all.first[0] + blockIdx.x, token = all.first[1] + blockIdx.y;
    unsigned count = lane < all.width ? (all.width - lane + 31) / 32 : 0;
    const float *queries = all.queries + ((size_t)token * all.heads + head) * all.width + lane;
    float query[HELD], sum[HELD], top = __int_as_float(0xFF800000), weights = 0;
    for (unsigned k = 0; k < HELD; k++) {
        query[k] = k < count ? queries[k * 32] : 0;
        sum[k] = 0;
    }
    for (unsigned row = crew; row < all.rows; row += CREWS) {
        if (all.is_chosen[(size_t)token * all.rows + row] == 0) continue;
        size_t place = ((size_t)row * all.kept + head / all.readers) * all.width + lane;
        float score = 0;
        for (unsigned k = 0; k < HELD; k++) if (k < count) score += query[k] * all.keys[place + k * 32];
        score = add_together(score);
        float smaller = 1, weight = 1;
        if (top < score) smaller = expf(top - score), top = score;
        else weight = expf(score - top);
        weights = weights * smaller + weight;
        for (unsigned k = 0; k < HELD; k++) if (k < count) sum[k] = sum[k] * smaller + weight * all.values[place + k * 32];
    }
    if (lane == 0) largest_of[crew] = top;
    __syncthreads();
    float larger = __int_as_float(0xFF800000);
    for (unsigned c = 0; c < CREWS; c++) larger = fmaxf(larger, largest_of[c]);
    float smaller = top < larger ? expf(top - larger) : 1;
    if (lane == 0) weights_of[crew] = weights * smaller;
    for (unsigned k = 0; k < HELD; k++) sums_of[crew][k * 32 + lane] = sum[k] * smaller;
    __syncthreads();
    if (crew > 0) return;
    float every = 0;
    for (unsigned c = 0; c < CREWS; c++) every += weights_of[c];
    float *result = all.result + ((size_t)token * all.heads + head) * all.width + lane;
    for (unsigned k = 0; k < HELD; k++) if (k < count) {
        float mine = 0;
        for (unsigned c = 0; c < CREWS; c++) mine += sums_of[c][k * 32 + lane];
        result[k * 32] = every > 0 ? mine / every : 0;
    }
}

extern "C" __global__ void attention_over_chosen_rows_4(given all) { attention<4>(all); }
extern "C" __global__ void attention_over_chosen_rows_16(given all) { attention<16>(all); }
