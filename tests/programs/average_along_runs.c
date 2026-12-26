// The mean of everything that the runs gave so far.
#include "maths.h"

trognon_let program(void)
{
    trognon_let n = trognon_at_most(5);
    trognon_let x = trognon_given(TROGNON_REAL_32, n);
    trognon_let run = trognon_in(TROGNON_RUNS);
    trognon_let i = trognon_in(n);
    trognon_let count = trognon_before(run, 0);
    trognon_let total = trognon_before(run, 0);
    trognon_let new_count = trognon_add(count, n);
    trognon_let new_total = trognon_add(total, SUM(i, trognon_at(x, i)));
    trognon_next(count, new_count);
    trognon_next(total, new_total);
    return trognon_divide(new_total, new_count);
}
