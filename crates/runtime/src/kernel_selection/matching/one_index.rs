//! Two indices that follow each other can count as one.
//!
//! For k under m and i under n, the place k n + i takes each value under m n once. So one index p can stand for both: k is
//! the quotient of p by n, i is what is left, and k n + i is p itself. A sum of sums is then one long sum, and a table with
//! many directions is a table of rows.

use crate::kernel_selection::matching::graph::{Inside, Name, Op, Shape};
use std::collections::HashMap;
use trognon_user_program::{Id, One, Two};

/// What each part became, by the address of what it is made of. A part that a writing has many times is changed once, and stays
/// shared: written out each time, it can be too large for any memory. The part is kept, so that nothing else gets this address.
#[derive(Default)]
pub struct Done(HashMap<(*const Inside<Id>, Op<Id>), (Shape<Id>, Option<Shape<Id>>)>);
impl Done {
    fn get(&self, x: &Shape<Id>) -> Option<Option<Shape<Id>>> {
        let Shape::Node { op, bound, args } = x else { return None };
        let (same, new) = self.0.get(&(args.as_ptr(), *op))?;
        matches!(same, Shape::Node { bound: b, args: a, .. } if b == bound && a.len() == args.len()).then(|| new.clone())
    }
    fn keep(&mut self, x: &Shape<Id>, new: Option<Shape<Id>>) {
        if let Shape::Node { op, args, .. } = x
            && !args.is_empty()
        {
            self.0.insert((args.as_ptr(), *op), (x.clone(), new));
        }
    }
}

/// The place of `inner` in the group `outer`, when each group has `each` places.
pub fn place(outer: Shape<Id>, each: Shape<Id>, inner: Shape<Id>) -> Shape<Id> {
    Shape::node(Two::Add, vec![Shape::node(Two::Multiply, vec![outer, each]), inner])
}

/// An index that stands for two others.
pub struct Joined {
    pub name: Name,
    pub outer: Name,
    pub inner: Name,
    /// How far the inner one goes.
    each: Shape<Id>,
}

struct Sum<'a> {
    step: Name,
    before: Name,
    count: &'a Shape<Id>,
    term: &'a Shape<Id>,
}
fn sum(x: &Shape<Id>) -> Option<Sum<'_>> {
    let Shape::Node { op: Op::Recursion, bound, args } = x else { return None };
    let ([step, before], [Inside::Shape(count), Inside::Shape(first), Inside::Shape(next)]) = (&bound[..], &args[..]) else { return None };
    let is_before = |x: &Shape<Id>| matches!(x, Shape::Node { op: Op::Before, args, .. } if args[..] == [Inside::Name(*before)]);
    let [a, b] = next.sides(Two::Add)?;
    let term = if is_before(a) { b } else if is_before(b) { a } else { return None };
    (first.number() == Some(0.0) && !term.names(*before)).then_some(Sum { step: *step, before: *before, count, term })
}

