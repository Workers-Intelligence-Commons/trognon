// The rows become the columns.
#include "maths.h"

trognon_let program(void)
{
    trognon_let x = trognon_given(TROGNON_REAL_32, 4, 7);
    trognon_let i = trognon_in(7), j = trognon_in(4);
    return trognon_for_all(trognon_at(x, j, i), i, j);
}
