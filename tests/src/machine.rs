//! Runs what a description says that each thread does, one thread after the other, and refuses what threads must never do.
//! It is slow, and it says nothing of the code of the kernel, only of its description (ADR 0073).

use std::{
    collections::{BTreeMap, BTreeSet},
    fmt,
};
use trognon::kernel_selection::kernel_descriptions::{Description, Values, Way, value};
use trognon::kernel_selection::kernel_descriptions::how::{Block, Do, How, Kind, Math, Memory, Step, Value, Where};
use trognon::kernel_selection::kernel_descriptions::words::Word;
use trognon_user_program::{Format, Set};

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum Fault {
    /// A place outside of a table or of a memory.
    Outside(String),
    /// Two threads use the same place, and one of them writes, without waiting for each other.
    AtOnce(String),
    WrittenTwice(String),
    NeverWritten(String),
    /// A thread loads what nobody stored.
    NothingThere(String),
    NotAllThere,
    /// The threads cannot be put in parts of this many.
    Sharing,
    /// The threads of a group do not ask for the same block.
    NotTheSameBlock,
    DividesByZero,
    ShiftsTooFar,
    NeverEnds,
    /// It needs more steps or more memory than the test gives.
    TooLong,
}
impl fmt::Display for Fault {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Fault::Outside(x) => write!(f, "a place is outside of {x}"),
            Fault::AtOnce(x) => write!(f, "two threads use the same place of {x} and nothing makes one wait for the other"),
            Fault::WrittenTwice(x) => write!(f, "a number of {x} is written twice"),
            Fault::NeverWritten(x) => write!(f, "a number of {x} is never written"),
            Fault::NothingThere(x) => write!(f, "{x} is loaded before anything is stored there"),
            Fault::NotAllThere => write!(f, "only some of the threads arrive here, and the others are awaited"),
            Fault::Sharing => write!(f, "the threads cannot be put in parts of this many"),
            Fault::NotTheSameBlock => write!(f, "the threads of a group do not ask for the same block"),
            Fault::DividesByZero => write!(f, "a whole number is divided by zero"),
            Fault::ShiftsTooFar => write!(f, "the bits move by 32 or more"),
            Fault::NeverEnds => write!(f, "this is repeated forever"),
            Fault::TooLong => write!(f, "this is too long for a test"),
        }
    }
}
/// A fault, and the line of the description where it happens.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Wrong {
    pub line: usize,
    pub fault: Fault,
}

/// Something that a test of a description has to reach, with its line.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Reached {
    Step(usize),
    /// A repeat goes on after its first time.
    Again(usize),
    /// A condition is false.
    Not(usize),
    /// Some threads of a group add together while the others are elsewhere.
    Alone(usize),
}
/// Everything that can be reached.
pub fn all(how: &How) -> BTreeSet<Reached> {
    let mut code = vec![];
    flat(&how.body, &mut code);
    let alone = code.iter().filter_map(|x| if let Code::Do(Step { line, does: Do::AddTogether { is_alone: true, .. } }) = x { Some(Reached::Alone(*line)) } else { None });
    code.iter().filter_map(reached).chain(alone).collect()
}
fn reached(code: &Code) -> Option<Reached> {
    match code {
        Code::Do(step) => Some(Reached::Step(step.line)),
        Code::Again { line, .. } => Some(Reached::Again(*line)),
        Code::Unless(line, ..) => Some(Reached::Not(*line)),
        _ => None,
    }
}

/// The steps one after the other, with jumps in the place of what is inside of what.
enum Code<'a> {
    Do(&'a Step),
    /// Gives this value to a name.
    Set(usize, Value),
    /// Goes there when the first is not less than the second.
    Until(Value, Value, usize),
    Again { line: usize, var: usize, by: Value, to: usize },
    Unless(usize, Value, usize),
    Jump(usize),
}
fn flat<'a>(steps: &'a [Step], out: &mut Vec<Code<'a>>) {
    for step in steps {
        match &step.does {
            Do::Repeat { var, from, to, by, body } => {
                out.push(Code::Set(*var, *from));
                let head = out.len();
                out.push(Code::Jump(0));
                flat(body, out);
                out.push(Code::Again { line: step.line, var: *var, by: *by, to: head });
                out[head] = Code::Until(Value::Var(*var), *to, out.len());
            }
            Do::If { condition, yes, no } => {
                let head = out.len();
                out.push(Code::Jump(0));
                flat(yes, out);
                let middle = out.len();
                out.push(Code::Jump(0));
                out[head] = Code::Unless(step.line, *condition, out.len());
                flat(no, out);
                out[middle] = Code::Jump(out.len());
            }
            _ => out.push(Code::Do(step)),
        }
    }
}

