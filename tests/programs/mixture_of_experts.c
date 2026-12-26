// Each row goes only through the two experts that it scores the highest.
#include "maths.h"

trognon_let program(void)
{
    trognon_let n = trognon_at_most(3);
    trognon_let x = trognon_given(TROGNON_REAL_32, n, 3);
    trognon_let router = trognon_given(TROGNON_REAL_32, 4, 3);
    trognon_let experts = trognon_given(TROGNON_REAL_32, 4, 3, 3);
    trognon_let row = trognon_in(n), e = trognon_in(4), i = trognon_in(3), o = trognon_in(3);
    trognon_let scores = trognon_for_all(SUM(i, trognon_multiply(trognon_at(router, e, i), trognon_at(x, row, i))), row, e);
    trognon_let score = trognon_at(scores, row, e);
    trognon_let kept = trognon_less(RANK(e, score), 2);
    trognon_let share = SOFTMAX(e, trognon_if(kept, score, MINUS_INFINITY));
    trognon_let given = SUM(i, trognon_multiply(trognon_at(experts, e, o, i), trognon_at(x, row, i)));
    return trognon_for_all(SUM(e, trognon_if(kept, trognon_multiply(share, given), 0)), row, o);
}
