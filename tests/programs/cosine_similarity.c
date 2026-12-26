// The cosine of the angle between each pair of rows.
#include "maths.h"

trognon_let program(void)
{
    trognon_let a = trognon_given(TROGNON_REAL_32, 3, 6);
    trognon_let b = trognon_given(TROGNON_REAL_32, 4, 6);
    trognon_let i = trognon_in(3), j = trognon_in(4), k = trognon_in(6);
    trognon_let both = SUM(k, trognon_multiply(trognon_at(a, i, k), trognon_at(b, j, k)));
    trognon_let left = SUM(k, trognon_multiply(trognon_at(a, i, k), trognon_at(a, i, k)));
    trognon_let right = SUM(k, trognon_multiply(trognon_at(b, j, k), trognon_at(b, j, k)));
    return trognon_for_all(trognon_divide(both, trognon_multiply(ROOT(left), ROOT(right))), i, j);
}