impl Joined {
    /// What stands for the outer index, then for the inner one.
    pub fn both(&self) -> [Shape<Id>; 2] {
        [self.outer, self.inner].map(|x| self.put_in(&Shape::index(x), &mut Done::default()))
    }
    /// The same writing, where this index stands for the two others. `done` serves for this index only.
    pub fn put_in(&self, x: &Shape<Id>, done: &mut Done) -> Shape<Id> {
        self.changed(x, done).unwrap_or_else(|| x.clone())
    }
    /// None when nothing changes, so that the parts that several writings share stay shared.
    fn changed(&self, x: &Shape<Id>, done: &mut Done) -> Option<Shape<Id>> {
        if let Some(new) = done.get(x) {
            return new;
        }
        let new = self.changed_once(x, done);
        done.keep(x, new.clone());
        new
    }
    fn changed_once(&self, x: &Shape<Id>, done: &mut Done) -> Option<Shape<Id>> {
        let is_place = |x: &Shape<Id>| {
            let (outer, inner) = (Shape::index(self.outer), Shape::index(self.inner));
            let is_far = |x: &Shape<Id>| x.sides(Two::Multiply).is_some_and(|[a, b]| (*a == outer && *b == self.each) || (*a == self.each && *b == outer));
            x.sides(Two::Add).is_some_and(|[a, b]| (is_far(a) && *b == inner) || (is_far(b) && *a == inner))
        };
        if is_place(x) {
            return Some(Shape::index(self.name));
        }
        let Shape::Node { op, bound, args } = x else { return None };
        let quotient = || Shape::node(One::Floor, vec![Shape::node(Two::Divide, vec![Shape::index(self.name), self.each.clone()])]);
        match (op, &args[..]) {
            (Op::Index, [Inside::Name(x)]) if *x == self.outer => Some(quotient()),
            (Op::Index, [Inside::Name(x)]) if *x == self.inner => {
                Some(Shape::node(Two::Subtract, vec![Shape::index(self.name), Shape::node(Two::Multiply, vec![self.each.clone(), quotient()])]))
            }
            _ => {
                let new: Vec<Option<Shape<Id>>> = args.iter().map(|x| if let Inside::Shape(x) = x { self.changed(x, done) } else { None }).collect();
                if new.iter().all(Option::is_none) {
                    return None;
                }
                let args = args.iter().zip(new).map(|(x, new)| new.map_or_else(|| x.clone(), Inside::Shape)).collect();
                Some(Shape::Node { op: *op, bound: bound.clone(), args })
            }
        }
    }
}

/// The writing with one sum for each sum of sums, and the indices that it has now. `next` is a name that nothing has yet.
/// None when there is no sum of sums.
pub fn one_sum(x: &Shape<Id>, next: &mut Name) -> Option<(Shape<Id>, Vec<Joined>)> {
    fn of(x: &Shape<Id>, next: &mut Name, all: &mut Vec<Joined>, done: &mut Done) -> Shape<Id> {
        if let Some(new) = done.get(x) {
            return new.unwrap_or_else(|| x.clone());
        }
        let new = joined(x, next, all, done);
        done.keep(x, Some(new.clone()));
        new
    }
    fn joined(x: &Shape<Id>, next: &mut Name, all: &mut Vec<Joined>, done: &mut Done) -> Shape<Id> {
        let Shape::Node { op, bound, args } = x else { return x.clone() };
        let new: Vec<Inside<Id>> = args.iter().map(|x| if let Inside::Shape(x) = x { Inside::Shape(of(x, next, all, done)) } else { x.clone() }).collect();
        // What did not change stays shared.
        let is_new = |(x, new): (&Inside<Id>, &Inside<Id>)| matches!((x, new), (Inside::Shape(Shape::Node { args: a, .. }), Inside::Shape(Shape::Node { args: b, .. })) if !std::sync::Arc::ptr_eq(a, b));
        let args = if args.iter().zip(&new).any(is_new) { new.into() } else { args.clone() };
        let x = Shape::Node { op: *op, bound: bound.clone(), args };
        let Some(outer) = sum(&x) else { return x };
        let Some(inner) = sum(outer.term).filter(|y| !y.count.names(outer.step)) else { return x };
        let joined = Joined { name: *next, outer: outer.step, inner: inner.step, each: inner.count.clone() };
        *next += 1;
        let count = match (outer.count.number(), inner.count.number()) {
            // A real of 64 bits holds each whole number up to 2^53, and nobody waits for a sum of more terms than this.
            (Some(a), Some(b)) => Shape::node(a * b, vec![]),
            _ => Shape::node(Two::Multiply, vec![outer.count.clone(), inner.count.clone()]),
        };
        let before = Shape::before(inner.before);
        let term = Shape::node(Two::Add, vec![before, joined.put_in(inner.term, &mut Done::default())]);
        let args = [count, Shape::node(0.0, vec![]), term].map(Inside::Shape).into();
        let new = Shape::Node { op: Op::Recursion, bound: vec![joined.name, inner.before], args };
        all.push(joined);
        new
    }
    let mut all = vec![];
    let x = of(x, next, &mut all, &mut Done::default());
    (!all.is_empty()).then_some((x, all))
}
