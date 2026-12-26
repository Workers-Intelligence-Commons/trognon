// Software with Trognon and nothing else. It says how it went only with the number that it ends with.
#include "trognon.h"
#include <stdatomic.h>
#include <string.h>
#include <threads.h>

enum { RIGHT = 0, WRONG = 1, NO_HARDWARE = 77 };

static int is_without(trognon_error error) { return error.code && strstr(error.message, "no hardware"); }
// The end of a run: 1 when it is right, NO_HARDWARE when nothing can calculate here.
static void done(trognon_error error, void *data) { atomic_store((atomic_int *)data, is_without(error) ? NO_HARDWARE : 1 + (int)error.code); }

int main(void)
{
    trognon_write_kernels_cache("kernels");
    trognon_program *program = trognon_begin();
    trognon_let x = trognon_given(TROGNON_REAL_32, 4), i = trognon_in(4), j = trognon_in(4);
    trognon_let sum = trognon_before(j, 0);
    trognon_next(sum, trognon_add(sum, trognon_at(x, j)));
    trognon_let y = trognon_for_all(trognon_multiply(trognon_last(sum), trognon_at(x, i)), i);
    if (trognon_end(program).code) return WRONG;

    float from[4] = {1, 2, 3, 4}, to[4] = {0};
    atomic_int end = 0;
    trognon_run *run = trognon_new_run(program);
    trognon_read_from(run, x, from);
    trognon_write_to(run, y, to);
    trognon_error error = trognon_start(run);
    if (!error.code) {
        trognon_callback_when_done(run, done, &end);
        while (!atomic_load(&end)) thrd_yield();
    }
    int is_right = end == 1 && to[0] == 10 && to[1] == 20 && to[2] == 30 && to[3] == 40;
    int has_none = is_without(error) || end == NO_HARDWARE;
    trognon_free_run(run);
    trognon_free_program(program);
    return is_right ? RIGHT : has_none ? NO_HARDWARE : WRONG;
}
