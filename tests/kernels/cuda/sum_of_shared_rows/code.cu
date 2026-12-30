// Each number of the result is the sum over the rows of `right`, where several heads read the same numbers. A thread gives one.
struct given {
    const float *left, *right;
    float *result;
    unsigned heads, rows, kept, width, readers;
    unsigned first[3]; // Of the groups of this launch.
};

extern "C" __global__ void sum_of_shared_rows(given all)
{
    unsigned place = (all.first[0] + blockIdx.x) * 64 + threadIdx.x, head = all.first[1] + blockIdx.y;
    if (place >= all.width) return;
    float mine = all.left[(size_t)head * all.width + place], sum = 0;
    for (unsigned row = 0; row < all.rows; row++) sum += mine * all.right[((size_t)row * all.kept + head / all.readers) * all.width + place];
    all.result[(size_t)head * all.width + place] = sum;
}
