//! Calculates the runs of a program, one after the other.

use crate::{
    bounds::Bounds,
    exact::Exact,
    limit::{Allowed, Hardware, Limits},
    program::{Calculation, Env, Literal, Node, Numbers, Program as Proved, Stop},
    value::{Around, One, Two},
};
use std::{collections::HashMap, iter::once, sync::Arc, thread};
use trognon_user_program::{Id, One as WrittenOne, Program, Size, Step, Two as WrittenTwo};
use vstd::prelude::Ghost;

/// How far the one who asks accepts to go before the reference says that it cannot answer.
#[derive(Debug, Clone, Copy)]
pub struct Patience {
    /// The most bits kept for a number. The reference begins with 128, more than twice those of an
    /// f64, and doubles them when it cannot decide.
    pub bits: u64,
    /// How many steps can be inside each other. Each one takes `STACK_OF_A_STEP` bytes of memory.
    pub depth: u64,
}
const STACK_OF_A_STEP: u64 = 8192;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Failure {
    /// The run gives no numbers for this step, or not as many as its sizes say.
    NotGiven(Id),
    /// A place is outside of a table.
    Outside(Id),
    /// Even with the most digits, the reference cannot decide. For example, two numbers that are equal come
    /// from two different calculations.
    Undecided(Id),
    TooDeep(Id),
    /// The program was not translated well.
    Broken(Id),
}

/// A table of what is known, in the order of its places.
pub struct Table {
    pub sizes: Vec<u64>,
    pub numbers: Vec<Around>,
    /// How far from each number the hardware can be (ADR 0056). Infinite when it can give anything.
    pub errors: Vec<Allowed>,
}

impl Table {
    /// The error at a place, when it is inside.
    pub fn error_at(&self, at: &[u64]) -> Option<Allowed> {
        let is_inside = at.iter().zip(&self.sizes).all(|(at, size)| at < size);
        let rank = at.iter().zip(&self.sizes).fold(0, |rank, (at, size)| rank * size + at);
        is_inside.then(|| self.errors[rank as usize])
    }

    /// Whether the hardware can give this number at this rank.
    pub fn accepts(&self, rank: usize, found: f64) -> bool {
        let Allowed { error, infinity, minus_infinity } = self.errors[rank];
        if error == f64::INFINITY || infinity && found == f64::INFINITY || minus_infinity && found == f64::NEG_INFINITY {
            return true;
        }
        match &self.numbers[rank] {
            // Both zeros are the same number, and only a division by one of them tells them apart.
            Around::Zero(_) => found.abs() <= error,
            Around::Real(b) if found.is_finite() => {
                let (found, error) = (Exact::from_f64(found), Exact::from_f64(error));
                // Twice the digits of an f64, so what is rounded here is far smaller than any error.
                let around = b.plus(&Bounds { low: error.opposite(), high: error }, 128);
                !found.is_less(&around.low) && !around.high.is_less(&found)
            }
            Around::Real(_) => false,
            Around::Nan => found.is_nan(),
            Around::Infinity => found == f64::INFINITY,
            Around::MinusInfinity => found == f64::NEG_INFINITY,
        }
    }
}

/// A program, and what it keeps from one run to the next.
pub struct Reference<'a> {
    program: &'a Program,
    hardware: &'a (dyn Hardware + Sync),
    patience: Patience,
    /// The bits of the first try.
    bits: u64,
    constants: HashMap<Id, Vec<f64>>,
    kept: HashMap<Id, Table>,
    /// The tables whose numbers count as exact in this run, instead of being calculated.
    taken: HashMap<Id, Table>,
    /// The numbers of the constants, of what was taken and of what is kept, in the form that the proof speaks of.
    literals: HashMap<Id, Numbers>,
    /// How many runs came before.
    runs: u64,
}

/// What a run gives: the numbers of each table and each size.
pub type Given = HashMap<Id, Vec<f64>>;

