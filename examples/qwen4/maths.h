// Calculations that this model repeats, written only with what trognon.h offers.
#pragma once
#include "trognon.h"

#define QUOTIENT(a, b) TROGNON_2(quotient, a, b)
#define REMAINDER(a, b) TROGNON_2(remainder_of, a, b)
#define SUM(i, x) TROGNON_2(sum, i, x)
#define SOFTMAX(i, x) TROGNON_2(softmax, i, x)
#define RANK(i, x) TROGNON_2(rank_of, i, x)
#define LARGER(a, b) TROGNON_2(larger, a, b)
#define ROOT(a) TROGNON_1(square_root, a)

// How many times b goes in a, as a whole number, and what is left.
static inline trognon_let quotient(trognon_let a, trognon_let b) { return trognon_floor(trognon_divide(a, b)); }
static inline trognon_let remainder_of(trognon_let a, trognon_let b) { return trognon_subtract(a, trognon_multiply(b, quotient(a, b))); }
static inline trognon_let larger(trognon_let a, trognon_let b) { return trognon_if(trognon_less(a, b), b, a); }
static inline trognon_let square_root(trognon_let a) { return trognon_exp(trognon_multiply(0.5, trognon_log(a))); }
// The sum of x over the index i.
static inline trognon_let sum(trognon_let i, trognon_let x)
{
    trognon_let all = trognon_before(i, 0);
    trognon_next(all, trognon_add(all, x));
    return trognon_last(all);
}
static inline trognon_let softmax(trognon_let i, trognon_let x)
{
    trognon_let all = trognon_exp(x);
    return trognon_divide(all, sum(i, all));
}
// How many x are larger over i. Between two equal ones, the first counts as larger.
static inline trognon_let rank_of(trognon_let i, trognon_let x)
{
    trognon_let j = trognon_in(trognon_size_of(i)), other = trognon_at(trognon_for_all(x, i), j);
    // A number is not compared with itself, because nothing shows that a real number is equal to another calculated one.
    trognon_let is_larger = trognon_if(trognon_equal(x, other), trognon_less(j, i), trognon_less(x, other));
    return sum(j, trognon_if(trognon_equal(i, j), 0, is_larger));
}
