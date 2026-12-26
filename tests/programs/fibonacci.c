// Each number is the sum of the two before it. Two recursions go together.
#include "maths.h"

trognon_let program(void)
{
    trognon_let n = trognon_given(TROGNON_NATURAL, 1);
    trognon_let i = trognon_in(trognon_add(20, trognon_at(n, 0)));
    trognon_let a = trognon_before(i, 0);
    trognon_let b = trognon_before(i, 1);
    trognon_next(a, b);
    trognon_next(b, trognon_add(a, b));
    return trognon_last(a);
}
