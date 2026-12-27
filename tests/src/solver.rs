//! Shows, from the description of a kernel and for every size, that nothing is read or written outside the tables and that each
//! number of a result is written exactly once (ADR 0066).
//!
//! Each question goes to the solver Z3, which looks for sizes, groups, threads and turns of the repeats where the statement is
//! false. What a kernel reads in memory can be any number here, so a kernel whose places come from there can be right and not
//! shown to be. Sums and products are those of maths: that they stay under 32 bits is not shown.

use std::{
    collections::{BTreeMap, BTreeSet},
    io::Write,
    path::PathBuf,
    process::{Command, Stdio},
    rc::Rc,
};
use trognon::runtime::assembler::description::{
    Description, Values, Way, What, Whole,
    how::{self, Block, Do, How, Kind, Math, Value, Where},
    words::Word,
};
use trognon::runtime::plan::kernels::settings;
use trognon_program::{Format, Id, Kind as Kinds, One, Set, Step, Two};

/// How much work the solver does for one answer, in its own unit: as much as Verus gives it for one proof. It only decides when a
/// statement counts as not shown. A time would depend on what else the machine does.
const MOST_WORK: u32 = 30_000_000;

type Rcx = Rc<X>;
/// A whole number or a truth.
#[derive(Debug, Clone, PartialEq, Eq)]
enum X {
    Number(u64),
    /// A size, a group, a thread, a turn of a repeat, or a number that nobody knows.
    Name(usize),
    Of(&'static str, Vec<Rcx>),
    /// The number of a table that is only read, at these places: the same one each time.
    At(String, Vec<Rcx>),
}
fn of(what: &'static str, all: &[&Rcx]) -> Rcx {
    Rc::new(X::Of(what, all.iter().map(|x| (*x).clone()).collect()))
}
fn number(x: u64) -> Rcx {
    Rc::new(X::Number(x))
}
fn text(x: &X) -> String {
    match x {
        X::Number(x) => x.to_string(),
        X::Name(x) => format!("n{x}"),
        X::Of(what, all) => format!("({what} {})", all.iter().map(|x| text(x)).collect::<Vec<_>>().join(" ")),
        // Nothing under 0 is in a table.
        X::At(table, all) => format!("(abs (of_{table} {}))", all.iter().map(|x| text(x)).collect::<Vec<_>>().join(" ")),
    }
}
/// The same with these names replaced.
fn with(x: &Rcx, new: &BTreeMap<usize, Rcx>) -> Rcx {
    match &**x {
        X::Number(_) => x.clone(),
        X::Name(k) => new.get(k).unwrap_or(x).clone(),
        X::Of(what, all) => Rc::new(X::Of(what, all.iter().map(|x| with(x, new)).collect())),
        X::At(table, all) => Rc::new(X::At(table.clone(), all.iter().map(|x| with(x, new)).collect())),
    }
}
fn names_in(x: &X, all: &mut BTreeSet<usize>) {
    match x {
        X::Number(_) => {}
        X::Name(k) => drop(all.insert(*k)),
        X::Of(_, parts) | X::At(_, parts) => parts.iter().for_each(|x| names_in(x, all)),
    }
}
fn has(x: &X, names: &BTreeSet<usize>) -> bool {
    match x {
        X::Number(_) => false,
        X::Name(k) => names.contains(k),
        X::Of(_, all) | X::At(_, all) => all.iter().any(|x| has(x, names)),
    }
}

/// A read or a write, and when it happens.
struct Access {
    line: usize,
    name: String,
    places: Vec<Rcx>,
    sizes: Vec<Rcx>,
    when: Vec<Rcx>,
    /// What tells one time from another: the group, the thread and the turns.
    turns: Vec<usize>,
    /// The thread, when the group does it once, whichever thread is asked.
    any: Option<usize>,
    is_result: bool,
}

struct Walk<'a> {
    of: &'a Description,
    how: &'a How,
    /// What a person calls each name, when it has one.
    names: Vec<Option<String>>,
    known: BTreeMap<String, Rcx>,
    vars: Vec<Option<Rcx>>,
    when: Vec<Rcx>,
    turns: Vec<usize>,
    any: Option<usize>,
    thread: usize,
    found: Vec<Access>,
}

