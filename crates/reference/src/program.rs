//! What a program means, and a calculation that is proved to follow it.
//!
//! The meaning is the function [`value`]. It calculates one number at one place, as the maths say it,
//! and it does it again for each place. [`Calculation`] gives the same numbers between two bounds, and
//! keeps those that it has already found.

#[cfg(verus_only)]
use crate::maths::plain;
use crate::{maths::Value, value::*};
use std::sync::Arc;
use vstd::prelude::*;

verus! {

/// A number that is given to the program. `exact` is the one between the bounds.
pub struct Literal { pub around: Around, pub exact: Ghost<Value> }

impl Literal {
    pub open spec fn is_good(&self) -> bool { self.around.is_good() && self.around.hold(self.exact@) }
}

/// The numbers of a table. All that read it share them, because a model has many.
pub type Numbers = Arc<Vec<Option<Literal>>>;

/// A step of a program, for one run: the sizes that a run gives are numbers here.
pub enum Node {
    Number(Literal),
    /// Its value is its place in what the calculation goes through.
    Index,
    /// The same as another step.
    Same(usize),
    One(One, usize),
    Two(Two, usize, usize),
    If(usize, usize, usize),
    Before { index: usize, start: usize, next: usize },
    /// The value after all the steps of `index`, which takes `limit` values.
    Last { index: usize, limit: usize, start: usize, next: usize },
    At { table: usize, places: Vec<usize> },
    ForAll { value: usize, indices: Vec<usize> },
    /// Numbers in the order of their places. Where there is none, the value is the one of `otherwise`.
    Data { numbers: Numbers, sizes: Vec<u64>, otherwise: Option<usize> },
    /// `table`, with the row k of `by` at the places that the tables `places` have at k.
    Replace { table: usize, by: usize, places: Vec<usize> },
}

pub struct Program {
    pub nodes: Vec<Node>,
    /// The indices that each step depends on.
    pub free: Vec<Vec<usize>>,
    /// The step that gives each size of a table. None when it has no limit.
    pub sizes: Vec<Vec<Option<usize>>>,
}

pub open spec fn are_good(numbers: Seq<Option<Literal>>) -> bool {
    forall|i: int| 0 <= i < numbers.len() ==> (#[trigger] numbers[i] matches Some(x) ==> x.is_good())
}

impl Program {
    pub open spec fn is_good(&self) -> bool {
        &&& self.free@.len() == self.nodes@.len()
        &&& self.sizes@.len() == self.nodes@.len()
        &&& forall|i: int| 0 <= i < self.nodes@.len() ==> match #[trigger] self.nodes@[i] {
            Node::Number(x) => x.is_good(),
            Node::Data { numbers, .. } => are_good(numbers@),
            _ => true,
        }
    }
}

// ---- The meaning

/// Where each index is.
pub type Places = Map<int, int>;

/// The part of the places that a step depends on.
pub open spec fn seen(p: &Program, env: Places, id: int) -> Places {
    env.restrict(env.dom().filter(|i: int| is_free(p, id, i)))
}

pub open spec fn is_free(p: &Program, id: int, i: int) -> bool {
    exists|k: int| 0 <= k < p.free@[id]@.len() && #[trigger] p.free@[id]@[k] == i
}

pub open spec fn is_step(p: &Program, id: int) -> bool { 0 <= id < p.nodes@.len() }

/// The indices, each one at its place in `at`.
pub open spec fn put(env: Places, indices: Seq<usize>, at: Seq<int>, n: nat) -> Places
    decreases n,
{
    if n == 0 { env } else { put(env, indices, at, (n - 1) as nat).insert(indices[n - 1] as int, at[n - 1]) }
}

/// The rank of a place among the numbers of a table. None when it is outside.
pub open spec fn rank(sizes: Seq<u64>, at: Seq<int>, n: nat) -> Option<int>
    decreases n,
{
    if n == 0 {
        Some(0)
    } else {
        match rank(sizes, at, (n - 1) as nat) {
            Some(r) => if 0 <= at[n - 1] < sizes[n - 1] { Some(r * sizes[n - 1] + at[n - 1]) } else { None },
            None => None,
        }
    }
}

pub open spec fn as_whole(v: Value) -> Option<int> {
    if exists|n: int| n >= 0 && plain(v) == #[trigger] whole_value(n) { Some(choose|n: int| n >= 0 && plain(v) == #[trigger] whole_value(n)) } else { None }
}

pub open spec fn whole_value(n: int) -> Value { Value::Real(n as real) }

/// The value of a step, with the indices at these places. None when it has none, for example because it
/// reads outside of a table, or because `fuel`, the number of steps that can be followed, is too small.
/// More fuel never changes a value.
pub open spec fn value(p: &Program, env: Places, id: int, fuel: nat) -> Option<Value>
    decreases fuel, 0nat,
{
    if fuel == 0 || !is_step(p, id) {
        None
    } else {
        let less = (fuel - 1) as nat;
        let env = seen(p, env, id);
        match p.nodes@[id] {
            Node::Number(x) => Some(x.exact@),
            Node::Index => if env.dom().contains(id) { Some(whole_value(env[id])) } else { None },
            Node::Same(a) => value(p, env, a as int, less),
            Node::One(what, a) => match value(p, env, a as int, less) {
                Some(x) => Some(one_value(what, x)),
                None => None,
            },
            Node::Two(what, a, b) => match (value(p, env, a as int, less), value(p, env, b as int, less)) {
                (Some(x), Some(y)) => Some(two_value(what, x, y)),
                _ => None,
            },
            Node::If(a, yes, no) => match value(p, env, a as int, less) {
                Some(x) => value(p, env, if plain(x) == Value::Real(0real) { no as int } else { yes as int }, less),
                None => None,
            },
            Node::Before { index, start, next } =>
                if !env.dom().contains(index as int) || env[index as int] < 0 { None }
                else if env[index as int] == 0 { value(p, env, start as int, less) }
                else { value(p, env.insert(index as int, env[index as int] - 1), next as int, less) },
            Node::Last { index, limit, start, next } => match value(p, env, limit as int, less) {
                Some(n) => match as_whole(n) {
                    Some(n) => if n == 0 { value(p, env, start as int, less) } else { value(p, env.insert(index as int, n - 1), next as int, less) },
                    None => None,
                },
                None => None,
            },
            Node::At { table, places } => match wholes(p, env, places@, places@.len(), less) {
                Some(at) => if is_inside(p, env, table as int, at, less) { element(p, env, table as int, at, less) } else { None },
                None => None,
            },
            _ => element(p, env, id, Seq::empty(), less),
        }
    }
}

/// The values of these steps, when they are all whole.
pub open spec fn wholes(p: &Program, env: Places, all: Seq<usize>, n: nat, fuel: nat) -> Option<Seq<int>>
    decreases fuel, 1nat, n,
{
    if n == 0 {
        Some(Seq::empty())
    } else {
        match (wholes(p, env, all, (n - 1) as nat, fuel), value(p, env, all[n - 1] as int, fuel)) {
            (Some(s), Some(v)) => match as_whole(v) { Some(x) => Some(s.push(x)), None => None },
            _ => None,
        }
    }
}

/// Whether a place is inside of a table.
pub open spec fn is_inside(p: &Program, env: Places, table: int, at: Seq<int>, fuel: nat) -> bool
    decreases fuel, 1nat, at.len() + 1,
{
    is_step(p, table) && p.sizes@[table]@.len() == at.len() && is_inside_until(p, seen(p, env, table), table, at, at.len(), fuel)
}

pub open spec fn is_inside_until(p: &Program, env: Places, table: int, at: Seq<int>, n: nat, fuel: nat) -> bool
    decreases fuel, 1nat, n,
{
    n == 0 || (is_inside_until(p, env, table, at, (n - 1) as nat, fuel) && match p.sizes@[table]@[n - 1] {
        Some(size) => value(p, env, size as int, fuel) matches Some(v) && as_whole(v) matches Some(size) && at[n - 1] < size,
        None => true,
    })
}

/// The number of a table at a place.
pub open spec fn element(p: &Program, env: Places, id: int, at: Seq<int>, fuel: nat) -> Option<Value>
    decreases fuel, 0nat,
{
    if fuel == 0 || !is_step(p, id) {
        None
    } else {
        let less = (fuel - 1) as nat;
        let env = seen(p, env, id);
        match p.nodes@[id] {
            // The table can be smaller than what is read of it, because this step can have no limit.
            Node::Same(a) => if is_inside(p, env, a as int, at, less) { element(p, env, a as int, at, less) } else { None },
            Node::ForAll { value: x, indices } =>
                if at.len() == indices@.len() { value(p, put(env, indices@, at, at.len()), x as int, less) } else { None },
            Node::Data { numbers, sizes, otherwise } => {
                let known = if at.len() == sizes@.len() { rank(sizes@, at, at.len()) } else { None };
                match known {
                    Some(r) if 0 <= r < numbers@.len() && numbers@[r] is Some => Some(numbers@[r]->Some_0.exact@),
                    _ => match otherwise {
                        Some(x) => value(p, env, x as int, less),
                        None => None,
                    },
                }
            }
            Node::Replace { table, by, places } => match count(p, env, places@, less) {
                Some(rows) => if are_inside(p, env, id, places@, rows as nat, less) { written(p, env, id, at, rows as nat, less) } else { None },
                None => None,
            },
            _ => None,
        }
    }
}

/// How many rows are written.
pub open spec fn count(p: &Program, env: Places, places: Seq<usize>, fuel: nat) -> Option<int>
    decreases fuel, 1nat, 0nat,
{
    if places.len() > 0 && is_step(p, places[0] as int) && p.sizes@[places[0] as int]@.len() == 1 {
        match p.sizes@[places[0] as int]@[0] {
            Some(size) => match value(p, env, size as int, fuel) { Some(v) => as_whole(v), None => None },
            None => None,
        }
    } else {
        None
    }
}

/// Where the row is written.
pub open spec fn target(p: &Program, env: Places, places: Seq<usize>, row: int, n: nat, fuel: nat) -> Option<Seq<int>>
    decreases fuel, 1nat, n,
{
    if n == 0 {
        Some(Seq::empty())
    } else {
        match (target(p, env, places, row, (n - 1) as nat, fuel), element(p, env, places[n - 1] as int, seq![row], fuel)) {
            (Some(s), Some(v)) => match as_whole(v) { Some(x) => Some(s.push(x)), None => None },
            _ => None,
        }
    }
}

/// Whether the first `rows` rows are written inside of the table `id`.
pub open spec fn are_inside(p: &Program, env: Places, id: int, places: Seq<usize>, rows: nat, fuel: nat) -> bool
    decreases fuel, 2nat, rows,
{
    rows == 0 || (are_inside(p, env, id, places, (rows - 1) as nat, fuel)
        && match target(p, env, places, rows - 1, places.len(), fuel) {
            Some(to) => is_inside_until(p, env, id, to, places.len(), fuel),
            None => false,
        })
}

/// The number at a place after the first `rows` rows are written, for the step `id`, which replaces.
pub open spec fn written(p: &Program, env: Places, id: int, at: Seq<int>, rows: nat, fuel: nat) -> Option<Value>
    decreases fuel, 2nat, rows,
{
    match p.nodes@[id] {
        Node::Replace { table, by, places } =>
            if rows == 0 {
                if is_inside(p, env, table as int, at, fuel) { element(p, env, table as int, at, fuel) } else { None }
            } else if at.len() < places@.len() {
                None
            } else {
                match target(p, env, places@, rows - 1, places@.len(), fuel) {
                    Some(to) =>
                        if to == at.take(places@.len() as int) {
                            let there = seq![rows - 1] + at.skip(places@.len() as int);
                            if is_inside(p, env, by as int, there, fuel) { element(p, env, by as int, there, fuel) } else { None }
                        } else {
                            written(p, env, id, at, (rows - 1) as nat, fuel)
                        },
                    None => None,
                }
            },
        _ => None,
    }
}

// ---- More fuel never changes a value

proof fn value_stays(p: &Program, env: Places, id: int, f: nat)
    ensures value(p, env, id, f) is Some ==> value(p, env, id, f + 1) == value(p, env, id, f),
    decreases f, 0nat,
{
    if f > 0 && is_step(p, id) {
        let less = (f - 1) as nat;
        let env = seen(p, env, id);
        assert((f + 1 - 1) as nat == less + 1);
        match p.nodes@[id] {
            Node::Number(_) | Node::Index => {}
            Node::Same(a) | Node::One(_, a) => value_stays(p, env, a as int, less),
            Node::Two(_, a, b) => { value_stays(p, env, a as int, less); value_stays(p, env, b as int, less); }
            Node::If(a, yes, no) => {
                value_stays(p, env, a as int, less);
                value_stays(p, env, yes as int, less);
                value_stays(p, env, no as int, less);
            }
            Node::Before { index, start, next } => {
                value_stays(p, env, start as int, less);
                value_stays(p, env.insert(index as int, env[index as int] - 1), next as int, less);
            }
            Node::Last { index, limit, start, next } => {
                value_stays(p, env, limit as int, less);
                value_stays(p, env, start as int, less);
                if let Some(v) = value(p, env, limit as int, less) {
                    if let Some(n) = as_whole(v) { value_stays(p, env.insert(index as int, n - 1), next as int, less); }
                }
            }
            Node::At { table, places } => {
                wholes_stay(p, env, places@, places@.len(), less);
                if let Some(at) = wholes(p, env, places@, places@.len(), less) {
                    inside_stays(p, env, table as int, at, less);
                    element_stays(p, env, table as int, at, less);
                }
            }
            _ => element_stays(p, env, id, Seq::empty(), less),
        }
    }
}

proof fn wholes_stay(p: &Program, env: Places, all: Seq<usize>, n: nat, f: nat)
    ensures wholes(p, env, all, n, f) is Some ==> wholes(p, env, all, n, f + 1) == wholes(p, env, all, n, f),
    decreases f, 1nat, n,
{
    if n > 0 {
        wholes_stay(p, env, all, (n - 1) as nat, f);
        value_stays(p, env, all[n - 1] as int, f);
    }
}

proof fn inside_stays(p: &Program, env: Places, table: int, at: Seq<int>, f: nat)
    ensures is_inside(p, env, table, at, f) ==> is_inside(p, env, table, at, f + 1),
    decreases f, 1nat, at.len() + 1,
{
    if is_step(p, table) { inside_until_stays(p, seen(p, env, table), table, at, at.len(), f); }
}

proof fn inside_until_stays(p: &Program, env: Places, table: int, at: Seq<int>, n: nat, f: nat)
    ensures is_inside_until(p, env, table, at, n, f) ==> is_inside_until(p, env, table, at, n, f + 1),
    decreases f, 1nat, n,
{
    if n > 0 {
        inside_until_stays(p, env, table, at, (n - 1) as nat, f);
        if let Some(size) = p.sizes@[table]@[n - 1] { value_stays(p, env, size as int, f); }
    }
}

proof fn element_stays(p: &Program, env: Places, id: int, at: Seq<int>, f: nat)
    ensures element(p, env, id, at, f) is Some ==> element(p, env, id, at, f + 1) == element(p, env, id, at, f),
    decreases f, 0nat,
{
    if f > 0 && is_step(p, id) {
        let less = (f - 1) as nat;
        let env = seen(p, env, id);
        assert((f + 1 - 1) as nat == less + 1);
        match p.nodes@[id] {
            Node::Same(a) => { inside_stays(p, env, a as int, at, less); element_stays(p, env, a as int, at, less); }
            Node::ForAll { value: x, indices } => value_stays(p, put(env, indices@, at, at.len()), x as int, less),
            Node::Data { otherwise: Some(x), .. } => value_stays(p, env, x as int, less),
            Node::Replace { places, .. } => {
                count_stays(p, env, places@, less);
                if let Some(rows) = count(p, env, places@, less) {
                    are_inside_stays(p, env, id, places@, rows as nat, less);
                    written_stays(p, env, id, at, rows as nat, less);
                }
            }
            _ => {}
        }
    }
}

proof fn count_stays(p: &Program, env: Places, places: Seq<usize>, f: nat)
    ensures count(p, env, places, f) is Some ==> count(p, env, places, f + 1) == count(p, env, places, f),
    decreases f, 1nat, 0nat,
{
    if places.len() > 0 && is_step(p, places[0] as int) && p.sizes@[places[0] as int]@.len() == 1 {
        if let Some(size) = p.sizes@[places[0] as int]@[0] { value_stays(p, env, size as int, f); }
    }
}

proof fn target_stays(p: &Program, env: Places, places: Seq<usize>, row: int, n: nat, f: nat)
    ensures target(p, env, places, row, n, f) is Some ==> target(p, env, places, row, n, f + 1) == target(p, env, places, row, n, f),
    decreases f, 1nat, n,
{
    if n > 0 {
        target_stays(p, env, places, row, (n - 1) as nat, f);
        element_stays(p, env, places[n - 1] as int, seq![row], f);
    }
}

proof fn are_inside_stays(p: &Program, env: Places, id: int, places: Seq<usize>, rows: nat, f: nat)
    ensures are_inside(p, env, id, places, rows, f) ==> are_inside(p, env, id, places, rows, f + 1),
    decreases f, 2nat, rows,
{
    if rows > 0 {
        are_inside_stays(p, env, id, places, (rows - 1) as nat, f);
        target_stays(p, env, places, rows - 1, places.len(), f);
        if let Some(to) = target(p, env, places, rows - 1, places.len(), f) { inside_until_stays(p, env, id, to, places.len(), f); }
    }
}

proof fn written_stays(p: &Program, env: Places, id: int, at: Seq<int>, rows: nat, f: nat)
    ensures written(p, env, id, at, rows, f) is Some ==> written(p, env, id, at, rows, f + 1) == written(p, env, id, at, rows, f),
    decreases f, 2nat, rows,
{
    if let Node::Replace { table, by, places } = p.nodes@[id] {
        if rows == 0 {
            inside_stays(p, env, table as int, at, f);
            element_stays(p, env, table as int, at, f);
        } else {
            target_stays(p, env, places@, rows - 1, places@.len(), f);
            inside_stays(p, env, by as int, seq![rows - 1] + at.skip(places@.len() as int), f);
            element_stays(p, env, by as int, seq![rows - 1] + at.skip(places@.len() as int), f);
            written_stays(p, env, id, at, (rows - 1) as nat, f);
        }
    }
}

// The same, for any more fuel.

proof fn value_later(p: &Program, env: Places, id: int, f: nat, g: nat)
    requires f <= g,
    ensures value(p, env, id, f) is Some ==> value(p, env, id, g) == value(p, env, id, f),
    decreases g - f,
{
    if f < g { value_stays(p, env, id, f); value_later(p, env, id, f + 1, g); }
}

proof fn element_later(p: &Program, env: Places, id: int, at: Seq<int>, f: nat, g: nat)
    requires f <= g,
    ensures element(p, env, id, at, f) is Some ==> element(p, env, id, at, g) == element(p, env, id, at, f),
    decreases g - f,
{
    if f < g { element_stays(p, env, id, at, f); element_later(p, env, id, at, f + 1, g); }
}

proof fn wholes_later(p: &Program, env: Places, all: Seq<usize>, n: nat, f: nat, g: nat)
    requires f <= g,
    ensures wholes(p, env, all, n, f) is Some ==> wholes(p, env, all, n, g) == wholes(p, env, all, n, f),
    decreases g - f,
{
    if f < g { wholes_stay(p, env, all, n, f); wholes_later(p, env, all, n, f + 1, g); }
}

proof fn inside_later(p: &Program, env: Places, table: int, at: Seq<int>, n: nat, f: nat, g: nat)
    requires f <= g,
    ensures is_inside_until(p, env, table, at, n, f) ==> is_inside_until(p, env, table, at, n, g),
    decreases g - f,
{
    if f < g { inside_until_stays(p, env, table, at, n, f); inside_later(p, env, table, at, n, f + 1, g); }
}

proof fn count_later(p: &Program, env: Places, places: Seq<usize>, f: nat, g: nat)
    requires f <= g,
    ensures count(p, env, places, f) is Some ==> count(p, env, places, g) == count(p, env, places, f),
    decreases g - f,
{
    if f < g { count_stays(p, env, places, f); count_later(p, env, places, f + 1, g); }
}

proof fn target_later(p: &Program, env: Places, places: Seq<usize>, row: int, n: nat, f: nat, g: nat)
    requires f <= g,
    ensures target(p, env, places, row, n, f) is Some ==> target(p, env, places, row, n, g) == target(p, env, places, row, n, f),
    decreases g - f,
{
    if f < g { target_stays(p, env, places, row, n, f); target_later(p, env, places, row, n, f + 1, g); }
}

proof fn are_inside_later(p: &Program, env: Places, id: int, places: Seq<usize>, rows: nat, f: nat, g: nat)
    requires f <= g,
    ensures are_inside(p, env, id, places, rows, f) ==> are_inside(p, env, id, places, rows, g),
    decreases g - f,
{
    if f < g { are_inside_stays(p, env, id, places, rows, f); are_inside_later(p, env, id, places, rows, f + 1, g); }
}

proof fn written_later(p: &Program, env: Places, id: int, at: Seq<int>, rows: nat, f: nat, g: nat)
    requires f <= g,
    ensures written(p, env, id, at, rows, f) is Some ==> written(p, env, id, at, rows, g) == written(p, env, id, at, rows, f),
    decreases g - f,
{
    if f < g { written_stays(p, env, id, at, rows, f); written_later(p, env, id, at, rows, f + 1, g); }
}

proof fn whole_is(n: int)
    requires n >= 0,
    ensures as_whole(Value::Real(n as real)) == Some(n),
{
    assert(whole_value(n) == Value::Real(n as real));
    let m = choose|m: int| m >= 0 && Value::Real(n as real) == #[trigger] whole_value(m);
    assert(m as real == n as real);
}

// ---- The calculation

/// Why there is no result, and the step where it was seen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stop {
    /// More digits are needed to decide.
    Undecided(usize),
    /// A place is outside of a table, or is not whole.
    Outside(usize),
    /// Something that the program needs has no value.
    Nothing(usize),
    TooDeep(usize),
}

