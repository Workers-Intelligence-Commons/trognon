// The square root of each number, by the method of Newton.
#include "maths.h"

trognon_let program(void)
{
    trognon_let x = trognon_given(TROGNON_REAL_32, 8);
    trognon_let i = trognon_in(8), step = trognon_in(6);
    trognon_let a = trognon_add(1.5, trognon_at(x, i));
    trognon_let guess = trognon_before(step, 1);
    trognon_next(guess, trognon_multiply(0.5, trognon_add(guess, trognon_divide(a, guess))));
    return trognon_for_all(trognon_last(guess), i);
}