impl Walk<'_> {
    fn new_name(&mut self, name: Option<&str>) -> (usize, Rcx) {
        self.names.push(name.map(str::to_owned));
        (self.names.len() - 1, Rc::new(X::Name(self.names.len() - 1)))
    }
    fn word(&self, x: &Word) -> Rcx {
        match x {
            Word::Whole(x) => number(*x),
            Word::Name(x) => self.known[x].clone(),
        }
    }
    fn value(&self, x: &Value) -> Rcx {
        match x {
            Value::Whole(x) => number(*x as u64),
            Value::Var(x) => self.vars[*x].clone().expect("a name is given before it is read"),
        }
    }
    fn is_whole(&self, x: &Value) -> bool {
        matches!(x, Value::Whole(_)) || matches!(x, Value::Var(x) if self.how.vars[*x].1 == Kind::Whole)
    }
    fn access(&mut self, line: usize, name: &str, places: Vec<Rcx>, sizes: &[Word], is_result: bool) {
        let sizes = sizes.iter().map(|x| self.word(x)).collect();
        self.found.push(Access { line, name: name.into(), places, sizes, when: self.when.clone(), turns: self.turns.clone(), any: self.any, is_result });
    }
    fn memory(&mut self, line: usize, at: &Where, places: &[Value]) {
        let memory = match at {
            Where::Own(k) => &self.how.own[*k],
            Where::Shared(k) => &self.how.shared[*k],
        };
        let places = places.iter().map(|x| self.value(x)).collect();
        self.access(line, &memory.name, places, &memory.sizes, false);
    }
    fn block(&mut self, line: usize, x: &Block) {
        let blocks = &self.how.team[x.of];
        let places = x.places.iter().map(|x| self.value(x)).collect();
        self.access(line, &blocks.name, places, &blocks.sizes, false);
    }
    /// Every number of a block, at this corner of a table.
    fn blocks(&mut self, line: usize, table: &str, at: &[Value; 2], block: &Block, is_turned: bool, is_result: bool) {
        self.block(line, block);
        let blocks = &self.how.team[block.of];
        let long = if is_turned { [blocks.columns, blocks.rows] } else { [blocks.rows, blocks.columns] };
        let (turns, when) = (self.turns.clone(), self.when.len());
        self.any = Some(self.thread);
        let mut places = vec![];
        for (at, long) in at.iter().zip(long) {
            let (rank, inside) = self.new_name(None);
            self.turns.push(rank);
            self.when.push(of("<", &[&inside, &number(long as u64)]));
            places.push(of("+", &[&self.value(at), &inside]));
        }
        self.access(line, table, places, &self.of.tables[table].sizes, is_result);
        (self.turns, self.any) = (turns, None);
        self.when.truncate(when);
    }

    fn steps(&mut self, all: &[how::Step]) {
        for how::Step { line, does } in all {
            let line = *line;
            match does {
                Do::Number { .. } | Do::Wait => {}
                Do::Calculate { to, how, of: given } => self.vars[*to] = Some(self.calculate(*to, *how, given)),
                Do::Load { to, from, places } => {
                    self.memory(line, from, places);
                    self.vars[*to] = Some(self.new_name(None).1);
                }
                Do::Store { to, places, .. } => self.memory(line, to, places),
                Do::AddTo { to, places, .. } => self.memory(line, &Where::Shared(*to), places),
                Do::Read { to, table, places } | Do::Write { table, places, value: Value::Var(to) } => {
                    let is_write = matches!(does, Do::Write { .. });
                    let places: Vec<Rcx> = places.iter().map(|x| self.value(x)).collect();
                    let from = &self.of.tables[table];
                    if !is_write {
                        let is_known = from.way == Way::Take && from.set == Set::Natural && !places.is_empty();
                        self.vars[*to] = Some(if is_known { Rc::new(X::At(table.clone(), places.clone())) } else { self.new_name(None).1 });
                    }
                    self.access(line, table, places, &from.sizes, is_write);
                }
                Do::Write { table, places, .. } => {
                    let places = places.iter().map(|x| self.value(x)).collect();
                    self.access(line, table, places, &self.of.tables[table].sizes, true);
                }
                Do::Repeat { var, from, to, by, body } => {
                    let when = self.when.len();
                    let (rank, turn) = self.new_name(None);
                    let now = of("+", &[&self.value(from), &of("*", &[&turn, &self.value(by)])]);
                    self.when.push(of("<", &[&now, &self.value(to)]));
                    self.vars[*var] = Some(now);
                    self.turns.push(rank);
                    self.steps(body);
                    self.turns.pop();
                    self.when.truncate(when);
                }
                Do::If { condition, yes, no } => {
                    let condition = self.value(condition);
                    for (side, body) in [(condition.clone(), yes), (of("not", &[&condition]), no)] {
                        self.when.push(side);
                        self.steps(body);
                        self.when.pop();
                    }
                }
                Do::AddTogether { to, .. } | Do::AddBefore { to, .. } => self.vars[*to] = Some(self.new_name(None).1),
                Do::ClearBlock(x) => self.block(line, x),
                Do::ReadBlock { to, table, at, is_turned } => self.blocks(line, table, at, to, *is_turned, false),
                Do::MultiplyAddBlocks { to, left, right } => [to, left, right].into_iter().for_each(|x| self.block(line, x)),
                Do::WriteBlock { table, at, from } => self.blocks(line, table, at, from, false, true),
            }
        }
    }

    fn calculate(&mut self, to: usize, how: Math, given: &[Value]) -> Rcx {
        let is_truth = self.how.vars[to].1 == Kind::Truth;
        let is_known = given.iter().all(|x| self.is_whole(x) || matches!(x, Value::Var(x) if self.how.vars[*x].1 == Kind::Truth));
        if self.how.vars[to].1 != Kind::Real && is_known {
            let all: Vec<Rcx> = given.iter().map(|x| self.value(x)).collect();
            let same = |what| Some(of(what, &all.iter().collect::<Vec<_>>()));
            let found = match how {
                Math::Add => same("+"),
                Math::Multiply => same("*"),
                // Under 0, the hardware turns around.
                Math::Subtract => Some(of("mod", &[&same("-").unwrap(), &number(1 << 32)])),
                Math::Quotient => same("div"),
                Math::Remainder => same("mod"),
                Math::QuotientUp => Some(of("div", &[&of("-", &[&of("+", &[&all[0], &all[1]]), &number(1)]), &all[1]])),
                Math::Smallest => Some(of("ite", &[&same("<").unwrap(), &all[0], &all[1]])),
                Math::Largest => Some(of("ite", &[&same("<").unwrap(), &all[1], &all[0]])),
                Math::Less => same("<"),
                Math::Same => same("="),
                Math::Both => same("and"),
                Math::Either => same("or"),
                Math::Opposite => same("not"),
                Math::Choose => same("ite"),
                // With a number that is known, they are divisions by powers of 2.
                Math::ShiftLeft | Math::ShiftRight | Math::BothBits => match &*all[1] {
                    X::Number(x) if how == Math::BothBits && (x + 1).is_power_of_two() => Some(of("mod", &[&all[0], &number(x + 1)])),
                    X::Number(x @ 0..32) if how == Math::ShiftRight => Some(of("div", &[&all[0], &number(1 << x)])),
                    X::Number(x @ 0..32) if how == Math::ShiftLeft => Some(of("mod", &[&of("*", &[&all[0], &number(1 << x)]), &number(1 << 32)])),
                    _ => None,
                },
                Math::WholeOf => Some(of("ite", &[&all[0], &number(1), &number(0)])),
                _ => None,
            };
            if let Some(found) = found {
                return found;
            }
        }
        let any = self.new_name(None).1;
        if is_truth { of("=", &[&any, &number(0)]) } else { any }
    }
}

