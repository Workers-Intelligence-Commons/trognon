// A softmax over each row.
#include "maths.h"

trognon_let program(void)
{
    trognon_let n = trognon_at_most(4);
    trognon_let x = trognon_given(TROGNON_REAL_32, n, 6);
    trognon_let row = trognon_in(n), i = trognon_in(6);
    return trognon_for_all(SOFTMAX(i, trognon_at(x, row, i)), row, i);
}
