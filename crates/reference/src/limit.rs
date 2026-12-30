//! How far from the exact result the hardware can be (ADR 0056).
//!
//! The errors of the basic operations are followed along the maths of the program. This part is not proved.
//! It calculates in f64, whose own error is hundreds of millions of times smaller than those it follows.

use crate::{
    program::{Calculation, Env, Stop},
    run::{Table, start_of},
    value::Around,
};
use std::collections::HashMap;
use trognon_user_program::{Format, Id, Kind, One, Program, Size, Step, Two};

/// The error of an operation is at most `relative` × |result| + `absolute`.
#[derive(Debug, Clone, Copy)]
pub struct Error {
    pub relative: f64,
    pub absolute: f64,
}

/// How far a number of the hardware can be from the exact one.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Allowed {
    pub error: f64,
    /// Whether the number can be too large for its format, so that the hardware can give this infinity.
    pub infinity: bool,
    pub minus_infinity: bool,
}

impl Allowed {
    pub const EXACT: Allowed = Allowed { error: 0.0, infinity: false, minus_infinity: false };
    fn only(error: f64) -> Allowed {
        Allowed { error, infinity: false, minus_infinity: false }
    }
    /// The error for a calculation that goes on from this number. It follows no infinity.
    fn going_on(self) -> f64 {
        if self.infinity || self.minus_infinity { ANYTHING } else { self.error }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum What {
    /// Write a number in a format.
    Round,
    One(One),
    Two(Two),
}

/// What the vendor of the hardware announces, or what the format gives.
pub trait Hardware {
    /// The error of an operation whose first number is `x`.
    fn error(&self, what: What, format: Format, x: f64) -> Error;
}

/// The value as an f64, close enough to follow an error.
pub fn near(x: &Around) -> f64 {
    match x {
        // A number too large for an f64 is still not infinite.
        Around::Real(b) => b.low.to_f64().clamp(-f64::MAX, f64::MAX),
        Around::Zero(is_negative) => if *is_negative { -0.0 } else { 0.0 },
        Around::Infinity => f64::INFINITY,
        Around::MinusInfinity => f64::NEG_INFINITY,
        Around::Nan => f64::NAN,
    }
}

pub struct Limits<'a> {
    hardware: &'a dyn Hardware,
    program: &'a Program,
    /// What the run before left.
    kept: &'a HashMap<Id, Table>,
    /// The tables that count as exact.
    taken: &'a HashMap<Id, &'a Table>,
    deepest: u64,
    depth: u64,
    found: HashMap<(Id, Places), Allowed>,
    terms: HashMap<Id, Option<Id>>,
}

/// Where each index is, in the order of the indices.
type Places = Vec<(usize, u64)>;
/// An error that is not finite: the hardware can give anything.
const ANYTHING: f64 = f64::INFINITY;

fn with(places: &Places, index: Id, at: u64) -> Places {
    let mut all: Places = places.iter().copied().filter(|x| x.0 != index.at()).collect();
    all.push((index.at(), at));
    all.sort_unstable();
    all
}

impl<'a> Limits<'a> {
    pub fn new(hardware: &'a dyn Hardware, program: &'a Program, kept: &'a HashMap<Id, Table>, taken: &'a HashMap<Id, &'a Table>, deepest: u64) -> Self {
        Limits { hardware, program, kept, taken, deepest, depth: 0, found: HashMap::new(), terms: HashMap::new() }
    }

    fn natural(&self, what: What, format: Format, x: f64, result: f64) -> f64 {
        let error = self.hardware.error(what, format, x);
        error.relative * result.abs() + error.absolute
    }

    /// The error once the result is written in its format. A result that can be too large for it becomes infinite.
    fn written(&self, what: What, format: Format, x: f64, result: f64, carried: f64) -> Allowed {
        if carried == ANYTHING {
            return Allowed::only(ANYTHING);
        }
        let error = carried + self.natural(what, format, x, result.abs() + carried);
        let largest = format.largest();
        Allowed { error, infinity: result + error > largest, minus_infinity: result - error < -largest }
    }

