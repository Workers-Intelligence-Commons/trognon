// The usual approximation of GELU, with a hyperbolic tangent.
#include "maths.h"

trognon_let program(void)
{
    trognon_let n = trognon_at_most(20);
    trognon_let x = trognon_given(TROGNON_REAL_32, n);
    trognon_let i = trognon_in(n);
    trognon_let a = trognon_multiply(4, trognon_at(x, i));
    return trognon_for_all(trognon_multiply(trognon_multiply(0.5, a), trognon_subtract(2, trognon_divide(2, trognon_add(trognon_exp(trognon_multiply(2, trognon_multiply(0.7978845608028654, trognon_add(a, trognon_multiply(0.044715, trognon_multiply(a, trognon_multiply(a, a))))))), 1)))), i);
}
