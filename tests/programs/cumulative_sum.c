// The sum of each number and of all those before it.
#include "maths.h"

trognon_let program(void)
{
    trognon_let n = trognon_at_most(12);
    trognon_let x = trognon_given(TROGNON_REAL_32, n);
    trognon_let i = trognon_in(n);
    trognon_let j = trognon_in(trognon_add(i, 1));
    return trognon_for_all(SUM(j, trognon_at(x, j)), i);
}
