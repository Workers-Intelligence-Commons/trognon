// Some rows of a table are written again. The last one written wins.
#include "maths.h"

trognon_let program(void)
{
    trognon_let x = trognon_given(TROGNON_REAL_32, 4, 3);
    trognon_let new = trognon_given(TROGNON_REAL_32, 5, 3);
    trognon_let rows = trognon_given(TROGNON_NATURAL, 5);
    return trognon_replace(x, new, rows);
}
