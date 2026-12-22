//! Linear attention: a state replaces the earlier tokens. Each token first
//! fades the state, then corrects it with some keys and values, then reads it
//! with its query. One value per key is enough to describe it, because the
//! values of a key never meet: each one has its own row of the state.

use crate::dot::*;
use crate::numbers::*;
use vstd::prelude::*;

verus! {

pub struct Token<N> {
    pub query: Vec<N>,
    /// How much of the state stays, from 0 to 1.
    pub keep: N,
    pub corrections: Vec<Correction<N>>,
}

/// Moves what the state answers to `key` towards `value`, by the share `strength`.
pub struct Correction<N> {
    pub key: Vec<N>,
    pub value: N,
    pub strength: N,
}

pub open spec fn faded(state: Seq<real>, keep: real) -> Seq<real> {
    Seq::new(state.len(), |i: int| state[i] * keep)
}

pub open spec fn corrected(state: Seq<real>, key: Seq<real>, value: real, strength: real) -> Seq<real> {
    Seq::new(state.len(), |i: int| state[i] + strength * (value - dot(state, key, state.len() as int)) * key[i])
}

/// The state after the first n corrections of a token.
pub open spec fn after_corrections<N: Num>(state: Seq<real>, c: Seq<Correction<N>>, n: int) -> Seq<real>
    decreases n,
{
    if n <= 0 {
        state
    } else {
        corrected(after_corrections(state, c, n - 1), vals(c[n - 1].key@), c[n - 1].value.val(), c[n - 1].strength.val())
    }
}

/// The state after the first n tokens.
pub open spec fn after_tokens<N: Num>(state: Seq<real>, t: Seq<Token<N>>, n: int) -> Seq<real>
    decreases n,
{
    if n <= 0 {
        state
    } else {
        after_corrections(
            faded(after_tokens(state, t, n - 1), t[n - 1].keep.val()),
            t[n - 1].corrections@,
            t[n - 1].corrections@.len() as int,
        )
    }
}

pub open spec fn result<N: Num>(state: Seq<real>, t: Seq<Token<N>>, i: int) -> real {
    dot(after_tokens(state, t, i + 1), vals(t[i].query@), state.len() as int)
}

pub open spec fn same_width<N: Num>(t: Seq<Token<N>>, width: nat) -> bool {
    forall|i: int| 0 <= i < t.len() ==> {
        &&& #[trigger] t[i].query.len() == width
        &&& forall|j: int| 0 <= j < t[i].corrections.len() ==> (#[trigger] t[i].corrections[j]).key.len() == width
    }
}

fn fade<N: Num>(state: &Vec<N>, keep: N) -> (r: Vec<N>)
    ensures vals(r@) =~= faded(vals(state@), keep.val()),
{
    let mut r: Vec<N> = Vec::new();
    let mut i: usize = 0;
    while i < state.len()
        invariant
            i <= state.len(),
            r.len() == i,
            forall|j: int| 0 <= j < i ==> (#[trigger] r[j]).val() == state[j].val() * keep.val(),
        decreases state.len() - i,
    {
        r.push(state[i].mul(keep));
        i = i + 1;
    }
    r
}

fn correct<N: Num>(state: &Vec<N>, c: &Correction<N>) -> (r: Vec<N>)
    requires state.len() == c.key.len(),
    ensures vals(r@) =~= corrected(vals(state@), vals(c.key@), c.value.val(), c.strength.val()),
{
    let missing = c.strength.mul(c.value.sub(dot_reference(state, &c.key)));
    let mut r: Vec<N> = Vec::new();
    let mut i: usize = 0;
    while i < state.len()
        invariant
            i <= state.len(),
            state.len() == c.key.len(),
            r.len() == i,
            forall|j: int| 0 <= j < i ==> (#[trigger] r[j]).val() == state[j].val() + missing.val() * c.key[j].val(),
        decreases state.len() - i,
    {
        r.push(state[i].add(missing.mul(c.key[i])));
        i = i + 1;
    }
    r
}

/// Gives one result per token, and the state after the last one.
pub fn linear_attention_reference<N: Num>(state: Vec<N>, t: &Vec<Token<N>>) -> (r: (Vec<N>, Vec<N>))
    requires same_width(t@, state.len() as nat),
    ensures
        r.0.len() == t.len(),
        forall|i: int| 0 <= i < t.len() ==> (#[trigger] r.0[i]).val() == result(vals(state@), t@, i),
        vals(r.1@) == after_tokens(vals(state@), t@, t.len() as int),
{
    let ghost start = vals(state@);
    let mut state = state;
    let mut results: Vec<N> = Vec::new();
    let mut i: usize = 0;
    while i < t.len()
        invariant
            i <= t.len(),
            same_width(t@, start.len()),
            state.len() == start.len(),
            vals(state@) == after_tokens(start, t@, i as int),
            results.len() == i,
            forall|j: int| 0 <= j < i ==> (#[trigger] results[j]).val() == result(start, t@, j),
        decreases t.len() - i,
    {
        let token = &t[i];
        assert(t@[i as int].query.len() == start.len());
        state = fade(&state, token.keep);
        let ghost before = vals(state@);
        let mut j: usize = 0;
        assert(before == faded(after_tokens(start, t@, i as int), token.keep.val()));
        while j < token.corrections.len()
            invariant
                j <= token.corrections.len(),
                forall|n: int| 0 <= n < token.corrections.len() ==> (#[trigger] token.corrections[n]).key.len() == start.len(),
                state.len() == start.len(),
                vals(state@) == after_corrections(before, token.corrections@, j as int),
            decreases token.corrections.len() - j,
        {
            let ghost old = vals(state@);
            state = correct(&state, &token.corrections[j]);
            assert(vals(state@).len() == old.len());
            j = j + 1;
        }
        results.push(dot_reference(&state, &token.query));
        i = i + 1;
        assert(vals(state@) == after_tokens(start, t@, i as int));
    }
    (results, state)
}

} // verus!
