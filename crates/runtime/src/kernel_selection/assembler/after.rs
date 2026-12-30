//! Joins a kernel with the part that reads what it gives, so that each number goes from one to the other without a table
//! (ADR 0061). The kernel gives a number and its place, and the code of the part calculates the rest for this place.

use crate::kernel_selection::assembler::{
    Code, Given, Line, Type, Var,
    parts::{Does, Item, Made, Next, Part, Store, Table, directions, store_of},
};
use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};
use trognon_user_program::{Format, Program};

/// The parts already joined, by the addresses of both. None when they cannot be.
pub type Joined = HashMap<(usize, usize), Option<Arc<Part>>>;

/// Joins each kernel that `is_joined` names with the only part that reads its table, when this part calculates each number from
/// the one at the same place. The tables that are `wanted` stay. Gives the tables that are not there any more.
pub fn join(p: &Program, items: &mut Vec<Item>, wanted: &[Made], is_joined: &dyn Fn(usize) -> bool, known: &mut Joined) -> Vec<Made> {
    let mut gone = vec![];
    let mut k = 0;
    while k < items.len() {
        let kernel = match &items[k] {
            Item::Part(part) if matches!(part.does, Does::Kernel { rank, next: None, .. } if is_joined(rank)) && !wanted.contains(&part.makes) => part.clone(),
            _ => {
                k += 1;
                continue;
            }
        };
        let readers: Vec<usize> = (0..items.len()).filter(|&other| other != k && uses(&items[other], &kernel.makes)).collect();
        if let [reader] = readers[..]
            && let Item::Part(part) = &items[reader]
            && let Some(both) = known.entry((items[k].address(), items[reader].address())).or_insert_with(|| both(p, &kernel, part).map(Arc::new))
        {
            // Everything that both read is there before the second one.
            items[reader] = Item::Part(both.clone());
            items.remove(k);
            gone.push(kernel.makes.clone());
            continue;
        }
        k += 1;
    }
    gone
}

/// What only writes each number at its place, in its first table. It serves to compare a kernel to which something is joined.
pub fn only_writes() -> Code {
    let mut code = Code::default();
    let [place, number, to] = [Type::Natural, Type::Real, Type::Address].map(|of| code.var(of));
    let call = |piece: &str, given: Vec<Given>, to| Line::Call { piece: piece.into(), given, to };
    code.given = Some([place, number]);
    code.lines = vec![call("table", vec![Given::Natural(0)], Some(to)), call("write_real_32", [to, place, number].map(Given::Var).to_vec(), None)];
    code
}
pub fn only_written(p: &Program, kernel: &Part) -> Option<Part> {
    with(p, kernel, only_writes(), &kernel.makes, vec![Table::Made(kernel.makes.clone())], &[])
}

fn uses(item: &Item, made: &Made) -> bool {
    match item {
        Item::Part(part) => part.tables.iter().any(|x| matches!(x, Table::Made(x) | Table::Faults(x, _) if x == made)),
        Item::Steps(steps) => steps.starts.iter().chain(&steps.nexts).any(|x| uses(x, made)),
    }
}

fn both(p: &Program, kernel: &Part, part: &Part) -> Option<Part> {
    let Does::Code(code) = &part.does else { return None };
    let table = Table::Made(kernel.makes.clone());
    // Each number of the kernel gives one number, and no other.
    if directions(p, &kernel.makes) != part.threads || part.tables.iter().any(|x| matches!(x, Table::Faults(x, _) if *x == kernel.makes)) {
        return None;
    }
    let rank = part.tables.iter().position(|x| *x == table)?;
    let tables = part.tables.iter().filter(|x| **x != table).cloned().collect();
    with(p, kernel, after(code, rank)?, &part.makes, tables, &part.sizes)
}

fn with(p: &Program, kernel: &Part, code: Code, makes: &Made, tables: Vec<Table>, sizes: &[super::parts::Extent]) -> Option<Part> {
    let Does::Kernel { rank, setting, next: None } = kernel.does else { return None };
    let given = Table::Made(kernel.makes.clone());
    // What it gives is a real number of 32 bits, so nothing is rounded when it goes through no table.
    if store_of(p, &given) != Store::Real(Format::Real32) {
        return None;
    }
    let place = kernel.tables.iter().position(|x| *x == given)?;
    let mut all = kernel.tables.clone();
    all.remove(place);
    let next = Next { code: Arc::new(code), place, tables: all.len(), sizes: kernel.sizes.len() };
    all.extend(tables);
    let sizes = kernel.sizes.iter().chain(sizes).copied().collect();
    Some(Part { makes: makes.clone(), does: Does::Kernel { rank, setting, next: Some(next) }, tables: all, sizes, threads: vec![] })
}