    /// The error of a number that goes into a step calculated in this format.
    fn going_in(&self, id: Id, x: f64, error: f64, format: Format) -> Allowed {
        let is_exact = match self.program.known(id).kind {
            Kind::Real(_) => true,
            Kind::Whole => x.abs() <= 2f64.powi(format.digits() as i32),
            Kind::Written => false,
        };
        if is_exact || !x.is_finite() { Allowed::only(error) } else { self.written(What::Round, format, x, x, error) }
    }

    /// The error of a value that only passes through a step.
    fn passing(&self, to: Id, id: Id, x: f64, allowed: Allowed) -> Allowed {
        if allowed.going_on() == ANYTHING {
            return allowed;
        }
        let error = allowed.error;
        match self.program.known(to).kind {
            Kind::Real(format) => self.going_in(id, x, error, format),
            Kind::Whole | Kind::Written => allowed,
        }
    }

    fn exact(&self, c: &mut Calculation, places: &Places, id: Id) -> Result<f64, Stop> {
        Ok(near(&c.value(&Env { all: places.clone() }, id.at(), self.deepest)?.around))
    }

    fn exact_element(&self, c: &mut Calculation, places: &Places, id: Id, to: &[u64]) -> Result<f64, Stop> {
        Ok(near(&c.element(&Env { all: places.clone() }, id.at(), &to.to_vec(), self.deepest)?.around))
    }

    /// A value, and its error for the calculation that uses it.
    fn both(&mut self, c: &mut Calculation, places: &Places, id: Id) -> Result<(f64, f64), Stop> {
        Ok((self.exact(c, places, id)?, self.of(c, places, id)?.going_on()))
    }

    /// The error of a value that passes through the step `to`.
    fn passed(&mut self, c: &mut Calculation, places: &Places, to: Id, id: Id) -> Result<Allowed, Stop> {
        let (x, allowed) = (self.exact(c, places, id)?, self.of(c, places, id)?);
        Ok(self.passing(to, id, x, allowed))
    }

    /// The same for a number of a table.
    fn passed_element(&mut self, c: &mut Calculation, places: &Places, to: Id, id: Id, at: &[u64]) -> Result<Allowed, Stop> {
        let (x, allowed) = (self.exact_element(c, places, id, at)?, self.element(c, places, id, at)?);
        Ok(self.passing(to, id, x, allowed))
    }

    /// The largest error allowed for the value of a step.
    pub fn of(&mut self, c: &mut Calculation, places: &Places, id: Id) -> Result<Allowed, Stop> {
        let free = &self.program.known(id).free;
        let places: Places = places.iter().copied().filter(|x| free.iter().any(|i| i.at() == x.0)).collect();
        let key = (id, places);
        if let Some(&error) = self.found.get(&key) {
            return Ok(error);
        }
        if self.depth == self.deepest {
            return Err(Stop::TooDeep(id.at()));
        }
        self.depth += 1;
        let error = self.calculated(c, &key.1, id);
        self.depth -= 1;
        let error = error?;
        self.found.insert(key, error);
        Ok(error)
    }

