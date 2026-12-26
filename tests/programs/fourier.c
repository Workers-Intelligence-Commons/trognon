// The Fourier transform of a list of real numbers, with its real and its imaginary part.
#include "maths.h"

trognon_let program(void)
{
    trognon_let x = trognon_given(TROGNON_REAL_32, 12);
    trognon_let f = trognon_in(12), i = trognon_in(12), part = trognon_in(2);
    trognon_let angle = trognon_multiply(trognon_divide(trognon_multiply(f, i), 12), -6.283185307179586);
    return trognon_for_all(SUM(i, trognon_multiply(trognon_at(x, i), trognon_if(trognon_equal(part, 0), trognon_cos(angle), trognon_sin(angle)))), f, part);
}
