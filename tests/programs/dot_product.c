// The dot product of two lists.
#include "maths.h"

trognon_let program(void)
{
    trognon_let n = trognon_at_most(40);
    trognon_let a = trognon_given(TROGNON_REAL_32, n);
    trognon_let b = trognon_given(TROGNON_REAL_32, n);
    trognon_let i = trognon_in(n);
    return SUM(i, trognon_multiply(trognon_at(a, i), trognon_at(b, i)));
}