    fn calculated(&mut self, c: &mut Calculation, places: &Places, id: Id) -> Result<Allowed, Stop> {
        let p = self.program;
        let format = p.known(id).format;
        Ok(match p.step(id) {
            Step::Number(_) | Step::AtMost(_) | Step::Runs | Step::Index { .. } | Step::SizeOf { .. } => Allowed::only(0.0),
            Step::One(One::Floor, a) => {
                // The whole part of a quotient of whole numbers is exact.
                if let Step::Two(Two::Divide, x, y) = p.step(*a)
                    && [x, y].iter().all(|x| p.known(**x).kind == Kind::Whole)
                {
                    let is_exact = self.of(c, places, *x)?.going_on() == 0.0 && self.of(c, places, *y)?.going_on() == 0.0;
                    return Ok(Allowed::only(if is_exact { 0.0 } else { ANYTHING }));
                }
                let (x, error) = self.both(c, places, *a)?;
                Allowed::only(if error == 0.0 || !x.is_finite() { error } else { (x + error).floor() - (x - error).floor() })
            }
            Step::One(what, a) => {
                let (x, error) = self.both(c, places, *a)?;
                let error = self.going_in(*a, x, error, format).going_on();
                let result = self.exact(c, places, id)?;
                if !x.is_finite() || !result.is_finite() {
                    return Ok(Allowed::only(if error == 0.0 { 0.0 } else { ANYTHING }));
                }
                let carried = match what {
                    One::Exp => result * error.exp_m1(),
                    One::Log if error < x => -(-error / x).ln_1p(),
                    One::Log => ANYTHING,
                    One::Sin | One::Cos => error.min(2.0),
                    One::Floor => unreachable!("done above"),
                };
                self.written(What::One(*what), format, x, result, carried)
            }
            Step::Two(what, a, b) => {
                let ((x, ex), (y, ey)) = (self.both(c, places, *a)?, self.both(c, places, *b)?);
                let (ex, ey) = (self.going_in(*a, x, ex, format).going_on(), self.going_in(*b, y, ey, format).going_on());
                let result = self.exact(c, places, id)?;
                if let Two::Less | Two::Equal = what {
                    let is_decided = ex + ey == 0.0 || (x - y).abs() > ex + ey || !x.is_finite() || !y.is_finite();
                    return Ok(Allowed::only(if is_decided && ex + ey < ANYTHING { 0.0 } else { 1.0 }));
                }
                if !(x.is_finite() && y.is_finite() && result.is_finite()) {
                    return Ok(Allowed::only(if ex + ey == 0.0 || self.stays(*what, (x, ex), (y, ey)) { 0.0 } else { ANYTHING }));
                }
                let carried = match what {
                    Two::Add | Two::Subtract => ex + ey,
                    Two::Multiply => product(x.abs(), ey) + product(y.abs(), ex) + product(ex, ey),
                    Two::Divide if ex + ey == 0.0 => 0.0,
                    Two::Divide if ey < y.abs() => (product(x.abs(), ey) / y.abs() + ex) / (y.abs() - ey),
                    _ => ANYTHING,
                };
                // Whole numbers are calculated exactly.
                if p.known(id).kind == Kind::Whole { Allowed::only(carried) } else { self.written(What::Two(*what), format, x, result, carried) }
            }
            Step::If { condition, yes, no } => {
                let (x, error) = match self.both(c, places, *condition) {
                    // The larger of two numbers that nothing tells apart: the hardware can take each of them.
                    Err(Stop::Undecided(at)) if at == condition.at() => (1.0, 1.0),
                    found => found?,
                };
                let (one, other) = if x == 0.0 { (*no, *yes) } else { (*yes, *no) };
                let chosen = self.passed(c, places, id, one)?;
                if error == 0.0 || x.abs() > error {
                    return Ok(chosen);
                }
                // The hardware can choose the other side.
                let y = self.exact(c, places, one)?;
                let far = self.exact(c, places, other).and_then(|z| Ok((z, self.passed(c, places, id, other)?)));
                Allowed::only(match far {
                    Ok((z, far)) if (z - y).is_finite() => chosen.going_on().max((z - y).abs() + far.going_on()),
                    Err(Stop::Undecided(at)) => return Err(Stop::Undecided(at)),
                    _ => ANYTHING,
                })
            }
            Step::Before { .. } if p.is_along_runs(id) => self.element(c, places, id, &[])?,
            Step::Before { index, start, next: Some(next) } => {
                let i = at(places, *index).ok_or(Stop::Nothing(id.at()))?;
                self.after(c, places, (id, *index, *start, *next), i)?
            }
            Step::Before { next: None, .. } => return Err(Stop::Nothing(id.at())),
            Step::Last { before } => {
                let Step::Before { index, start, next: Some(next) } = p.step(*before) else { return Err(Stop::Nothing(id.at())) };
                let Step::Index { limit } = p.step(*index) else { return Err(Stop::Nothing(id.at())) };
                let (n, error) = self.both(c, places, *limit)?;
                if error > 0.0 {
                    return Ok(Allowed::only(ANYTHING));
                }
                self.after(c, places, (*before, *index, *start, *next), n as u64)?
            }
            Step::At { table, places: to } => match self.wholes(c, places, to)? {
                Some(to) => self.element(c, places, *table, &to)?,
                None => Allowed::only(ANYTHING),
            },
            _ => self.element(c, places, id, &[])?,
        })
    }

