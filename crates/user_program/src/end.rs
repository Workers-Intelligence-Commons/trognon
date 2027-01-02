//! Looks at a whole program, and finds what is known of each step before any run.

use std::collections::{BTreeSet, HashMap};

use crate::{
    Format, Id, Kind, Known, Mistake, One, Program, Range, Set, Size, Step, Two, Writing, Wrong, Written, circles,
    kind,
};

pub fn is_along_runs(steps: &[Step], id: Id) -> bool {
    match steps[id.at()] {
        Step::Index { limit } => matches!(steps[limit.at()], Step::Runs),
        Step::Before { index, .. } => is_along_runs(steps, index),
        _ => false,
    }
}

pub fn end(writing: Writing) -> Result<Program, Mistake> {
    let Writing {
        steps,
        places,
        mistake,
        ..
    } = writing;
    if let Some(mistake) = mistake {
        return Err(mistake);
    }
    let refuse = |i: usize, wrong| {
        Err(Mistake {
            place: places[i].clone(),
            wrong,
        })
    };
    if let Some(i) = steps
        .iter()
        .position(|s| matches!(s, Step::Before { next: None, .. }))
    {
        return refuse(i, Wrong::NextMissing);
    }
    let sizes = sizes(&steps);
    for (i, step) in steps.iter().enumerate() {
        if let Some(wrong) = wrong_shape(&steps, step, &sizes) {
            return refuse(i, wrong);
        }
    }
    if let Some(id) = circles::endless(&steps) {
        return refuse(id.at(), Wrong::NeverEnds);
    }
    let free = free(&steps);
    // What the numbers of a constant and what a calculation is made of say changes no format and refuses no program: only what
    // goes in does (ADR 0051, ADR 0057). It serves to know that a place is inside of a table.
    let written = written(&steps);
    let (values, close) = (values(&steps, &written, false), values(&steps, &written, true));
    for (i, step) in steps.iter().enumerate() {
        if let Some(wrong) = wrong_table(&steps, step, &free).or_else(|| wrong_value(&steps, step, &sizes, &values)) {
            return refuse(i, wrong);
        }
    }
    let formats: Vec<_> = steps.iter().zip(&values).map(|(step, x)| format(step, x, &values)).collect();
    let known = values
        .into_iter()
        .zip(sizes)
        .zip(free)
        .zip(formats)
        .zip(close)
        .zip(written)
        .map(|(((((value, sizes), free), format), close), written)| Known {
            kind: value.kind,
            format,
            range: close.range,
            sizes,
            free,
            written,
        })
        .collect();
    Ok(Program {
        steps,
        known,
        places,
        inside: Default::default(),
    })
}

/// For each step, the first one that is written the same way.
fn written(steps: &[Step]) -> Vec<Written> {
    #[derive(PartialEq, Eq, Hash)]
    enum Form {
        Number(u64),
        One(One, Written),
        Two(Two, Written, Written),
    }
    let (mut all, mut known) = (Vec::<Written>::with_capacity(steps.len()), HashMap::new());
    for (i, step) in steps.iter().enumerate() {
        let (of, mine) = (|x: &Id| all[x.at()], Written(Id(i as u32)));
        let form = match step {
            // 0 and -0 are the same number.
            Step::Number(x) => Some(Form::Number((x + 0.0).to_bits())),
            Step::One(what, a) => Some(Form::One(*what, of(a))),
            Step::Two(what, a, b) => Some(Form::Two(*what, of(a), of(b))),
            _ => None,
        };
        all.push(match (form, step) {
            (Some(form), _) => *known.entry(form).or_insert(mine),
            (None, Step::SizeOf { index }) if let Step::Index { limit } = &steps[index.at()] => of(limit),
            _ => mine,
        });
    }
    all
}

/// Calculates one thing for each step from those of the steps that it uses, again and again until
/// nothing changes, because the next value of a recursion comes after it.
fn settle<T: PartialEq>(steps: &[Step], mut all: Vec<T>, of: impl Fn(&[T], usize) -> T) -> Vec<T> {
    loop {
        let mut is_changed = false;
        for i in 0..steps.len() {
            let new = of(&all, i);
            is_changed |= new != all[i];
            all[i] = new;
        }
        if !is_changed {
            return all;
        }
    }
}

