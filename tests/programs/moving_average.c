// Each number moves an average by one tenth.
#include "maths.h"

trognon_let program(void)
{
    trognon_let n = trognon_at_most(30);
    trognon_let x = trognon_given(TROGNON_REAL_32, n);
    trognon_let i = trognon_in(n);
    trognon_let old = trognon_before(i, 0);
    trognon_next(old, trognon_add(trognon_multiply(0.9, old), trognon_multiply(0.1, trognon_at(x, i))));
    return trognon_last(old);
}
