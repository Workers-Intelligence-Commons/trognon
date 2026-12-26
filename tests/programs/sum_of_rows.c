// The sum of each row of a table.
#include "maths.h"

trognon_let program(void)
{
    trognon_let n = trognon_at_most(6);
    trognon_let x = trognon_given(TROGNON_REAL_32, n, 5);
    trognon_let row = trognon_in(n), i = trognon_in(5);
    return trognon_for_all(SUM(i, trognon_at(x, row, i)), row);
}
