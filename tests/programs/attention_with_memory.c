// Each run gives one token, which reads all those of the runs before it.
#include "maths.h"

trognon_let program(void)
{
    trognon_let q = trognon_given(TROGNON_REAL_32, 4);
    trognon_let k = trognon_given(TROGNON_REAL_32, 1, 4);
    trognon_let v = trognon_given(TROGNON_REAL_32, 1, 4);
    trognon_let run = trognon_in(TROGNON_RUNS);
    trognon_let seen = trognon_before(run, 0);
    trognon_next(seen, trognon_add(seen, 1));
    trognon_let one = trognon_in(1), i = trognon_in(4);
    trognon_let place = trognon_for_all(trognon_add(seen, one), one);
    trognon_let keys = KEPT(run, k, place);
    trognon_let values = KEPT(run, v, place);
    trognon_let from = trognon_in(trognon_add(seen, 1));
    trognon_let score = trognon_divide(SUM(i, trognon_multiply(trognon_at(q, i), trognon_at(keys, from, i))), 2);
    return trognon_for_all(SUM(from, trognon_multiply(SOFTMAX(from, score), trognon_at(values, from, i))), i);
}
