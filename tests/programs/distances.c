// The square of the distance between each pair of points.
#include "maths.h"

trognon_let program(void)
{
    trognon_let a = trognon_given(TROGNON_REAL_32, 4, 3);
    trognon_let b = trognon_given(TROGNON_REAL_32, 5, 3);
    trognon_let i = trognon_in(4), j = trognon_in(5), k = trognon_in(3);
    trognon_let far = trognon_subtract(trognon_at(a, i, k), trognon_at(b, j, k));
    return trognon_for_all(SUM(k, trognon_multiply(far, far)), i, j);
}
