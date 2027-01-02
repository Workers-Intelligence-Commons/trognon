//! Writes programs at random, with every form that a person can write.

use crate::Random;
use trognon::kernel_selection::basic_operations::parts::{Store, store};
pub use trognon::kernel_selection::fastest_plan::cases::{decoded, given};
use trognon_user_program::{Format, Id, One, Program, Set, Two, Writing};
use trognon_reference::{run::Patience, value::Around};

pub const PATIENCE: Patience = Patience { bits: 512, depth: 3_000 };

/// A table that the program can read, with how many indices it has.
#[derive(Clone, Copy)]
struct Known {
    id: Id,
    rank: usize,
    is_whole: bool,
}

struct Author {
    w: Writing,
    random: Random,
    tables: Vec<Known>,
    /// The indices that can be used here.
    scope: Vec<Id>,
    /// The recursions that go on here.
    held: Vec<(Id, bool)>,
    sizes: Vec<Id>,
    steps: usize,
    /// Whether nearly every number is a recursion that reads the values before it at other places.
    is_deep: bool,
}

impl Author {
    fn one_of<T: Copy>(&mut self, all: &[T]) -> T {
        all[self.random.below(all.len() as u32) as usize]
    }
    fn chance(&mut self, percent: u32) -> bool {
        self.random.below(100) < percent
    }

    /// A small limit. It can change with an index around.
    fn limit(&mut self) -> Id {
        if self.chance(25) && !self.scope.is_empty() {
            let i = self.one_of(&self.scope.clone());
            let more = self.random.below(3) as f64;
            let more = self.w.number(more);
            return self.w.two(Two::Add, i, more);
        }
        if self.chance(40) && !self.sizes.is_empty() {
            return self.one_of(&self.sizes.clone());
        }
        let n = self.random.below(4) as f64;
        self.w.number(n)
    }
    fn index(&mut self) -> Id {
        let limit = self.limit();
        self.w.within(limit)
    }

    /// A whole number, that is often a right place.
    fn whole(&mut self, depth: u32) -> Id {
        self.steps += 1;
        let choice = self.random.below(100);
        if choice < 45 && !self.scope.is_empty() {
            return self.one_of(&self.scope.clone());
        }
        let whole: Vec<Known> = self.tables.iter().copied().filter(|x| x.is_whole).collect();
        let held: Vec<Id> = self.held.iter().filter(|x| x.1).map(|x| x.0).collect();
        match choice {
            _ if depth == 0 || choice < 55 => {
                let n = self.random.below(3) as f64;
                self.w.number(n)
            }
            55..65 if !whole.is_empty() => {
                let table = self.one_of(&whole);
                self.read(table, depth - 1)
            }
            65..70 if !held.is_empty() => self.one_of(&held),
            70..85 => {
                let what = self.one_of(&[Two::Add, Two::Subtract, Two::Multiply, Two::Less, Two::Equal]);
                let (a, b) = (self.whole(depth - 1), self.whole(depth - 1));
                self.w.two(what, a, b)
            }
            85..92 => {
                let (a, b) = (self.whole(depth - 1), self.random.below(3) as f64 + 1.0);
                let b = self.w.number(b);
                let x = self.w.two(Two::Divide, a, b);
                self.w.one(One::Floor, x)
            }
            _ => self.recursion(depth - 1, true),
        }
    }

    /// Any number.
    fn number(&mut self, depth: u32) -> Id {
        self.steps += 1;
        if depth == 0 {
            let n = self.random.below(9) as f64 / 4.0 - 1.0;
            return self.w.number(n);
        }
        if self.is_deep && self.held.len() < 3 && self.chance(60) {
            return self.recursion(depth - 1, false);
        }
        let held: Vec<Id> = self.held.iter().map(|x| x.0).collect();
        match self.random.below(100) {
            0..30 if !self.tables.is_empty() => {
                let table = self.one_of(&self.tables.clone());
                self.read(table, depth - 1)
            }
            30..45 if !held.is_empty() => self.one_of(&held),
            45..60 => {
                let what = self.one_of(&[Two::Add, Two::Subtract, Two::Multiply]);
                let (a, b) = (self.number(depth - 1), self.number(depth - 1));
                self.w.two(what, a, b)
            }
            60..66 => {
                let what = self.one_of(&[One::Sin, One::Cos]);
                let a = self.number(depth - 1);
                self.w.one(what, a)
            }
            66..76 => {
                let (a, b) = (self.whole(depth - 1), self.whole(depth - 1));
                let condition = self.w.two(Two::Less, a, b);
                let (yes, no) = (self.number(depth - 1), self.number(depth - 1));
                self.w.choose(condition, yes, no)
            }
            76..90 => self.recursion(depth - 1, false),
            90..94 => self.written_here(depth - 1),
            _ => self.whole(depth - 1),
        }
    }