fn around(x: f64) -> Around {
    match x {
        f64::INFINITY => Around::Infinity,
        f64::NEG_INFINITY => Around::MinusInfinity,
        x if x.is_nan() => Around::Nan,
        0.0 => Around::Zero(x.is_sign_negative()),
        x => Around::Real(Bounds::only(&Exact::from_f64(x))),
    }
}
fn literal(around: Around) -> Literal {
    Literal { around, exact: Ghost::assume_new() }
}
fn literals(all: impl Iterator<Item = Around>) -> Numbers {
    Arc::new(all.map(|x| Some(literal(x))).collect())
}

impl<'a> Reference<'a> {
    pub fn new(program: &'a Program, hardware: &'a (dyn Hardware + Sync), patience: Patience, constants: HashMap<Id, Vec<f64>>) -> Reference<'a> {
        let literals = constants.iter().map(|(id, x)| (*id, literals(x.iter().map(|&x| around(x))))).collect();
        Reference { program, hardware, patience, bits: 128, constants, kept: HashMap::new(), taken: HashMap::new(), literals, runs: 0 }
    }

    /// Begins with this many bits, so that the bounds are closer to each other.
    pub fn with_bits(self, bits: u64) -> Self {
        Reference { bits, ..self }
    }

    /// Takes these numbers for a table, as if they were exact, until `follow`. What reads this table is then judged from
    /// them alone, and not from the whole program before it.
    pub fn take(&mut self, id: Id, sizes: Vec<u64>, numbers: &[f64]) {
        assert_eq!(sizes.iter().product::<u64>(), numbers.len() as u64);
        let numbers: Vec<_> = numbers.iter().map(|&x| around(x)).collect();
        let errors = vec![Allowed::EXACT; numbers.len()];
        self.literals.insert(id, literals(numbers.iter().map(Around::copy)));
        self.taken.insert(id, Table { sizes, numbers, errors });
    }
    /// The sizes of these tables in the next run.
    pub fn sizes(&self, given: &Given, ids: &[Id]) -> Result<Vec<Vec<u64>>, Failure> {
        self.decided(|bits| self.with_tables(given, bits, None, |all| ids.iter().map(|&id| all.sizes(id)).collect()))
    }
    /// The numbers of a table at these places, one after the other. They are calculated even when the table was taken.
    pub fn at(&self, given: &Given, id: Id, places: &[Vec<u64>]) -> Result<Table, Failure> {
        self.decided(|bits| {
            self.with_tables(given, bits, Some(id), |all| {
                let (mut numbers, mut errors) = (vec![], vec![]);
                for at in places {
                    let (number, error) = all.number(id, at)?;
                    numbers.push(number);
                    errors.push(error);
                }
                Ok(Table { sizes: vec![places.len() as u64], numbers, errors })
            })
        })
    }
    /// Goes on to the next run, which finds what was taken in this one.
    pub fn follow(&mut self) {
        let mut taken = std::mem::take(&mut self.taken);
        for id in self.program.ids() {
            if let Step::Before { next: Some(next), .. } = self.program.step(id)
                && self.program.is_along_runs(id)
            {
                self.kept.insert(id, taken.remove(next).expect("what is kept was taken"));
                let numbers = self.literals.remove(next).expect("what was taken has its numbers");
                self.literals.insert(id, numbers);
            }
        }
        taken.keys().for_each(|id| drop(self.literals.remove(id)));
        self.runs += 1;
    }

    /// A recursion goes back to its first step, so it needs more memory for calls than a thread has.
    fn alone<T: Send>(&self, work: impl FnOnce() -> T + Send) -> T {
        let stack = (self.patience.depth * STACK_OF_A_STEP) as usize;
        let found = thread::scope(|scope| thread::Builder::new().stack_size(stack).spawn_scoped(scope, work).expect("a thread can start").join());
        found.unwrap_or_else(|panic| std::panic::resume_unwind(panic))
    }
    /// Calculates with more digits until everything can be decided.
    fn decided<T: Send>(&self, work: impl Fn(u64) -> Result<T, Failure> + Sync) -> Result<T, Failure> {
        let mut bits = self.bits;
        loop {
            match self.alone(|| work(bits)) {
                Err(Failure::Undecided(_)) if bits * 2 <= self.patience.bits => bits *= 2,
                found => return found,
            }
        }
    }

    /// Calculates one run, and gives what is wanted. A run that fails changes nothing.
    pub fn run(&mut self, given: &Given, wanted: &[Id]) -> Result<Vec<Table>, Failure> {
        let (results, kept) = self.decided(|bits| self.run_with(given, wanted, bits))?;
        self.literals.extend(kept.iter().map(|(id, x)| (*id, literals(x.numbers.iter().map(Around::copy)))));
        self.kept = kept;
        self.runs += 1;
        Ok(results)
    }

    fn run_with(&self, given: &Given, wanted: &[Id], bits: u64) -> Result<(Vec<Table>, HashMap<Id, Table>), Failure> {
        self.with_tables(given, bits, None, |all| {
            let results = wanted.iter().map(|&id| all.table(id)).collect::<Result<_, _>>()?;
            let mut kept = HashMap::new();
            for id in self.program.ids() {
                if let Step::Before { next: Some(next), .. } = self.program.step(id)
                    && self.program.is_along_runs(id)
                {
                    kept.insert(id, all.table(*next)?);
                }
            }
            Ok((results, kept))
        })
    }

    /// Everything taken counts as exact, except this table.
    fn with_tables<T>(&self, given: &Given, bits: u64, but: Option<Id>, work: impl FnOnce(&mut Tables) -> Result<T, Failure>) -> Result<T, Failure> {
        let taken: HashMap<Id, &Table> = self.taken.iter().filter(|x| Some(*x.0) != but).map(|(id, x)| (*id, x)).collect();
        let proved = self.translated(given, &taken)?;
        let limits = Limits::new(self.hardware, self.program, &self.kept, &taken, self.patience.depth);
        work(&mut Tables { calculation: Calculation::new(&proved, bits), limits, depth: self.patience.depth, program: self.program, kept: &self.kept, taken: &taken })
    }

    /// The program for this run, in the form that the proof speaks of. Each step keeps its rank.
    fn translated(&self, given: &Given, taken: &HashMap<Id, &Table>) -> Result<Proved, Failure> {
        let p = self.program;
        let at = |id: &Id| id.at();
        let all = |ids: &[Id]| ids.iter().map(at).collect::<Vec<_>>();
        let numbers = |id: Id| given.get(&id).or(self.constants.get(&id)).ok_or(Failure::NotGiven(id));
        let node = |id: Id| -> Result<Node, Failure> {
            if let Some(table) = taken.get(&id) {
                return Ok(Node::Data { numbers: self.literals[&id].clone(), sizes: table.sizes.clone(), otherwise: start_of(p, id).map(|x| x.at()) });
            }
            Ok(match p.step(id) {
                Step::Number(x) => Node::Number(literal(around(*x))),
                Step::AtMost(most) => match numbers(id)?[..] {
                    [x] if x <= *most as f64 => Node::Number(literal(around(x))),
                    [_] => return Err(Failure::Outside(id)),
                    _ => return Err(Failure::NotGiven(id)),
                },
                Step::Runs => Node::Number(literal(Around::Infinity)),
                Step::Index { limit } if matches!(p.step(*limit), Step::Runs) => Node::Number(literal(around(self.runs as f64))),
                Step::Index { .. } => Node::Index,
                Step::SizeOf { index } => match p.step(*index) {
                    Step::Index { limit } => Node::Same(limit.at()),
                    _ => return Err(Failure::Broken(id)),
                },
                Step::One(what, a) => Node::One(
                    match what {
                        WrittenOne::Exp => One::Exp,
                        WrittenOne::Log => One::Log,
                        WrittenOne::Sin => One::Sin,
                        WrittenOne::Cos => One::Cos,
                        WrittenOne::Floor => One::Floor,
                    },
                    a.at(),
                ),
                Step::Two(what, a, b) => Node::Two(
                    match what {
                        WrittenTwo::Add => Two::Add,
                        WrittenTwo::Subtract => Two::Subtract,
                        WrittenTwo::Multiply => Two::Multiply,
                        WrittenTwo::Divide => Two::Divide,
                        WrittenTwo::Less => Two::Less,
                        WrittenTwo::Equal => Two::Equal,
                    },
                    a.at(),
                    b.at(),
                ),
                Step::If { condition, yes, no } => Node::If(condition.at(), yes.at(), no.at()),
                Step::Before { start, .. } if p.is_along_runs(id) => match self.kept.get(&id) {
                    None if !p.known(*start).sizes.is_empty() => Node::Same(start.at()),
                    None => Node::Data { numbers: Arc::default(), sizes: vec![], otherwise: Some(start.at()) },
                    Some(kept) => Node::Data {
                        numbers: self.literals[&id].clone(),
                        sizes: kept.sizes.clone(),
                        otherwise: p.known(*start).sizes.is_empty().then_some(start.at()),
                    },
                },
                Step::Before { index, start, next: Some(next) } => {
                    Node::Before { index: index.at(), start: start.at(), next: next.at() }
                }
                Step::Last { before } => match p.step(*before) {
                    Step::Before { index, start, next: Some(next) } => match p.step(*index) {
                        Step::Index { limit } => {
                            Node::Last { index: index.at(), limit: limit.at(), start: start.at(), next: next.at() }
                        }
                        _ => return Err(Failure::Broken(id)),
                    },
                    _ => return Err(Failure::Broken(id)),
                },
                Step::Before { next: None, .. } => return Err(Failure::Broken(id)),
                Step::At { table, places } => Node::At { table: table.at(), places: all(places) },
                Step::ForAll { value, indices } => Node::ForAll { value: value.at(), indices: all(indices) },
                Step::Given { sizes, .. } | Step::Constant { sizes, .. } => {
                    let size = |id: &Id| match p.step(*id) {
                        Step::Number(x) => Ok(*x as u64),
                        _ => numbers(*id)?.first().map(|&x| x as u64).ok_or(Failure::NotGiven(*id)),
                    };
                    let sizes = sizes.iter().map(size).collect::<Result<Vec<u64>, _>>()?;
                    let numbers = numbers(id)?;
                    if numbers.len() as u64 != sizes.iter().product() {
                        return Err(Failure::NotGiven(id));
                    }
                    let numbers = self.literals.get(&id).cloned().unwrap_or_else(|| literals(numbers.iter().map(|&x| around(x))));
                    Node::Data { numbers, sizes, otherwise: None }
                }
                Step::Replace { table, by, places } => {
                    Node::Replace { table: table.at(), by: by.at(), places: all(places) }
                }
                Step::Copy { of, .. } => Node::Same(of.at()),
            })
        };
        let size = |size: &Size| match size {
            Size::Of(id) => Some(id.at()),
            Size::Endless => None,
        };
        Ok(Proved {
            nodes: p.ids().map(node).collect::<Result<_, _>>()?,
            free: p.ids().map(|id| all(&p.known(id).free)).collect(),
            sizes: p.ids().map(|id| p.known(id).sizes.iter().map(size).collect()).collect(),
        })
    }
}

