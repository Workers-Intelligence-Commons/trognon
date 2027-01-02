// Each number of the result is the product of a row of the state of a linear attention, after this token, with the queries of its head.
//
// The state of a head is a matrix. Each token makes it fade, then corrects each row by what the row misses of its value, along
// the keys. A row stays in the registers until the last token.
//
// A group gives the numbers of 4 rows, and 32 threads share the numbers of each one, `HELD` for each thread at most.
struct given {
    const float *queries, *keys, *values, *keep, *strength, *old;
    float *result;
    unsigned tokens, heads, rows, terms;
    unsigned first[3]; // Of the groups of this launch.
};

__device__ __forceinline__ float add_together(float x)
{
    for (unsigned far = 1; far < 32; far *= 2) x += __shfl_xor_sync(0xFFFFFFFF, x, far);
    return x;
}

template <unsigned HELD> __device__ void answer(const given &all)
{
    unsigned lane = threadIdx.x % 32, row = (all.first[0] + blockIdx.x) * 4 + threadIdx.x / 32, head = all.first[1] + blockIdx.y;
    bool is_there = row < all.rows;
    size_t across = (size_t)head * all.rows + row;
    unsigned count = is_there && lane < all.terms ? (all.terms - lane + 31) / 32 : 0;
    float mine[HELD];
    for (unsigned k = 0; k < HELD; k++) if (k < count) mine[k] = all.old[across * all.terms + k * 32 + lane];
    for (unsigned token = 0; token < all.tokens; token++) {
        size_t place = (size_t)token * all.heads + head;
        const float *keys = all.keys + place * all.terms + lane;
        float keep = all.keep[place], known = 0;
        for (unsigned k = 0; k < HELD; k++) if (k < count) {
            mine[k] *= keep;
            known += mine[k] * keys[k * 32];
        }
        known = add_together(known);
        float missing = is_there ? all.strength[place] * (all.values[place * all.rows + row] - known) : 0;
        const float *queries = all.queries + place * all.terms + lane;
        float sum = 0;
        for (unsigned k = 0; k < HELD; k++) if (k < count) {
            mine[k] += missing * keys[k * 32];
            sum += mine[k] * queries[k * 32];
        }
        sum = add_together(sum);
        if (is_there && lane == 0) all.result[place * all.rows + row] = sum;
    }
}

extern "C" __global__ void answer_of_linear_attention_4(given all) { answer<4>(all); }
extern "C" __global__ void answer_of_linear_attention_16(given all) { answer<16>(all); }
