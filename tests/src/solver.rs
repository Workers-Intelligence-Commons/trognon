//! Shows, from the description of a kernel and for every size that it accepts, that what it calculates reads nothing outside of the
//! tables and gives each number of a result exactly once. Then it looks for the sizes where a mistake is likely (ADR 0073).
//!
//! Each question goes to the solver Z3, which looks for sizes and indices where the statement is false. What a table holds can be
//! any number here, so a place that is a number of a table is left out: Trognon looks at these numbers in each run. Sums and
//! products are those of maths: that they stay under 32 bits is not shown.

use std::{
    collections::{BTreeMap, BTreeSet},
    io::Write,
    path::PathBuf,
    process::{Command, Stdio},
    rc::Rc,
};
use trognon::kernel_selection::kernel_descriptions::{Description, Values, What, sizes::holds};
use trognon::kernel_selection::trees::{Node, Tree};
use trognon_user_program::{Id, Kind as Kinds, One, Set, Step, Two};

/// How much work the solver does for one answer, in its own unit: as much as Verus gives it for one proof. It only decides when a
/// statement counts as not shown. A time would depend on what else the machine does.
const MOST_WORK: u32 = 30_000_000;

type Rcx = Rc<X>;
/// A whole number or a truth.
#[derive(Debug, Clone, PartialEq, Eq)]
enum X {
    Number(u64),
    /// A size, an index or a place, so never under 0.
    Name(usize),
    /// A number that nobody knows, which can be under 0.
    Unknown(usize),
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
        X::Unknown(x) => format!("u{x}"),
        X::Of(what, all) => format!("({what} {})", all.iter().map(|x| text(x)).collect::<Vec<_>>().join(" ")),
        // Nothing under 0 is in a table.
        X::At(table, all) => format!("(abs (of_{table} {}))", all.iter().map(|x| text(x)).collect::<Vec<_>>().join(" ")),
    }
}
/// The same with these names replaced.
fn with(x: &Rcx, new: &BTreeMap<usize, Rcx>) -> Rcx {
    match &**x {
        X::Number(_) | X::Unknown(_) => x.clone(),
        X::Name(k) => new.get(k).unwrap_or(x).clone(),
        X::Of(what, all) => Rc::new(X::Of(what, all.iter().map(|x| with(x, new)).collect())),
        X::At(table, all) => Rc::new(X::At(table.clone(), all.iter().map(|x| with(x, new)).collect())),
    }
}
fn not(x: &Rcx) -> Rcx {
    of("not", &[x])
}
fn all_of(all: &[Rcx]) -> Rcx {
    of("and", &all.iter().chain([&always_true()]).collect::<Vec<_>>())
}
/// Whether it reads a number of a table.
fn is_read(x: &X) -> bool {
    match x {
        X::At(..) => true,
        X::Of(_, all) => all.iter().any(|x| is_read(x)),
        _ => false,
    }
}
fn names_in(x: &X, names: &mut BTreeSet<usize>, unknown: &mut BTreeSet<usize>) {
    match x {
        X::Number(_) => {}
        X::Name(k) => drop(names.insert(*k)),
        X::Unknown(k) => drop(unknown.insert(*k)),
        X::Of(_, parts) | X::At(_, parts) => parts.iter().for_each(|x| names_in(x, names, unknown)),
    }
}
fn has(x: &X, names: &BTreeSet<usize>) -> bool {
    match x {
        X::Number(_) | X::Unknown(_) => false,
        X::Name(k) => names.contains(k),
        X::Of(_, all) | X::At(_, all) => all.iter().any(|x| has(x, names)),
    }
}

fn always_true() -> Rcx {
    of("=", &[&number(0), &number(0)])
}

