// A matrix product for each of several pairs of matrices.
#include "maths.h"

trognon_let program(void)
{
    trognon_let a = trognon_given(TROGNON_REAL_32, 3, 4, 6);
    trognon_let b = trognon_given(TROGNON_REAL_32, 3, 6, 5);
    trognon_let pair = trognon_in(3), i = trognon_in(4), j = trognon_in(5), k = trognon_in(6);
    return trognon_for_all(SUM(k, trognon_multiply(trognon_at(a, pair, i, k), trognon_at(b, pair, k, j))), pair, i, j);
}
