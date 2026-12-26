// The mean of each square of 2 by 2.
#include "maths.h"

trognon_let program(void)
{
    trognon_let x = trognon_given(TROGNON_REAL_32, 6, 6);
    trognon_let i = trognon_in(3), j = trognon_in(3), a = trognon_in(2), b = trognon_in(2);
    trognon_let number = trognon_at(x, trognon_add(trognon_multiply(2, i), a), trognon_add(trognon_multiply(2, j), b));
    return trognon_for_all(trognon_divide(SUM(a, SUM(b, number)), 4), i, j);
}
