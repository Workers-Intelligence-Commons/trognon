// Each row gets the mean 0 and the variance 1, then a scale and a shift.
#include "maths.h"

trognon_let program(void)
{
    trognon_let x = trognon_given(TROGNON_REAL_32, 3, 8);
    trognon_let scale = trognon_given(TROGNON_REAL_32, 8);
    trognon_let shift = trognon_given(TROGNON_REAL_32, 8);
    trognon_let row = trognon_in(3), i = trognon_in(8);
    trognon_let number = trognon_at(x, row, i);
    trognon_let mean = trognon_divide(SUM(i, number), 8);
    trognon_let far = trognon_subtract(number, mean);
    trognon_let variance = trognon_divide(SUM(i, trognon_multiply(far, far)), 8);
    trognon_let new = trognon_divide(far, ROOT(trognon_add(variance, 1e-5)));
    return trognon_for_all(trognon_add(trognon_multiply(new, trognon_at(scale, i)), trognon_at(shift, i)), row, i);
}
