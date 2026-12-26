// Attention without softmax, from sums that go from one token to the next.
#include "maths.h"

trognon_let program(void)
{
    trognon_let n = trognon_at_most(4);
    trognon_let q = trognon_given(TROGNON_REAL_32, n, 3);
    trognon_let k = trognon_given(TROGNON_REAL_32, n, 3);
    trognon_let v = trognon_given(TROGNON_REAL_32, n, 3);
    trognon_let to = trognon_in(n), i = trognon_in(3), j = trognon_in(3);
    trognon_let from = trognon_in(trognon_add(to, 1));
    return trognon_for_all(SUM(i, trognon_multiply(trognon_at(q, to, i), SUM(from, trognon_multiply(trognon_at(k, from, i), trognon_at(v, from, j))))), to, j);
}
