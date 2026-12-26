// How far the scores are from the right words.
#include "maths.h"

trognon_let program(void)
{
    trognon_let n = trognon_at_most(5);
    trognon_let scores = trognon_given(TROGNON_REAL_32, n, 4);
    trognon_let words = trognon_given(TROGNON_NATURAL, n);
    trognon_let t = trognon_in(n), i = trognon_in(4);
    trognon_let total = SUM(i, trognon_exp(trognon_at(scores, t, i)));
    trognon_let wrong = trognon_subtract(trognon_log(total), trognon_at(scores, t, trognon_at(words, t)));
    return trognon_divide(SUM(t, wrong), n);
}
