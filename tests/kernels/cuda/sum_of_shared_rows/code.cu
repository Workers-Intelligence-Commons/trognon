// Each number of the result is the sum over the rows of `right`, where several heads read the same numbers. A thread gives one.
struct given {
    const float *left, *right;
    float *result;
    unsigned heads, rows, kept, width, readers;
    unsigned first[3]; // Of the groups of this launch.
};

#ifdef JOINED // Trognon writes there what comes next.
__device__ __forceinline__ void give(float *result, unsigned place, float x) { asm volatile("trognon_give %0, %1, %2;" :: "l"(result), "r"(place), "f"(x)); }
#else
__device__ __forceinline__ void give(float *result, size_t place, float x) { result[place] = x; }
#endif

extern "C" __global__ void sum_of_shared_rows(given all)
{
    unsigned place = (all.first[0] + blockIdx.x) * 64 + threadIdx.x, head = all.first[1] + blockIdx.y;
    if (place >= all.width) return;
    float mine = all.left[(size_t)head * all.width + place], sum = 0;
    for (unsigned row = 0; row < all.rows; row++) sum += mine * all.right[((size_t)row * all.kept + head / all.readers) * all.width + place];
    give(all.result, (size_t)head * all.width + place, sum);
}