    fn read(&mut self, table: Known, depth: u32) -> Id {
        let places: Vec<Id> = (0..table.rank).map(|_| self.whole(depth.min(1))).collect();
        self.w.read(table.id, &places)
    }

    /// The last value of a recursion. Sometimes its steps read the value before them at another place.
    fn recursion(&mut self, depth: u32, is_whole: bool) -> Id {
        let start = if is_whole { self.whole(depth) } else { self.number(depth) };
        let i = self.index();
        let before = self.w.before(i, start);
        self.scope.push(i);
        self.held.push((before, is_whole));
        let mut other = None;
        let percent = if self.is_deep { 80 } else { 40 };
        if self.chance(percent) && self.scope.len() > 1 {
            // The value before, for another place along an index around.
            let along = self.scope[self.random.below(self.scope.len() as u32 - 1) as usize];
            let row = self.w.for_all(before, &[along]);
            let place = self.whole(1);
            other = Some(self.w.read(row, &[place]));
        }
        let mut value = if is_whole { self.whole(depth) } else { self.number(depth) };
        let what = self.one_of(&[Two::Add, Two::Subtract]);
        value = self.w.two(what, before, value);
        if let Some(other) = other {
            value = self.w.two(what, value, other);
        }
        self.w.next(before, value);
        self.held.pop();
        self.scope.pop();
        self.w.last(before)
    }

    /// The new rows. Sometimes there are not as many as there are places to write at.
    fn rows(&mut self, value: Id, t: Id) -> Id {
        if self.chance(85) {
            return self.w.for_all(value, &[t]);
        }
        let limit = self.limit();
        let other = self.w.within(limit);
        self.w.for_all(other, &[other])
    }

    /// A number of a table where rows were just written, and where the rows can change with the indices around.
    fn written_here(&mut self, depth: u32) -> Id {
        let all: Vec<Known> = self.tables.iter().copied().filter(|x| x.rank == 1).collect();
        let old = self.one_of(&all);
        let t = self.index();
        self.scope.push(t);
        let (value, place) = (self.number(depth.min(1)), self.whole(1));
        self.scope.pop();
        let (rows, places) = (self.rows(value, t), self.w.for_all(place, &[t]));
        let mut table = self.w.replace(old.id, rows, &[places]);
        if self.chance(30) {
            // Once more, with the first rows as the new ones.
            table = self.w.replace(table, rows, &[places]);
        }
        let place = self.whole(1);
        self.w.read(table, &[place])
    }

    /// A table of its own, that the steps after it can read.
    fn table(&mut self) {
        let rank = 1 + self.random.below(2) as usize;
        let indices: Vec<Id> = (0..rank).map(|_| self.index()).collect();
        self.scope = indices.clone();
        let is_whole = self.chance(35);
        let value = if is_whole { self.whole(2) } else { self.number(3) };
        self.scope.clear();
        let id = self.w.for_all(value, &indices);
        self.tables.push(Known { id, rank, is_whole });
    }

    /// Rows written in a table that was given, or in what the earlier runs kept.
    fn written(&mut self) {
        let t = self.index();
        self.scope = vec![t];
        let (value, place) = (self.number(2), self.whole(1));
        self.scope.clear();
        let (rows, places) = (self.rows(value, t), self.w.for_all(place, &[t]));
        let is_kept = self.chance(60);
        let old = if is_kept {
            let runs = self.w.runs();
            let run = self.w.within(runs);
            // It can also start from a table that is already there.
            let all: Vec<Known> = self.tables.iter().copied().filter(|x| x.rank == 1).collect();
            let start = if self.chance(30) { self.one_of(&all).id } else { self.w.number(0.5) };
            self.w.before(run, start)
        } else {
            let all: Vec<Known> = self.tables.iter().copied().filter(|x| x.rank == 1).collect();
            if all.is_empty() {
                return;
            }
            self.one_of(&all).id
        };
        let id = self.w.replace(old, rows, &[places]);
        if is_kept {
            self.w.next(old, id);
        }
        self.tables.push(Known { id, rank: 1, is_whole: false });
    }