/// A read of the maths, where it happens for every value of these turns.
struct Read {
    table: Id,
    places: Vec<Rcx>,
    when: Vec<Rcx>,
    turns: BTreeSet<usize>,
}
/// Goes through what a kernel calculates. A size for which these maths read outside of a table is no size of the kernel.
struct Maths<'a> {
    what: &'a What,
    known: BTreeMap<Id, Rcx>,
    next: usize,
    when: Vec<Rcx>,
    turns: BTreeSet<usize>,
    found: Vec<Read>,
}
impl Maths<'_> {
    fn any(&mut self) -> Rcx {
        self.next += 1;
        Rc::new(X::Name(self.next - 1))
    }
    fn index(&mut self, id: Id) {
        let Step::Index { limit } = self.what.program.step(id) else { return };
        let limit = self.value(*limit);
        let x = self.any();
        self.turns.insert(self.next - 1);
        self.when.push(of("<", &[&x, &limit]));
        self.known.insert(id, x);
    }
    /// The value of a step, whose reads are added on the way.
    fn value(&mut self, id: Id) -> Rcx {
        if let Some(x) = self.known.get(&id) {
            return x.clone();
        }
        let p = &self.what.program;
        let truth = |x: Rcx| of("ite", &[&x, &number(1), &number(0)]);
        match p.step(id) {
            Step::Number(x) if x.fract() == 0.0 && *x >= 0.0 => number(*x as u64),
            Step::Two(what, a, b) => {
                let (a, b) = (self.value(*a), self.value(*b));
                match what {
                    _ if p.known(id).kind == Kinds::Real(Format::Real32) => self.any(),
                    Two::Add => of("+", &[&a, &b]),
                    Two::Subtract => of("-", &[&a, &b]),
                    Two::Multiply => of("*", &[&a, &b]),
                    Two::Less => truth(of("<", &[&a, &b])),
                    Two::Equal => truth(of("=", &[&a, &b])),
                    Two::Divide => self.any(),
                }
            }
            Step::One(One::Floor, x) if matches!(p.step(*x), Step::Two(Two::Divide, ..)) => {
                let Step::Two(_, a, b) = p.step(*x) else { unreachable!("it was just seen") };
                let (a, b) = (self.value(*a), self.value(*b));
                of("div", &[&a, &b])
            }
            Step::One(_, x) => {
                self.value(*x);
                self.any()
            }
            Step::If { condition, yes, no } => {
                let condition = of("not", &[&of("=", &[&self.value(*condition), &number(0)])]);
                let mut side = |when: Rcx, id: Id| {
                    // What is known of a step on one side is not known on the other.
                    let known = self.known.clone();
                    self.when.push(when);
                    let x = self.value(id);
                    self.when.pop();
                    self.known = known;
                    x
                };
                let (yes, no) = (side(condition.clone(), *yes), side(of("not", &[&condition]), *no));
                of("ite", &[&condition, &yes, &no])
            }
            Step::Last { before } => {
                let Step::Before { index, start, next: Some(next) } = p.step(*before) else { unreachable!("the program is right") };
                self.value(*start);
                let (known, turns, when) = (self.known.clone(), self.turns.clone(), self.when.len());
                self.index(*index);
                let x = self.any();
                self.known.insert(*before, x);
                self.value(*next);
                (self.known, self.turns) = (known, turns);
                self.when.truncate(when);
                self.any()
            }
            Step::At { table, places } => {
                let places: Vec<Rcx> = places.iter().map(|x| self.value(*x)).collect();
                if matches!(p.step(*table), Step::Given { .. }) {
                    self.found.push(Read { table: *table, places: places.clone(), when: self.when.clone(), turns: self.turns.clone() });
                    let name = self.what.tables.iter().find(|x| x.1 == table).map(|x| x.0.clone());
                    if let (Some(name), Step::Given { set: Set::Natural, .. }, false) = (name, p.step(*table), places.is_empty()) {
                        return Rc::new(X::At(name, places));
                    }
                }
                self.any()
            }
            _ => self.any(),
        }
    }
}

