// The layer between two attentions: two products, one of which opens or closes the other.
#include "maths.h"

trognon_let program(void)
{
    trognon_let n = trognon_at_most(4);
    trognon_let x = trognon_given(TROGNON_REAL_32, n, 4);
    trognon_let gate = trognon_given(TROGNON_REAL_32, 6, 4);
    trognon_let up = trognon_given(TROGNON_REAL_32, 6, 4);
    trognon_let down = trognon_given(TROGNON_REAL_32, 4, 6);
    trognon_let row = trognon_in(n), i = trognon_in(4), h = trognon_in(6), to = trognon_in(4);
    trognon_let a = SUM(i, trognon_multiply(trognon_at(gate, h, i), trognon_at(x, row, i)));
    trognon_let b = SUM(i, trognon_multiply(trognon_at(up, h, i), trognon_at(x, row, i)));
    trognon_let inside = trognon_for_all(trognon_multiply(trognon_divide(a, trognon_add(1, trognon_exp(trognon_subtract(0, a)))), b), row, h);
    return trognon_for_all(SUM(h, trognon_multiply(trognon_at(down, to, h), trognon_at(inside, row, h))), row, to);
}
