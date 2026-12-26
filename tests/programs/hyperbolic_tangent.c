// The hyperbolic tangent of each number.
#include "maths.h"

trognon_let program(void)
{
    trognon_let n = trognon_at_most(20);
    trognon_let x = trognon_given(TROGNON_REAL_32, n);
    trognon_let i = trognon_in(n);
    trognon_let a = trognon_multiply(4, trognon_at(x, i));
    return trognon_for_all(trognon_subtract(1, trognon_divide(2, trognon_add(trognon_exp(trognon_multiply(2, a)), 1))), i);
}