/// The number that a table kept from one run to the next has where nobody wrote.
pub(crate) fn start_of(p: &Program, id: Id) -> Option<Id> {
    match p.step(id) {
        Step::Replace { table: of, .. } | Step::Copy { of, .. } => start_of(p, *of),
        Step::Before { start, .. } if p.is_along_runs(id) => p.known(*start).sizes.is_empty().then_some(*start),
        _ => None,
    }
}

/// Calculates whole tables.
struct Tables<'a> {
    calculation: Calculation<'a>,
    limits: Limits<'a>,
    depth: u64,
    program: &'a Program,
    kept: &'a HashMap<Id, Table>,
    taken: &'a HashMap<Id, &'a Table>,
}

impl Tables<'_> {
    fn stopped(stop: Stop) -> Failure {
        let id = |i: usize| Id(i as u32);
        match stop {
            Stop::Undecided(i) => Failure::Undecided(id(i)),
            Stop::Outside(i) => Failure::Outside(id(i)),
            Stop::TooDeep(i) => Failure::TooDeep(id(i)),
            Stop::Nothing(i) => Failure::Broken(id(i)),
        }
    }

    fn whole(&self, x: &Around, id: Id) -> Result<u64, Failure> {
        match crate::value::whole(x, Ghost::assume_new()) {
            crate::value::Whole::Is(x) => Ok(x),
            crate::value::Whole::No => Err(Failure::Outside(id)),
            crate::value::Whole::Undecided => Err(Failure::Undecided(id)),
        }
    }

    fn sizes(&mut self, id: Id) -> Result<Vec<u64>, Failure> {
        (0..self.program.known(id).sizes.len()).map(|k| self.size(id, k)).collect()
    }

    fn table(&mut self, id: Id) -> Result<Table, Failure> {
        let sizes = self.sizes(id)?;
        let count = sizes.iter().product::<u64>();
        let (mut numbers, mut errors) = (vec![], vec![]);
        for mut left in 0..count {
            let mut at = vec![0; sizes.len()];
            for k in (0..sizes.len()).rev() {
                (at[k], left) = (left % sizes[k], left / sizes[k]);
            }
            let (number, error) = self.number(id, &at)?;
            numbers.push(number);
            errors.push(error);
        }
        Ok(Table { sizes, numbers, errors })
    }

    fn number(&mut self, id: Id, at: &Vec<u64>) -> Result<(Around, Allowed), Failure> {
        let (found, error) = if at.is_empty() {
            (self.calculation.value(&Env::new(), id.at(), self.depth), self.limits.of(&mut self.calculation, &vec![], id))
        } else {
            (self.calculation.element(&Env::new(), id.at(), at, self.depth), self.limits.element(&mut self.calculation, &vec![], id, at))
        };
        Ok((found.map_err(Self::stopped)?.around, error.map_err(Self::stopped)?))
    }

    /// The size of a table along its index k. One without limit is as large as what is written in it.
    fn size(&mut self, id: Id, k: usize) -> Result<u64, Failure> {
        if let Some(table) = self.taken.get(&id) {
            return Ok(table.sizes[k]);
        }
        if let Size::Of(size) = self.program.known(id).sizes[k] {
            let found = self.calculation.value(&Env::new(), size.at(), self.depth).map_err(Self::stopped)?;
            return self.whole(&found.around, size);
        }
        match self.program.step(id) {
            Step::Copy { of, .. } => self.size(*of, k),
            Step::Replace { table, places, .. } if k < places.len() => {
                let before = self.size(*table, k)?;
                let to = self.table(places[k])?;
                let ends = to.numbers.iter().map(|x| self.whole(x, places[k]).map(|x| x + 1));
                once(Ok(before)).chain(ends).try_fold(0, |all, x| Ok(all.max(x?)))
            }
            Step::Before { start, .. } => match self.kept.get(&id) {
                Some(table) => Ok(table.sizes[k]),
                // A number is a table where nothing is written.
                None if self.program.known(*start).sizes.is_empty() => Ok(0),
                None => self.size(*start, k),
            },
            _ => Err(Failure::Broken(id)),
        }
    }
}
