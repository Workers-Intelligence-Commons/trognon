// A convolution along a line, with zeros before its start.
#include "maths.h"

trognon_let program(void)
{
    trognon_let n = trognon_at_most(10);
    trognon_let x = trognon_given(TROGNON_REAL_32, n);
    trognon_let w = trognon_given(TROGNON_REAL_32, 3);
    trognon_let i = trognon_in(n), k = trognon_in(3);
    return trognon_for_all(SUM(k, trognon_multiply(trognon_at(w, k), trognon_if(trognon_less(i, k), 0, trognon_at(x, trognon_subtract(i, k))))), i);
}
