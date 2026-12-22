//! Choosing the largest numbers of a row, and adding all the numbers of a row.

use crate::numbers::*;
use vstd::prelude::*;

verus! {

/// Whether the number at place `a` comes before the one at place `b`. Between two equal numbers,
/// the first place wins.
pub open spec fn beats(x: Seq<real>, a: int, b: int) -> bool {
    x[a] > x[b] || (x[a] == x[b] && a < b)
}

/// How many of the first n places beat this one.
pub open spec fn beaten_by(x: Seq<real>, place: int, n: int) -> int
    decreases n,
{
    if n <= 0 { 0 } else { beaten_by(x, place, n - 1) + if beats(x, n - 1, place) { 1int } else { 0 } }
}

/// The largest `count` numbers are those that fewer than `count` others beat.
pub open spec fn is_chosen(x: Seq<real>, count: int, place: int) -> bool {
    beaten_by(x, place, x.len() as int) < count
}

/// Says of each place whether it is chosen.
pub fn choice_reference<N: Num>(x: &Vec<N>, count: usize) -> (r: Vec<bool>)
    ensures
        r.len() == x.len(),
        forall|p: int| 0 <= p < x.len() ==> #[trigger] r[p] == is_chosen(vals(x@), count as int, p),
{
    let mut chosen: Vec<bool> = Vec::new();
    let mut place: usize = 0;
    while place < x.len()
        invariant
            place <= x.len(),
            chosen.len() == place,
            forall|p: int| 0 <= p < place ==> #[trigger] chosen[p] == is_chosen(vals(x@), count as int, p),
        decreases x.len() - place,
    {
        let mut better: usize = 0;
        let mut other: usize = 0;
        while other < x.len()
            invariant
                place < x.len(),
                other <= x.len(),
                better <= other,
                better == beaten_by(vals(x@), place as int, other as int),
            decreases x.len() - other,
        {
            let larger = x[other].gt(x[place]);
            let smaller = x[place].gt(x[other]);
            if larger || (!smaller && other < place) { better = better + 1; }
            other = other + 1;
        }
        chosen.push(better < count);
        place = place + 1;
    }
    chosen
}

/// Sum of the first n numbers.
pub open spec fn sum(x: Seq<real>, n: int) -> real
    decreases n,
{
    if n <= 0 { 0real } else { sum(x, n - 1) + x[n - 1] }
}

pub fn sum_reference<N: Num>(x: &Vec<N>) -> (r: N)
    ensures r.val() == sum(vals(x@), x.len() as int),
{
    let mut all = N::zero();
    let mut i: usize = 0;
    while i < x.len()
        invariant
            i <= x.len(),
            all.val() == sum(vals(x@), i as int),
        decreases x.len() - i,
    {
        all = all.add(x[i]);
        i = i + 1;
    }
    all
}

} // verus!
