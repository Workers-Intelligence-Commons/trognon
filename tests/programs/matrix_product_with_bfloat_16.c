// The weights have 16 bits and the inputs have 32.
#include "maths.h"

trognon_let program(void)
{
    trognon_let w = trognon_given(TROGNON_BFLOAT_16, 5, 6);
    trognon_let x = trognon_given(TROGNON_REAL_32, 3, 6);
    trognon_let row = trognon_in(3), i = trognon_in(5), k = trognon_in(6);
    return trognon_for_all(SUM(k, trognon_multiply(trognon_at(w, i, k), trognon_at(x, row, k))), row, i);
}
