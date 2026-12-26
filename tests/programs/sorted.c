// A list from the largest number to the smallest.
#include "maths.h"

trognon_let program(void)
{
    trognon_let n = trognon_at_most(8);
    trognon_let x = trognon_given(TROGNON_REAL_32, n);
    trognon_let i = trognon_in(n), to = trognon_in(n);
    trognon_let ranks = trognon_for_all(RANK(i, trognon_at(x, i)), i);
    return trognon_for_all(SUM(i, trognon_if(trognon_equal(trognon_at(ranks, i), to), trognon_at(x, i), 0)), to);
}
