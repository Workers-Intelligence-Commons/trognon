// The place of the largest number of each row.
#include "maths.h"

trognon_let program(void)
{
    trognon_let n = trognon_at_most(4);
    trognon_let x = trognon_given(TROGNON_REAL_32, n, 7);
    trognon_let row = trognon_in(n), i = trognon_in(7);
    trognon_let rank = RANK(i, trognon_at(x, row, i));
    return trognon_for_all(SUM(i, trognon_if(trognon_equal(rank, 0), i, 0)), row);
}
