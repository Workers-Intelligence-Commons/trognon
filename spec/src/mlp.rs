//! A layer with a bias and a ReLU activation, then a second layer with one output.

use crate::{dot::*, numbers::*};
use vstd::prelude::*;

verus! {

pub open spec fn relu(x: real) -> real {
    if x > 0real { x } else { 0real }
}

pub open spec fn hidden(w: Seq<Seq<real>>, b: Seq<real>, x: Seq<real>) -> Seq<real> {
    Seq::new(w.len(), |j: int| relu(dot(w[j], x, x.len() as int) + b[j]))
}

pub open spec fn mlp(w1: Seq<Seq<real>>, b: Seq<real>, w2: Seq<real>, x: Seq<real>) -> real {
    dot(w2, hidden(w1, b, x), w2.len() as int)
}

pub fn mlp_reference<N: Num>(w1: &Vec<Vec<N>>, b: &Vec<N>, w2: &Vec<N>, x: &Vec<N>) -> (r: N)
    requires
        w1.len() == b.len(),
        w1.len() == w2.len(),
        forall|j: int| 0 <= j < w1.len() ==> (#[trigger] w1[j]).len() == x.len(),
    ensures r.val() == mlp(rows(w1@), vals(b@), vals(w2@), vals(x@)),
{
    let ghost expected = hidden(rows(w1@), vals(b@), vals(x@));
    let mut h: Vec<N> = Vec::new();
    let mut j: usize = 0;
    while j < w1.len()
        invariant
            w1.len() == b.len(),
            j <= w1.len(),
            h.len() == j,
            forall|j: int| 0 <= j < w1.len() ==> (#[trigger] w1[j]).len() == x.len(),
            expected == hidden(rows(w1@), vals(b@), vals(x@)),
            forall|p: int| 0 <= p < j ==> (#[trigger] h[p]).val() == expected[p],
        decreases w1.len() - j,
    {
        let z = dot_reference(&w1[j], x).add(b[j]);
        h.push(if z.gt(N::zero()) { z } else { N::zero() });
        j = j + 1;
    }
    assert(vals(h@) =~= expected);
    dot_reference(w2, &h)
}

} // verus!