/// Sizes as the solver has them, and what holds because the kernel accepts them.
struct Sizes<'a> {
    chosen: &'a Values,
    known: BTreeMap<String, Rcx>,
    always: Vec<Rcx>,
}
impl Sizes<'_> {
    /// A number of maths, as a whole number over another one, which is over 0.
    fn exact(&mut self, x: &Tree) -> (Rcx, Rcx) {
        let one = number(1);
        let truth = |x: Rcx| (of("ite", &[&x, &number(1), &number(0)]), number(1));
        let (sign, given) = match &x.node {
            Node::Number(x) if *x < 0.0 => return (of("-", &[&number(0), &number(-*x as u64)]), one),
            Node::Number(x) => return (number(*x as u64), one),
            Node::Name(x) => return (self.known[x].clone(), one),
            Node::List(_) => x.call().expect("the description was read"),
        };
        if let ("if", [condition, yes, no]) = (sign, given) {
            if let Ok(is_yes) = holds(condition, self.chosen) {
                return self.exact(if is_yes { yes } else { no });
            }
            let condition = not(&of("=", &[&self.exact(condition).0, &number(0)]));
            // What makes one side exist is not asked for when the other one is chosen.
            let mut side = |when: &Rcx, x: &Tree| {
                let from = self.always.len();
                let found = self.exact(x);
                self.always[from..].iter_mut().for_each(|x| *x = of("=>", &[when, x]));
                found
            };
            let ((a, b), (c, d)) = (side(&condition, yes), side(&not(&condition), no));
            return (of("ite", &[&condition, &a, &c]), of("ite", &[&condition, &b, &d]));
        }
        let all: Vec<(Rcx, Rcx)> = given.iter().map(|x| self.exact(x)).collect();
        let times = |a: &Rcx, b: &Rcx| match (&**a, &**b) {
            (X::Number(1), _) => b.clone(),
            (_, X::Number(1)) => a.clone(),
            _ => of("*", &[a, b]),
        };
        let [(a, b), rest @ ..] = &all[..] else { unreachable!("the description was read") };
        let [(c, d)] = rest else { return (if **b == X::Number(1) { a.clone() } else { of("div", &[a, b]) }, one) };
        let (left, right, under) = (times(a, d), times(c, b), times(b, d));
        match sign {
            "+" => (of("+", &[&left, &right]), under),
            "-" => (of("-", &[&left, &right]), under),
            "*" => (times(a, c), under),
            "<" => truth(of("<", &[&left, &right])),
            "=" => truth(of("=", &[&left, &right])),
            // No size is accepted when something is divided by 0.
            _ if matches!(**c, X::Number(x) if x > 0) => (left, times(b, c)),
            _ if matches!(**c, X::Name(_)) => {
                self.always.push(of("<", &[&number(0), c]));
                (left, times(b, c))
            }
            _ => {
                self.always.push(not(&of("=", &[c, &number(0)])));
                let is_over = of("<", &[&number(0), c]);
                let side = |x: &Rcx| of("ite", &[&is_over, x, &of("-", &[&number(0), x])]);
                (side(&left), times(b, &side(c)))
            }
        }
    }
    /// A size is a whole number from 0, and no other one is accepted.
    fn size(&mut self, x: &Tree) -> Rcx {
        if let Some(x) = self.known.get(&x.to_string()) {
            return x.clone();
        }
        let (a, b) = self.exact(x);
        let value = if *b == X::Number(1) { a.clone() } else { of("div", &[&a, &b]) };
        if *b != X::Number(1) {
            self.always.push(of("=", &[&of("mod", &[&a, &b]), &number(0)]));
        }
        self.always.push(of("<=", &[&number(0), &value]));
        value
    }
}