    /// Whether a result that is not a real number stays the same when what goes in moves this much.
    fn stays(&self, what: Two, (x, ex): (f64, f64), (y, ey): (f64, f64)) -> bool {
        if ex + ey == ANYTHING {
            return false;
        }
        match what {
            Two::Add | Two::Subtract => !x.is_finite() || !y.is_finite(),
            // NaN stays NaN, and an infinite result keeps its sign when the other number keeps its own.
            _ => x.is_nan() || y.is_nan() || (x.is_infinite() && y.abs() > ey) || (y.is_infinite() && (x.abs() > ex || ex == 0.0)),
        }
    }

    /// The error of a recursion after n of its steps.
    fn after(&mut self, c: &mut Calculation, places: &Places, of: (Id, Id, Id, Id), n: u64) -> Result<Allowed, Stop> {
        let (before, index, start, next) = of;
        let x = self.exact(c, places, start)?;
        let first = self.passed(c, places, before, start)?;
        if n == 0 {
            return Ok(first);
        }
        let Kind::Real(format) = self.program.known(before).kind else {
            return self.last_of(c, places, before, index, next, n);
        };
        let Some(term) = self.term(before, index, next) else {
            return self.last_of(c, places, before, index, next, n);
        };
        // A sum. Its numbers can be added in any order, so each addition can round the sum of all their sizes.
        let (mut above, mut under, mut errors, mut is_real) = (x.max(0.0), (-x).max(0.0), first.going_on(), x.is_finite());
        for i in 0..n {
            let (x, error) = self.both(c, &with(places, index, i), term)?;
            errors += self.going_in(term, x, error, format).going_on();
            is_real &= x.is_finite();
            above += x.max(0.0);
            under += (-x).max(0.0);
        }
        if errors == ANYTHING {
            return Ok(Allowed::only(ANYTHING));
        }
        if !is_real {
            return Ok(Allowed::only(0.0));
        }
        let size = above + under;
        let error = self.hardware.error(What::Two(Two::Add), format, size);
        let rounded = (size + errors) * (n as f64 * error.relative.ln_1p()).exp_m1() + n as f64 * error.absolute;
        // The terms can come in any order, so on the way the sum can be as large as all those of one sign.
        let (error, largest) = (errors + rounded, format.largest());
        let (infinity, minus_infinity) = (above + error > largest, under + error > largest);
        // An infinity of each sign gives NaN.
        Ok(if infinity && minus_infinity { Allowed::only(ANYTHING) } else { Allowed { error, infinity, minus_infinity } })
    }

    /// From the first step, so each one finds the one before among what is known.
    fn last_of(&mut self, c: &mut Calculation, places: &Places, before: Id, index: Id, next: Id, n: u64) -> Result<Allowed, Stop> {
        let mut last = Allowed::only(0.0);
        for i in 0..n {
            let here = with(places, index, i);
            last = self.passed(c, &here, before, next)?;
        }
        Ok(last)
    }

