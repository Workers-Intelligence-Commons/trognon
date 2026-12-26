// The nearest number that the format E4M3 has.
#include "maths.h"

trognon_let program(void)
{
    trognon_let n = trognon_at_most(24);
    trognon_let x = trognon_given(TROGNON_REAL_32, n);
    trognon_let i = trognon_in(n);
    trognon_let number = trognon_at(x, i);
    trognon_let a = trognon_multiply(560.0, trognon_multiply(number, trognon_multiply(number, number)));
    trognon_let size = trognon_if(trognon_less(a, 0), trognon_subtract(0, a), a);
    // The step between two numbers of the format doubles each time that the power of two below the number does.
    trognon_let k = trognon_in(14);
    trognon_let step = trognon_before(k, 0.001953125);
    trognon_next(step, trognon_if(trognon_less(size, trognon_multiply(step, 16)), step, trognon_multiply(step, 2)));
    trognon_let steps = trognon_divide(size, trognon_last(step));
    trognon_let below = trognon_floor(steps);
    trognon_let rest = trognon_subtract(steps, below);
    trognon_let is_odd = REMAINDER(below, 2);
    // The nearest one, and the even one when two are as near.
    trognon_let up = trognon_if(trognon_equal(rest, 0.5), is_odd, trognon_less(0.5, rest));
    trognon_let rounded = trognon_multiply(trognon_add(below, up), trognon_last(step));
    trognon_let most = trognon_if(trognon_less(448, rounded), 448, rounded);
    return trognon_for_all(trognon_if(trognon_less(a, 0), trognon_subtract(0, most), most), i);
}
