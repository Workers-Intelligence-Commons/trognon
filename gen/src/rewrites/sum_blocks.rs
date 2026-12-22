//! Cutting a sum into blocks.

use trognon_spec::dot::*;
use vstd::prelude::*;

verus! {

/// The part of the dot product that covers the elements [lo, hi).
pub open spec fn dot_block(a: Seq<real>, b: Seq<real>, lo: int, hi: int) -> real
    decreases hi - lo,
{
    if hi <= lo { 0real } else { dot_block(a, b, lo, hi - 1) + a[hi - 1] * b[hi - 1] }
}

/// Adding a block to the sum of what comes before it gives the sum of the
/// specification, wherever the cut is. Applied to each block in turn, it
/// covers any number of blocks.
pub proof fn block_keeps_dot(a: Seq<real>, b: Seq<real>, lo: int, hi: int)
    requires 0 <= lo <= hi,
    ensures dot(a, b, lo) + dot_block(a, b, lo, hi) == dot(a, b, hi),
    decreases hi - lo,
{
    if lo < hi { block_keeps_dot(a, b, lo, hi - 1); }
}

} // verus!