fn sizes(steps: &[Step]) -> Vec<Vec<Size>> {
    let all = settle(
        steps,
        vec![None; steps.len()],
        |all: &[Option<Vec<Size>>], i| match &steps[i] {
            Step::Before { next, .. } if is_along_runs(steps, Id(i as u32)) => {
                next.and_then(|next| {
                    if next.at() == i {
                        Some(vec![])
                    } else {
                        all[next.at()].clone()
                    }
                })
            }
            Step::ForAll { indices, .. } => Some(
                indices
                    .iter()
                    .map(|index| match steps[index.at()] {
                        Step::Index { limit } if matches!(steps[limit.at()], Step::Runs) => {
                            Size::Endless
                        }
                        Step::Index { limit } => Size::Of(limit),
                        _ => unreachable!("the writing puts only indices here"),
                    })
                    .collect(),
            ),
            Step::Given { sizes, .. } | Step::Constant { sizes, .. } => {
                Some(sizes.iter().map(|&x| Size::Of(x)).collect())
            }
            Step::Copy { of, .. } => all[of.at()].clone(),
            Step::Replace { table, by, places } => all[table.at()].clone().or_else(|| {
                let rest = all[by.at()].iter().flatten().skip(1).copied();
                Some(places.iter().map(|_| Size::Endless).chain(rest).collect())
            }),
            _ => Some(vec![]),
        },
    );
    all.into_iter().map(Option::unwrap_or_default).collect()
}

fn wrong_shape(steps: &[Step], step: &Step, sizes: &[Vec<Size>]) -> Option<Wrong> {
    let rank = |x: &Id| sizes[x.at()].len();
    match step {
        Step::At { table, places } if rank(table) != places.len() => {
            return Some(Wrong::WrongPlaces {
                given: places.len(),
                needed: rank(table),
            });
        }
        Step::At { places, .. } => places.iter().any(|x| rank(x) > 0),
        Step::Replace { table, by, places } => {
            let is_right = rank(by) > 0 && rank(table) + 1 == places.len() + rank(by);
            return (!is_right).then_some(Wrong::WrongShape);
        }
        Step::Before {
            index,
            start,
            next: Some(next),
        } if is_along_runs(steps, *index) => {
            let is_right = rank(start) == 0 || rank(start) == rank(next);
            return (!is_right).then_some(Wrong::NextOfAnotherShape);
        }
        Step::Copy { .. } => false,
        _ => step.uses().iter().any(|x| rank(x) > 0),
    }
    .then_some(Wrong::TableAsNumber)
}

