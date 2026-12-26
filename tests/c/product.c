// A matrix product written with the header only. It ends with 0 when the result is exact, and leaves in the file `fastest` what
// Trognon chose.
#include "trognon.h"
#include <stdatomic.h>
#include <string.h>
#include <threads.h>

enum { RIGHT = 0, WRONG = 1, NO_HARDWARE = 77 };
// Large enough for a kernel to be clearly faster than the basic operations.
enum { ROWS = 256, TERMS = 256 };

static float a[ROWS][TERMS], b[ROWS][TERMS], found[ROWS][ROWS];

static int is_without(trognon_error error) { return error.code && strstr(error.message, "no hardware"); }
// The end of a run: 1 when it is right, NO_HARDWARE when nothing can calculate here.
static void done(trognon_error error, void *data) { atomic_store((atomic_int *)data, is_without(error) ? NO_HARDWARE : 1 + (int)error.code); }

int main(void)
{
    trognon_write_kernels_cache("fastest");
    trognon_program *program = trognon_begin();
    trognon_let x = trognon_given(TROGNON_REAL_32, ROWS, TERMS), y = trognon_given(TROGNON_REAL_32, ROWS, TERMS);
    trognon_let i = trognon_in(ROWS), j = trognon_in(ROWS), k = trognon_in(TERMS);
    trognon_let sum = trognon_before(k, 0);
    trognon_next(sum, trognon_add(sum, trognon_multiply(trognon_at(x, i, k), trognon_at(y, j, k))));
    trognon_let z = trognon_for_all(trognon_last(sum), i, j);
    if (trognon_end(program).code) return WRONG;

    // Whole numbers this small are exact in any order.
    for (int n = 0; n < ROWS * TERMS; n++) {
        a[n / TERMS][n % TERMS] = (float)(n * 7 % 17 - 8);
        b[n / TERMS][n % TERMS] = (float)(n * 5 % 13 - 6);
    }
    atomic_int end = 0;
    trognon_run *run = trognon_new_run(program);
    trognon_read_from(run, x, a);
    trognon_read_from(run, y, b);
    trognon_write_to(run, z, &found[0][0]);
    trognon_error error = trognon_start(run);
    if (!error.code) {
        trognon_callback_when_done(run, done, &end);
        while (!atomic_load(&end)) thrd_yield();
    }
    int has_none = is_without(error) || end == NO_HARDWARE;
    int is_right = end == 1;
    for (int n = 0; n < ROWS * ROWS; n++) {
        float right = 0;
        for (int m = 0; m < TERMS; m++) right += a[n / ROWS][m] * b[n % ROWS][m];
        is_right &= found[n / ROWS][n % ROWS] == right;
    }
    trognon_free_run(run);
    trognon_free_program(program);
    return is_right ? RIGHT : has_none ? NO_HARDWARE : WRONG;
}
