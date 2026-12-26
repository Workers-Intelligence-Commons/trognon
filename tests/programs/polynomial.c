// A polynomial, from its highest power down.
#include "maths.h"

trognon_let program(void)
{
    trognon_let n = trognon_at_most(20);
    trognon_let x = trognon_given(TROGNON_REAL_32, n);
    trognon_let i = trognon_in(n);
    trognon_let a = trognon_multiply(4, trognon_at(x, i));
    return trognon_for_all(trognon_add(1, trognon_multiply(a, trognon_subtract(3, trognon_multiply(a, trognon_add(0.5, trognon_multiply(a, 0.25)))))), i);
}
