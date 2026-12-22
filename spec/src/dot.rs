//! The dot product.

use crate::numbers::*;
use vstd::prelude::*;

verus! {

/// Sum of a * b over the first n elements.
pub open spec fn dot(a: Seq<real>, b: Seq<real>, n: int) -> real
    decreases n,
{
    if n <= 0 { 0real } else { dot(a, b, n - 1) + a[n - 1] * b[n - 1] }
}

pub fn dot_reference<N: Num>(a: &Vec<N>, b: &Vec<N>) -> (r: N)
    requires a.len() == b.len(),
    ensures r.val() == dot(vals(a@), vals(b@), a.len() as int),
{
    let mut sum = N::zero();
    let mut i: usize = 0;
    while i < a.len()
        invariant
            a.len() == b.len(),
            i <= a.len(),
            sum.val() == dot(vals(a@), vals(b@), i as int),
        decreases a.len() - i,
    {
        sum = sum.add(a[i].mul(b[i]));
        i = i + 1;
    }
    sum
}

} // verus!