/// This code for one place and the number that the table `rank` has there. None when it reads another place of this table, or
/// when its threads can take many steps, because only threads of the base can stop and go on later (ADR 0064).
fn after(code: &Code, rank: usize) -> Option<Code> {
    let [Line::Call { piece, to: Some(thread), .. }, Line::Call { .. }, Line::Call { .. }, Line::If { yes, no, .. }] = &code.lines[..] else { return None };
    if piece != "thread" || !no.is_empty() {
        return None;
    }
    let mut new = Code { types: code.types.clone(), is_large: code.is_large, ..Code::default() };
    let number = new.var(Type::Real);
    new.given = Some([*thread, number]);
    let mut changed = HashSet::new();
    set_in(yes, &mut changed);
    let mut reader = Reader { rank: rank as u64, thread: *thread, number, changed, addresses: HashSet::new(), same: HashMap::new(), found: HashMap::new() };
    new.lines = reader.lines(yes)?;
    Some(new)
}

/// What these lines can set more than once.
fn set_in(lines: &[Line], all: &mut HashSet<Var>) {
    for line in lines {
        match line {
            Line::Call { .. } => {}
            Line::Set { to, .. } => drop(all.insert(*to)),
            Line::Repeat { index, body, .. } => {
                all.insert(*index);
                set_in(body, all);
            }
            Line::If { yes, no, .. } => [yes, no].into_iter().for_each(|x| set_in(x, all)),
        }
    }
}

/// What a natural is made of.
#[derive(Clone, Copy)]
enum From {
    Quotient(Given, Given),
    Remainder(Given, Given),
    /// The quotient of the first one by the second one, times the second one.
    Whole(Given, Given),
}

struct Reader {
    rank: u64,
    thread: Var,
    number: Var,
    /// What can change after it is known, so nothing is said of it.
    changed: HashSet<Var>,
    /// What holds the address of the table.
    addresses: HashSet<Var>,
    /// The naturals that are always equal to another one, and what the others are made of. A thread finds its place along each
    /// direction, then puts them together again: x / n * n + x % n is x.
    same: HashMap<Var, Given>,
    found: HashMap<Var, From>,
}

impl Reader {
    fn first(&self, x: Given) -> Given {
        if let Given::Var(x) = x { self.same.get(&x).copied().unwrap_or(x.into()) } else { x }
    }
    fn from(&self, x: Given) -> Option<From> {
        if let Given::Var(x) = x { self.found.get(&x).copied() } else { None }
    }

    fn lines(&mut self, lines: &[Line]) -> Option<Vec<Line>> {
        let mut all = vec![];
        for line in lines {
            match line {
                Line::Call { piece, given, to } => all.extend(self.call(piece, given, *to)?),
                Line::Set { .. } => all.push(line.clone()),
                Line::Repeat { .. } => return None,
                Line::If { condition, yes, no } => all.push(Line::If { condition: *condition, yes: self.lines(yes)?, no: self.lines(no)? }),
            }
        }
        Some(all)
    }

    fn call(&mut self, piece: &str, given: &[Given], to: Option<Var>) -> Option<Option<Line>> {
        let line = |given: Vec<Given>| Some(Some(Line::Call { piece: piece.into(), given, to }));
        let is_address = |x: &Given| matches!(x, Given::Var(x) if self.addresses.contains(x));
        match (piece, given, to) {
            ("thread" | "count", ..) => return None,
            ("table", [Given::Natural(k)], Some(to)) => {
                if *k == self.rank {
                    self.addresses.insert(to);
                    return Some(None);
                }
                return line(vec![Given::Natural(k - (*k > self.rank) as u64)]);
            }
            ("read_real_32", [table, place], Some(to)) if is_address(table) => {
                return (self.first(*place) == self.thread.into()).then_some(Some(Line::Set { to, from: self.number.into() }));
            }
            _ if given.iter().any(is_address) => return None,
            _ if given.iter().any(|x| matches!(x, Given::Var(x) if self.changed.contains(x))) => {}
            ("quotient_natural", &[a, b], Some(to)) => drop(self.found.insert(to, From::Quotient(self.first(a), self.first(b)))),
            ("remainder_natural", &[a, b], Some(to)) => drop(self.found.insert(to, From::Remainder(self.first(a), self.first(b)))),
            ("multiply_natural", &[a, b], Some(to)) => {
                if let Some(From::Quotient(x, by)) = self.from(a)
                    && by == self.first(b)
                {
                    self.found.insert(to, From::Whole(x, by));
                }
            }
            ("add_natural", &[a, b], Some(to)) => {
                if let (Some(From::Whole(x, by)), Some(From::Remainder(y, other))) = (self.from(a), self.from(b))
                    && (x, by) == (y, other)
                {
                    self.same.insert(to, x);
                }
            }
            _ => {}
        }
        line(given.to_vec())
    }
}
