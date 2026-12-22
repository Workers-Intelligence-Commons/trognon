//! Softmax attention for one query, with one number as the value of each key.

use crate::{dot::*, numbers::*};
use vstd::prelude::*;

verus! {

/// Sum of exp(x - m) * v over the first n elements.
pub open spec fn wsum(x: Seq<real>, v: Seq<real>, m: real, n: int) -> real
    decreases n,
{
    if n <= 0 { 0real } else { wsum(x, v, m, n - 1) + exp(x[n - 1] - m) * v[n - 1] }
}

/// Sum of exp(x - m) over the first n elements.
pub open spec fn esum(x: Seq<real>, m: real, n: int) -> real
    decreases n,
{
    if n <= 0 { 0real } else { esum(x, m, n - 1) + exp(x[n - 1] - m) }
}

pub open spec fn scores(q: Seq<real>, k: Seq<Seq<real>>) -> Seq<real> {
    Seq::new(k.len(), |i: int| dot(q, k[i], q.len() as int))
}

pub open spec fn attention(q: Seq<real>, k: Seq<Seq<real>>, v: Seq<real>) -> real {
    let n = k.len() as int;
    wsum(scores(q, k), v, 0real, n) / esum(scores(q, k), 0real, n)
}

/// Changing what is subtracted from the scores multiplies both sums by the same number.
pub proof fn rescale(x: Seq<real>, v: Seq<real>, m1: real, m2: real, n: int)
    ensures
        wsum(x, v, m2, n) == wsum(x, v, m1, n) * exp(m1 - m2),
        esum(x, m2, n) == esum(x, m1, n) * exp(m1 - m2),
    decreases n,
{
    if n > 0 {
        rescale(x, v, m1, m2, n - 1);
        exp_add(x[n - 1] - m1, m1 - m2);
        assert((x[n - 1] - m1) + (m1 - m2) == x[n - 1] - m2);
        let (w, e) = (wsum(x, v, m1, n - 1), esum(x, m1, n - 1));
        let (a, c, y) = (exp(x[n - 1] - m1), exp(m1 - m2), v[n - 1]);
        assert((w + a * y) * c == w * c + (a * c) * y) by (nonlinear_arith);
        assert((e + a) * c == e * c + a * c) by (nonlinear_arith);
    }
}

pub proof fn esum_positive(x: Seq<real>, m: real, n: int)
    requires n > 0,
    ensures esum(x, m, n) > 0real,
    decreases n,
{
    reveal_with_fuel(esum, 2);
    exp_pos(x[n - 1] - m);
    if n > 1 { esum_positive(x, m, n - 1); }
}

/// The result is the same whatever is subtracted from the scores.
pub proof fn shift_cancels(x: Seq<real>, v: Seq<real>, m: real, n: int)
    requires n > 0,
    ensures wsum(x, v, m, n) / esum(x, m, n) == wsum(x, v, 0real, n) / esum(x, 0real, n),
{
    rescale(x, v, 0real, m, n);
    esum_positive(x, 0real, n);
    exp_pos(0real - m);
    let (w, e, c) = (wsum(x, v, 0real, n), esum(x, 0real, n), exp(0real - m));
    assert((w * c) / (e * c) == w / e) by (nonlinear_arith) requires e > 0real, c > 0real;
}

/// The largest score is subtracted first, because `exp` of a large number
/// does not fit in a floating-point number.
pub fn attention_reference<N: Num>(q: &Vec<N>, k: &Vec<Vec<N>>, v: &Vec<N>) -> (r: N)
    requires
        k.len() == v.len(),
        k.len() > 0,
        forall|i: int| 0 <= i < k.len() ==> (#[trigger] k[i]).len() == q.len(),
    ensures r.val() == attention(vals(q@), rows(k@), vals(v@)),
{
    let ghost x = scores(vals(q@), rows(k@));
    let mut s: Vec<N> = Vec::new();
    let mut max = dot_reference(q, &k[0]);
    let mut i: usize = 0;
    while i < k.len()
        invariant
            i <= k.len(),
            s.len() == i,
            x == scores(vals(q@), rows(k@)),
            forall|i: int| 0 <= i < k.len() ==> (#[trigger] k[i]).len() == q.len(),
            forall|p: int| 0 <= p < i ==> (#[trigger] s[p]).val() == x[p],
        decreases k.len() - i,
    {
        let score = dot_reference(q, &k[i]);
        if score.gt(max) { max = score; }
        s.push(score);
        i = i + 1;
    }
    let mut top = N::zero();
    let mut bottom = N::zero();
    i = 0;
    while i < k.len()
        invariant
            i <= k.len(),
            k.len() == v.len(),
            s.len() == k.len(),
            forall|p: int| 0 <= p < s.len() ==> (#[trigger] s[p]).val() == x[p],
            top.val() == wsum(x, vals(v@), max.val(), i as int),
            bottom.val() == esum(x, max.val(), i as int),
        decreases k.len() - i,
    {
        let e = s[i].sub(max).exp();
        top = top.add(e.mul(v[i]));
        bottom = bottom.add(e);
        i = i + 1;
    }
    proof {
        esum_positive(x, max.val(), k.len() as int);
        shift_cancels(x, vals(v@), max.val(), k.len() as int);
    }
    top.div(bottom)
}

} // verus!