/// A read of a table, where it happens for every value of these indices. What a recursion keeps is a table too.
struct Read {
    line: usize,
    name: String,
    places: Vec<Rcx>,
    sizes: Vec<Rcx>,
    when: Vec<Rcx>,
}
/// Goes through what a kernel calculates.
struct Maths<'a> {
    what: &'a What,
    known: BTreeMap<Id, Rcx>,
    next: usize,
    when: Vec<Rcx>,
    found: Vec<Read>,
    /// Each side of each condition, with the indices for which it is looked at.
    sides: Vec<Vec<Rcx>>,
}
impl Maths<'_> {
    fn any(&mut self) -> Rcx {
        self.next += 1;
        Rc::new(X::Unknown(self.next - 1))
    }
    fn index(&mut self, id: Id) -> Rcx {
        let Step::Index { limit } = self.what.program.step(id) else { unreachable!("it is an index") };
        let limit = self.value(*limit);
        let x = Rc::new(X::Name(self.next));
        self.next += 1;
        self.when.push(of("<", &[&x, &limit]));
        self.known.insert(id, x.clone());
        x
    }
    /// Does this where more is known, and forgets it afterwards.
    fn inside<T>(&mut self, does: impl FnOnce(&mut Self) -> T) -> T {
        let (known, when) = (self.known.clone(), self.when.len());
        let found = does(self);
        self.known = known;
        self.when.truncate(when);
        found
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
            Step::Number(x) if x.fract() == 0.0 => of("-", &[&number(0), &number(-*x as u64)]),
            Step::Two(what, a, b) => {
                let is_whole = [*a, *b].iter().all(|x| p.known(*x).kind == Kinds::Whole);
                let (a, b) = (self.value(*a), self.value(*b));
                match what {
                    // The solver only has whole numbers, and there is none between 0 and 1.
                    Two::Less | Two::Equal if !is_whole => truth(of("=", &[&self.any(), &number(0)])),
                    _ if !is_whole => self.any(),
                    Two::Add => of("+", &[&a, &b]),
                    Two::Subtract => rest_of(&a, &b).unwrap_or_else(|| of("-", &[&a, &b])),
                    Two::Multiply => of("*", &[&a, &b]),
                    Two::Less => truth(of("<", &[&a, &b])),
                    Two::Equal => truth(of("=", &[&a, &b])),
                    Two::Divide => self.any(),
                }
            }
            Step::One(One::Floor, x) if matches!(p.step(*x), Step::Two(Two::Divide, ..)) => {
                let Step::Two(_, a, b) = p.step(*x) else { unreachable!("it was just seen") };
                let (a, b) = (self.value(*a), self.value(*b));
                if matches!(*b, X::Number(x) if x > 0) || matches!(*b, X::Name(_)) {
                    return of("div", &[&a, &b]);
                }
                // The solver rounds down only when it divides by a number over 0.
                let under = |x: &Rcx| of("-", &[&number(0), x]);
                of("ite", &[&of("<", &[&number(0), &b]), &of("div", &[&a, &b]), &of("div", &[&under(&a), &under(&b)])])
            }
            Step::One(_, x) => {
                self.value(*x);
                self.any()
            }
            Step::If { condition, yes, no } => {
                let condition = not(&of("=", &[&self.value(*condition), &number(0)]));
                let mut side = |when: Rcx, id: Id| self.inside(|x| {
                    x.when.push(when);
                    x.sides.push(x.when.clone());
                    x.value(id)
                });
                let (yes, no) = (side(condition.clone(), *yes), side(not(&condition), *no));
                of("ite", &[&condition, &yes, &no])
            }
            Step::Last { before } => {
                let Step::Before { index, start, next: Some(next) } = p.step(*before) else { unreachable!("the program is right") };
                self.value(*start);
                self.inside(|x| {
                    x.index(*index);
                    let old = x.any();
                    x.known.insert(*before, old);
                    x.value(*next);
                });
                self.any()
            }
            Step::At { table, places } => {
                let places: Vec<Rcx> = places.iter().map(|x| self.value(*x)).collect();
                let read = |x: &mut Self, name: String, sizes: Vec<Rcx>| x.found.push(Read { line: p.place(id).line as usize, name, places: places.clone(), sizes, when: x.when.clone() });
                match p.step(*table) {
                    Step::Given { set, sizes } => {
                        let name = self.what.tables.iter().find(|x| x.1 == table).expect("it is a table of the kernel").0.clone();
                        let sizes = sizes.iter().map(|x| self.value(*x)).collect();
                        read(self, name.clone(), sizes);
                        if *set == Set::Natural && !places.is_empty() {
                            return Rc::new(X::At(name, places));
                        }
                    }
                    // What a recursion keeps, for all of its indices.
                    Step::ForAll { value, indices } => {
                        let sizes = indices.iter().map(|x| if let Step::Index { limit } = p.step(*x) { self.value(*limit) } else { unreachable!("it is an index") }).collect();
                        read(self, "what a recursion keeps".into(), sizes);
                        self.inside(|x| {
                            indices.iter().for_each(|y| drop(x.index(*y)));
                            x.value(*value);
                        });
                    }
                    _ => unreachable!("a description reads only these"),
                }
                self.any()
            }
            // What is kept is asked for at the indices that it has.
            Step::Index { .. } => self.index(id),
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
/// Guesses the indices for which this place has this value. The solver judges the guess afterwards. `order` says which term of each sum
/// counts as the largest.
fn guess(x: &Rcx, value: Rcx, turns: &BTreeSet<usize>, mut order: usize, found: &mut BTreeMap<usize, Rcx>) {
    if let X::Name(k) = &**x
        && turns.contains(k)
    {
        found.entry(*k).or_insert(value);
        return;
    }
    let (mut all, mut rest) = (vec![], vec![]);
    terms(x, turns, &number(1), &mut all, &mut rest);
    if all.is_empty() || all.len() == 1 && all[0].1 == *x {
        return;
    }
    let mut left = rest.iter().fold(value, |all, x| of("-", &[&all, x]));
    while !all.is_empty() {
        let (by, x) = all.remove(order % all.len());
        order /= all.len() + 1;
        let is_last = all.is_empty() && *by == X::Number(1);
        guess(&x, if is_last { left.clone() } else { of("div", &[&left, &by]) }, turns, order, found);
        left = of("mod", &[&left, &by]);
    }
}
/// The remainder that a - b is, when b is d (a div d) for a number d that is not 0.
fn rest_of(a: &Rcx, b: &Rcx) -> Option<Rcx> {
    let X::Of("*", parts) = &**b else { return None };
    [(0, 1), (1, 0)].into_iter().find_map(|(d, quotient)| {
        let X::Of("div", of_it) = &*parts[quotient] else { return None };
        let is_right = of_it[0] == *a && of_it[1] == parts[d] && matches!(*parts[d], X::Number(x) if x > 0);
        is_right.then(|| of("mod", &[a, &parts[d]]))
    })
}
/// How many orders are tried for the terms of a place: all of them for three terms.
const ORDERS: usize = 6;

struct Question {
    line: usize,
    /// What is wrong when the answer is yes.
    wrong: String,
    all: Vec<Rcx>,
    /// Other questions about the same statement. When one of them has no answer, the statement holds.
    or: Vec<Vec<Rcx>>,
}

/// What a description says with one choice of its settings, as the solver has it.
struct Asked<'a> {
    from: &'a Description,
    what: &'a What,
    sizes: Sizes<'a>,
    /// Those of the sizes that a run gives.
    names: Vec<String>,
    maths: Maths<'a>,
    /// The places of each result, with its indices and their limits.
    results: Vec<(String, Vec<Rcx>, BTreeSet<usize>, Vec<Rcx>)>,
}
impl<'a> Asked<'a> {
    fn new(from: &'a Description, what: &'a What, chosen: &'a Values) -> Asked<'a> {
        let mut sizes = Sizes { chosen, known: chosen.iter().map(|(name, x)| (name.clone(), number(*x))).collect(), always: vec![] };
        for (k, name) in from.sizes.iter().enumerate() {
            let x = Rc::new(X::Name(k));
            sizes.always.push(of("<", &[&x, &number(1 << 32)]));
            sizes.known.insert(name.clone(), x);
        }
        for x in &from.calculated {
            let value = sizes.size(x);
            sizes.known.insert(x.to_string(), value);
        }
        for x in &from.accepts {
            let value = sizes.exact(x).0;
            sizes.always.push(not(&of("=", &[&value, &number(0)])));
        }
        let known = what.sizes.iter().map(|(name, id)| (*id, sizes.known[name].clone())).collect();
        let mut maths = Maths { what, known, next: from.sizes.len(), when: vec![], found: vec![], sides: vec![] };
        let results = what.results.iter().map(|result| maths.inside(|x| {
            let turns = result.along.iter().map(|y| if let X::Name(k) = *x.index(*y) { k } else { unreachable!("an index has a name") }).collect();
            let when = x.when.clone();
            let places = result.places.iter().map(|y| x.value(*y)).collect();
            x.value(result.value);
            (result.table.clone(), places, turns, when)
        })).collect();
        Asked { from, what, sizes, names: from.sizes.clone(), maths, results }
    }
    fn tables(&self) -> Vec<(String, usize)> {
        self.what.tables.keys().map(|name| (name.clone(), self.from.tables[name].sizes.len())).collect()
    }
    fn with_always(&self, more: impl IntoIterator<Item = Rcx>) -> Vec<Rcx> {
        self.sizes.always.iter().cloned().chain(more).collect()
    }

    fn questions(&mut self) -> Vec<Question> {
        let is_outside = |place: &Rcx, size: &Rcx| of("or", &[&of("<", &[place, &number(0)]), &of("<=", &[size, place])]);
        let mut all = vec![];
        for x in &self.maths.found {
            for (k, (place, size)) in x.places.iter().zip(&x.sizes).enumerate().filter(|x| !is_read(x.1.0)) {
                let asked = self.with_always(x.when.iter().cloned().chain([is_outside(place, size)]));
                all.push(Question { line: x.line, wrong: format!("the place {k} is outside of {}", x.name), all: asked, or: vec![] });
            }
        }
        for (name, places, turns, when) in &self.results {
            let table = &self.from.tables[name];
            let sizes: Vec<Rcx> = table.sizes.iter().map(|x| self.sizes.known.get(&x.to_string()).cloned().unwrap_or_else(|| if let Node::Number(x) = x.node { number(x as u64) } else { unreachable!("a size is known") })).collect();
            for (k, (place, size)) in places.iter().zip(&sizes).enumerate() {
                let asked = self.with_always(when.iter().cloned().chain([is_outside(place, size)]));
                all.push(Question { line: table.line, wrong: format!("the place {k} is outside of {name}"), all: asked, or: vec![] });
            }
            let new = self.maths.next;
            let again: BTreeMap<usize, Rcx> = turns.iter().enumerate().map(|(k, x)| (*x, Rc::new(X::Name(new + k)))).collect();
            let same = |x: &Rcx| of("=", &[x, &with(x, &again)]);
            let turned: Vec<Rcx> = turns.iter().map(|x| same(&Rc::new(X::Name(*x)))).collect();
            let twice = when.iter().cloned().chain(when.iter().map(|x| with(x, &again))).chain(places.iter().map(same)).chain([not(&all_of(&turned))]);
            all.push(Question { line: table.line, wrong: format!("a number of {name} is given twice"), all: self.with_always(twice), or: vec![] });
            // Each guess says which indices give a place. One guess that is right for every place is enough.
            let wanted: Vec<Rcx> = (0..places.len()).map(|k| Rc::new(X::Name(new + turns.len() + k))).collect();
            let mut tried: Vec<Vec<Rcx>> = vec![];
            for order in 0..ORDERS {
                let mut turn = BTreeMap::new();
                places.iter().zip(&wanted).for_each(|(x, value)| guess(x, value.clone(), turns, order, &mut turn));
                for x in turns {
                    turn.entry(*x).or_insert(number(0));
                }
                let is_there = places.iter().zip(&wanted).map(|(x, y)| of("=", &[&with(x, &turn), y]));
                let right: Vec<Rcx> = when.iter().map(|x| with(x, &turn)).chain(is_there).chain(turn.values().map(|x| of("<=", &[&number(0), x]))).collect();
                let asked = self.with_always(wanted.iter().zip(&sizes).map(|(x, size)| of("<", &[x, size])).chain([not(&all_of(&right))]));
                if !tried.contains(&asked) {
                    tried.push(asked);
                }
            }
            let first = tried.remove(0);
            all.push(Question { line: table.line, wrong: format!("a number of {name} may never be given"), all: first, or: tried });
        }
        all
    }
}

/// The faults that the solver finds in a description, and what it cannot show. One line for each.
pub fn solve(of: &Description) -> Vec<String> {
    solve_what(of, &of.what(u32::MAX).expect("the description was read"))
}
/// The same when the description would say that it calculates this.
pub fn solve_what(of: &Description, what: &What) -> Vec<String> {
    let mut faults = BTreeMap::new();
    // One after the other, because the questions of each one already share the cores.
    for chosen in of.choices() {
        let mut asked = Asked::new(of, what, &chosen);
        let mut left: Vec<(Question, String)> = vec![];
        let questions = asked.questions();
        let all: Vec<&[Rcx]> = questions.iter().flat_map(|x| std::iter::once(&x.all).chain(&x.or)).map(|x| &x[..]).collect();
        let end = |x: &str| x.lines().nth(1).unwrap_or_default().to_owned();
        let simple: Vec<Vec<Rcx>> = all.iter().map(|x| without_products(x)).collect();
        let mut found = ask_solver(&asked.tables(), &simple.iter().map(|x| &x[..]).collect::<Vec<_>>(), &asked.names);
        // A right statement can look false without its products.
        let hard: Vec<usize> = (0..all.len()).filter(|&k| end(&found[k]) != "unsat").collect();
        let answers = ask_solver(&asked.tables(), &hard.iter().map(|&k| all[k]).collect::<Vec<_>>(), &asked.names);
        hard.into_iter().zip(answers).for_each(|(k, x)| found[k] = x);
        let mut found = found.into_iter();
        for x in questions {
            let answers: Vec<String> = found.by_ref().take(1 + x.or.len()).collect();
            if answers.iter().all(|x| end(x) != "unsat") {
                left.push((x, answers[0].clone()));
            }
        }
        for (x, answer) in left {
            let with = match end(&answer).as_str() {
                "sat" => shown(&chosen, &values(&answer, &asked.names)),
                "unknown" | "timeout" => format!("nothing shows that this is false, {}", shown(&chosen, &[])),
                other => panic!("the solver does not understand a question: {other}"),
            };
            faults.entry((x.line, x.wrong.clone())).or_insert(format!("description.lisp:{}: {} ({with})", x.line, x.wrong));
        }
    }
    faults.into_values().collect()
}
fn values(answer: &str, names: &[String]) -> Vec<(String, u64)> {
    let said = answer.lines().skip(2).collect::<Vec<_>>().join(" ");
    let value = |k: usize| said.split(&format!("(n{k} ")).nth(1)?.split(')').next()?.parse().ok();
    names.iter().enumerate().filter_map(|(k, name)| Some((name.clone(), value(k)?))).collect()
}
fn shown(chosen: &Values, sizes: &[(String, u64)]) -> String {
    let all: Vec<String> = chosen.iter().map(|(name, x)| format!("{name} = {x}")).chain(sizes.iter().map(|(name, x)| format!("{name} = {x}"))).collect();
    format!("with {}", if all.is_empty() { "any size".into() } else { all.join(", ") })
}

/// How large the sizes of a case can be, tried one after the other so that the first ones that are found are small.
const BOUNDS: [u64; 8] = [1, 2, 4, 8, 16, 64, 256, 1024];

/// Sizes where a mistake is likely, with this choice of the settings: the smallest ones, those that read the last place of each table,
/// and those for each side of each condition (ADR 0073).
pub fn likely(of_it: &Description, what: &What, chosen: &Values) -> Vec<Values> {
    let asked = Asked::new(of_it, what, chosen);
    // A case without any number would show nothing.
    let some: Vec<Rcx> = (0..of_it.sizes.len()).map(|k| of("<", &[&number(0), &Rc::new(X::Name(k))])).collect();
    let mut goals = vec![asked.with_always(some.clone())];
    for x in &asked.maths.found {
        for (place, size) in x.places.iter().zip(&x.sizes).filter(|x| !is_read(x.0)) {
            goals.push(asked.with_always(x.when.iter().chain(&some).cloned().chain([of("=", &[&of("+", &[place, &number(1)]), size])])));
        }
    }
    goals.extend(asked.maths.sides.iter().map(|x| asked.with_always(x.iter().chain(&some).cloned())));
    let (mut all, mut left): (Vec<Values>, Vec<Vec<Rcx>>) = (vec![], vec![]);
    for x in goals {
        if !left.contains(&x) {
            left.push(x);
        }
    }
    for most in BOUNDS {
        let small = (0..of_it.sizes.len()).map(|k| of("<=", &[&Rc::new(X::Name(k)), &number(most)]));
        let small: Vec<Rcx> = small.collect();
        let questions: Vec<Vec<Rcx>> = left.iter().map(|x| x.iter().chain(&small).cloned().collect()).collect();
        let found = ask_solver(&asked.tables(), &questions.iter().map(|x| &x[..]).collect::<Vec<_>>(), &asked.names);
        let mut found = found.into_iter();
        left.retain(|_| {
            let answer = found.next().expect("one answer for each question");
            let is_found = answer.lines().nth(1) == Some("sat");
            if is_found {
                let sizes: Values = values(&answer, &asked.names).into_iter().collect();
                all.extend(of_it.accepted_with(&sizes, chosen));
            }
            !is_found
        });
    }
    all.sort();
    all.dedup();
    all
}

/// The same question where each product of two numbers that are not known, and each division by such a number, is only a name, because
/// the solver can stop without an answer on them. Facts about the size of the products are added. A statement that holds for the names
/// also holds for the numbers themselves, as long as each fact is true of every product.
fn without_products(all: &[Rcx]) -> Vec<Rcx> {
    #[derive(Default)]
    struct Names {
        next: usize,
        known: BTreeMap<String, Rcx>,
        /// Each product, with its two numbers.
        products: Vec<(Rcx, [Rcx; 2])>,
    }
    impl Names {
        /// The name of this, and whether it is new.
        fn name(&mut self, x: &Rcx) -> (Rcx, bool) {
            let many = self.known.len();
            let name = self.known.entry(text(x)).or_insert_with(|| Rc::new(X::Unknown(self.next + many))).clone();
            (name, self.known.len() > many)
        }
        /// What a product multiplies: a number that is known, and all the others. None when the known one does not fit in 64 bits.
        fn multiplied(&mut self, x: &Rcx) -> Option<(u64, Vec<Rcx>)> {
            match &**x {
                X::Number(x) => Some((*x, vec![])),
                X::Of("*", parts) => {
                    let ((a, mut all), (b, more)) = (self.multiplied(&parts[0])?, self.multiplied(&parts[1])?);
                    all.extend(more);
                    Some((a.checked_mul(b)?, all))
                }
                _ => Some((1, vec![self.simple(x)])),
            }
        }
        fn simple(&mut self, x: &Rcx) -> Rcx {
            match &**x {
                X::Number(_) | X::Name(_) | X::Unknown(_) => x.clone(),
                X::At(table, all) => Rc::new(X::At(table.clone(), all.iter().map(|x| self.simple(x)).collect())),
                X::Of("*", _) => {
                    let Some((by, mut all)) = self.multiplied(x) else { return self.name(x).0 };
                    // The same product has the same name, whatever the order of its numbers is.
                    all.sort_by_key(|x| text(x));
                    let product = all.into_iter().reduce(|a, b| {
                        let (name, is_new) = self.name(&of("*", &[&a, &b]));
                        if is_new {
                            self.products.push((name.clone(), [a, b]));
                        }
                        name
                    });
                    match product {
                        None => number(by),
                        Some(x) if by == 1 => x,
                        Some(x) => of("*", &[&number(by), &x]),
                    }
                }
                X::Of(what, all) => {
                    let new = Rc::new(X::Of(what, all.iter().map(|x| self.simple(x)).collect()));
                    let is_hard = matches!(*what, "div" | "mod") && !matches!(&*new, X::Of(_, all) if matches!(*all[1], X::Number(_)));
                    if is_hard { self.name(&new).0 } else { new }
                }
            }
        }
    }
    let mut unknown = BTreeSet::new();
    all.iter().for_each(|x| names_in(x, &mut BTreeSet::new(), &mut unknown));
    let mut names = Names { next: unknown.last().map_or(0, |x| x + 1), ..Names::default() };
    let mut found: Vec<Rcx> = all.iter().map(|x| names.simple(x)).collect();
    let zero = number(0);
    for (k, (product, [a, b])) in names.products.iter().enumerate() {
        found.push(of("=>", &[&of("and", &[&of("<=", &[&zero, a]), &of("<=", &[&zero, b])]), &of("<=", &[&zero, product])]));
        // For whole numbers, x < y gives x d + d <= y d when d is not under 0.
        for (other, parts) in names.products.iter().enumerate().filter(|x| x.0 != k).map(|x| x.1) {
            for (x, d) in [(a, b), (b, a)] {
                for (y, _) in [(&parts[0], &parts[1]), (&parts[1], &parts[0])].into_iter().filter(|y| y.1 == d) {
                    let is_less = of("and", &[&of("<=", &[&zero, d]), &of("<", &[x, y])]);
                    found.push(of("=>", &[&is_less, &of("<=", &[&of("+", &[product, d]), other])]));
                }
            }
        }
    }
    found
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

/// What the solver answers to each of these questions, with the values of these names.
fn ask_solver(tables: &[(String, usize)], all: &[&[Rcx]], names: &[String]) -> Vec<String> {
    let mut first = format!("(set-option :rlimit {MOST_WORK})\n");
    for (name, sizes) in tables {
        first += &format!("(declare-fun of_{name} ({}) Int)\n", vec!["Int"; *sizes].join(" "));
    }
    let asked: Vec<String> = all.iter().map(|given| {
        // Without this, the solver takes another way, which is slower for these questions.
        let mut said = first.clone() + "(push)\n";
        let (mut there, mut unknown): (BTreeSet<usize>, _) = ((0..names.len()).collect(), BTreeSet::new());
        given.iter().for_each(|x| names_in(x, &mut there, &mut unknown));
        unknown.iter().for_each(|k| said += &format!("(declare-const u{k} Int)\n"));
        there.iter().for_each(|k| said += &format!("(declare-const n{k} Int) (assert (<= 0 n{k}))\n"));
        given.iter().chain(&facts(given)).for_each(|x| said += &format!("(assert {})\n", text(x)));
        let named: String = (0..names.len()).map(|k| format!(" n{k}")).collect();
        said + &format!("(echo \"question\")\n(check-sat)\n(get-value ({}))\n", named.trim())
    }).collect();
    // One for each question, because some of them take as much work as the solver is given.
    crate::shared_out(0..asked.len() as u64, |k| {
        let mut child = Command::new(solver()).args(["-in", "-smt2"]).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().expect("the solver starts");
        let mut to = child.stdin.take().unwrap();
        let said = asked[k as usize].as_bytes();
        let found = std::thread::scope(|scope| {
            let sent = scope.spawn(move || to.write_all(said));
            let found = child.wait_with_output().unwrap();
            sent.join().unwrap().expect("the solver reads the question");
            found
        });
        let found = String::from_utf8_lossy(&found.stdout).into_owned();
        assert!(found.starts_with("question"), "the solver stopped:\n{found}");
        found
    })
}