/// The sum as numbers that multiply what the turns change, and the rest.
fn terms(x: &Rcx, turns: &BTreeSet<usize>, by: &Rcx, all: &mut Vec<(Rcx, Rcx)>, rest: &mut Vec<Rcx>) {
    let times = |x: &Rcx| if **by == X::Number(1) { x.clone() } else { of("*", &[by, x]) };
    match &**x {
        _ if !has(x, turns) => rest.push(times(x)),
        X::Of("+", parts) => parts.iter().for_each(|x| terms(x, turns, by, all, rest)),
        X::Of("*", parts) if !has(&parts[1], turns) => terms(&parts[0], turns, &times(&parts[1]), all, rest),
        X::Of("*", parts) if !has(&parts[0], turns) => terms(&parts[1], turns, &times(&parts[0]), all, rest),
        _ => all.push((by.clone(), x.clone())),
    }
}
/// Guesses the turns for which these expressions have these values. The solver judges the guess afterwards. `order` says which
/// term of each sum counts as the largest.
fn guess(x: &Rcx, value: Rcx, turns: &BTreeSet<usize>, order: usize, is_part: bool, found: &mut BTreeMap<usize, Rcx>) {
    match &**x {
        X::Name(k) if turns.contains(k) => {
            let whole = match found.get(k) {
                None => value,
                // Such as a thread whose quotient is known by one place and whose remainder by another.
                Some(x) if is_part => of("+", &[x, &value]),
                Some(_) => return,
            };
            found.insert(*k, whole);
        }
        X::Of("div", parts) => guess(&parts[0], of("*", &[&value, &parts[1]]), turns, order, true, found),
        X::Of("mod", parts) => guess(&parts[0], value, turns, order, true, found),
        X::Of("ite", parts) => guess(&parts[1], value, turns, order, is_part, found),
        _ => {
            let (mut all, mut rest) = (vec![], vec![]);
            terms(x, turns, &number(1), &mut all, &mut rest);
            if all.is_empty() || all.len() == 1 && all[0].1 == *x {
                return;
            }
            let mut left = rest.iter().fold(value, |all, x| of("-", &[&all, x]));
            let mut order = order;
            while !all.is_empty() {
                let (by, x) = all.remove(order % all.len());
                order /= all.len() + 1;
                let is_last = all.is_empty() && *by == X::Number(1);
                guess(&x, if is_last { left.clone() } else { of("div", &[&left, &by]) }, turns, order, is_part, found);
                left = of("mod", &[&left, &by]);
            }
        }
    }
}
/// What the divisions of this expression divide by. Nothing is read at a place that no number says.
fn divisors(x: &X) -> Vec<Rcx> {
    match x {
        X::Of(what, all) => all.iter().flat_map(|x| divisors(x)).chain((*what == "div").then(|| all[1].clone())).collect(),
        _ => vec![],
    }
}
fn always_true() -> Rcx {
    of("=", &[&number(0), &number(0)])
}
/// The most directions of a table whose places are asked for.
const MOST_PLACES: usize = 8;
/// Finds the turns for which the first expression becomes the second one, part by part.
fn is_like(x: &Rcx, other: &Rcx, turns: &BTreeSet<usize>, found: &mut BTreeMap<usize, Rcx>) -> bool {
    fn added(x: &Rcx, all: &mut Vec<Rcx>) {
        match &**x {
            X::Of("+", parts) => parts.iter().for_each(|x| added(x, all)),
            _ => all.push(x.clone()),
        }
    }
    let is_turn = |x: &Rcx| matches!(&**x, X::Name(k) if turns.contains(k));
    match (&**x, &**other) {
        (X::Name(k), _) if turns.contains(k) => *found.entry(*k).or_insert(other.clone()) == *other,
        _ if !has(x, turns) => x == other,
        (X::Of("+", _), _) => {
            let (mut mine, mut theirs) = (vec![], vec![]);
            added(x, &mut mine);
            added(other, &mut theirs);
            // An index alone takes what the others leave.
            mine.sort_by_key(|x| is_turn(x));
            for x in mine {
                if is_turn(&x) {
                    let rest = std::mem::take(&mut theirs).into_iter().reduce(|a, b| of("+", &[&a, &b])).unwrap_or(number(0));
                    if !is_like(&x, &rest, turns, found) {
                        return false;
                    }
                    continue;
                }
                let place = theirs.iter().position(|y| {
                    let mut new = found.clone();
                    let is_right = is_like(&x, y, turns, &mut new);
                    if is_right {
                        *found = new;
                    }
                    is_right
                });
                let Some(place) = place else { return false };
                theirs.remove(place);
            }
            theirs.is_empty()
        }
        (X::Of(a, x), X::Of(b, y)) if a == b && x.len() == y.len() => {
            let before = found.clone();
            if x.iter().zip(y).all(|(x, y)| is_like(x, y, turns, found)) {
                return true;
            }
            *found = before;
            *a == "*" && is_like(&x[0], &y[1], turns, found) && is_like(&x[1], &y[0], turns, found)
        }
        _ => false,
    }
}
/// How many orders are tried for the terms of a sum: all of them for four terms.
const ORDERS: usize = 24;

