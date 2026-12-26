// The logarithm of a softmax, without the overflow of large numbers.
#include "maths.h"

trognon_let program(void)
{
    trognon_let x = trognon_given(TROGNON_REAL_32, 3, 6);
    trognon_let row = trognon_in(3), i = trognon_in(6);
    trognon_let number = trognon_multiply(100, trognon_at(x, row, i));
    trognon_let largest = LARGEST(i, number);
    trognon_let total = SUM(i, trognon_exp(trognon_subtract(number, largest)));
    return trognon_for_all(trognon_subtract(trognon_subtract(number, largest), trognon_log(total)), row, i);
}
