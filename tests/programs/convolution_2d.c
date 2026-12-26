// A convolution over an image, from two channels to three.
#include "maths.h"

trognon_let program(void)
{
    trognon_let x = trognon_given(TROGNON_REAL_32, 2, 6, 6);
    trognon_let w = trognon_given(TROGNON_REAL_32, 3, 2, 3, 3);
    trognon_let to = trognon_in(3), c = trognon_in(2), i = trognon_in(4), j = trognon_in(4), a = trognon_in(3), b = trognon_in(3);
    return trognon_for_all(SUM(c, SUM(a, SUM(b, trognon_multiply(trognon_at(w, to, c, a, b), trognon_at(x, c, trognon_add(i, a), trognon_add(j, b)))))), to, i, j);
}
