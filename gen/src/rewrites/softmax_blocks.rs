//! Computing softmax attention block by block, without knowing the largest
//! score in advance.

use trognon_spec::{attention::*, numbers::*};
use vstd::prelude::*;

verus! {

/// The parts of the two sums of a softmax that cover the elements [lo, hi).
pub open spec fn top_block(x: Seq<real>, v: Seq<real>, m: real, lo: int, hi: int) -> real
    decreases hi - lo,
{
    if hi <= lo { 0real } else { top_block(x, v, m, lo, hi - 1) + exp(x[hi - 1] - m) * v[hi - 1] }
}

pub open spec fn bottom_block(x: Seq<real>, m: real, lo: int, hi: int) -> real
    decreases hi - lo,
{
    if hi <= lo { 0real } else { bottom_block(x, m, lo, hi - 1) + exp(x[hi - 1] - m) }
}

proof fn block_keeps_sums(x: Seq<real>, v: Seq<real>, m: real, lo: int, hi: int)
    requires 0 <= lo <= hi,
    ensures
        wsum(x, v, m, lo) + top_block(x, v, m, lo, hi) == wsum(x, v, m, hi),
        esum(x, m, lo) + bottom_block(x, m, lo, hi) == esum(x, m, hi),
    decreases hi - lo,
{
    if lo < hi { block_keeps_sums(x, v, m, lo, hi - 1); }
}

/// The two partial sums kept from one block to the next, and what was subtracted from the scores.
pub struct Partial {
    pub top: real,
    pub bottom: real,
    pub shift: real,
}

/// The partial sums of one block alone.
pub open spec fn block(x: Seq<real>, v: Seq<real>, shift: real, lo: int, hi: int) -> Partial {
    Partial { top: top_block(x, v, shift, lo, hi), bottom: bottom_block(x, shift, lo, hi), shift }
}

/// Adds a block to the partial sums, after moving them to its shift.
pub open spec fn add_block(p: Partial, b: Partial) -> Partial {
    let c = exp(p.shift - b.shift);
    Partial { top: p.top * c + b.top, bottom: p.bottom * c + b.bottom, shift: b.shift }
}

/// The partial sums after the first n blocks. Block b ends at ends[b] and uses shifts[b].
/// The first block is taken alone: rescaling an empty sum would multiply zero
/// by an exponential that may be infinite in floating point.
pub open spec fn after_blocks(x: Seq<real>, v: Seq<real>, ends: Seq<int>, shifts: Seq<real>, n: int) -> Partial
    decreases n,
{
    if n <= 1 {
        block(x, v, shifts[0], 0, ends[0])
    } else {
        add_block(
            after_blocks(x, v, ends, shifts, n - 1),
            block(x, v, shifts[n - 1], ends[n - 2], ends[n - 1]),
        )
    }
}

pub open spec fn cuts(ends: Seq<int>, n: int) -> bool {
    &&& ends.len() > 0
    &&& ends.last() == n
    &&& ends[0] >= 0
    &&& forall|a: int, b: int| 0 <= a <= b < ends.len() ==> ends[a] <= ends[b]
}

proof fn partial_sums_are_right(x: Seq<real>, v: Seq<real>, ends: Seq<int>, shifts: Seq<real>, total: int, n: int)
    requires cuts(ends, total), 1 <= n <= ends.len(),
    ensures ({
        let p = after_blocks(x, v, ends, shifts, n);
        p.top == wsum(x, v, p.shift, ends[n - 1]) && p.bottom == esum(x, p.shift, ends[n - 1])
    }),
    decreases n,
{
    if n == 1 {
        block_keeps_sums(x, v, shifts[0], 0, ends[0]);
    } else {
        partial_sums_are_right(x, v, ends, shifts, total, n - 1);
        let before = after_blocks(x, v, ends, shifts, n - 1);
        rescale(x, v, before.shift, shifts[n - 1], ends[n - 2]);
        block_keeps_sums(x, v, shifts[n - 1], ends[n - 2], ends[n - 1]);
    }
}

/// Whatever the blocks and the shifts, the result is the one of the specification.
pub proof fn blocks_keep_attention(q: Seq<real>, k: Seq<Seq<real>>, v: Seq<real>, ends: Seq<int>, shifts: Seq<real>)
    requires k.len() > 0, cuts(ends, k.len() as int),
    ensures ({
        let p = after_blocks(scores(q, k), v, ends, shifts, ends.len() as int);
        p.top / p.bottom == attention(q, k, v)
    }),
{
    let x = scores(q, k);
    partial_sums_are_right(x, v, ends, shifts, k.len() as int, ends.len() as int);
    let p = after_blocks(x, v, ends, shifts, ends.len() as int);
    shift_cancels(x, v, p.shift, k.len() as int);
}

} // verus!