/// The places as the calculation holds them. The last ones hide the first ones.
pub struct Env { pub all: Vec<(usize, u64)> }

pub open spec fn as_map(all: Seq<(usize, u64)>) -> Places
    decreases all.len(),
{
    if all.len() == 0 { Map::empty() } else { as_map(all.drop_last()).insert(all.last().0 as int, all.last().1 as int) }
}

pub open spec fn ints(all: Seq<u64>) -> Seq<int> { Seq::new(all.len(), |i: int| all[i] as int) }

impl Env {
    pub open spec fn view(&self) -> Places { as_map(self.all@) }

    pub fn new() -> (r: Env)
        ensures r@ == Map::<int, int>::empty(),
    {
        Env { all: Vec::new() }
    }

    fn at(&self, index: usize) -> (r: Option<u64>)
        ensures match r {
            Some(x) => self@.dom().contains(index as int) && self@[index as int] == x,
            None => !self@.dom().contains(index as int),
        },
    {
        let mut k = self.all.len();
        assert(self.all@.take(k as int) == self.all@);
        while k > 0
            invariant
                k <= self.all@.len(),
                self@.dom().contains(index as int) == as_map(self.all@.take(k as int)).dom().contains(index as int),
                self@.dom().contains(index as int) ==> self@[index as int] == as_map(self.all@.take(k as int))[index as int],
            decreases k,
        {
            proof {
                let now = self.all@.take(k as int);
                assert(now.drop_last() == self.all@.take(k - 1));
                assert(now.last() == self.all@[k - 1]);
            }
            k = k - 1;
            if self.all[k].0 == index { return Some(self.all[k].1); }
        }
        None
    }