    /// What a recursion adds at each step, when it is a sum.
    fn term(&mut self, before: Id, index: Id, next: Id) -> Option<Id> {
        if let Some(&term) = self.terms.get(&before) {
            return term;
        }
        let term = match self.program.step(next) {
            Step::Two(Two::Add, a, b) if *a == before => Some(*b),
            Step::Two(Two::Add, a, b) if *b == before => Some(*a),
            _ => None,
        };
        let term = term.filter(|&term| !self.needs(term, before, index));
        self.terms.insert(before, term);
        term
    }

    /// Whether a step needs another one at the same place of the index. A step that does not depend on the
    /// index cannot.
    fn needs(&self, id: Id, other: Id, index: Id) -> bool {
        let (mut left, mut seen) = (vec![id], vec![false; self.program.steps().len()]);
        while let Some(id) = left.pop() {
            if id == other {
                return true;
            }
            if !seen[id.at()] && self.program.known(id).free.contains(&index) {
                left.extend(self.program.step(id).uses());
            }
            seen[id.at()] = true;
        }
        false
    }

    /// The places, or None when the hardware can take another one.
    fn wholes(&mut self, c: &mut Calculation, places: &Places, to: &[Id]) -> Result<Option<Vec<u64>>, Stop> {
        let mut all = vec![];
        for &x in to {
            let (x, error) = self.both(c, places, x)?;
            if error > 0.0 {
                return Ok(None);
            }
            all.push(x as u64);
        }
        Ok(Some(all))
    }

    /// The largest error allowed for a number of a table.
    pub fn element(&mut self, c: &mut Calculation, places: &Places, id: Id, to: &[u64]) -> Result<Allowed, Stop> {
        let p = self.program;
        if let Some(table) = self.taken.get(&id) {
            return match (table.error_at(to), start_of(p, id)) {
                (Some(allowed), _) => Ok(allowed),
                (None, Some(start)) => self.passed(c, places, id, start),
                (None, None) => Err(Stop::Nothing(id.at())),
            };
        }
        match p.step(id) {
            Step::Given { .. } | Step::Constant { .. } => Ok(Allowed::only(0.0)),
            Step::Copy { of, .. } if to.is_empty() => self.of(c, places, *of),
            Step::Copy { of, .. } => self.element(c, places, *of, to),
            Step::ForAll { value, indices } => {
                let here = indices.iter().zip(to).fold(places.clone(), |all, (&i, &x)| with(&all, i, x));
                self.of(c, &here, *value)
            }
            Step::Before { start, .. } => {
                let kept = self.kept.get(&id).and_then(|table| table.error_at(to));
                match kept {
                    Some(allowed) => Ok(allowed),
                    _ if p.known(*start).sizes.is_empty() => self.passed(c, places, id, *start),
                    _ => self.element(c, places, *start, to),
                }
            }
            Step::Replace { table, by, places: rows } => {
                let Size::Of(count) = p.known(rows[0]).sizes[0] else { return Err(Stop::Nothing(id.at())) };
                let count = self.exact(c, places, count)? as u64;
                for row in (0..count).rev() {
                    let mut is_here = true;
                    for (&x, &at) in rows.iter().zip(to) {
                        if self.element(c, places, x, &[row])?.going_on() > 0.0 {
                            return Ok(Allowed::only(ANYTHING));
                        }
                        is_here &= self.exact_element(c, places, x, &[row])? == at as f64;
                    }
                    if is_here {
                        let from: Vec<u64> = [row].iter().chain(&to[rows.len()..]).copied().collect();
                        return self.passed_element(c, places, id, *by, &from);
                    }
                }
                self.passed_element(c, places, id, *table, to)
            }
            _ => Err(Stop::Nothing(id.at())),
        }
    }
}

fn at(places: &Places, index: Id) -> Option<u64> {
    places.iter().find(|x| x.0 == index.at()).map(|x| x.1)
}

/// Even 0 multiplied by anything can be anything, because 0 × ∞ is not a number.
fn product(a: f64, b: f64) -> f64 {
    if a == ANYTHING || b == ANYTHING { ANYTHING } else { a * b }
}
