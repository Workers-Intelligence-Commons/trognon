// The product of two matrices.
#include "maths.h"

trognon_let program(void)
{
    trognon_let n = trognon_at_most(6);
    trognon_let a = trognon_given(TROGNON_REAL_32, n, 7);
    trognon_let b = trognon_given(TROGNON_REAL_32, 7, 5);
    trognon_let i = trognon_in(n), j = trognon_in(5), k = trognon_in(7);
    return trognon_for_all(SUM(k, trognon_multiply(trognon_at(a, i, k), trognon_at(b, k, j))), i, j);
}