    fn put(&mut self, index: usize, x: u64)
        ensures final(self)@ == old(self)@.insert(index as int, x as int),
    {
        let ghost old = self.all@;
        self.all.push((index, x));
        assert(self.all@.drop_last() == old);
    }

    fn copy(&self) -> (r: Env)
        ensures r@ == self@,
    {
        let mut all: Vec<(usize, u64)> = Vec::new();
        for k in 0..self.all.len()
            invariant all@ == self.all@.take(k as int),
        {
            all.push(self.all[k]);
            assert(all@ == self.all@.take(k + 1));
        }
        assert(self.all@.take(self.all@.len() as int) == self.all@);
        Env { all }
    }

    fn is_same(&self, other: &Env) -> (r: bool)
        ensures r ==> self@ == other@,
    {
        if self.all.len() != other.all.len() { return false; }
        for k in 0..self.all.len()
            invariant
                self.all@.len() == other.all@.len(),
                forall|i: int| 0 <= i < k ==> self.all@[i] == other.all@[i],
        {
            if self.all[k].0 != other.all[k].0 || self.all[k].1 != other.all[k].1 { return false; }
        }
        assert(self.all@ == other.all@);
        true
    }

    /// Only the places that a step depends on, in the order of its list.
    fn seen(&self, p: &Program, id: usize) -> (r: Env)
        requires p.is_good(), is_step(p, id as int),
        ensures r@ == seen(p, self@, id as int),
    {
        let mut r = Env::new();
        let free = &p.free[id];
        for k in 0..free.len()
            invariant
                free@ == p.free@[id as int]@,
                forall|i: int| #[trigger] r@.dom().contains(i) <==> self@.dom().contains(i) && exists|j: int| 0 <= j < k && #[trigger] free@[j] == i,
                forall|i: int| #[trigger] r@.dom().contains(i) ==> r@[i] == self@[i],
        {
            let ghost old = r@;
            let index = free[k];
            let found = self.at(index);
            if let Some(x) = found { r.put(index, x); }
            proof {
                assert forall|i: int| #[trigger] r@.dom().contains(i) <==> self@.dom().contains(i) && exists|j: int| 0 <= j < k + 1 && #[trigger] free@[j] == i by {
                    if self@.dom().contains(i) && exists|j: int| 0 <= j < k + 1 && #[trigger] free@[j] == i {
                        let j = choose|j: int| 0 <= j < k + 1 && #[trigger] free@[j] == i;
                        if j < k { assert(old.dom().contains(i)); }
                    }
                    if r@.dom().contains(i) && !old.dom().contains(i) { assert(free@[k as int] == i); }
                }
            }
        }
        assert(r@ =~= seen(p, self@, id as int));
        r
    }
}

