//! Root mean square normalization: a row is divided by the root of the mean of
//! its squares, then each number is multiplied by its own scale. A small number,
//! `floor`, is added to the mean, so that a row of zeros divides by something.

use crate::{dot::*, numbers::*};
use vstd::prelude::*;

verus! {

pub open spec fn mean_square(x: Seq<real>, floor: real) -> real {
    dot(x, x, x.len() as int) / (x.len() as real) + floor
}

/// Only one number is the positive root of another, so this fixes the result.
pub open spec fn is_rms_norm(x: Seq<real>, scale: Seq<real>, floor: real, r: Seq<real>) -> bool {
    exists|root: real| #[trigger] is_root(root, mean_square(x, floor)) && r =~= Seq::new(x.len(), |i: int| x[i] * scale[i] / root)
}

proof fn squares_are_not_negative(x: Seq<real>, n: int)
    requires 0 <= n <= x.len(),
    ensures dot(x, x, n) >= 0real,
    decreases n,
{
    if n > 0 {
        squares_are_not_negative(x, n - 1);
        let last = x[n - 1];
        assert(last * last >= 0real) by (nonlinear_arith);
    }
}

pub fn rms_norm_reference<N: Num>(x: &Vec<N>, scale: &Vec<N>, floor: N) -> (r: Vec<N>)
    requires
        x.len() > 0,
        x.len() == scale.len(),
        floor.val() > 0real,
    ensures is_rms_norm(vals(x@), vals(scale@), floor.val(), vals(r@)),
{
    let mut width = N::zero();
    let mut i: usize = 0;
    while i < x.len()
        invariant
            i <= x.len(),
            width.val() == i as real,
        decreases x.len() - i,
    {
        width = width.add(N::one());
        i = i + 1;
    }
    let squares = dot_reference(x, x);
    proof {
        squares_are_not_negative(vals(x@), x.len() as int);
        let (s, w) = (squares.val(), width.val());
        assert(s / w >= 0real) by (nonlinear_arith) requires s >= 0real, w > 0real;
    }
    let root = squares.div(width).add(floor).sqrt();
    let mut r: Vec<N> = Vec::new();
    i = 0;
    while i < x.len()
        invariant
            i <= x.len(),
            x.len() == scale.len(),
            root.val() > 0real,
            r.len() == i,
            forall|j: int| 0 <= j < i ==> (#[trigger] r[j]).val() == x[j].val() * scale[j].val() / root.val(),
        decreases x.len() - i,
    {
        r.push(x[i].mul(scale[i]).div(root));
        i = i + 1;
    }
    assert(is_root(root.val(), mean_square(vals(x@), floor.val())));
    r
}

} // verus!
