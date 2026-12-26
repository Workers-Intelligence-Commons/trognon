// Each pair of numbers turns by an angle that depends on the position.
#include "maths.h"

trognon_let program(void)
{
    trognon_let n = trognon_at_most(5);
    trognon_let x = trognon_given(TROGNON_REAL_32, n, 8);
    trognon_let t = trognon_in(n), i = trognon_in(4), side = trognon_in(2);
    trognon_let speed = trognon_exp(trognon_multiply(i, -9.210340371976184 / 4));
    trognon_let angle = trognon_multiply(t, speed);
    trognon_let a = trognon_at(x, t, trognon_multiply(2, i));
    trognon_let b = trognon_at(x, t, trognon_add(trognon_multiply(2, i), 1));
    trognon_let first = trognon_subtract(trognon_multiply(a, trognon_cos(angle)), trognon_multiply(b, trognon_sin(angle)));
    trognon_let second = trognon_add(trognon_multiply(a, trognon_sin(angle)), trognon_multiply(b, trognon_cos(angle)));
    return trognon_for_all(trognon_if(trognon_equal(side, 0), first, second), t, i, side);
}
