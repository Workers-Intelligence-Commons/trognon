// Attention where a token reads only itself and the two before it.
#include "maths.h"

trognon_let program(void)
{
    trognon_let n = trognon_at_most(5);
    trognon_let q = trognon_given(TROGNON_REAL_32, 2, n, 4);
    trognon_let k = trognon_given(TROGNON_REAL_32, 2, n, 4);
    trognon_let v = trognon_given(TROGNON_REAL_32, 2, n, 4);
    trognon_let head = trognon_in(2), to = trognon_in(n), from = trognon_in(n), i = trognon_in(4);
    trognon_let score = trognon_if(trognon_less(trognon_add(from, 2), to), MINUS_INFINITY, trognon_if(trognon_less(to, from), MINUS_INFINITY, trognon_divide(SUM(i, trognon_multiply(trognon_at(q, head, to, i), trognon_at(k, head, from, i))), 2)));
    trognon_let share = SOFTMAX(from, score);
    return trognon_for_all(SUM(from, trognon_multiply(share, trognon_at(v, head, from, i))), head, to, i);
}
