// The greatest common divisor by the method of Euclid. The condition keeps it from dividing by zero.
#include "maths.h"

trognon_let program(void)
{
    trognon_let x = trognon_given(TROGNON_NATURAL, 6);
    trognon_let y = trognon_given(TROGNON_NATURAL, 6);
    trognon_let i = trognon_in(6), step = trognon_in(8);
    trognon_let a = trognon_before(step, trognon_add(trognon_multiply(6, trognon_at(x, i)), 12));
    trognon_let b = trognon_before(step, trognon_add(trognon_multiply(4, trognon_at(y, i)), 2));
    trognon_next(a, trognon_if(trognon_equal(b, 0), a, b));
    trognon_next(b, trognon_if(trognon_equal(b, 0), 0, REMAINDER(a, b)));
    return trognon_for_all(trognon_last(a), i);
}