fn free(steps: &[Step]) -> Vec<Vec<Id>> {
    settle(steps, vec![vec![]; steps.len()], |all: &[Vec<Id>], i| {
        let mut found: Vec<Id> = vec![];
        let mut add = |x: Id, without: &[Id]| {
            found.extend(all[x.at()].iter().filter(|i| !without.contains(i)));
        };
        let limit = |index: Id| match steps[index.at()] {
            Step::Index { limit } => limit,
            _ => unreachable!("the writing puts only indices here"),
        };
        match &steps[i] {
            Step::Index { limit } if matches!(steps[limit.at()], Step::Runs) => {}
            Step::Index { .. } => found.push(Id(i as u32)),
            Step::SizeOf { index } => add(limit(*index), &[]),
            Step::Last { before } => {
                if let Step::Before { index, .. } = steps[before.at()] {
                    add(*before, &[index]);
                    add(limit(index), &[index]);
                }
            }
            // What was kept does not depend on what the run before had as indices.
            Step::Before { start, index, .. } if is_along_runs(steps, *index) => add(*start, &[]),
            Step::ForAll { value, indices } => {
                add(*value, indices);
                indices.iter().for_each(|&index| add(limit(index), indices));
            }
            step => step.uses().into_iter().for_each(|x| add(x, &[])),
        }
        found.sort_unstable();
        found.dedup();
        found
    })
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Value {
    kind: Kind,
    pub(crate) range: Range,
    /// It is calculated only from numbers written in the program, so nobody gave it a format.
    is_written: bool,
}

impl Value {
    /// A step whose kind is known, in this range.
    pub(crate) fn of(kind: Kind, range: Range) -> Value {
        Value { kind, range, is_written: false }
    }
    fn whole(range: Range) -> Value {
        Value {
            kind: Kind::Whole,
            range,
            is_written: false,
        }
    }
    fn parts(self) -> (Kind, Range, bool) {
        (self.kind, self.range, self.is_written)
    }
}

/// The value of each step. When `is_close`, their ranges also follow from what the steps are made of together.
fn values(steps: &[Step], written: &[Written], is_close: bool) -> Vec<Value> {
    let of = |all: &[Option<Value>], i: usize| {
        let of = |x: Id| all[x.at()];
        match &steps[i] {
            Step::Number(x) if x.is_finite() && *x == x.floor() => Some(Value {
                is_written: true,
                ..Value::whole(Range::only(*x))
            }),
            Step::Number(x) => Some(Value {
                kind: Kind::Written,
                range: Range::only(*x),
                is_written: true,
            }),
            Step::AtMost(most) => Some(Value::whole(Range::new(0.0, *most as f64))),
            Step::Runs => Some(Value::whole(Range::new(0.0, f64::INFINITY))),
            Step::Index { limit } => {
                let limit = of(*limit)?;
                Some(Value::whole(Range::new(
                    0.0,
                    (limit.range.high - 1.0).max(0.0),
                )))
            }
            Step::SizeOf { index } => match steps[index.at()] {
                Step::Index { limit } => Some(Value {
                    is_written: false,
                    ..of(limit)?
                }),
                _ => unreachable!("the writing puts only indices here"),
            },
            Step::One(what, a) => {
                of(*a)?;
                Some(one_of(steps, *what, *a, &mut |x| of(x).expect("what it is made of is known")))
            }
            Step::Two(what, a, b) => {
                let (x, y) = (of(*a)?, of(*b)?);
                if !is_close {
                    return Some(two(*what, x, y));
                }
                Some(two_of(steps, |x| written[x.at()], *what, (*a, *b), &mut |x| of(x).expect("what it is made of is known")))
            }
            Step::If { yes, no, .. } => match (of(*yes), of(*no)) {
                (Some(a), Some(b)) => Some(either(a, b)),
                (a, b) => a.or(b),
            },
            Step::Before { start, next, .. } => {
                let start = Value {
                    is_written: false,
                    ..of(*start)?
                };
                let Some(next) = next.and_then(of) else {
                    return Some(start);
                };
                let mut new = either(start, next);
                new.is_written = false;
                // A range that still grows after a turn has no limit that we know.
                if let Some(old) = of(Id(i as u32)) {
                    if new.range.low < old.range.low {
                        new.range.low = f64::NEG_INFINITY;
                    }
                    if new.range.high > old.range.high {
                        new.range.high = f64::INFINITY;
                    }
                    new.range = new.range.with(old.range);
                }
                Some(new)
            }
            Step::Last { before: x } | Step::At { table: x, .. } => of(*x),
            Step::ForAll { value: x, .. } | Step::Copy { of: x, .. } => of(*x),
            Step::Constant { range: Some(range), .. } if is_close => Some(Value::whole(*range)),
            Step::Given { set, .. } | Step::Constant { set, .. } => Some(match set {
                Set::Natural => Value::whole(Range::new(0.0, u32::MAX as f64)),
                Set::Real(format) => Value {
                    kind: Kind::Real(*format),
                    range: Range::ALL,
                    is_written: false,
                },
            }),
            Step::Replace { table, by, .. } => match (of(*table), of(*by)) {
                (Some(a), Some(b)) => Some(either(a, b)),
                (a, b) => a.or(b),
            },
        }
    };
    // None until something is known, which happens only inside a recursion.
    let mut all = settle(steps, vec![None; steps.len()], of);
    if is_close {
        limit_by_turns(steps, &mut all, of);
    }
    all.into_iter()
        .map(|x| {
            x.unwrap_or(Value {
                kind: Kind::Written,
                range: Range::ALL,
                is_written: false,
            })
        })
        .collect()
}

/// Gives a limit to each recursion that has none, when it adds at most so much at each turn, because the number of its turns has a
/// limit. A count of 256 conditions, for example, is at most 256. What follows from these recursions gets its limit too.
fn limit_by_turns(steps: &[Step], all: &mut [Option<Value>], of: impl Fn(&[Option<Value>], usize) -> Option<Value>) {
    // Only a recursion can use what comes after it, and each one gets its limits once, so this ends.
    loop {
        let mut is_changed = false;
        for i in 0..steps.len() {
            let Some(old) = all[i] else { continue };
            let new = match &steps[i] {
                Step::Before { index, start, next: Some(next) } if old.kind == Kind::Whole && !old.range.is_exact() => {
                    after_all_turns(steps, all, Id(i as u32), (*index, *start, *next))
                }
                Step::Before { .. } => None,
                _ => of(all, i).map(|x| x.range),
            };
            // Both are right, so the number is in both.
            let Some(new) = new.map(|x| Range::new(x.low.max(old.range.low), x.high.min(old.range.high))) else { continue };
            if new != old.range && new.low <= new.high {
                all[i] = Some(Value { range: new, ..old });
                is_changed = true;
            }
        }
        if !is_changed {
            return;
        }
    }
}

/// The range of a recursion on whole numbers from what each turn adds to it. None when a turn does something else than adding, or
/// when hardware could round the result.
fn after_all_turns(steps: &[Step], all: &[Option<Value>], before: Id, (index, start, next): (Id, Id, Id)) -> Option<Range> {
    let range = |x: Id| all[x.at()].filter(|x| x.kind == Kind::Whole).map(|x| x.range);
    let Step::Index { limit } = steps[index.at()] else { return None };
    let turns = range(limit)?.high;
    // The steps that can pass the value on, each one after those that it uses.
    let (mut left, mut passing) = (vec![next], BTreeSet::new());
    while let Some(id) = left.pop() {
        if id > before && passing.insert(id) {
            match steps[id.at()] {
                Step::Two(Two::Add, a, b) | Step::If { yes: a, no: b, .. } => left.extend([a, b]),
                Step::Two(Two::Subtract, a, _) => left.push(a),
                _ => {}
            }
        }
    }
    // What each of them adds to the value before the turn.
    let mut added = HashMap::from([(before, Range::only(0.0))]);
    for id in passing {
        let there = |x: Id| added.get(&x).copied();
        let plus = |a: Id, b: Id| Some(corners(Two::Add, there(a)?, range(b)?)).filter(|x| x.is_exact());
        let mine = match steps[id.at()] {
            Step::Two(Two::Add, a, b) => plus(a, b).or_else(|| plus(b, a)),
            Step::Two(Two::Subtract, a, b) => there(a).zip(range(b)).map(|(x, y)| corners(Two::Subtract, x, y)),
            Step::If { yes, no, .. } => there(yes).zip(there(no)).map(|(x, y)| x.with(y)),
            _ => None,
        };
        added.extend(mine.map(|x| (id, x)));
    }
    let (start, each) = (range(start)?, added.get(&next)?);
    let found = Range::new(start.low + (turns * each.low).min(0.0), start.high + (turns * each.high).max(0.0));
    found.is_exact().then_some(found)
}

fn format(step: &Step, x: &Value, values: &[Value]) -> Format {
    match (step, x.kind) {
        (Step::Two(Two::Less | Two::Equal, a, b), _) => {
            kind::result(&[values[a.at()].parts(), values[b.at()].parts()])
        }
        (_, Kind::Real(format)) => format,
        _ => Format::Real32,
    }
}

/// The value of two steps together, by what they are made of when this says more than their ranges. Nothing is said of a quotient,
/// because hardware rounds it.
pub(crate) fn two_of(steps: &[Step], written: impl Fn(Id) -> Written, what: Two, (a, b): (Id, Id), of: &mut impl FnMut(Id) -> Value) -> Value {
    let mut found = two(what, of(a), of(b));
    if let (Two::Subtract, Some(by)) = (what, divided_by(steps, written, a, b)) {
        found.range = remainder(of(a), of(by)).unwrap_or(found.range);
    }
    if what == Two::Divide {
        found.range = Range::ALL;
    }
    found
}

/// The value of one of these on a step, by what this step is made of when this says more than its range. The whole part of a
/// quotient is calculated without rounding the quotient first, so only here is something known of its range.
pub(crate) fn one_of(steps: &[Step], what: One, a: Id, of: &mut impl FnMut(Id) -> Value) -> Value {
    let mut found = one(what, of(a));
    if let (One::Floor, Step::Two(Two::Divide, x, y)) = (what, &steps[a.at()]) {
        let (x, y) = (of(*x), of(*y));
        if x.kind == Kind::Whole && y.kind == Kind::Whole && y.range.low > 0.0 && x.range.is_exact() {
            let all = corners(Two::Divide, x.range, y.range);
            found.range = Range::new(all.low.floor(), all.high.floor());
        }
    }
    found
}

/// The step d when b is d floor(a / d), so that a - b is what is left of a.
fn divided_by(steps: &[Step], written: impl Fn(Id) -> Written, a: Id, b: Id) -> Option<Id> {
    let Step::Two(Two::Multiply, x, y) = steps[b.at()] else {
        return None;
    };
    [(x, y), (y, x)].into_iter().find_map(|(by, quotient)| {
        let Step::One(One::Floor, inside) = steps[quotient.at()] else {
            return None;
        };
        let Step::Two(Two::Divide, of, d) = steps[inside.at()] else {
            return None;
        };
        (written(of) == written(a) && written(d) == written(by)).then_some(by)
    })
}

/// The range of a - d floor(a / d), for whole numbers and a d that is never 0. Rounding a larger one can move it out.
fn remainder(a: Value, d: Value) -> Option<Range> {
    let is_right = a.kind == Kind::Whole && d.kind == Kind::Whole && a.range.low >= 0.0 && d.range.low > 0.0 && a.range.is_exact();
    is_right.then(|| Range::new(0.0, (d.range.high - 1.0).min(a.range.high)))
}

fn either(a: Value, b: Value) -> Value {
    Value {
        kind: kind::passing(a.parts(), b.parts()),
        range: a.range.with(b.range),
        is_written: a.is_written && b.is_written,
    }
}

/// A result that is not whole. Rounding can move it, so nothing is said of its range.
fn real(all: &[Value]) -> Value {
    let is_written = all.iter().all(|x| x.is_written);
    let parts: Vec<_> = all.iter().map(|x| x.parts()).collect();
    let kind = if is_written {
        Kind::Written
    } else {
        Kind::Real(kind::result(&parts))
    };
    Value {
        kind,
        range: Range::ALL,
        is_written,
    }
}

pub(crate) fn one(what: One, a: Value) -> Value {
    match what {
        One::Floor => Value {
            kind: Kind::Whole,
            range: Range::new(a.range.low.floor(), a.range.high.floor()),
            is_written: a.is_written,
        },
        One::Exp | One::Log | One::Sin | One::Cos => real(&[a]),
    }
}

/// The range of what goes only up or only down with each of the two.
fn corners(what: Two, x: Range, y: Range) -> Range {
    let all = [(x.low, y.low), (x.low, y.high), (x.high, y.low), (x.high, y.high)].map(|(x, y)| what.of(x, y));
    if all.iter().any(|x| x.is_nan()) {
        return Range::ALL;
    }
    all.iter().fold(Range::only(all[0]), |found, &x| found.with(Range::only(x)))
}

fn two(what: Two, a: Value, b: Value) -> Value {
    let is_whole = a.kind == Kind::Whole && b.kind == Kind::Whole;
    let range = match what {
        Two::Less | Two::Equal => return Value::whole(Range::new(0.0, 1.0)),
        // By the maths. The format of what follows comes from it.
        Two::Divide if is_whole && b.range.low > 0.0 => {
            return Value { range: corners(what, a.range, b.range), ..real(&[a, b]) };
        }
        _ if !is_whole => return real(&[a, b]),
        Two::Divide => return real(&[a, b]),
        Two::Add | Two::Subtract | Two::Multiply => corners(what, a.range, b.range),
    };
    Value {
        kind: Kind::Whole,
        range,
        is_written: a.is_written && b.is_written,
    }
}

fn wrong_table(steps: &[Step], step: &Step, free: &[Vec<Id>]) -> Option<Wrong> {
    let Step::ForAll { indices, .. } = step else { return None };
    indices.iter().find_map(|index| {
        let Step::Index { limit } = steps[index.at()] else { return None };
        if matches!(steps[limit.at()], Step::Runs) {
            return Some(Wrong::TableOfAllRuns);
        }
        free[limit.at()].iter().any(|x| indices.contains(x)).then_some(Wrong::SizeOfItsOwnIndex)
    })
}

fn wrong_value(
    steps: &[Step],
    step: &Step,
    sizes: &[Vec<Size>],
    values: &[Value],
) -> Option<Wrong> {
    let outside = |table: Id, places: &[Id]| {
        places
            .iter()
            .zip(&sizes[table.at()])
            .find_map(|(place, size)| {
                let place = values[place.at()].range;
                let Size::Of(size) = size else { return None };
                let size = values[size.at()].range.high;
                // Some of the places can be inside, and a condition can keep the others from being read.
                (place.low >= size || place.high < 0.0).then_some(Wrong::Outside {
                    lowest: place.low,
                    highest: place.high,
                    size,
                })
            })
    };
    match step {
        Step::Index { limit } => {
            let is_size =
                values[limit.at()].kind == Kind::Whole || matches!(steps[limit.at()], Step::Runs);
            (!is_size).then_some(Wrong::NotASize)
        }
        Step::At { table, places } | Step::Replace { table, places, .. } => {
            if places.iter().any(|x| values[x.at()].kind != Kind::Whole) {
                return Some(Wrong::PlaceNotWhole);
            }
            outside(*table, places)
        }
        _ => None,
    }
}
