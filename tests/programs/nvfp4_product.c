// A matrix product whose weights have 4 bits. 16 of them share a multiplier of 8 bits, and all share one of 32.
#include "maths.h"

trognon_let program(void)
{
    trognon_let x = trognon_given(TROGNON_REAL_32, 2, 32);
    trognon_let w = trognon_given(TROGNON_REAL_4, 3, 32);
    trognon_let scales = trognon_given(TROGNON_REAL_8, 3, 2);
    trognon_let scale = trognon_given(TROGNON_REAL_32, 1);
    trognon_let row = trognon_in(2), to = trognon_in(3), i = trognon_in(32);
    trognon_let weight = trognon_multiply(trognon_multiply(trognon_at(w, to, i), trognon_at(scales, to, trognon_floor(trognon_divide(i, 16)))), trognon_at(scale, 0));
    return trognon_for_all(SUM(i, trognon_multiply(weight, trognon_at(x, row, i))), row, to);
}
