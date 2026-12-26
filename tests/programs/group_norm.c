// The channels of an image are normalized by groups.
#include "maths.h"

trognon_let program(void)
{
    trognon_let x = trognon_given(TROGNON_REAL_32, 4, 3, 3);
    trognon_let group = trognon_in(2), c = trognon_in(2), i = trognon_in(3), j = trognon_in(3);
    trognon_let number = trognon_at(x, trognon_add(trognon_multiply(group, 2), c), i, j);
    trognon_let mean = trognon_divide(SUM(c, SUM(i, SUM(j, number))), 18);
    trognon_let far = trognon_subtract(number, mean);
    trognon_let variance = trognon_divide(SUM(c, SUM(i, SUM(j, trognon_multiply(far, far)))), 18);
    return trognon_for_all(trognon_divide(far, ROOT(trognon_add(variance, 1e-5))), group, c, i, j);
}