/// Who used a place since the threads last waited for each other.
#[derive(Clone, Copy, PartialEq)]
enum By {
    One(u32),
    /// Several threads, or all of them with a block.
    Many,
}
#[derive(Clone, Copy, Default)]
struct Cell {
    value: Option<f64>,
    round: u32,
    loaded: Option<By>,
    stored: Option<By>,
    is_added: bool,
}
fn also(by: Option<By>, me: By) -> Option<By> {
    Some(if by.is_none_or(|x| x == me) { me } else { By::Many })
}
fn is_other(by: Option<By>, me: By) -> bool {
    by.is_some_and(|x| x != me)
}

/// A group, a time in it and its threads.
#[derive(Clone, Copy)]
struct Seen {
    group: Option<u64>,
    round: u32,
    by: By,
}
struct Table {
    name: String,
    way: Way,
    format: Option<Format>,
    sizes: Vec<u64>,
    numbers: Vec<f64>,
    written: Vec<Option<Seen>>,
    read: Vec<Option<Seen>>,
}

fn place(sizes: &[u64], at: impl Iterator<Item = u64>) -> Option<usize> {
    at.zip(sizes).try_fold(0, |all, (at, size)| (at < *size).then_some(all * size + at)).map(|x| x as usize)
}

/// The number of this format that is the closest.
pub fn rounded(format: Format, x: f64) -> f64 {
    let (smallest, largest) = match format {
        Format::Real16 => (-24, 65504.0),
        Format::Bfloat16 => (-133, 2f64.powi(128) - 2f64.powi(119)),
        _ => return x as f32 as f64,
    };
    if x == 0.0 || !x.is_finite() {
        return x;
    }
    let step = 2f64.powi((x.abs().log2().floor() as i32 + 1 - format.digits() as i32).max(smallest));
    let found = (x / step).round_ties_even() * step;
    if (-largest..=largest).contains(&found) { found } else { f64::INFINITY.copysign(x) }
}

fn calculated(how: Math, is_real: bool, x: &[f64]) -> Result<f64, Fault> {
    let (a, b) = (x.first().copied().unwrap_or(0.0), x.get(1).copied().unwrap_or(0.0));
    let (m, n) = (a as u32, b as u32);
    let real = |x: f64| x as f32 as f64;
    let truth = |x: bool| x as u32 as f64;
    let part = |x: Option<u32>| x.map(f64::from).ok_or(Fault::DividesByZero);
    let bits = |x: Option<u32>| x.map(f64::from).ok_or(Fault::ShiftsTooFar);
    Ok(match how {
        Math::Add if is_real => real(a + b),
        Math::Subtract if is_real => real(a - b),
        Math::Multiply if is_real => real(a * b),
        Math::Add => m.wrapping_add(n) as f64,
        Math::Subtract => m.wrapping_sub(n) as f64,
        Math::Multiply => m.wrapping_mul(n) as f64,
        Math::Divide => real(a / b),
        Math::MultiplyAdd => real(a * b + x[2]),
        Math::Quotient => part(m.checked_div(n))?,
        Math::QuotientUp => part((n > 0).then(|| m.div_ceil(n)))?,
        Math::Remainder => part(m.checked_rem(n))?,
        Math::Smallest => a.min(b),
        Math::Largest => a.max(b),
        Math::Exponential => real(a.exp()),
        Math::Root => real(a.sqrt()),
        Math::MinusInfinity => f64::NEG_INFINITY,
        Math::RealOf => real(a),
        Math::WholeOf => a,
        Math::Less => truth(a < b),
        Math::Same => truth(a == b),
        Math::Both => truth(a != 0.0 && b != 0.0),
        Math::Either => truth(a != 0.0 || b != 0.0),
        Math::Opposite => truth(a == 0.0),
        Math::Choose => if a != 0.0 { b } else { x[2] },
        Math::BitsOf => (a as f32).to_bits() as f64,
        Math::ShiftLeft => bits(m.checked_shl(n))?,
        Math::ShiftRight => bits(m.checked_shr(n))?,
        Math::BothBits => (m & n) as f64,
        Math::EitherBits => (m | n) as f64,
        Math::OppositeBits => !m as f64,
    })
}

struct Thread {
    at: usize,
    vars: Vec<f64>,
    own: Vec<Vec<Option<f64>>>,
}