struct Question {
    line: usize,
    /// What is wrong when the answer is yes.
    wrong: String,
    names: usize,
    all: Vec<Rcx>,
    /// The result whose numbers are looked for. One answer is enough among those of a result.
    of: Option<String>,
}

/// The faults that the solver finds in a description, and what it cannot show. One line for each step.
pub fn solve(of: &Description) -> Vec<String> {
    let all = settings(of);
    let found = crate::shared_out(0..all.len() as u64, |k| solve_one(of, &all[k as usize]));
    let mut faults = BTreeMap::new();
    for (line, kind, why) in found.into_iter().flatten() {
        faults.entry((line, kind)).or_insert(why);
    }
    faults.into_iter().map(|((line, _), why)| format!("description.toml:{line}: {why}")).collect()
}

fn solve_one(from: &Description, chosen: &Values) -> Vec<(usize, String, String)> {
    let how = from.how().expect("the description was read");
    let mut w = Walk { of: from, how: &how, names: vec![], known: BTreeMap::new(), vars: vec![None; how.vars.len()], when: vec![], turns: vec![], any: None, thread: 0, found: vec![] };
    w.known.extend(chosen.iter().map(|(name, x)| (name.clone(), number(*x))));
    let mut always = vec![];
    for (name, only) in &from.sizes {
        let x = only.map_or_else(|| w.new_name(Some(name)).1, number);
        always.push(of("<", &[&x, &number(1 << 32)]));
        w.known.insert(name.clone(), x);
    }
    let sizes = w.names.len();
    for count in &from.counts {
        let [a, b] = [0, 1].map(|k| w.word(&count.of[k]));
        let x = match count.how {
            Whole::Add => of("+", &[&a, &b]),
            Whole::Multiply => of("*", &[&a, &b]),
            Whole::Subtract => {
                always.push(of("<=", &[&b, &a]));
                of("-", &[&a, &b])
            }
            Whole::Quotient | Whole::QuotientUp | Whole::Remainder => {
                always.push(of("<", &[&number(0), &b]));
                match count.how {
                    Whole::Quotient => of("div", &[&a, &b]),
                    Whole::Remainder => of("mod", &[&a, &b]),
                    _ => of("div", &[&of("-", &[&of("+", &[&a, &b]), &number(1)]), &b]),
                }
            }
            Whole::Smallest => of("ite", &[&of("<", &[&a, &b]), &a, &b]),
            Whole::Largest => of("ite", &[&of("<", &[&a, &b]), &b, &a]),
        };
        w.known.insert(count.name.clone(), x);
    }
    always.extend(from.musts.iter().map(|[a, b]| of("=", &[&w.word(a), &w.word(b)])));
    for (k, name) in from.settings.keys().chain(from.sizes.iter().map(|x| &x.0)).chain(from.counts.iter().map(|x| &x.name)).enumerate() {
        w.vars[how.known[k]] = Some(w.known[name].clone());
    }
    for (var, many) in &how.groups {
        let (rank, x) = w.new_name(Some(&how.vars[*var].0));
        w.when.push(of("<", &[&x, &w.word(many)]));
        w.turns.push(rank);
        w.vars[*var] = Some(x);
    }
    let (rank, x) = w.new_name(Some(&how.vars[how.thread].0));
    w.when.push(of("<", &[&x, &number(how.threads as u64)]));
    w.turns.push(rank);
    w.thread = rank;
    w.vars[how.thread] = Some(x);
    w.steps(&how.body);
    // The names of a second time, for two writes at one place.
    let (first, accesses) = (w.names.len(), std::mem::take(&mut w.found));
    let what = from.what(u32::MAX).expect("the description was read");
    let known = what.sizes.iter().filter_map(|(name, id)| Some((*id, w.known.get(name)?.clone()))).collect();
    let mut maths = Maths { what: &what, known, next: 2 * first + MOST_PLACES, when: vec![], turns: BTreeSet::new(), found: vec![] };
    for result in &what.results {
        let known = maths.known.clone();
        result.along.iter().for_each(|x| maths.index(*x));
        result.places.iter().chain([&result.value]).for_each(|x| drop(maths.value(*x)));
        (maths.known, maths.when, maths.turns) = (known, vec![], BTreeSet::new());
    }
    let reads = maths.found;
    // The maths read inside of this table for every turn, so also for those where they read this place.
    let inside = |table: &str, places: &[Rcx], sizes: &[Rcx]| -> Vec<Rcx> {
        let Some(id) = what.tables.get(table) else { return vec![] };
        let mut all = vec![];
        for x in reads.iter().filter(|x| x.table == *id) {
            let turns = &x.turns;
            for order in 0..=ORDERS {
                let mut turn = BTreeMap::new();
                // First as the maths and the kernel write it, because this keeps more than the value of the place.
                let is_written_alike = order == 0 && x.places.iter().zip(places).all(|(x, place)| is_like(x, place, turns, &mut turn));
                if order == 0 && !is_written_alike {
                    turn.clear();
                }
                if !is_written_alike {
                    x.places.iter().zip(places).for_each(|(x, value)| guess(x, value.clone(), turns, order, false, &mut turn));
                }
                x.turns.iter().filter(|x| !turn.contains_key(x)).copied().collect::<Vec<_>>().into_iter().for_each(|x| drop(turn.insert(x, number(0))));
                let when: Vec<Rcx> = x.when.iter().map(|x| with(x, &turn)).chain(turn.values().map(|x| of("<=", &[&number(0), x]))).collect();
                let is_inside: Vec<Rcx> = x.places.iter().zip(sizes).flat_map(|(x, size)| [of("<=", &[&number(0), &with(x, &turn)]), of("<", &[&with(x, &turn), size])]).collect();
                let divisors: Vec<Rcx> = x.places.iter().flat_map(|x| divisors(x)).map(|x| of("<", &[&number(0), &x])).collect();
                let new = of("=>", &[&of("and", &when.iter().chain([&always_true()]).collect::<Vec<_>>()), &of("and", &is_inside.iter().chain(&divisors).chain([&always_true()]).collect::<Vec<_>>())]);
                if !all.contains(&new) {
                    all.push(new);
                }
                if is_written_alike {
                    break;
                }
            }
        }
        all
    };
    // Trognon starts no kernel for a result without a number.
    for table in from.tables.values().filter(|x| x.way == Way::Give) {
        always.extend(table.sizes.iter().map(|x| of("<", &[&number(0), &w.word(x)])));
    }
    let mut questions: Vec<Question> = vec![];
    let mut ask = |of: Option<&String>, line, wrong: String, names, more: Vec<Rcx>| questions.push(Question { line, wrong, names, all: always.iter().cloned().chain(more).collect(), of: of.cloned() });
    for x in &accesses {
        for (k, (place, size)) in x.places.iter().zip(&x.sizes).enumerate() {
            let is_outside = of("or", &[&of("<", &[place, &number(0)]), &of("<=", &[size, place])]);
            ask(None, x.line, format!("the place {k} is outside of {}", x.name), first, x.when.iter().cloned().chain(inside(&x.name, &x.places, &x.sizes)).chain([is_outside]).collect());
        }
    }
    let writes: Vec<&Access> = accesses.iter().filter(|x| x.is_result).collect();
    for (k, a) in writes.iter().enumerate() {
        for (j, b) in writes[k..].iter().enumerate().filter(|x| x.1.name == a.name) {
            // Everything but the sizes can be different the second time.
            let again: BTreeMap<usize, Rcx> = (0..first).filter(|x| *x >= sizes).map(|x| (x, Rc::new(X::Name(first + x)))).collect();
            let mut all: Vec<Rcx> = a.when.iter().cloned().chain(b.when.iter().map(|x| with(x, &again))).collect();
            all.extend(a.places.iter().zip(&b.places).map(|(x, y)| of("=", &[x, &with(y, &again)])));
            if j == 0 {
                let same: Vec<Rcx> = a.turns.iter().filter(|x| a.any != Some(**x)).map(|x| of("=", &[&Rc::new(X::Name(*x)), &again[x]])).collect();
                all.push(of("not", &[&of("and", &same.iter().collect::<Vec<_>>())]));
            }
            ask(None, b.line, format!("a number of {} is written twice", a.name), 2 * first, all);
        }
    }
    for (name, table) in from.tables.iter().filter(|x| x.1.way == Way::Give) {
        let mine: Vec<&&Access> = writes.iter().filter(|x| x.name == *name).collect();
        let places: Vec<Rcx> = (0..table.sizes.len()).map(|k| Rc::new(X::Name(first + k))).collect();
        let line = mine.first().map_or(table.line, |x| x.line);
        let missing = || format!("a number of {name} may never be written");
        assert!(places.len() <= MOST_PLACES);
        let mut all: Vec<Rcx> = places.iter().zip(&table.sizes).map(|(x, size)| of("<", &[x, &w.word(size)])).collect();
        for x in &mine {
            let turns: BTreeSet<usize> = x.turns.iter().copied().collect();
            let mut tried: Vec<BTreeMap<usize, Rcx>> = vec![];
            for order in 0..ORDERS {
                let mut turn = BTreeMap::new();
                x.places.iter().zip(&places).for_each(|(x, value)| guess(x, value.clone(), &turns, order, false, &mut turn));
                for x in &turns {
                    turn.entry(*x).or_insert(number(0));
                }
                if !tried.contains(&turn) {
                    let is_there = x.places.iter().zip(&places).map(|(x, y)| of("=", &[&with(x, &turn), y]));
                    let is_natural = turn.values().map(|x| of("<=", &[&number(0), x]));
                    let right: Vec<Rcx> = x.when.iter().map(|x| with(x, &turn)).chain(is_there).chain(is_natural).collect();
                    let is_not = of("not", &[&of("and", &right.iter().collect::<Vec<_>>())]);
                    // Alone, a guess is easier to judge.
                    ask(Some(name), line, missing(), first + places.len(), all[..places.len()].iter().cloned().chain([is_not.clone()]).collect());
                    all.push(is_not);
                    tried.push(turn);
                }
            }
        }
        // Several steps can write a result together.
        if mine.len() != 1 {
            ask(Some(name), line, missing(), first + places.len(), all);
        }
    }
    let tables: Vec<(String, usize)> = from.tables.iter().map(|(name, x)| (name.clone(), x.sizes.len())).collect();
    answers(&tables, &questions, &w.names, chosen)
}

