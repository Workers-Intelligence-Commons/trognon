// Each number is brought between -1 and 2.
#include "maths.h"

trognon_let program(void)
{
    trognon_let n = trognon_at_most(20);
    trognon_let x = trognon_given(TROGNON_REAL_32, n);
    trognon_let i = trognon_in(n);
    trognon_let a = trognon_multiply(4, trognon_at(x, i));
    return trognon_for_all(trognon_if(trognon_less(a, -1), -1, trognon_if(trognon_less(2, a), 2, a)), i);
}