proof fn seen_twice(p: &Program, env: Places, id: int)
    ensures seen(p, seen(p, env, id), id) == seen(p, env, id),
{
    assert(seen(p, seen(p, env, id), id) =~= seen(p, env, id));
}

/// A value that was found, with the number that it is about and how many steps its meaning follows.
pub struct Found { pub around: Around, pub exact: Ghost<Value>, pub fuel: Ghost<nat> }

impl Found {
    pub open spec fn is_good(&self) -> bool { self.around.is_good() && self.around.hold(self.exact@) }
    pub open spec fn is_of(&self, p: &Program, env: Places, id: int) -> bool {
        self.is_good() && value(p, env, id, self.fuel@) == Some(self.exact@)
    }
    pub open spec fn is_at(&self, p: &Program, env: Places, id: int, at: Seq<int>) -> bool {
        self.is_good() && element(p, env, id, at, self.fuel@) == Some(self.exact@)
    }
}

struct Kept { id: usize, env: Env, found: Found }

pub struct Calculation<'a> { p: &'a Program, kept: Vec<Vec<Kept>>, bits: u64 }

pub open spec fn larger(a: nat, b: nat) -> nat { if a < b { b } else { a } }

impl<'a> Calculation<'a> {
    pub closed spec fn is_good(&self) -> bool {
        &&& self.p.is_good()
        &&& self.bits < 0x10_0000
        &&& forall|i: int, k: int| 0 <= i < self.kept@.len() && 0 <= k < self.kept@[i]@.len() ==>
            (#[trigger] self.kept@[i]@[k]).found.is_of(self.p, self.kept@[i]@[k].env@, self.kept@[i]@[k].id as int)
    }
    pub closed spec fn of(&self) -> &Program { self.p }

    /// Numbers are kept with about this many bits.
    pub fn new(p: &'a Program, bits: u64) -> (r: Calculation<'a>)
        requires p.is_good(), bits < 0x10_0000,
        ensures r.is_good(), r.of() == p,
    {
        Calculation { p, kept: Vec::new(), bits }
    }

    fn recalled(&self, env: &Env, id: usize) -> (r: Option<Found>)
        requires self.is_good(),
        ensures r matches Some(x) ==> x.is_of(self.of(), env@, id as int),
    {
        if self.kept.len() == 0 { return None; }
        let i = guessed_bucket(env, id, self.kept.len());
        if i >= self.kept.len() { return None; }
        for k in 0..self.kept[i].len()
            invariant self.is_good(), i < self.kept@.len(),
        {
            let one = &self.kept[i][k];
            assert(self.kept@[i as int]@[k as int].found.is_of(self.p, self.kept@[i as int]@[k as int].env@, self.kept@[i as int]@[k as int].id as int));
            if one.id == id && one.env.is_same(env) {
                return Some(Found { around: one.found.around.copy(), exact: one.found.exact, fuel: one.found.fuel });
            }
        }
        None
    }

    fn keep(&mut self, env: Env, id: usize, found: &Found)
        requires old(self).is_good(), found.is_of(old(self).of(), env@, id as int),
        ensures final(self).is_good(), final(self).of() == old(self).of(),
    {
        if self.kept.len() == 0 {
            for i in 0..65536usize
                invariant self.is_good(), self.of() == old(self).of(), forall|i: int| 0 <= i < self.kept@.len() ==> (#[trigger] self.kept@[i])@.len() == 0,
            {
                self.kept.push(Vec::new());
            }
        }
        let i = guessed_bucket(&env, id, self.kept.len());
        if i >= self.kept.len() { return; }
        let found = Found { around: found.around.copy(), exact: found.exact, fuel: found.fuel };
        let ghost before = self.kept@;
        self.kept[i].push(Kept { id, env, found });
        proof {
            assert forall|j: int, k: int| 0 <= j < self.kept@.len() && 0 <= k < self.kept@[j]@.len() implies
                (#[trigger] self.kept@[j]@[k]).found.is_of(self.p, self.kept@[j]@[k].env@, self.kept@[j]@[k].id as int) by {
                if j != i || k < before[i as int]@.len() { assert(self.kept@[j]@[k] == before[j]@[k]); }
            }
        }
    }

    /// The value of a step.
    pub fn value(&mut self, env: &Env, id: usize, depth: u64) -> (r: Result<Found, Stop>)
        requires old(self).is_good(),
        ensures
            final(self).is_good(), final(self).of() == old(self).of(),
            r matches Ok(x) ==> x.is_of(old(self).of(), env@, id as int),
        decreases depth, 0nat, 0nat,
    {
        if depth == 0 { return Err(Stop::TooDeep(id)); }
        if id >= self.p.nodes.len() { return Err(Stop::Nothing(id)); }
        let ghost whole_env = env@;
        let env = env.seen(self.p, id);
        proof { seen_twice(self.p, whole_env, id as int); }
        if let Some(found) = self.recalled(&env, id) {
            proof { assert(found.fuel@ > 0); }
            return Ok(found);
        }
        let found = self.calculated(&env, id, depth - 1)?;
        proof {
            let f = found.fuel@;
            assert(f > 0);
        }
        self.keep(env, id, &found);
        Ok(found)
    }

    /// The larger or the smaller of two numbers that nothing tells apart: it is one of them, so it is between the bounds of
    /// both. They are no wider than those of the two numbers together.
    fn nearly_equal(&mut self, env: &Env, id: usize, less: u64) -> (r: Result<Found, Stop>)
        requires
            old(self).is_good(), is_step(old(self).of(), id as int),
            seen(old(self).of(), env@, id as int) == env@,
        ensures
            final(self).is_good(), final(self).of() == old(self).of(),
            r matches Ok(x) ==> x.is_of(old(self).of(), env@, id as int),
        decreases less, 2nat, 0nat,
    {
        let p = self.p;
        let Node::If(a, yes, no) = &p.nodes[id] else { return Err(Stop::Undecided(id)) };
        let (a, yes, no) = (*a, *yes, *no);
        if a >= p.nodes.len() { return Err(Stop::Nothing(id)); }
        let Node::Two(Two::Less, c, d) = &p.nodes[a] else { return Err(Stop::Undecided(a)) };
        let (c, d) = (*c, *d);
        if !(c == yes && d == no) && !(c == no && d == yes) { return Err(Stop::Undecided(a)); }
        // The comparison sees only the indices that it depends on.
        let there = env.seen(p, a);
        let x = self.value(&there, c, less)?;
        let z = self.value(&there, d, less)?;
        let y = self.value(env, yes, less)?;
        let n = self.value(env, no, less)?;
        let (Some(b), Some(e)) = (y.around.bounds(y.exact), n.around.bounds(n.exact)) else { return Err(Stop::Undecided(a)) };
        let ghost f = larger(larger(x.fuel@, z.fuel@), larger(y.fuel@, n.fuel@));
        let ghost chosen = two_value(Two::Less, x.exact@, z.exact@);
        let ghost exact = if plain(chosen) == Value::Real(0real) { n.exact@ } else { y.exact@ };
        proof {
            value_later(p, there@, c as int, x.fuel@, f);
            value_later(p, there@, d as int, z.fuel@, f);
            value_later(p, env@, yes as int, y.fuel@, f + 1);
            value_later(p, env@, no as int, n.fuel@, f + 1);
            assert(value(p, env@, a as int, f + 1) == Some(chosen));
            assert(value(p, env@, id as int, f + 2) == Some(exact));
            assert(b.hold(plain(y.exact@)->Real_0) && e.hold(plain(n.exact@)->Real_0));
        }
        Ok(Found { around: Around::Real(b.either(&e)), exact: Ghost(exact), fuel: Ghost(f + 2) })
    }

    /// The same, when `env` holds only what the step depends on.
    fn calculated(&mut self, env: &Env, id: usize, less: u64) -> (r: Result<Found, Stop>)
        requires
            old(self).is_good(), is_step(old(self).of(), id as int),
            seen(old(self).of(), env@, id as int) == env@,
        ensures
            final(self).is_good(), final(self).of() == old(self).of(),
            r matches Ok(x) ==> x.is_of(old(self).of(), env@, id as int),
        decreases less, 3nat, 0nat,
    {
        let p = self.p;
        let bits = self.bits;
        match &p.nodes[id] {
            Node::Number(x) => Ok(Found { around: x.around.copy(), exact: x.exact, fuel: Ghost(1) }),
            Node::Index => match env.at(id) {
                Some(x) => Ok(Found { around: Around::whole(x), exact: Ghost(whole_value(x as int)), fuel: Ghost(1) }),
                None => Err(Stop::Nothing(id)),
            },
            Node::Same(a) => {
                let x = self.value(env, *a, less)?;
                Ok(Found { around: x.around, exact: x.exact, fuel: Ghost(x.fuel@ + 1) })
            }
            Node::One(what, a) => {
                let x = self.value(env, *a, less)?;
                match one(*what, &x.around, bits, x.exact) {
                    Some(around) => Ok(Found { around, exact: Ghost(one_value(*what, x.exact@)), fuel: Ghost(x.fuel@ + 1) }),
                    None => Err(Stop::Undecided(id)),
                }
            }
            Node::Two(what, a, b) => {
                let x = self.value(env, *a, less)?;
                let y = self.value(env, *b, less)?;
                let ghost f = larger(x.fuel@, y.fuel@);
                proof {
                    value_later(p, env@, *a as int, x.fuel@, f);
                    value_later(p, env@, *b as int, y.fuel@, f);
                }
                match two(*what, &x.around, &y.around, bits, x.exact, y.exact) {
                    Some(around) => Ok(Found { around, exact: Ghost(two_value(*what, x.exact@, y.exact@)), fuel: Ghost(f + 1) }),
                    None => Err(Stop::Undecided(id)),
                }
            }
            Node::If(a, yes, no) => {
                let x = match self.value(env, *a, less) {
                    Err(Stop::Undecided(at)) if at == *a => return self.nearly_equal(env, id, less),
                    found => found?,
                };
                let is_zero = match x.around.bounds(x.exact) {
                    Some(b) => match is_zero(&b, Ghost(plain(x.exact@)->Real_0)) {
                        Some(is_zero) => is_zero,
                        None => return Err(Stop::Undecided(id)),
                    },
                    None => false,
                };
                let to = if is_zero { *no } else { *yes };
                let y = self.value(env, to, less)?;
                let ghost f = larger(x.fuel@, y.fuel@);
                proof {
                    value_later(p, env@, *a as int, x.fuel@, f);
                    value_later(p, env@, to as int, y.fuel@, f);
                }
                Ok(Found { around: y.around, exact: y.exact, fuel: Ghost(f + 1) })
            }
            Node::Before { index, start, next } => {
                let x = match env.at(*index) { Some(x) => x, None => return Err(Stop::Nothing(id)) };
                let y = if x == 0 {
                    self.value(env, *start, less)?
                } else {
                    let mut back = env.copy();
                    back.put(*index, x - 1);
                    self.value(&back, *next, less)?
                };
                Ok(Found { around: y.around, exact: y.exact, fuel: Ghost(y.fuel@ + 1) })
            }
            Node::Last { index, limit, start, next } => {
                let (n, f) = self.whole(env, *limit, less)?;
                if n == 0 {
                    let y = self.value(env, *start, less)?;
                    let ghost g = larger(f@, y.fuel@);
                    proof {
                        whole_later(p, env@, *limit as int, 0, f@, g);
                        value_later(p, env@, *start as int, y.fuel@, g);
                    }
                    return Ok(Found { around: y.around, exact: y.exact, fuel: Ghost(g + 1) });
                }
                // From the first one, so each step finds the one before among what is kept.
                let mut i: u64 = 0;
                loop
                    invariant
                        i < n, self.is_good(), self.of() == p, old(self).of() == p,
                        seen(p, env@, id as int) == env@, is_step(p, id as int),
                        p.nodes@[id as int] == (Node::Last { index: *index, limit: *limit, start: *start, next: *next }),
                        value(p, env@, *limit as int, f@) matches Some(v) && as_whole(v) == Some(n as int),
                    decreases n - i,
                {
                    let mut at = env.copy();
                    at.put(*index, i);
                    let y = self.value(&at, *next, less)?;
                    if i == n - 1 {
                        let ghost g = larger(f@, y.fuel@);
                        proof {
                            whole_later(p, env@, *limit as int, n as int, f@, g);
                            value_later(p, at@, *next as int, y.fuel@, g);
                        }
                        return Ok(Found { around: y.around, exact: y.exact, fuel: Ghost(g + 1) });
                    }
                    i = i + 1;
                }
            }
            Node::At { table, places } => {
                let (at, f) = self.wholes(env, places, less)?;
                let g = self.inside(env, *table, &at, less, id)?;
                let y = self.element(env, *table, &at, less)?;
                let ghost h = larger(larger(f@, g@), y.fuel@);
                proof {
                    wholes_later(p, env@, places@, places@.len(), f@, h);
                    inside_later(p, seen(p, env@, *table as int), *table as int, ints(at@), at@.len(), g@, h);
                    element_later(p, env@, *table as int, ints(at@), y.fuel@, h);
                    assert(is_inside(p, env@, *table as int, ints(at@), h));
                    assert(wholes(p, env@, places@, places@.len(), h) == Some(ints(at@)));
                    assert(value(p, env@, id as int, h + 1) == Some(y.exact@));
                }
                Ok(Found { around: y.around, exact: y.exact, fuel: Ghost(h + 1) })
            }
            _ => {
                let at: Vec<u64> = Vec::new();
                let y = self.element(env, id, &at, less)?;
                assert(ints(at@) == Seq::<int>::empty());
                Ok(Found { around: y.around, exact: y.exact, fuel: Ghost(y.fuel@ + 1) })
            }
        }
    }

    fn whole(&mut self, env: &Env, id: usize, depth: u64) -> (r: Result<(u64, Ghost<nat>), Stop>)
        requires old(self).is_good(),
        ensures
            final(self).is_good(), final(self).of() == old(self).of(),
            r matches Ok((n, f)) ==> (value(old(self).of(), env@, id as int, f@) matches Some(v) && as_whole(v) == Some(n as int)),
        decreases depth, 1nat, 0nat,
    {
        let x = self.value(env, id, depth)?;
        match whole(&x.around, x.exact) {
            Whole::Is(n) => {
                proof { whole_is(n as int); }
                Ok((n, x.fuel))
            }
            Whole::No => Err(Stop::Outside(id)),
            Whole::Undecided => Err(Stop::Undecided(id)),
        }
    }

    fn wholes(&mut self, env: &Env, all: &Vec<usize>, depth: u64) -> (r: Result<(Vec<u64>, Ghost<nat>), Stop>)
        requires old(self).is_good(),
        ensures
            final(self).is_good(), final(self).of() == old(self).of(),
            r matches Ok((at, f)) ==> wholes(old(self).of(), env@, all@, all@.len(), f@) == Some(ints(at@)),
        decreases depth, 2nat, 0nat,
    {
        let mut at: Vec<u64> = Vec::new();
        let ghost mut f = 0nat;
        assert(ints(at@) == Seq::<int>::empty());
        for k in 0..all.len()
            invariant
                self.is_good(), self.of() == old(self).of(),
                wholes(self.of(), env@, all@, k as nat, f) == Some(ints(at@)),
        {
            let (x, g) = self.whole(env, all[k], depth)?;
            let ghost h = larger(f, g@);
            proof {
                wholes_later(self.of(), env@, all@, k as nat, f, h);
                whole_later(self.of(), env@, all@[k as int] as int, x as int, g@, h);
                f = h;
            }
            let ghost old_at = at@;
            at.push(x);
            assert(ints(at@) == ints(old_at).push(x as int));
        }
        Ok((at, Ghost(f)))
    }

    /// Checks that a place is inside of a table.
    fn inside(&mut self, env: &Env, table: usize, at: &Vec<u64>, depth: u64, id: usize) -> (r: Result<Ghost<nat>, Stop>)
        requires old(self).is_good(),
        ensures
            final(self).is_good(), final(self).of() == old(self).of(),
            r matches Ok(f) ==> is_inside(old(self).of(), env@, table as int, ints(at@), f@)
                && is_inside_until(old(self).of(), seen(old(self).of(), env@, table as int), table as int, ints(at@), at@.len(), f@),
        decreases depth, 2nat, 0nat,
    {
        let p = self.p;
        if table >= p.nodes.len() || p.sizes[table].len() != at.len() { return Err(Stop::Nothing(id)); }
        self.inside_until(&env.seen(p, table), table, at, depth, id)
    }

    fn inside_until(&mut self, env: &Env, table: usize, at: &Vec<u64>, depth: u64, id: usize) -> (r: Result<Ghost<nat>, Stop>)
        requires old(self).is_good(), is_step(old(self).of(), table as int), at@.len() <= old(self).of().sizes@[table as int]@.len(),
        ensures
            final(self).is_good(), final(self).of() == old(self).of(),
            r matches Ok(f) ==> is_inside_until(old(self).of(), env@, table as int, ints(at@), at@.len(), f@),
        decreases depth, 1nat, 1nat,
    {
        let p = self.p;
        let ghost mut f = 0nat;
        for k in 0..at.len()
            invariant
                self.is_good(), self.of() == p, p.is_good(), old(self).of() == p,
                is_step(p, table as int), at@.len() <= p.sizes@[table as int]@.len(),
                is_inside_until(p, env@, table as int, ints(at@), k as nat, f),
        {
            if let Some(size) = p.sizes[table][k] {
                let (n, g) = self.whole(env, size, depth)?;
                if at[k] >= n { return Err(Stop::Outside(id)); }
                proof {
                    let h = larger(f, g@);
                    inside_later(p, env@, table as int, ints(at@), k as nat, f, h);
                    whole_later(p, env@, size as int, n as int, g@, h);
                    f = h;
                }
            }
        }
        Ok(Ghost(f))
    }

    /// The number of a table at a place.
    pub fn element(&mut self, env: &Env, id: usize, at: &Vec<u64>, depth: u64) -> (r: Result<Found, Stop>)
        requires old(self).is_good(),
        ensures
            final(self).is_good(), final(self).of() == old(self).of(),
            r matches Ok(x) ==> x.is_at(old(self).of(), env@, id as int, ints(at@)),
        decreases depth, 0nat, 0nat,
    {
        if depth == 0 { return Err(Stop::TooDeep(id)); }
        if id >= self.p.nodes.len() { return Err(Stop::Nothing(id)); }
        let less = depth - 1;
        let p = self.p;
        proof { seen_twice(p, env@, id as int); }
        let env = env.seen(p, id);
        match &p.nodes[id] {
            Node::Same(a) => {
                let g = self.inside(&env, *a, at, less, id)?;
                let x = self.element(&env, *a, at, less)?;
                let ghost h = larger(g@, x.fuel@);
                proof {
                    inside_later(p, seen(p, env@, *a as int), *a as int, ints(at@), at@.len(), g@, h);
                    assert(is_inside(p, env@, *a as int, ints(at@), h));
                    element_later(p, env@, *a as int, ints(at@), x.fuel@, h);
                    assert(element(p, env@, id as int, ints(at@), h + 1) == Some(x.exact@));
                }
                Ok(Found { around: x.around, exact: x.exact, fuel: Ghost(h + 1) })
            }
            Node::ForAll { value: x, indices } => {
                if at.len() != indices.len() { return Err(Stop::Nothing(id)); }
                let mut inner = env.copy();
                for k in 0..at.len()
                    invariant at@.len() == indices@.len(), inner@ == put(env@, indices@, ints(at@), k as nat),
                {
                    inner.put(indices[k], at[k]);
                }
                let x = self.value(&inner, *x, less)?;
                Ok(Found { around: x.around, exact: x.exact, fuel: Ghost(x.fuel@ + 1) })
            }
            Node::Data { numbers, sizes, otherwise } => {
                let known = if at.len() == sizes.len() { rank_of(sizes, at) } else { None };
                if let Some(r) = known {
                    if r < numbers.len() {
                        if let Some(x) = &numbers[r] {
                            assert(numbers@[r as int] matches Some(x) ==> x.is_good());
                            return Ok(Found { around: x.around.copy(), exact: x.exact, fuel: Ghost(1) });
                        }
                    }
                }
                match otherwise {
                    Some(x) => {
                        let x = self.value(&env, *x, less)?;
                        Ok(Found { around: x.around, exact: x.exact, fuel: Ghost(x.fuel@ + 1) })
                    }
                    None if at.len() == sizes.len() && known.is_none() => Err(Stop::Outside(id)),
                    None => Err(Stop::Nothing(id)),
                }
            }
            Node::Replace { table, by, places } => {
                if places.len() == 0 || places[0] >= p.nodes.len() || p.sizes[places[0]].len() != 1 { return Err(Stop::Nothing(id)); }
                let Some(size) = p.sizes[places[0]][0] else { return Err(Stop::Nothing(id)) };
                let (rows, f) = self.whole(&env, size, less)?;
                let g = self.are_inside(&env, id, places, rows, less)?;
                let x = self.written(&env, id, at, rows, less)?;
                let ghost h = larger(larger(f@, g@), x.fuel@);
                proof {
                    are_inside_later(p, env@, id as int, places@, rows as nat, g@, h);
                    whole_later(p, env@, size as int, rows as int, f@, h);
                    written_later(p, env@, id as int, ints(at@), rows as nat, x.fuel@, h);
                    assert(count(p, env@, places@, h) == Some(rows as int));
                    assert(element(p, env@, id as int, ints(at@), h + 1) == Some(x.exact@));
                }
                Ok(Found { around: x.around, exact: x.exact, fuel: Ghost(h + 1) })
            }
            _ => Err(Stop::Nothing(id)),
        }
    }

    /// Checks that each row is written inside of the table.
    fn are_inside(&mut self, env: &Env, id: usize, places: &Vec<usize>, rows: u64, depth: u64) -> (r: Result<Ghost<nat>, Stop>)
        requires old(self).is_good(), is_step(old(self).of(), id as int),
        ensures
            final(self).is_good(), final(self).of() == old(self).of(),
            r matches Ok(f) ==> are_inside(old(self).of(), env@, id as int, places@, rows as nat, f@),
        decreases depth, 2nat, 0nat,
    {
        let p = self.p;
        if p.sizes[id].len() < places.len() { return Err(Stop::Nothing(id)); }
        let ghost mut f = 0nat;
        for row in 0..rows
            invariant
                self.is_good(), self.of() == p, old(self).of() == p, is_step(p, id as int),
                places@.len() <= p.sizes@[id as int]@.len(),
                are_inside(p, env@, id as int, places@, row as nat, f),
        {
            let (to, g) = self.target(env, places, row, depth)?;
            let k = self.inside_until(env, id, &to, depth, id)?;
            proof {
                let h = larger(larger(f, g@), k@);
                are_inside_later(p, env@, id as int, places@, row as nat, f, h);
                target_later(p, env@, places@, row as int, places@.len(), g@, h);
                inside_later(p, env@, id as int, ints(to@), places@.len(), k@, h);
                f = h;
            }
        }
        Ok(Ghost(f))
    }

    fn target(&mut self, env: &Env, places: &Vec<usize>, row: u64, depth: u64) -> (r: Result<(Vec<u64>, Ghost<nat>), Stop>)
        requires old(self).is_good(),
        ensures
            final(self).is_good(), final(self).of() == old(self).of(),
            r matches Ok((at, f)) ==> at@.len() == places@.len() && target(old(self).of(), env@, places@, row as int, places@.len(), f@) == Some(ints(at@)),
        decreases depth, 1nat, 0nat,
    {
        let mut at: Vec<u64> = Vec::new();
        let mut here: Vec<u64> = Vec::new();
        here.push(row);
        assert(ints(here@) == seq![row as int]);
        assert(ints(at@) == Seq::<int>::empty());
        let ghost mut f = 0nat;
        for k in 0..places.len()
            invariant
                self.is_good(), self.of() == old(self).of(), at@.len() == k,
                ints(here@) == seq![row as int],
                target(self.of(), env@, places@, row as int, k as nat, f) == Some(ints(at@)),
        {
            let x = self.element(env, places[k], &here, depth)?;
            let n = match whole(&x.around, x.exact) {
                Whole::Is(n) => n,
                Whole::No => return Err(Stop::Outside(places[k])),
                Whole::Undecided => return Err(Stop::Undecided(places[k])),
            };
            proof {
                whole_is(n as int);
                let h = larger(f, x.fuel@);
                target_later(self.of(), env@, places@, row as int, k as nat, f, h);
                element_later(self.of(), env@, places@[k as int] as int, seq![row as int], x.fuel@, h);
                f = h;
            }
            let ghost old_at = at@;
            at.push(n);
            assert(ints(at@) == ints(old_at).push(n as int));
        }
        Ok((at, Ghost(f)))
    }

    /// The number at a place after the first `rows` rows are written.
    fn written(&mut self, env: &Env, id: usize, at: &Vec<u64>, rows: u64, depth: u64) -> (r: Result<Found, Stop>)
        requires old(self).is_good(), is_step(old(self).of(), id as int),
        ensures
            final(self).is_good(), final(self).of() == old(self).of(),
            r matches Ok(x) ==> x.is_good() && written(old(self).of(), env@, id as int, ints(at@), rows as nat, x.fuel@) == Some(x.exact@),
        decreases depth, 2nat, rows + 1,
    {
        let p = self.p;
        let Node::Replace { table, by, places } = &p.nodes[id] else { return Err(Stop::Nothing(id)) };
        if rows == 0 {
            let g = self.inside(env, *table, at, depth, id)?;
            let x = self.element(env, *table, at, depth)?;
            let ghost h = larger(g@, x.fuel@);
            proof {
                inside_later(p, seen(p, env@, *table as int), *table as int, ints(at@), at@.len(), g@, h);
                assert(is_inside(p, env@, *table as int, ints(at@), h));
                element_later(p, env@, *table as int, ints(at@), x.fuel@, h);
            }
            return Ok(Found { around: x.around, exact: x.exact, fuel: Ghost(h) });
        }
        if at.len() < places.len() { return Err(Stop::Nothing(id)); }
        let (to, f) = self.target(env, places, rows - 1, depth)?;
        let mut is_here = true;
        for k in 0..to.len()
            invariant
                to@.len() == places@.len(), at@.len() >= places@.len(),
                is_here == (forall|i: int| 0 <= i < k ==> to@[i] == at@[i]),
        {
            if to[k] != at[k] { is_here = false; }
        }
        let ghost n = places@.len() as int;
        let ghost mut g = 0nat;
        let x = if is_here {
            assert(ints(to@) == ints(at@).take(n));
            let mut there: Vec<u64> = Vec::new();
            there.push(rows - 1);
            for k in places.len()..at.len()
                invariant
                    places@.len() <= at@.len(), n == places@.len(), rows > 0,
                    ints(there@) == seq![rows - 1] + ints(at@).skip(n).take(k - n),
            {
                let ghost before = there@;
                there.push(at[k]);
                assert(ints(there@) == ints(before).push(at@[k as int] as int));
                assert(ints(at@).skip(n).take(k + 1 - n) == ints(at@).skip(n).take(k - n).push(at@[k as int] as int));
                assert(ints(there@) == seq![rows - 1] + ints(at@).skip(n).take(k + 1 - n));
            }
            assert(ints(at@).skip(n).take(at@.len() - n) == ints(at@).skip(n));
            let inside = self.inside(env, *by, &there, depth, id)?;
            proof { g = inside@; }
            assert(ints(there@) == seq![rows - 1] + ints(at@).skip(n));
            self.element(env, *by, &there, depth)?
        } else {
            proof {
                let i = choose|i: int| 0 <= i < to@.len() && to@[i] != at@[i];
                assert(ints(to@)[i] != ints(at@).take(n)[i]);
            }
            self.written(env, id, at, rows - 1, depth)?
        };
        let ghost h = larger(larger(f@, g), x.fuel@);
        proof {
            let there = seq![rows - 1] + ints(at@).skip(n);
            inside_later(p, seen(p, env@, *by as int), *by as int, there, there.len(), g, h);
            if is_here { assert(is_inside(p, env@, *by as int, there, h)); }
            target_later(p, env@, places@, rows - 1, places@.len(), f@, h);
            element_later(p, env@, *by as int, seq![rows - 1] + ints(at@).skip(n), x.fuel@, h);
            written_later(p, env@, id as int, ints(at@), (rows - 1) as nat, x.fuel@, h);
        }
        Ok(Found { around: x.around, exact: x.exact, fuel: Ghost(h) })
    }
}

proof fn whole_later(p: &Program, env: Places, id: int, n: int, f: nat, g: nat)
    requires f <= g, value(p, env, id, f) matches Some(v) && as_whole(v) == Some(n),
    ensures value(p, env, id, g) matches Some(v) && as_whole(v) == Some(n),
{
    value_later(p, env, id, f, g);
}

proof fn rank_stops(sizes: Seq<u64>, at: Seq<int>, k: nat, n: nat)
    requires k <= n, rank(sizes, at, k) is None,
    ensures rank(sizes, at, n) is None,
    decreases n,
{
    if k < n { rank_stops(sizes, at, k, (n - 1) as nat); }
}

fn rank_of(sizes: &Vec<u64>, at: &Vec<u64>) -> (r: Option<usize>)
    requires sizes@.len() == at@.len(),
    ensures match r {
        Some(r) => rank(sizes@, ints(at@), at@.len()) == Some(r as int),
        None => rank(sizes@, ints(at@), at@.len()) is None,
    },
{
    let mut r: usize = 0;
    for k in 0..at.len()
        invariant sizes@.len() == at@.len(), rank(sizes@, ints(at@), k as nat) == Some(r as int),
    {
        if at[k] >= sizes[k] {
            proof { rank_stops(sizes@, ints(at@), (k + 1) as nat, at@.len()); }
            return None;
        }
        let size = sizes[k] as usize;
        if size as u64 != sizes[k] { crate::natural::broken(); }
        r = match r.checked_mul(size) { Some(x) => x, None => crate::natural::broken() };
        r = match r.checked_add(at[k] as usize) { Some(x) => x, None => crate::natural::broken() };
    }
    Some(r)
}

/// Where a value is kept. A wrong answer only makes it be calculated again.
#[verifier::external_body]
fn guessed_bucket(env: &Env, id: usize, count: usize) -> usize {
    let start = id as u64;
    let all = env.all.iter().fold(start, |all, &(i, x)| (all ^ x.wrapping_add((i as u64) << 32)).wrapping_mul(0x9e37_79b9_7f4a_7c15).rotate_left(29));
    (all % count as u64) as usize
}

} // verus!