/// Facts that hold for every division by a size, which the solver does not find alone: a = d (a div d) + a mod d, and a < x d
/// gives a div d < x.
fn facts(all: &[Rcx]) -> Vec<Rcx> {
    fn look(x: &Rcx, divided: &mut BTreeMap<String, (Rcx, Rcx)>, products: &mut BTreeMap<String, (Rcx, Rcx)>) {
        let (X::Of(_, parts) | X::At(_, parts)) = &**x else { return };
        parts.iter().for_each(|x| look(x, divided, products));
        let X::Of(what, _) = &**x else { return };
        if matches!(*what, "div" | "mod" | "*") && !matches!(*parts[1], X::Number(_)) {
            let to = if *what == "*" { &mut *products } else { divided };
            to.insert(format!("{} {}", text(&parts[0]), text(&parts[1])), (parts[0].clone(), parts[1].clone()));
        }
        if *what == "*" && !matches!(*parts[0], X::Number(_)) {
            products.insert(format!("{} {}", text(&parts[1]), text(&parts[0])), (parts[1].clone(), parts[0].clone()));
        }
    }
    let (mut divided, mut products) = (BTreeMap::new(), BTreeMap::new());
    all.iter().for_each(|x| look(x, &mut divided, &mut products));
    let mut found = vec![];
    for (a, d) in divided.values() {
        let (quotient, rest, is_right) = (of("div", &[a, d]), of("mod", &[a, d]), of("<", &[&number(0), d]));
        let whole = of("=", &[a, &of("+", &[&of("*", &[&quotient, d]), &rest])]);
        found.push(of("=>", &[&is_right, &whole]));
        for (x, _) in products.values().filter(|x| x.1 == *d) {
            found.push(of("=>", &[&of("and", &[&is_right, &of("<", &[a, &of("*", &[x, d])])]), &of("<", &[&quotient, x])]));
        }
    }
    found
}

