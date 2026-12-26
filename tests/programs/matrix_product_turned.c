// A matrix product where the second matrix is stored by columns.
#include "maths.h"

trognon_let program(void)
{
    trognon_let a = trognon_given(TROGNON_REAL_32, 5, 8);
    trognon_let b = trognon_given(TROGNON_REAL_32, 4, 8);
    trognon_let i = trognon_in(5), j = trognon_in(4), k = trognon_in(8);
    return trognon_for_all(SUM(k, trognon_multiply(trognon_at(b, j, k), trognon_at(a, i, k))), i, j);
}
