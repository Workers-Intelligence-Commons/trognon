//! Accepts a plan only when every number is written before it is read and no part writes where another one still reads or
//! writes. The proof is here too (ADR 0063).

use vstd::prelude::*;

verus! {

/// The numbers of a table, and the bytes where they sit: from `start` to `end` − 1 of a memory.
#[derive(Debug, Clone, Copy)]
pub struct Table { pub name: usize, pub memory: usize, pub start: u64, pub end: u64 }

#[derive(Debug)]
pub struct Part { pub reads: Vec<Table>, pub writes: Vec<Table> }

#[derive(Debug)]
pub enum Moment {
    /// These parts can run at the same time.
    Together(Vec<Part>),
    /// What follows can be this moment as well as the next one.
    Jump(usize),
}

/// The numbers of this table are there when each moment from `first` to `last` begins.
#[derive(Debug, Clone, Copy)]
pub struct Claim { pub table: Table, pub first: usize, pub last: usize }

/// Whose numbers each byte of each memory holds.
pub type Bytes = spec_fn(usize, u64) -> Option<usize>;

pub open spec fn covers(t: Table, memory: usize, byte: u64) -> bool { t.memory == memory && t.start <= byte < t.end }
pub open spec fn holds(bytes: Bytes, t: Table) -> bool {
    forall|memory: usize, byte: u64| #[trigger] covers(t, memory, byte) ==> bytes(memory, byte) == Some(t.name)
}
pub open spec fn is_written(parts: Seq<Part>, t: Table) -> bool {
    exists|i: int, j: int| 0 <= i < parts.len() && 0 <= j < parts[i].writes@.len() && #[trigger] parts[i].writes@[j] == t
}
/// What parts leave: the numbers of one that writes there, and everywhere else what was there.
pub open spec fn leaves(before: Bytes, parts: Seq<Part>, after: Bytes) -> bool {
    forall|memory: usize, byte: u64| #[trigger] after(memory, byte) == before(memory, byte)
        || exists|t: Table| #[trigger] is_written(parts, t) && covers(t, memory, byte) && after(memory, byte) == Some(t.name)
}
pub open spec fn writes_all(parts: Seq<Part>, after: Bytes) -> bool { forall|t: Table| #[trigger] is_written(parts, t) ==> holds(after, t) }

pub open spec fn is_apart(a: Table, b: Table) -> bool { a.memory != b.memory || a.end <= b.start || b.end <= a.start }
/// No part writes where another one of the same moment reads or writes.
pub open spec fn are_apart(parts: Seq<Part>) -> bool {
    forall|i: int, k: int, j: int| 0 <= i < parts.len() && 0 <= k < parts.len() && i != k && 0 <= j < parts[i].writes@.len() ==> #[trigger] is_free(parts[i].writes@[j], parts[k])
}
pub open spec fn is_free(t: Table, part: Part) -> bool {
    (forall|n: int| 0 <= n < part.reads@.len() ==> is_apart(t, #[trigger] part.reads@[n])) && (forall|n: int| 0 <= n < part.writes@.len() ==> is_apart(t, #[trigger] part.writes@[n]))
}

/// Where an execution is: the moment that begins, and what the memories hold.
pub struct Now { pub moment: int, pub bytes: Bytes }

pub open spec fn follows(plan: Seq<Moment>, a: Now, b: Now) -> bool {
    0 <= a.moment < plan.len() && match plan[a.moment] {
        Moment::Together(parts) => b.moment == a.moment + 1 && leaves(a.bytes, parts@, b.bytes) && writes_all(parts@, b.bytes),
        Moment::Jump(to) => (b.moment == a.moment + 1 || b.moment == to) && b.bytes == a.bytes,
    }
}
/// Any way to go through the plan, when the memories hold what is given.
pub open spec fn is_execution(plan: Seq<Moment>, given: Seq<Table>, all: Seq<Now>) -> bool {
    all.len() > 0 && all[0].moment == 0 && (forall|k: int| 0 <= k < given.len() ==> holds(all[0].bytes, #[trigger] given[k]))
        && forall|n: int| 0 <= n < all.len() - 1 ==> follows(plan, #[trigger] all[n], all[n + 1])
}
pub open spec fn is_right(plan: Seq<Moment>, now: Now) -> bool {
    0 <= now.moment < plan.len() ==> match plan[now.moment] {
        Moment::Together(parts) => are_apart(parts@) && forall|i: int, j: int| 0 <= i < parts@.len() && 0 <= j < parts@[i].reads@.len() ==> holds(now.bytes, #[trigger] parts@[i].reads@[j]),
        Moment::Jump(_) => true,
    }
}
/// What a proof has to show of a plan before it runs.
pub open spec fn is_always_right(plan: Seq<Moment>, given: Seq<Table>) -> bool {
    forall|all: Seq<Now>, n: int| is_execution(plan, given, all) && 0 <= n < all.len() ==> is_right(plan, #[trigger] all[n])
}

pub open spec fn is_there(c: Claim, moment: int) -> bool { c.first <= moment <= c.last }
/// A claim begins with what is given, or just after a part wrote the table.
pub open spec fn begins(plan: Seq<Moment>, given: Seq<Table>, c: Claim) -> bool {
    if c.first == 0 { given.contains(c.table) } else {
        c.first <= plan.len() && match plan[c.first - 1] { Moment::Together(parts) => is_written(parts@, c.table), Moment::Jump(_) => false }
    }
}
pub open spec fn is_kept(plan: Seq<Moment>, claims: Seq<Claim>, k: int) -> bool {
    match plan[k] {
        Moment::Together(parts) => forall|t: Table, c: int| #[trigger] is_written(parts@, t) && 0 <= c < claims.len() && is_there(#[trigger] claims[c], k + 1) ==> t.name == claims[c].table.name || is_apart(t, claims[c].table),
        Moment::Jump(to) => forall|c: int| 0 <= c < claims.len() && is_there(#[trigger] claims[c], to as int) ==> is_there(claims[c], k),
    }
}
pub open spec fn is_read_well(plan: Seq<Moment>, claims: Seq<Claim>, k: int) -> bool {
    match plan[k] {
        Moment::Together(parts) => are_apart(parts@) && forall|i: int, j: int| 0 <= i < parts@.len() && 0 <= j < parts@[i].reads@.len() ==> is_claimed(claims, #[trigger] parts@[i].reads@[j], k),
        Moment::Jump(_) => true,
    }
}
pub open spec fn is_claimed(claims: Seq<Claim>, t: Table, k: int) -> bool { exists|c: int| 0 <= c < claims.len() && (#[trigger] claims[c]).table == t && is_there(claims[c], k) }

pub open spec fn are_true(claims: Seq<Claim>, now: Now) -> bool {
    forall|c: int| 0 <= c < claims.len() && is_there(#[trigger] claims[c], now.moment) ==> holds(now.bytes, claims[c].table)
}

proof fn claims_stay_true(plan: Seq<Moment>, given: Seq<Table>, claims: Seq<Claim>, a: Now, b: Now)
    requires
        follows(plan, a, b), are_true(claims, a), is_kept(plan, claims, a.moment),
        forall|c: int| 0 <= c < claims.len() ==> begins(plan, given, #[trigger] claims[c]),
    ensures are_true(claims, b),
{
    assert forall|c: int| 0 <= c < claims.len() && is_there(#[trigger] claims[c], b.moment) implies holds(b.bytes, claims[c].table) by {
        let claim = claims[c];
        assert(begins(plan, given, claim));
        match plan[a.moment] {
            Moment::Together(parts) => {
                if claim.first == b.moment {
                    assert(is_written(parts@, claim.table));
                } else {
                    assert(is_there(claim, a.moment));
                    assert forall|memory: usize, byte: u64| #[trigger] covers(claim.table, memory, byte) implies (b.bytes)(memory, byte) == Some(claim.table.name) by {
                        assert((a.bytes)(memory, byte) == Some(claim.table.name));
                        if (b.bytes)(memory, byte) != (a.bytes)(memory, byte) {
                            let t = choose|t: Table| #[trigger] is_written(parts@, t) && covers(t, memory, byte) && (b.bytes)(memory, byte) == Some(t.name);
                            assert(t.name == claim.table.name || is_apart(t, claim.table));
                        }
                    }
                }
            },
            Moment::Jump(to) => {
                if b.moment == a.moment + 1 && claim.first == b.moment { assert(false); }
                assert(is_there(claim, a.moment));
            },
        }
    }
}

proof fn claims_are_always_true(plan: Seq<Moment>, given: Seq<Table>, claims: Seq<Claim>, all: Seq<Now>, n: int)
    requires
        is_execution(plan, given, all), 0 <= n < all.len(),
        forall|c: int| 0 <= c < claims.len() ==> begins(plan, given, #[trigger] claims[c]),
        forall|k: int| 0 <= k < plan.len() ==> #[trigger] is_kept(plan, claims, k),
    ensures are_true(claims, all[n]),
    decreases n,
{
    if n == 0 {
        assert forall|c: int| 0 <= c < claims.len() && is_there(#[trigger] claims[c], 0) implies holds(all[0].bytes, claims[c].table) by {
            assert(begins(plan, given, claims[c]));
            let k = choose|k: int| 0 <= k < given.len() && given[k] == claims[c].table;
            assert(holds(all[0].bytes, given[k]));
        }
    } else {
        claims_are_always_true(plan, given, claims, all, n - 1);
        assert(follows(plan, all[n - 1], all[n - 1 + 1]));
        assert(is_kept(plan, claims, all[n - 1].moment));
        claims_stay_true(plan, given, claims, all[n - 1], all[n]);
    }
}

fn is_same(a: &Table, b: &Table) -> (same: bool)
    ensures same == (*a == *b),
{ a.name == b.name && a.memory == b.memory && a.start == b.start && a.end == b.end }

fn apart(a: &Table, b: &Table) -> (apart: bool)
    ensures apart == is_apart(*a, *b),
{ a.memory != b.memory || a.end <= b.start || b.end <= a.start }

fn has(all: &Vec<Table>, t: &Table) -> (found: bool)
    ensures found == all@.contains(*t),
{
    for k in 0..all.len()
        invariant forall|j: int| 0 <= j < k ==> all@[j] != *t,
    {
        if is_same(&all[k], t) { assert(all@[k as int] == *t); return true; }
    }
    false
}

fn all_apart(t: &Table, all: &Vec<Table>) -> (apart: bool)
    ensures apart ==> forall|n: int| 0 <= n < all@.len() ==> is_apart(*t, #[trigger] all@[n]),
{
    for k in 0..all.len()
        invariant forall|n: int| 0 <= n < k ==> is_apart(*t, #[trigger] all@[n]),
    {
        if !apart(t, &all[k]) { return false; }
    }
    true
}

fn parts_are_apart(parts: &Vec<Part>) -> (apart: bool)
    ensures apart ==> are_apart(parts@),
{
    for i in 0..parts.len()
        invariant forall|a: int, k: int, j: int| 0 <= a < i && 0 <= k < parts@.len() && a != k && 0 <= j < parts@[a].writes@.len() ==> #[trigger] is_free(parts@[a].writes@[j], parts@[k]),
    {
        for k in 0..parts.len()
            invariant
                0 <= i < parts@.len(),
                forall|b: int, j: int| 0 <= b < k && i != b && 0 <= j < parts@[i as int].writes@.len() ==> #[trigger] is_free(parts@[i as int].writes@[j], parts@[b]),
        {
            if i != k {
                for j in 0..parts[i].writes.len()
                    invariant
                        0 <= i < parts@.len(), 0 <= k < parts@.len(),
                        forall|n: int| 0 <= n < j ==> #[trigger] is_free(parts@[i as int].writes@[n], parts@[k as int]),
                {
                    if !all_apart(&parts[i].writes[j], &parts[k].reads) || !all_apart(&parts[i].writes[j], &parts[k].writes) { return false; }
                }
            }
        }
    }
    true
}

#[verifier::loop_isolation(false)]
fn begins_well(plan: &Vec<Moment>, given: &Vec<Table>, c: &Claim) -> (well: bool)
    ensures well ==> begins(plan@, given@, *c),
{
    if c.first == 0 { return has(given, &c.table); }
    if c.first > plan.len() { return false; }
    match &plan[c.first - 1] {
        Moment::Jump(_) => false,
        Moment::Together(parts) => {
            for i in 0..parts.len() {
                if has(&parts[i].writes, &c.table) {
                    proof {
                        let j = choose|j: int| 0 <= j < parts@[i as int].writes@.len() && parts@[i as int].writes@[j] == c.table;
                        assert(parts@[i as int].writes@[j] == c.table);
                        assert(is_written(parts@, c.table));
                    }
                    return true;
                }
            }
            false
        },
    }
}

fn claimed(claims: &Vec<Claim>, t: &Table, k: usize) -> (found: bool)
    ensures found ==> is_claimed(claims@, *t, k as int),
{
    for c in 0..claims.len() {
        if is_same(&claims[c].table, t) && claims[c].first <= k && k <= claims[c].last {
            assert(claims@[c as int].table == *t);
            return true;
        }
    }
    false
}

/// Whether nothing that is still needed is written over by these parts.
fn keeps(parts: &Vec<Part>, claims: &Vec<Claim>, k: usize) -> (kept: bool)
    requires k < usize::MAX,
    ensures kept ==> forall|t: Table, c: int| #[trigger] is_written(parts@, t) && 0 <= c < claims@.len() && is_there(#[trigger] claims@[c], k + 1) ==> t.name == claims@[c].table.name || is_apart(t, claims@[c].table),
{
    for i in 0..parts.len()
        invariant
            k < usize::MAX,
            forall|a: int, j: int, c: int| 0 <= a < i && 0 <= j < parts@[a].writes@.len() && 0 <= c < claims@.len() && is_there(#[trigger] claims@[c], k + 1) ==> (#[trigger] parts@[a].writes@[j]).name == claims@[c].table.name || is_apart(parts@[a].writes@[j], claims@[c].table),
    {
        for j in 0..parts[i].writes.len()
            invariant
                0 <= i < parts@.len(), k < usize::MAX,
                forall|n: int, c: int| 0 <= n < j && 0 <= c < claims@.len() && is_there(#[trigger] claims@[c], k + 1) ==> (#[trigger] parts@[i as int].writes@[n]).name == claims@[c].table.name || is_apart(parts@[i as int].writes@[n], claims@[c].table),
        {
            let t = &parts[i].writes[j];
            for c in 0..claims.len()
                invariant
                    k < usize::MAX,
                    forall|n: int| 0 <= n < c && is_there(#[trigger] claims@[n], k + 1) ==> t.name == claims@[n].table.name || is_apart(*t, claims@[n].table),
            {
                let claim = &claims[c];
                if claim.first <= k + 1 && k + 1 <= claim.last && t.name != claim.table.name && !apart(t, &claim.table) { return false; }
            }
        }
    }
    true
}

#[verifier::loop_isolation(false)]
fn moment_is_right(plan: &Vec<Moment>, claims: &Vec<Claim>, k: usize) -> (right: bool)
    requires k < plan@.len(),
    ensures right ==> is_kept(plan@, claims@, k as int) && is_read_well(plan@, claims@, k as int),
{
    let _count = plan.len();
    assert(k < _count);
    match &plan[k] {
        Moment::Jump(to) => {
            for c in 0..claims.len()
                invariant forall|n: int| 0 <= n < c && is_there(#[trigger] claims@[n], *to as int) ==> is_there(claims@[n], k as int),
            {
                let claim = &claims[c];
                if claim.first <= *to && *to <= claim.last && !(claim.first <= k && k <= claim.last) { return false; }
            }
            true
        },
        Moment::Together(parts) => {
            if !parts_are_apart(parts) || !keeps(parts, claims, k) { return false; }
            for i in 0..parts.len()
                invariant forall|a: int, j: int| 0 <= a < i && 0 <= j < parts@[a].reads@.len() ==> is_claimed(claims@, #[trigger] parts@[a].reads@[j], k as int),
            {
                for j in 0..parts[i].reads.len()
                    invariant 0 <= i < parts@.len(), forall|n: int| 0 <= n < j ==> is_claimed(claims@, #[trigger] parts@[i as int].reads@[n], k as int),
                {
                    if !claimed(claims, &parts[i].reads[j], k) { return false; }
                }
            }
            true
        },
    }
}

/// Whether this plan can run when these tables are there. A plan that is accepted is right, however many times its
/// recursions go back. `claims` can be false: the plan is then refused.
pub fn accepts(plan: &Vec<Moment>, given: &Vec<Table>, claims: &Vec<Claim>) -> (accepted: bool)
    ensures accepted ==> is_always_right(plan@, given@),
{
    for c in 0..claims.len()
        invariant forall|n: int| 0 <= n < c ==> begins(plan@, given@, #[trigger] claims@[n]),
    {
        if !begins_well(plan, given, &claims[c]) { return false; }
    }
    for k in 0..plan.len()
        invariant
            forall|n: int| 0 <= n < k ==> #[trigger] is_kept(plan@, claims@, n),
            forall|n: int| 0 <= n < k ==> #[trigger] is_read_well(plan@, claims@, n),
    {
        if !moment_is_right(plan, claims, k) { return false; }
    }
    proof {
        assert forall|k: int| 0 <= k < plan@.len() implies #[trigger] is_kept(plan@, claims@, k) by { }
        assert forall|all: Seq<Now>, n: int| is_execution(plan@, given@, all) && 0 <= n < all.len() implies is_right(plan@, #[trigger] all[n]) by {
            claims_are_always_true(plan@, given@, claims@, all, n);
            let now = all[n];
            if 0 <= now.moment < plan@.len() {
                assert(is_kept(plan@, claims@, now.moment) && is_read_well(plan@, claims@, now.moment));
                if let Moment::Together(parts) = plan@[now.moment] {
                    assert forall|i: int, j: int| 0 <= i < parts@.len() && 0 <= j < parts@[i].reads@.len() implies holds(now.bytes, #[trigger] parts@[i].reads@[j]) by {
                        assert(is_claimed(claims@, parts@[i].reads@[j], now.moment));
                    }
                }
            }
        }
    }
    true
}

} // verus!
