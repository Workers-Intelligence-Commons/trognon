// Calculations that several of these programs repeat, written only with what trognon.h offers.
#pragma once
#include "trognon.h"

// Each file has one program. It gives its result. The test finds alone what a run has to give, and gives real numbers
// from -1 to 1, natural numbers from 0 to 3, and any size up to its maximum.
trognon_let program(void);

#define MINUS_INFINITY trognon_divide(-1, 0)
#define SUM(i, x) TROGNON_2(sum, i, x)
#define LARGEST(i, x) TROGNON_2(largest_of, i, x)
#define SOFTMAX(i, x) TROGNON_2(softmax, i, x)
#define RANK(i, x) TROGNON_2(rank_of, i, x)
#define REMAINDER(a, b) TROGNON_2(remainder_of, a, b)
#define ROOT(a) TROGNON_1(square_root, a)
#define SIGMOID(a) TROGNON_1(sigmoid_of, a)
#define KEPT(run, rows, places) (TROGNON_HERE, kept_rows(run, rows, places))

static inline trognon_let sum(trognon_let i, trognon_let x)
{
    trognon_let all = trognon_before(i, 0);
    trognon_next(all, trognon_add(all, x));
    return trognon_last(all);
}
static inline trognon_let largest_of(trognon_let i, trognon_let x)
{
    trognon_let most = trognon_before(i, MINUS_INFINITY);
    trognon_next(most, trognon_if(trognon_less(most, x), x, most));
    return trognon_last(most);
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
static inline trognon_let remainder_of(trognon_let a, trognon_let b)
{
    return trognon_subtract(a, trognon_multiply(b, trognon_floor(trognon_divide(a, b))));
}
static inline trognon_let square_root(trognon_let a) { return trognon_exp(trognon_multiply(0.5, trognon_log(a))); }
static inline trognon_let sigmoid_of(trognon_let a) { return trognon_divide(1, trognon_add(1, trognon_exp(trognon_subtract(0, a)))); }
// The rows of all the runs so far, with those of this run at these places.
static inline trognon_let kept_rows(trognon_let run, trognon_let rows, trognon_let places)
{
    trognon_let old = trognon_before(run, 0), all = trognon_replace(old, rows, places);
    trognon_next(old, all);
    return all;
}
