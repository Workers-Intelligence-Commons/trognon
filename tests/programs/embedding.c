// The row of a table for each word.
#include "maths.h"

trognon_let program(void)
{
    trognon_let n = trognon_at_most(6);
    trognon_let words = trognon_given(TROGNON_NATURAL, n);
    trognon_let table = trognon_given(TROGNON_REAL_16, 4, 5);
    trognon_let t = trognon_in(n), i = trognon_in(5);
    return trognon_for_all(trognon_at(table, trognon_at(words, t), i), t, i);
}
