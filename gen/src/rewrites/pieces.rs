//! Making a value piece by piece in a place of the group, instead of whole in memory.

use vstd::arithmetic::div_mod::*;
use vstd::prelude::*;

verus! {

/// What a place holds, by row and column from its corner.
pub type Held = spec_fn(int, int) -> real;

/// Writes the piece number `n` of a region: pieces of `rows` by `columns`, `across` of them
/// side by side, then the next line of pieces.
pub open spec fn with_piece(held: Held, value: Held, rows: int, columns: int, across: int, n: int) -> Held {
    |r: int, c: int| if r / rows == n / across && c / columns == n % across { value(r, c) } else { held(r, c) }
}

pub open spec fn with_pieces(held: Held, value: Held, rows: int, columns: int, across: int, n: int) -> Held
    decreases n,
{
    if n <= 0 { held } else { with_piece(with_pieces(held, value, rows, columns, across, n - 1), value, rows, columns, across, n - 1) }
}

/// Once written, a number stays right, because each later piece writes the right numbers too.
proof fn written_stays(held: Held, value: Held, rows: int, columns: int, across: int, m: int, n: int, r: int, c: int)
    requires
        0 <= m < n,
        r / rows == m / across,
        c / columns == m % across,
    ensures with_pieces(held, value, rows, columns, across, n)(r, c) == value(r, c),
    decreases n,
{
    if m < n - 1 { written_stays(held, value, rows, columns, across, m, n - 1, r, c); }
}

/// When whole pieces fill the region, the place then holds the value everywhere in it,
/// so reading the place gives what reading the memory would.
pub proof fn pieces_fill_the_region(held: Held, value: Held, rows: int, columns: int, down: int, across: int, r: int, c: int)
    requires
        rows > 0,
        columns > 0,
        0 <= r < down * rows,
        0 <= c < across * columns,
    ensures with_pieces(held, value, rows, columns, across, down * across)(r, c) == value(r, c),
{
    let (i, j) = (r / rows, c / columns);
    assert(0 <= i < down) by (nonlinear_arith) requires i == r / rows, rows > 0, 0 <= r < down * rows;
    assert(0 <= j < across) by (nonlinear_arith) requires j == c / columns, columns > 0, 0 <= c < across * columns;
    let m = i * across + j;
    lemma_fundamental_div_mod_converse(m, across, i, j);
    assert(0 <= m < down * across) by (nonlinear_arith) requires m == i * across + j, 0 <= i < down, 0 <= j < across;
    written_stays(held, value, rows, columns, across, m, down * across, r, c);
}

/// Two numbers of a region never share a place in the row after row layout.
pub proof fn places_are_apart(width: int, r1: int, c1: int, r2: int, c2: int)
    requires
        0 <= c1 < width,
        0 <= c2 < width,
        r1 * width + c1 == r2 * width + c2,
    ensures r1 == r2 && c1 == c2,
{
    assert(r1 == r2) by (nonlinear_arith)
        requires 0 <= c1 < width, 0 <= c2 < width, r1 * width + c1 == r2 * width + c2;
}

/// The round that a loop cut in blocks does for the index `i`: which block, then which round in it.
pub open spec fn round(i: int, block: int) -> (int, int) { (i / block, i % block) }

/// Cutting a loop in blocks keeps every index, and keeps their order. A kernel that must see
/// its tokens one after the other still does.
pub proof fn blocks_keep_the_order(i: int, j: int, block: int)
    requires block > 0, 0 <= i < j,
    ensures
        round(i, block).0 * block + round(i, block).1 == i,
        0 <= round(i, block).1 < block,
        round(i, block).0 < round(j, block).0 || (round(i, block).0 == round(j, block).0 && round(i, block).1 < round(j, block).1),
{
    assert((i / block) * block + i % block == i && 0 <= i % block < block) by (nonlinear_arith) requires block > 0;
    assert((j / block) * block + j % block == j && 0 <= j % block < block) by (nonlinear_arith) requires block > 0;
    let (a, b, x, y) = (i / block, j / block, i % block, j % block);
    assert(a < b || (a == b && x < y)) by (nonlinear_arith)
        requires a * block + x < b * block + y, 0 <= x < block, 0 <= y < block;
}

} // verus!
