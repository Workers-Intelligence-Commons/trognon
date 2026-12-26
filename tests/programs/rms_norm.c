// Each row is divided by the root of its mean square.
#include "maths.h"

trognon_let program(void)
{
    trognon_let n = trognon_at_most(4);
    trognon_let x = trognon_given(TROGNON_REAL_32, n, 8);
    trognon_let scale = trognon_given(TROGNON_REAL_32, 8);
    trognon_let row = trognon_in(n), i = trognon_in(8);
    trognon_let number = trognon_at(x, row, i);
    trognon_let square = trognon_divide(SUM(i, trognon_multiply(number, number)), 8);
    return trognon_for_all(trognon_multiply(trognon_divide(number, ROOT(trognon_add(square, 1e-6))), trognon_at(scale, i)), row, i);
}