    /// A number or a table that goes from one run to the next.
    fn kept(&mut self) {
        let runs = self.w.runs();
        let run = self.w.within(runs);
        let start = self.w.number(1.0);
        let before = self.w.before(run, start);
        if self.chance(50) {
            let i = self.index();
            self.scope = vec![i];
            let (old, new) = (self.w.read(before, &[i]), self.number(2));
            self.scope.clear();
            let half = self.w.number(0.5);
            let old = self.w.two(Two::Multiply, old, half);
            let value = self.w.two(Two::Add, old, new);
            let next = self.w.for_all(value, &[i]);
            self.w.next(before, next);
            self.tables.push(Known { id: next, rank: 1, is_whole: false });
        } else {
            let size = self.sizes[0];
            let next = self.w.two(Two::Add, before, size);
            self.w.next(before, next);
            self.sizes.push(before);
        }
    }
}

/// A program, what is wanted, its size, and the tables that each run gives.
pub fn written(seed: u64) -> Option<(Program, Id, Id, Vec<Id>)> {
    let mut random = Random(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15));
    random.bits();
    let mut a = Author { w: Writing::new(), random, tables: vec![], scope: vec![], held: vec![], sizes: vec![], steps: 0, is_deep: seed % 8 == 7 };
    let size = a.w.at_most(4);
    a.sizes.push(size);
    let three = a.w.number(3.0);
    let formats = [Format::Real32, Format::Real32, Format::Real16, Format::Bfloat16, Format::Real8, Format::Real4];
    let (f, g) = (a.one_of(&formats), a.one_of(&formats));
    let (x, y, k) = (a.w.given(Set::Real(f), &[size]), a.w.given(Set::Real(g), &[three, three]), a.w.given(Set::Natural, &[size]));
    a.tables = vec![Known { id: x, rank: 1, is_whole: false }, Known { id: y, rank: 2, is_whole: false }, Known { id: k, rank: 1, is_whole: true }];
    for _ in 0..1 + a.random.below(3) {
        match a.random.below(10) {
            0..6 => a.table(),
            6..8 => a.written(),
            _ => a.kept(),
        }
    }
    a.table();
    // Larger programs take the reference too long, and small ones hold every form.
    if a.steps > 60 {
        return None;
    }
    let wanted = a.tables.last().unwrap().id;
    let p = a.w.end().ok()?;
    Some((p, wanted, size, vec![x, y, k]))
}

pub fn numbers(p: &Program, id: Id, found: &[u8]) -> Vec<f64> {
    match store(p, id) {
        Store::Natural => found.chunks(4).map(|x| u32::from_le_bytes(x.try_into().unwrap()) as f64).collect(),
        Store::Wide => found.chunks(8).map(|x| f64::from_le_bytes(x.try_into().unwrap())).collect(),
        Store::Real(Format::Real16) => found.chunks(2).map(|x| decoded(half(x), 5, 10)).collect(),
        Store::Real(Format::Bfloat16) => found.chunks(2).map(|x| decoded(half(x), 8, 7)).collect(),
        _ => found.chunks(4).map(|x| f32::from_le_bytes(x.try_into().unwrap()) as f64).collect(),
    }
}

pub fn shown(x: &Around) -> f64 {
    match x {
        Around::Real(b) => b.low.to_f64(),
        Around::Zero(_) => 0.0,
        Around::Infinity => f64::INFINITY,
        Around::MinusInfinity => f64::NEG_INFINITY,
        Around::Nan => f64::NAN,
    }
}

/// How many programs are tried. More of them can be asked for, to look longer.
pub fn asked() -> (u64, u64) {
    let read = |name: &str, otherwise| std::env::var(name).ok().and_then(|x| x.parse().ok()).unwrap_or(otherwise);
    (read("TROGNON_SEED", 0), read("TROGNON_PROGRAMS", 1000))
}

fn half(x: &[u8]) -> u32 {
    u16::from_le_bytes([x[0], x[1]]) as u32
}
