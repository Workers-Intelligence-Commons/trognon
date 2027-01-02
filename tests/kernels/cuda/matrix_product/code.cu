// Each number of the result is the sum of the products of a row of `left` with a row of `right`.
//
// A group gives `HEIGHT` rows of `WIDTH` numbers. Each thread does four columns, and threads that follow each other share
// the terms, as many as it takes for the group to have 64 threads.
struct given {
    const float *left, *right;
    float *result;
    unsigned rows, right_rows, columns, terms, together;
    unsigned first[3]; // Of the groups of this launch.
};

#ifdef JOINED // Trognon writes there what comes next.
__device__ __forceinline__ void give(float *result, unsigned place, float x) { asm volatile("trognon_give %0, %1, %2;" :: "l"(result), "r"(place), "f"(x)); }
#else
__device__ __forceinline__ void give(float *result, size_t place, float x) { result[place] = x; }
#endif

// The threads that share the terms are in the same warp, because there are 16 of them at most.
template <unsigned SHARING> __device__ float add(float x)
{
    for (unsigned far = 1; far < SHARING; far *= 2) x += __shfl_xor_sync(0xFFFFFFFF, x, far);
    return x;
}

template <unsigned HEIGHT, unsigned WIDTH> __device__ void product(const given &given)
{
    const unsigned SHARING = 256 / WIDTH;
    unsigned thread = threadIdx.x, share = thread % SHARING;
    unsigned row = (given.first[1] + blockIdx.y) * HEIGHT, first = row / given.together * given.columns;
    unsigned column = (given.first[0] + blockIdx.x) * WIDTH + thread / SHARING * 4;
    float sum[HEIGHT * 4];
    for (unsigned i = 0; i < HEIGHT * 4; i++) sum[i] = 0;
    for (unsigned t = share; t < (given.terms + 3) / 4; t += SHARING)
        for (unsigned c = 0; c < 4; c++) {
            if (column + c >= given.columns) break;
            for (unsigned e = 0; e < 4; e++) {
                unsigned term = t * 4 + e;
                if (term >= given.terms) break;
                float right = given.right[(size_t)(first + column + c) * given.terms + term];
                for (unsigned r = 0; r < HEIGHT; r++) sum[r * 4 + c] += given.left[(size_t)(row + r) * given.terms + term] * right;
            }
        }
    for (unsigned r = 0; r < HEIGHT; r++)
        for (unsigned c = 0; c < 4; c++) {
            float all = add<SHARING>(sum[r * 4 + c]);
            if (share == 0 && column + c < given.columns) give(given.result, (size_t)(row + r) * given.columns + column + c, all);
        }
}

#define WITH(HEIGHT, WIDTH) extern "C" __global__ void matrix_product_##HEIGHT##_##WIDTH(given all) { product<HEIGHT, WIDTH>(all); }
#define WITH_EACH_WIDTH(HEIGHT) WITH(HEIGHT, 16) WITH(HEIGHT, 64) WITH(HEIGHT, 256)
WITH_EACH_WIDTH(1)
WITH_EACH_WIDTH(4)
WITH_EACH_WIDTH(16)
WITH_EACH_WIDTH(32)