struct Group<'a> {
    how: &'a How,
    rank: u64,
    round: u32,
    shared: Vec<Vec<Cell>>,
    /// The numbers of each block, one block after the other. None before anything is there.
    team: Vec<Vec<Option<Vec<f64>>>>,
    own_sizes: Vec<Vec<u64>>,
    shared_sizes: Vec<Vec<u64>>,
    team_sizes: Vec<Vec<u64>>,
}

fn get(vars: &[f64], x: Value) -> f64 {
    match x {
        Value::Var(x) => vars[x],
        Value::Whole(x) => x as f64,
    }
}
fn at<'v>(vars: &'v [f64], places: &'v [Value]) -> impl Iterator<Item = u64> + 'v {
    places.iter().map(|x| get(vars, *x) as u64)
}

impl Table {
    fn read(&mut self, group: &Group, by: By, at: impl Iterator<Item = u64>) -> Result<f64, Fault> {
        let k = place(&self.sizes, at).ok_or_else(|| Fault::Outside(self.name.clone()))?;
        let mine = Some(group.rank);
        if self.written[k].is_some_and(|x| x.group != mine || x.round == group.round && x.by != by) {
            return Err(Fault::AtOnce(self.name.clone()));
        }
        if self.way == Way::Change {
            let old = self.read[k];
            self.read[k] = Some(Seen {
                group: mine.filter(|_| old.is_none_or(|x| x.group == mine)),
                round: group.round,
                by: also(old.filter(|x| x.round == group.round).map(|x| x.by), by).expect("it always gives one"),
            });
        }
        Ok(self.numbers[k])
    }
    fn write(&mut self, group: &Group, by: By, at: impl Iterator<Item = u64>, x: f64) -> Result<(), Fault> {
        let k = place(&self.sizes, at).ok_or_else(|| Fault::Outside(self.name.clone()))?;
        if self.written[k].is_some() {
            return Err(Fault::WrittenTwice(self.name.clone()));
        }
        if self.read[k].is_some_and(|x| x.group != Some(group.rank) || x.round == group.round && x.by != by) {
            return Err(Fault::AtOnce(self.name.clone()));
        }
        self.written[k] = Some(Seen { group: Some(group.rank), round: group.round, by });
        self.numbers[k] = self.format.map_or(x, |format| rounded(format, x));
        Ok(())
    }
}

impl<'a> Group<'a> {
    fn cell(&mut self, of: usize, vars: &[f64], places: &[Value]) -> Result<&mut Cell, Fault> {
        let name = || self.how.shared[of].name.clone();
        let k = place(&self.shared_sizes[of], at(vars, places)).ok_or_else(|| Fault::Outside(name()))?;
        let cell = &mut self.shared[of][k];
        if cell.round != self.round {
            *cell = Cell { value: cell.value, round: self.round, ..Cell::default() };
        }
        Ok(cell)
    }