/// The solver that comes with Verus.
fn solver() -> PathBuf {
    let paths = std::env::var_os("PATH").unwrap_or_default();
    let verus = std::env::split_paths(&paths).map(|x| x.join(format!("verus{}", std::env::consts::EXE_SUFFIX))).find(|x| x.is_file());
    let verus = verus.expect("Verus has to be installed: its solver, Z3, serves here (requirements.toml)");
    verus.canonicalize().unwrap().with_file_name(format!("z3{}", std::env::consts::EXE_SUFFIX))
}

fn answers(tables: &[(String, usize)], all: &[Question], names: &[Option<String>], chosen: &Values) -> Vec<(usize, String, String)> {
    let mut said = format!("(set-option :rlimit {MOST_WORK})\n");
    for (name, sizes) in tables {
        said += &format!("(declare-fun of_{name} ({}) Int)\n", vec!["Int"; *sizes].join(" "));
    }
    for (k, x) in all.iter().enumerate() {
        said += "(push)\n";
        let mut there: BTreeSet<usize> = (0..x.names).collect();
        x.all.iter().for_each(|x| names_in(x, &mut there));
        there.iter().for_each(|k| said += &format!("(declare-const n{k} Int) (assert (<= 0 n{k}))\n"));
        x.all.iter().chain(&facts(&x.all)).for_each(|x| said += &format!("(assert {})\n", text(x)));
        let named: Vec<usize> = (0..names.len().min(x.names)).filter(|k| names[*k].is_some()).collect();
        let named: String = named.iter().map(|k| format!(" n{k}")).collect();
        said += &format!("(echo \"question {k}\")\n(check-sat)\n(get-value ({}))\n(pop)\n", named.trim());
    }
    let mut child = Command::new(solver()).args(["-in", "-smt2"]).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().expect("the solver starts");
    let mut to = child.stdin.take().unwrap();
    let sent = std::thread::spawn(move || to.write_all(said.as_bytes()));
    let found = child.wait_with_output().unwrap();
    sent.join().unwrap().expect("the solver reads the questions");
    let found = String::from_utf8_lossy(&found.stdout).into_owned();
    let (mut faults, mut shown, mut missing) = (vec![], BTreeSet::new(), vec![]);
    let answers: Vec<&str> = found.split("question ").skip(1).collect();
    assert_eq!(answers.len(), all.len(), "the solver stopped:\n{found}");
    for (x, answer) in all.iter().zip(answers) {
        let mut lines = answer.lines().skip(1);
        let end = lines.next().unwrap_or_default();
        if let (Some(of), "unsat") = (&x.of, end) {
            shown.insert(of);
        }
        let count = faults.len();
        let settings = chosen.iter().map(|(name, x)| format!("{name} = {x}"));
        match end {
            "unsat" => {}
            "sat" => {
                let values = lines.collect::<Vec<_>>().join(" ");
                let value = |k: usize| Some(values.split(&format!("(n{k} ")).nth(1)?.split(')').next()?.to_owned());
                let shown = names.iter().enumerate().filter_map(|(k, name)| Some(format!("{} = {}", name.as_ref()?, value(k)?)));
                faults.push((x.line, x.wrong.clone(), format!("{} (with {})", x.wrong, settings.chain(shown).collect::<Vec<_>>().join(", "))));
            }
            "unknown" | "timeout" => faults.push((x.line, x.wrong.clone(), format!("nothing shows that this is false: {} (with {})", x.wrong, settings.collect::<Vec<_>>().join(", ")))),
            other => panic!("the solver does not understand a question: {other}"),
        }
        if let Some(of) = &x.of {
            missing.extend(faults.drain(count..).map(|x| (of, x)));
        }
    }
    // Every wrong guess has a place that it does not write, and it says nothing when another guess is right.
    let missing = missing.into_iter().filter(|x| !shown.contains(x.0)).map(|x| x.1);
    faults.extend(missing);
    faults
}
