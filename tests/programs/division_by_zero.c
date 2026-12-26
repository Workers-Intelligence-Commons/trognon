// A division by zero gives an infinity, and zero by zero is not a number.
#include "maths.h"

trognon_let program(void)
{
    trognon_let n = trognon_at_most(20);
    trognon_let x = trognon_given(TROGNON_REAL_32, n);
    trognon_let i = trognon_in(n);
    trognon_let a = trognon_multiply(4, trognon_at(x, i));
    return trognon_for_all(trognon_divide(trognon_floor(a), 0), i);
}