    /// Does one step that a thread does alone.
    fn step(&mut self, step: &Step, me: u32, thread: &mut Thread, tables: &mut BTreeMap<String, Table>) -> Result<(), Fault> {
        let (how, by) = (self.how, By::One(me));
        let vars = &mut thread.vars;
        match &step.does {
            Do::Number { to, number } => vars[*to] = *number as f32 as f64,
            Do::Calculate { to, how: math, of } => {
                let given: Vec<f64> = of.iter().map(|x| get(vars, *x)).collect();
                // Only the first ones say it: a choice and a comparison do the same thing with both kinds.
                let is_real = matches!(of.first(), Some(Value::Var(x)) if how.vars[*x].1 == Kind::Real);
                vars[*to] = calculated(*math, is_real, &given)?;
            }
            Do::Load { to, from: Where::Own(of), places } => {
                let name = || how.own[*of].name.clone();
                let k = place(&self.own_sizes[*of], at(vars, places)).ok_or_else(|| Fault::Outside(name()))?;
                vars[*to] = thread.own[*of][k].ok_or_else(|| Fault::NothingThere(name()))?;
            }
            Do::Store { to: Where::Own(of), places, value } => {
                let k = place(&self.own_sizes[*of], at(vars, places)).ok_or_else(|| Fault::Outside(how.own[*of].name.clone()))?;
                thread.own[*of][k] = Some(get(vars, *value));
            }
            Do::Load { to, from: Where::Shared(of), places } => {
                let name = || how.shared[*of].name.clone();
                let cell = self.cell(*of, vars, places)?;
                if is_other(cell.stored, by) || cell.is_added {
                    return Err(Fault::AtOnce(name()));
                }
                cell.loaded = also(cell.loaded, by);
                vars[*to] = cell.value.ok_or_else(|| Fault::NothingThere(name()))?;
            }
            Do::Store { to: Where::Shared(of), places, value } => {
                let x = get(vars, *value);
                let cell = self.cell(*of, vars, places)?;
                if is_other(cell.stored, by) || is_other(cell.loaded, by) || cell.is_added {
                    return Err(Fault::AtOnce(how.shared[*of].name.clone()));
                }
                (cell.stored, cell.value) = (Some(by), Some(x));
            }
            Do::AddTo { to, places, value } => {
                let x = get(vars, *value) as u32;
                let name = || how.shared[*to].name.clone();
                let cell = self.cell(*to, vars, places)?;
                if cell.stored.is_some() || cell.loaded.is_some() {
                    return Err(Fault::AtOnce(name()));
                }
                cell.is_added = true;
                cell.value = Some((cell.value.ok_or_else(|| Fault::NothingThere(name()))? as u32).wrapping_add(x) as f64);
            }
            Do::Read { to, table, places } => {
                let table = tables.get_mut(table).expect("the reader looked for it");
                vars[*to] = table.read(self, by, at(vars, places))?;
            }
            Do::Write { table, places, value } => {
                let table = tables.get_mut(table).expect("the reader looked for it");
                table.write(self, by, at(vars, places), get(vars, *value))?;
            }
            _ => unreachable!("the others are done by all the threads"),
        }
        Ok(())
    }

    /// Does one step where all the threads are.
    fn together(&mut self, step: &Step, threads: &mut [Thread], tables: &mut BTreeMap<String, Table>) -> Result<(), Fault> {
        let how = self.how;
        match &step.does {
            Do::Wait => self.round += 1,
            Do::AddTogether { to, value, among, .. } => {
                let first = threads.iter().map(|x| x.at).min().expect("a group has threads");
                let is_there = |x: &Thread| x.at == first;
                let many = threads.iter().find(|x| is_there(x)).map(|x| get(&x.vars, *among) as usize).expect("a thread arrived");
                let is_same = threads.iter().filter(|x| is_there(x)).all(|x| get(&x.vars, *among) as usize == many);
                if many == 0 || !threads.len().is_multiple_of(many) || !is_same {
                    return Err(Fault::Sharing);
                }
                let is_real = how.vars[*to].1 == Kind::Real;
                for part in threads.chunks_mut(many).filter(|x| x.iter().any(is_there)) {
                    if !part.iter().all(is_there) {
                        return Err(Fault::NotAllThere);
                    }
                    let all = part.iter().map(|x| get(&x.vars, *value)).reduce(|a, b| if is_real { (a + b) as f32 as f64 } else { (a as u32).wrapping_add(b as u32) as f64 });
                    part.iter_mut().for_each(|x| x.vars[*to] = all.expect("a part has a thread"));
                }
            }
            Do::AddBefore { to, value } => {
                let mut before = 0u32;
                for x in threads {
                    let mine = get(&x.vars, *value) as u32;
                    x.vars[*to] = before as f64;
                    before = before.wrapping_add(mine);
                }
            }
            Do::ClearBlock(block) => {
                let k = self.block(block, threads)?;
                let of = &how.team[block.of];
                self.team[block.of][k] = Some(vec![0.0; (of.rows * of.columns) as usize]);
            }
            Do::ReadBlock { to, table, at, is_turned } => {
                let k = self.block(to, threads)?;
                let [row, column] = corner(at, threads)?;
                let table = tables.get_mut(table).expect("the reader looked for it");
                let of = &how.team[to.of];
                let mut all = vec![];
                for i in 0..of.rows as u64 {
                    for j in 0..of.columns as u64 {
                        let (i, j) = if *is_turned { (j, i) } else { (i, j) };
                        all.push(rounded(of.format, table.read(self, By::Many, [row + i, column + j].into_iter())?));
                    }
                }
                self.team[to.of][k] = Some(all);
            }
            Do::MultiplyAddBlocks { to, left, right } => {
                let [t, l, r] = [to, left, right].map(|x| self.block(x, threads));
                let (t, l, r) = (t?, l?, r?);
                let name = |x: &Block| Fault::NothingThere(how.team[x.of].name.clone());
                let a = self.team[left.of][l].as_ref().ok_or_else(|| name(left))?;
                let b = self.team[right.of][r].as_ref().ok_or_else(|| name(right))?;
                let mut sum = self.team[to.of][t].clone().ok_or_else(|| name(to))?;
                let (rows, terms, columns) = (how.team[left.of].rows as usize, how.team[left.of].columns as usize, how.team[right.of].columns as usize);
                for i in 0..rows {
                    for j in 0..columns {
                        let more: f64 = (0..terms).map(|k| a[i * terms + k] * b[k * columns + j]).sum();
                        sum[i * columns + j] = rounded(how.team[to.of].format, sum[i * columns + j] + more);
                    }
                }
                self.team[to.of][t] = Some(sum);
            }
            Do::WriteBlock { table, at, from } => {
                let k = self.block(from, threads)?;
                let [row, column] = corner(at, threads)?;
                let table = tables.get_mut(table).expect("the reader looked for it");
                let columns = how.team[from.of].columns as u64;
                let all = self.team[from.of][k].clone().ok_or_else(|| Fault::NothingThere(how.team[from.of].name.clone()))?;
                for (k, x) in all.into_iter().enumerate() {
                    table.write(self, By::Many, [row + k as u64 / columns, column + k as u64 % columns].into_iter(), x)?;
                }
            }
            _ => unreachable!("a thread does the others alone"),
        }
        Ok(())
    }
    fn block(&self, block: &Block, threads: &[Thread]) -> Result<usize, Fault> {
        let name = || Fault::Outside(self.how.team[block.of].name.clone());
        let places = same(&block.places, threads)?;
        place(&self.team_sizes[block.of], places.into_iter()).ok_or_else(name)
    }
}

