// How many times each word comes.
#include "maths.h"

trognon_let program(void)
{
    trognon_let n = trognon_at_most(12);
    trognon_let words = trognon_given(TROGNON_NATURAL, n);
    trognon_let word = trognon_in(4), i = trognon_in(n);
    return trognon_for_all(SUM(i, trognon_equal(trognon_at(words, i), word)), word);
}
