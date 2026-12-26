// A product of matrices of 16 bits. A sum of them has 16 bits too.
#include "maths.h"

trognon_let program(void)
{
    trognon_let a = trognon_given(TROGNON_REAL_16, 4, 6);
    trognon_let b = trognon_given(TROGNON_REAL_16, 6, 3);
    trognon_let i = trognon_in(4), j = trognon_in(3), k = trognon_in(6);
    return trognon_for_all(SUM(k, trognon_multiply(trognon_at(a, i, k), trognon_at(b, k, j))), i, j);
}