/// These values, which have to be the same in all the threads.
fn same(places: &[Value], threads: &[Thread]) -> Result<Vec<u64>, Fault> {
    let first: Vec<u64> = at(&threads[0].vars, places).collect();
    if threads.iter().all(|x| at(&x.vars, places).eq(first.iter().copied())) { Ok(first) } else { Err(Fault::NotTheSameBlock) }
}
fn corner(at: &[Value; 2], threads: &[Thread]) -> Result<[u64; 2], Fault> {
    let found = same(at, threads)?;
    Ok([found[0], found[1]])
}

/// Runs all the groups, with at most this many steps and numbers in memory. `values` is one of [`Description::accepted`].
/// It gives the tables that the kernel changes or gives, and adds to `seen` what its threads reached.
pub fn run(of: &Description, how: &How, values: &Values, given: &BTreeMap<String, Vec<f64>>, mut patience: u64, seen: &mut BTreeSet<Reached>) -> Result<BTreeMap<String, Vec<f64>>, Wrong> {
    let nowhere = |fault: Fault| Wrong { line: 1, fault };
    let sized = |sizes: &[Word]| sizes.iter().map(|x| value(x, values).expect("the reader looked for it")).collect::<Vec<u64>>();
    let count = |sizes: &[u64]| sizes.iter().try_fold(1u64, |all, x| all.checked_mul(*x)).filter(|x| *x <= patience).ok_or(nowhere(Fault::TooLong));
    let mut tables = BTreeMap::new();
    for (name, table) in &of.tables {
        let sizes = sized(&table.sizes);
        let count = count(&sizes)? as usize;
        let numbers = if table.way == Way::Give { vec![f64::NAN; count] } else { given[name].clone() };
        assert_eq!(numbers.len(), count, "{name} does not have the right size");
        let format = if let Set::Real(x) = table.set { Some(x) } else { None };
        let (written, read) = (vec![None; count], vec![None; if table.way == Way::Take { 0 } else { count }]);
        tables.insert(name.clone(), Table { name: name.clone(), way: table.way, format, sizes, numbers, written, read });
    }
    let sizes = |all: &[Memory]| all.iter().map(|x| sized(&x.sizes)).collect::<Vec<_>>();
    let (own_sizes, shared_sizes) = (sizes(&how.own), sizes(&how.shared));
    let team_sizes: Vec<Vec<u64>> = how.team.iter().map(|x| sized(&x.sizes)).collect();
    let mut needed = 0u64;
    for (all, times) in [(&own_sizes, how.threads as u64), (&shared_sizes, 1), (&team_sizes, 1)] {
        for x in all {
            needed = needed.saturating_add(count(x)?.saturating_mul(times));
        }
    }
    let many = sized(&how.groups.iter().map(|x| x.1.clone()).collect::<Vec<_>>());
    if needed > patience {
        return Err(nowhere(Fault::TooLong));
    }
    let mut code = vec![];
    flat(&how.body, &mut code);
    let mut done = vec![false; code.len()];
    let code_at = |k: usize| code.get(k);
    let start = |sizes: &[Vec<u64>]| sizes.iter().map(|x| vec![None; x.iter().product::<u64>() as usize]).collect::<Vec<_>>();
    for rank in 0..count(&many)? {
        let mut vars = vec![0.0; how.vars.len()];
        for var in &how.known {
            vars[*var] = values[&how.vars[*var].0] as f64;
        }
        let mut left = rank;
        for ((var, _), many) in how.groups.iter().zip(&many).rev() {
            vars[*var] = (left % many) as f64;
            left /= many;
        }
        let mut threads: Vec<Thread> = (0..how.threads)
            .map(|me| {
                let mut vars = vars.clone();
                vars[how.thread] = me as f64;
                Thread { at: 0, vars, own: start(&own_sizes) }
            })
            .collect();
        let shared = shared_sizes.iter().map(|x| vec![Cell::default(); x.iter().product::<u64>() as usize]).collect();
        let team = team_sizes.iter().map(|x| vec![None; x.iter().product::<u64>() as usize]).collect();
        let mut group = Group { how, rank, round: 0, shared, team, own_sizes: own_sizes.clone(), shared_sizes: shared_sizes.clone(), team_sizes: team_sizes.clone() };
        loop {
            // Each thread goes on alone until a step that all of them do.
            for (me, thread) in threads.iter_mut().enumerate() {
                while let Some(code) = code.get(thread.at) {
                    patience = patience.checked_sub(1).ok_or(nowhere(Fault::TooLong))?;
                    let vars = &mut thread.vars;
                    match code {
                        Code::Do(step) if matches!(step.does, Do::Wait | Do::AddTogether { .. } | Do::AddBefore { .. } | Do::ClearBlock(_) | Do::ReadBlock { .. } | Do::MultiplyAddBlocks { .. } | Do::WriteBlock { .. }) => break,
                        Code::Do(step) => {
                            done[thread.at] = true;
                            group.step(step, me as u32, thread, &mut tables).map_err(|fault| Wrong { line: step.line, fault })?;
                        }
                        Code::Set(var, x) => vars[*var] = get(vars, *x),
                        Code::Until(a, b, to) => if get(vars, *a) >= get(vars, *b) {
                            thread.at = *to;
                            continue;
                        },
                        Code::Again { line, var, by, to } => {
                            let (old, by) = (vars[*var], get(vars, *by));
                            if by == 0.0 || old + by > u32::MAX as f64 {
                                return Err(Wrong { line: *line, fault: Fault::NeverEnds });
                            }
                            vars[*var] = old + by;
                            // The end of a repeat is the only place that comes from before it.
                            let Some(Code::Until(_, end, _)) = code_at(*to) else { unreachable!("a repeat begins with its end") };
                            done[thread.at] |= old + by < get(vars, *end);
                            thread.at = *to;
                            continue;
                        }
                        Code::Unless(_, x, to) => if get(vars, *x) == 0.0 {
                            done[thread.at] = true;
                            thread.at = *to;
                            continue;
                        },
                        Code::Jump(to) => {
                            thread.at = *to;
                            continue;
                        }
                    }
                    thread.at += 1;
                }
            }
            let first = threads.iter().map(|x| x.at).min().expect("a group has threads");
            let Some(Code::Do(step)) = code.get(first) else { break };
            let wrong = |fault| Wrong { line: step.line, fault };
            if threads.iter().any(|x| x.at != first) {
                if !matches!(step.does, Do::AddTogether { is_alone: true, .. }) {
                    return Err(wrong(Fault::NotAllThere));
                }
                seen.insert(Reached::Alone(step.line));
            }
            done[first] = true;
            group.together(step, &mut threads, &mut tables).map_err(wrong)?;
            threads.iter_mut().filter(|x| x.at == first).for_each(|x| x.at += 1);
        }
    }
    seen.extend(done.iter().zip(&code).filter(|x| *x.0).filter_map(|x| reached(x.1)));
    let mut results = BTreeMap::new();
    for (name, table) in tables.into_iter().filter(|x| x.1.way != Way::Take) {
        if table.way == Way::Give && table.written.iter().any(|x| x.is_none()) {
            return Err(Wrong { line: of.tables[&name].line, fault: Fault::NeverWritten(name) });
        }
        results.insert(name, table.numbers);
    }
    Ok(results)
}
