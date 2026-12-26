// Four heads of queries share two heads of keys and values.
#include "maths.h"

trognon_let program(void)
{
    trognon_let n = trognon_at_most(4);
    trognon_let q = trognon_given(TROGNON_REAL_32, 4, n, 4);
    trognon_let k = trognon_given(TROGNON_REAL_32, 2, n, 4);
    trognon_let v = trognon_given(TROGNON_REAL_32, 2, n, 4);
    trognon_let head = trognon_in(4), to = trognon_in(n), from = trognon_in(n), i = trognon_in(4);
    trognon_let shared = trognon_floor(trognon_divide(head, 2));
    trognon_let score = trognon_divide(SUM(i, trognon_multiply(trognon_at(q, head, to, i), trognon_at(k, shared, from, i))), 2);
    return trognon_for_all(SUM(from, trognon_multiply(SOFTMAX(from, score), trognon_at(v, shared, from, i))), head, to, i);
}
