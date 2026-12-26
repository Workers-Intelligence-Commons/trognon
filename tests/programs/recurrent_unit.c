// A gated recurrent unit. Its state goes from one run to the next.
#include "maths.h"

trognon_let program(void)
{
    trognon_let x = trognon_given(TROGNON_REAL_32, 3);
    trognon_let w = trognon_given(TROGNON_REAL_32, 3, 4, 7);
    trognon_let run = trognon_in(TROGNON_RUNS);
    trognon_let i = trognon_in(4), j = trognon_in(7), k = trognon_in(4);
    trognon_let zero = trognon_for_all(trognon_multiply(0, k), k);
    trognon_let state = trognon_before(run, zero);
    trognon_let old = trognon_if(trognon_less(j, 3), 0, trognon_at(state, trognon_subtract(j, 3)));
    trognon_let input = trognon_if(trognon_less(j, 3), trognon_at(x, j), old);
    trognon_let update = SIGMOID(SUM(j, trognon_multiply(trognon_at(w, 0, i, j), input)));
    trognon_let reset = trognon_for_all(SIGMOID(SUM(j, trognon_multiply(trognon_at(w, 1, i, j), input))), i);
    trognon_let kept = trognon_if(trognon_less(j, 3), input, trognon_multiply(trognon_at(reset, trognon_subtract(j, 3)), old));
    trognon_let new = SUM(j, trognon_multiply(trognon_at(w, 2, i, j), kept));
    trognon_let next = trognon_for_all(trognon_add(trognon_multiply(trognon_subtract(1, update), trognon_at(state, i)), trognon_multiply(update, new)), i);
    trognon_next(state, next);
    return next;
}
