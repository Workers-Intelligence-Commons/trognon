// Each number of the result says how many numbers of its row are larger. Between two equal ones, the first counts as larger.
//
// A group gives the ranks of 256 numbers. It brings the row 256 numbers at a time in the memory that its threads share, because
// each thread compares its number with the whole row.
struct given {
    const float *input;
    unsigned *result;
    unsigned rows, terms;
    unsigned first[3]; // Of the groups of this launch.
};

extern "C" __global__ void rank_in_rows(given all)
{
    __shared__ float numbers[256];
    unsigned mine = (all.first[0] + blockIdx.x) * 256 + threadIdx.x, row = all.first[1] + blockIdx.y, thread = threadIdx.x;
    const float *input = all.input + (size_t)row * all.terms;
    float number = mine < all.terms ? input[mine] : 0;
    unsigned rank = 0;
    for (unsigned start = 0; start < all.terms; start += 256) {
        if (start + thread < all.terms) numbers[thread] = input[start + thread];
        __syncthreads();
        unsigned count = min(all.terms - start, 256u);
        for (unsigned k = 0; k < count; k++) {
            float other = numbers[k];
            unsigned place = start + k;
            rank += place != mine && (number == other ? place < mine : number < other);
        }
        __syncthreads();
    }
    if (mine < all.terms) all.result[(size_t)row * all.terms + mine] = rank;
}
