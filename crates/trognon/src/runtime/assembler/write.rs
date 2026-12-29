//! Writes the lines of a part from the maths of the program.

use crate::runtime::assembler::{Code, Given, Line, Type, Var, base, parts::*};
use std::collections::{HashMap, HashSet};
use trognon_program::{Format, Id, Kind, One, Program, Size, Step, Two};

type Result<T> = std::result::Result<T, NotYet>;

/// How far a code was written at some moment.
struct SoFar {
    types: usize,
    head: usize,
    lines: usize,
    tables: usize,
    sizes: usize,
    fault: Option<[Var; 3]>,
    uncertain: HashMap<Var, bool>,
    known: Known,
}

/// A condition around what is written, and where its indices were.
#[derive(Clone)]
struct Around {
    /// What says whether it holds.
    truth: Given,
    condition: Id,
    is: bool,
    places: Vec<Option<Given>>,
}

/// A place in a table. `id` is the step that gives it, when there is one, and the place is under the size `under`.
#[derive(Clone, Copy)]
struct At {
    place: Given,
    id: Option<Id>,
    under: Option<Id>,
}

fn of_size(size: Size) -> Option<Id> {
    if let Size::Of(size) = size { Some(size) } else { None }
}

/// What is known of the size of a table along a direction.
#[derive(Clone, Copy)]
enum Dim {
    Of(Id),
    Is(Extent),
    /// The table grows, so every place that is not negative is right.
    Any,
}

/// What is already calculated here.
#[derive(Clone, Default)]
struct Known {
    values: HashMap<Id, Given>,
    /// The recursions that ended, with their last value.
    lasts: HashMap<Id, Given>,
}

pub(crate) struct Writer<'w, 'a> {
    p: &'a Program,
    parts: &'w mut Parts<'a>,
    code: Code,
    /// Done once, before everything else.
    head: Vec<Line>,
    lines: Vec<Line>,
    tables: Vec<Table>,
    addresses: Vec<Given>,
    sizes: Vec<Extent>,
    extents: Vec<Given>,
    places: HashMap<Id, Given>,
    /// The recursions that a loop around is calculating.
    held: HashMap<Id, Given>,
    /// Where this part is.
    level: usize,
    /// The places of the fixed indices.
    now: HashMap<Id, Given>,
    known: Known,
    around: Vec<Around>,
    /// The same for the conditions of the table that this part makes.
    of_table: Vec<Around>,
    /// The table that this part makes whole.
    whole: Option<Id>,
    /// The value whose table this part makes.
    makes: Option<Id>,
    /// How many times what is written now is calculated, for the largest sizes.
    times: f64,
    /// The step that read outside plus 1, the place and the size.
    fault: Option<[Var; 3]>,
    /// What follows from a table that Trognon makes. In a trial nobody calculated this table, while the launch has its real sizes, so
    /// what the maths say of both together is not true. Says whether something was calculated from the number of the table: before
    /// that, it is at most the right one, and not under 0 when a place cannot be.
    uncertain: HashMap<Var, bool>,
    /// The recursions whose next value was found to follow from such a table, while their body was written.
    doubtful: HashSet<Id>,
    /// The numbers of turns that were calculated here, and the step that each one is.
    counts: Vec<(Given, Id)>,
}

/// The same lines, where a loop reads how many turns it has from the sizes of the launch when they say it. It is then known
/// before the threads start whether one of them can stop before its end (ADR 0064).
fn with_known_turns(lines: &mut [Line], known: &[(Given, Given)]) {
    for line in lines {
        match line {
            Line::Repeat { count, body, .. } => {
                if let Some(x) = known.iter().find(|x| x.0 == *count) {
                    *count = x.1;
                }
                with_known_turns(body, known);
            }
            Line::If { yes, no, .. } => [yes, no].into_iter().for_each(|x| with_known_turns(x, known)),
            Line::Call { .. } | Line::Set { .. } => {}
        }
    }
}

impl<'w, 'a> Writer<'w, 'a> {
    /// The part of a level that makes a table, and whether it can fail. For a recursion made step by step, `is_next`
    /// says whether the next value is wanted, and not the start.
    pub fn part(parts: &'w mut Parts<'a>, made: &Made, level: usize, is_next: bool) -> Result<(Part, bool)> {
        let p = parts.program;
        let threads = directions(p, made);
        let fixed = parts.fixed(level);
        let can_fail = parts.known(made);
        let mut w = Writer {
            p, parts, code: Code::default(), head: vec![], lines: vec![], tables: vec![], addresses: vec![], sizes: vec![],
            extents: vec![], places: HashMap::new(), held: HashMap::new(), level, now: HashMap::new(), known: Known::default(), around: vec![], of_table: vec![], times: 1.0, fault: None, uncertain: HashMap::new(), doubtful: HashSet::new(), counts: vec![],
            whole: if let Made::Whole(id) = made { Some(*id) } else { None },
            makes: if let Made::Once { value, .. } = made { Some(*value) } else { None },
        };
        w.times = threads.iter().map(|x| w.most(*x)).product();
        let thread = w.call("thread", &[]);
        let count = w.call("count", &[]);
        let is_inside = w.call("less_natural", &[thread, count]);
        let first = std::mem::take(&mut w.lines);

        for along in fixed {
            let now = w.extent(Extent::Step(along));
            let before = w.call("subtract_natural", &[now, Given::Natural(1)]);
            w.now.insert(along, before);
            w.places.insert(along, before);
        }
        // Which place this thread calculates.
        let mut all = vec![Given::Natural(0); threads.len()];
        let mut left = thread;
        for k in (0..threads.len()).rev() {
            if k == 0 {
                all[0] = left;
                break;
            }
            let size = w.extent(threads[k]);
            all[k] = w.call("remainder_natural", &[left, size]);
            left = w.call("quotient_natural", &[left, size]);
        }
        let mut place = thread;
        let (of, value) = match made {
            Made::Whole(id) => {
                let value = match p.step(*id) {
                    Step::ForAll { value, indices } => {
                        w.places.extend(indices.iter().copied().zip(all));
                        let x = w.value(*value)?;
                        w.turned(x, w.of(*id))
                    }
                    _ if all.is_empty() => w.value(*id)?,
                    _ => {
                        if let Some(firsts) = firsts(p, *id) {
                            all = w.row(written(p, *id), firsts, all);
                        }
                        let at: Vec<At> = all.into_iter().zip(&p.known(*id).sizes).map(|(place, &size)| At { place, id: None, under: of_size(size) }).collect();
                        w.element(*id, *id, &at)?
                    }
                };
                (*id, value)
            }
            Made::Once { value, conditions, .. } => {
                w.places.extend(indices(p, made).into_iter().zip(all));
                (*value, w.when(conditions, *value)?)
            }
            Made::Steps { before: id, .. } => {
                let along = index(p, *id);
                w.places.extend(indices(p, made).into_iter().zip(all));
                let Step::Before { start, .. } = p.step(*id) else { unreachable!("only recursions have steps") };
                let from = if is_next {
                    let now = w.extent(Extent::Step(along));
                    let cells = w.product(&threads);
                    let row = w.call("multiply_natural", &[now, cells]);
                    place = w.call("add_natural", &[row, thread]);
                    next(p, *id)
                } else {
                    *start
                };
                (*id, w.valued(from, w.of(*id))?)
            }
        };
        let to = w.table(Table::Made(made.clone()));
        let write = match store(p, of) {
            Store::Real(Format::Real16) => "write_real_16",
            Store::Real(Format::Bfloat16) => "write_bfloat_16",
            Store::Real(_) => "write_real_32",
            Store::Natural => "write_natural",
            Store::Wide => "write_wide",
        };
        w.call(write, &[to, place, value]);
        let can_fail = can_fail.unwrap_or(w.fault.is_some());
        if can_fail {
            for (k, x) in w.fault_vars().into_iter().enumerate() {
                let to = w.table(Table::Faults(made.clone(), k as u8));
                w.call("write_wide", &[to, place, x.into()]);
            }
        }
        // The size of an index is its limit.
        let limit_of = |mut id| {
            while let Step::SizeOf { index } = p.step(id) {
                id = limit(p, *index);
            }
            id
        };
        let size_of = |id| w.sizes.iter().position(|x| matches!(x, Extent::Of(size) if limit_of(*size) == limit_of(id))).map(|k| w.extents[k]);
        let known: Vec<(Given, Given)> = w.counts.iter().filter_map(|&(x, id)| Some((x, size_of(id)?))).collect();
        with_known_turns(&mut w.lines, &known);
        let Writer { mut code, head, lines, tables, sizes, .. } = w;
        code.lines = first;
        code.lines.push(Line::If { condition: is_inside, yes: head.into_iter().chain(lines).collect(), no: vec![] });
        let does = Does::Code(parts.shared(code));
        Ok((Part { makes: made.clone(), does, tables, sizes, threads }, can_fail))
    }

    // ---- Lines

    fn call(&mut self, piece: &str, given: &[Given]) -> Given {
        let piece = base::piece(piece).expect("the base has it");
        debug_assert!(piece.takes.iter().zip(given).all(|(&of, &x)| self.code.type_of(x) == of), "{} with {given:?}", piece.name);
        let to = piece.gives.map(|of| self.code.var(of));
        if given.iter().any(|x| self.is_uncertain(*x)) {
            self.uncertain.extend(to.map(|x| (x, true)));
        }
        self.lines.push(Line::Call { piece: piece.name.into(), given: given.to_vec(), to });
        to.map_or(Given::Natural(0), Given::Var)
    }
    fn at_head(&mut self, piece: &str, given: &[Given]) -> Given {
        let lines = std::mem::take(&mut self.lines);
        let x = self.call(piece, given);
        self.head.append(&mut self.lines);
        self.lines = lines;
        x
    }
    fn is_uncertain(&self, x: Given) -> bool {
        matches!(x, Given::Var(x) if self.uncertain.contains_key(&x))
    }
    /// Whether it can be larger than the number that the maths say, or smaller than 0 where they say that it is not.
    fn is_loose(&self, x: Given) -> bool {
        matches!(x, Given::Var(x) if self.uncertain.get(&x) == Some(&true))
    }
    fn set(&mut self, to: Var, from: Given) {
        if self.is_uncertain(from) {
            self.uncertain.insert(to, true);
        }
        self.lines.push(Line::Set { to, from });
    }
    /// The lines that `write` adds. What they calculate is not known after them.
    fn apart<T>(&mut self, write: impl FnOnce(&mut Self) -> Result<T>) -> Result<(Vec<Line>, T)> {
        let (lines, known) = (std::mem::take(&mut self.lines), self.known.clone());
        let found = write(self);
        self.known = known;
        Ok((std::mem::replace(&mut self.lines, lines), found?))
    }
    /// The same, with these indices at other places.
    fn with_places<T>(&mut self, all: &[(Id, Given)], write: impl FnOnce(&mut Self) -> Result<T>) -> Result<T> {
        let (places, known) = (self.places.clone(), self.known.clone());
        self.places.extend(all.iter().copied());
        let is_moved = |id: &Id| self.p.known(*id).free.iter().any(|i| all.iter().any(|x| x.0 == *i));
        self.known.values.retain(|id, _| !is_moved(id));
        self.known.lasts.retain(|id, _| !is_moved(id));
        let found = write(self);
        (self.places, self.known) = (places, known);
        found
    }

    fn table(&mut self, table: Table) -> Given {
        let k = self.tables.iter().position(|x| *x == table).unwrap_or(self.tables.len());
        if k == self.tables.len() {
            self.tables.push(table);
            let x = self.at_head("table", &[Given::Natural(k as u64)]);
            self.addresses.push(x);
        }
        self.addresses[k]
    }
    fn extent(&mut self, extent: Extent) -> Given {
        if let Extent::Of(id) = extent
            && let Step::Number(x) = self.p.step(id)
        {
            return Given::Natural(*x as u64);
        }
        let k = self.sizes.iter().position(|x| *x == extent).unwrap_or(self.sizes.len());
        if k == self.sizes.len() {
            self.sizes.push(extent);
            let x = self.at_head("size", &[Given::Natural(k as u64)]);
            self.extents.push(x);
        }
        self.extents[k]
    }
    fn most(&self, extent: Extent) -> f64 {
        // This only says what is worth a table of its own, and a size that is not known counts as the largest of 32 bits.
        if let Extent::Of(id) | Extent::Largest(id) = extent { self.p.known(id).range.high.min(u32::MAX as f64) } else { 1.0 }
    }
    fn product(&mut self, all: &[Extent]) -> Given {
        let mut product = Given::Natural(1);
        for (k, &x) in all.iter().enumerate() {
            let x = self.extent(x);
            product = if k == 0 { x } else { self.call("multiply_natural", &[product, x]) };
        }
        product
    }

    // ---- Types

    fn of(&self, id: Id) -> Type {
        match self.p.known(id).kind {
            Kind::Whole if fits_natural(self.p, id) => Type::Natural,
            Kind::Whole => Type::Wide,
            _ => Type::Real,
        }
    }
    fn turned(&mut self, x: Given, to: Type) -> Given {
        match (x, self.code.type_of(x), to) {
            (_, from, to) if from == to => x,
            (Given::Natural(x), _, Type::Real) => Given::Real(x as f32),
            (Given::Natural(x), _, Type::Wide) => Given::Wide(x as f64),
            (Given::Wide(x), _, Type::Real) => Given::Real(x as f32),
            (Given::Wide(x), _, Type::Natural) => Given::Natural(x as u64),
            (_, Type::Natural, Type::Real) => self.call("real_of_natural", &[x]),
            (_, Type::Natural, Type::Wide) => self.call("wide_of_natural", &[x]),
            (_, Type::Wide, Type::Real) => self.call("real_of_wide", &[x]),
            (_, Type::Wide, Type::Natural) => self.call("natural_of_wide", &[x]),
            (_, from, to) => unreachable!("a {from:?} never becomes a {to:?}"),
        }
    }
    fn valued(&mut self, id: Id, of: Type) -> Result<Given> {
        // A number written in the program is rounded only once.
        if let (Step::Number(x), Type::Real) = (self.p.step(id), of) {
            return Ok(Given::Real(*x as f32));
        }
        let x = self.value(id)?;
        Ok(self.turned(x, of))
    }
    /// 0 when the value is 0.
    fn truth(&mut self, id: Id) -> Result<Given> {
        let x = self.value(id)?;
        Ok(match self.code.type_of(x) {
            Type::Real => self.call("is_not_zero", &[x]),
            Type::Wide => self.call("is_not_zero_wide", &[x]),
            _ => x,
        })
    }

    // ---- Values

    fn value(&mut self, id: Id) -> Result<Given> {
        if let Some(&x) = self.known.values.get(&id) {
            return Ok(x);
        }
        // A program can have thousands of steps that need each other, and a thread has little room for calls inside calls.
        // So what is always needed is calculated first, from a list.
        let mut waiting = vec![id];
        while let Some(&step) = waiting.last() {
            if self.parts.is_too_long(self.code.types.len()) {
                return Err(NotYet(step, "a code this long"));
            }
            if self.parts.is_cut(step) && !self.is_made_here(step) {
                self.make_below(step)?;
            }
            if self.parts.is_cut(step) && !self.is_made_here(step)
                && let Some(x) = self.in_a_table(step)?
            {
                waiting.pop();
                self.known.values.insert(step, x);
                continue;
            }
            if let Some(x) = self.next_of(step)? {
                waiting.pop();
                self.known.values.insert(step, x);
                continue;
            }
            if let Some(first) = self.always_needed(step).into_iter().find(|x| !self.known.values.contains_key(x)) {
                waiting.push(first);
                continue;
            }
            waiting.pop();
            let x = self.calculated(step)?;
            self.known.values.insert(step, x);
        }
        Ok(self.known.values[&id])
    }

    /// The values that `calculated` asks for before anything else, whatever the numbers are.
    fn always_needed(&self, id: Id) -> Vec<Id> {
        let p = self.p;
        let is_whole = |id: Id| p.known(id).kind == Kind::Whole;
        let all = match *p.step(id) {
            // A quotient of whole numbers has code of its own, so the division alone is not calculated.
            Step::One(One::Floor, a) => match *p.step(a) {
                Step::Two(Two::Divide, x, y) if !is_whole(a) && is_whole(x) && is_whole(y) => vec![x, y],
                _ => vec![a],
            },
            Step::One(_, a) => vec![a],
            Step::Two(_, a, b) => vec![a, b],
            Step::If { condition, .. } => vec![condition],
            _ => vec![],
        };
        // A number that is written in the program is used as it is.
        all.into_iter().filter(|&x| !matches!(p.step(x), Step::Number(_))).collect()
    }

    fn calculated(&mut self, id: Id) -> Result<Given> {
        let p = self.p;
        let of = self.of(id);
        Ok(match p.step(id) {
            Step::Number(x) => match of {
                Type::Natural => Given::Natural(*x as u64),
                Type::Wide => Given::Wide(*x),
                _ => Given::Real(*x as f32),
            },
            Step::AtMost(_) => self.extent(Extent::Of(id)),
            Step::Runs => Given::Wide(f64::INFINITY),
            Step::Index { limit } if matches!(p.step(*limit), Step::Runs) => {
                let x = self.extent(Extent::Run);
                self.turned(x, of)
            }
            Step::Index { .. } => self.places[&id],
            Step::SizeOf { index } => self.valued(limit(p, *index), of)?,
            Step::One(One::Floor, a) => {
                let whole = |id: &Id| p.known(*id).kind == Kind::Whole;
                let x = match p.step(*a) {
                    _ if whole(a) => self.value(*a)?,
                    Step::Two(Two::Divide, x, y) if whole(x) && whole(y) => {
                        let is_natural = [x, y].iter().all(|x| self.of(**x) == Type::Natural) && p.known(*y).range.low > 0.0;
                        let (of, piece) = if is_natural { (Type::Natural, "quotient_natural") } else { (Type::Wide, "quotient_wide") };
                        let given = [self.valued(*x, of)?, self.valued(*y, of)?];
                        self.call(piece, &given)
                    }
                    _ => {
                        let x = self.valued(*a, Type::Real)?;
                        self.call("floor_of_real", &[x])
                    }
                };
                self.turned(x, of)
            }
            Step::One(what, a) => {
                let x = self.valued(*a, Type::Real)?;
                self.call(match what { One::Exp => "exponential", One::Log => "logarithm", One::Sin => "sine", _ => "cosine" }, &[x])
            }
            Step::Two(what, a, b) => {
                let is_comparison = matches!(what, Two::Less | Two::Equal);
                let types = [self.of(*a), self.of(*b)];
                let is_whole = [a, b].iter().all(|x| p.known(**x).kind == Kind::Whole);
                let is_natural = types == [Type::Natural; 2] && (is_comparison || of == Type::Natural);
                let with = match () {
                    _ if !is_whole || *what == Two::Divide => Type::Real,
                    _ if is_natural => Type::Natural,
                    _ => Type::Wide,
                };
                let given = [self.valued(*a, with)?, self.valued(*b, with)?];
                let name = match what {
                    Two::Add => "add", Two::Subtract => "subtract", Two::Multiply => "multiply",
                    Two::Divide => "divide", Two::Less => "less", Two::Equal => "equal",
                };
                let end = match with { Type::Natural => "_natural", Type::Wide => "_wide", _ => "" };
                let x = self.call(&format!("{name}{end}"), &given);
                self.turned(x, of)
            }
            Step::If { condition, yes, no } => {
                let is_true = self.truth(*condition)?;
                let to = self.code.var(of);
                let places: Vec<_> = p.known(*condition).free.iter().map(|i| self.places.get(i).copied()).collect();
                let mut sides = [(yes, true), (no, false)].into_iter().map(|(side, is)| {
                    self.around.push(Around { truth: is_true, condition: *condition, is, places: places.clone() });
                    let lines = self.apart(|w| {
                        let x = w.valued(*side, of)?;
                        w.set(to, x);
                        Ok(())
                    });
                    self.around.pop();
                    lines.map(|x| x.0)
                });
                let (yes, no) = (sides.next().expect("two sides")?, sides.next().expect("two sides")?);
                drop(sides);
                self.lines.push(Line::If { condition: is_true, yes, no });
                if self.is_uncertain(is_true) {
                    self.uncertain.insert(to, true);
                }
                to.into()
            }
            Step::Before { .. } if p.is_along_runs(id) => self.element(id, id, &[])?,
            Step::Before { index, .. } => match self.held.get(&id) {
                Some(&x) => x,
                None => {
                    let step = self.places[index];
                    self.step_of(id, step)?
                }
            },
            Step::Last { before } => {
                let x = self.last(id, *before)?;
                self.turned(x, of)
            }
            Step::At { table, places } => {
                let mut at = vec![];
                for &place in places {
                    at.push(At { place: self.value(place)?, id: Some(place), under: None });
                }
                let x = self.element(id, *table, &at)?;
                self.turned(x, of)
            }
            _ => unreachable!("a program that ended never uses a table as a number"),
        })
    }

    /// Whether this part is the table of this value.
    fn is_made_here(&self, id: Id) -> bool {
        self.makes == Some(id)
    }

    /// The level where a value can have a table of its own, because everything that it needs is known there. None when
    /// it needs what this thread is calculating.
    fn level_of(&self, id: Id) -> Option<usize> {
        if reaches(self.p, id, &self.held.keys().copied().collect()) {
            return None;
        }
        let level = self.parts.around(self.level).into_iter().find(|&x| x == 0 || reaches(self.p, id, &self.parts.levels[x].group))?;
        // The table holds only the current step.
        let is_now = |i: &Id| self.places.get(i) == self.now.get(i);
        self.parts.fixed(level).iter().all(is_now).then_some(level)
    }

    /// The level of the table of this value, when it has one.
    fn has_table(&mut self, id: Id) -> Option<usize> {
        let level = self.level_of(id)?;
        let (p, fixed) = (self.p, self.parts.fixed(level));
        let cells: f64 = p.known(id).free.iter().filter(|i| !fixed.contains(i)).map(|&i| self.most(Extent::Of(limit(p, i)))).product();
        let is_asked = !self.is_made_here(id);
        self.parts.has_table(id, cells, self.times, is_asked).then_some(level)
    }
    /// Reads this value from a table of its own, when it has one.
    fn in_a_table(&mut self, id: Id) -> Result<Option<Given>> {
        self.has_table(id).map(|level| self.once(id, level)).transpose()
    }
    /// Makes the tables of the cuts under a value, the first one first, so that none is written inside another one.
    fn make_below(&mut self, id: Id) -> Result<()> {
        let mut waiting = vec![(id, false)];
        while let Some((x, is_ready)) = waiting.pop() {
            let made = |level| Made::Once { value: x, conditions: vec![], fixed: level, order: vec![] };
            if is_ready {
                if let Some(level) = self.has_table(x) {
                    let made = self.parts.named(made(self.parts.fixed(level)));
                    self.parts.need(&made, level)?;
                }
                continue;
            }
            if x != id {
                let Some(level) = self.level_of(x) else { continue };
                if self.parts.known(&self.parts.named(made(self.parts.fixed(level)))).is_some() {
                    continue;
                }
                waiting.push((x, true));
            }
            waiting.extend(self.parts.cuts_below(x).into_iter().map(|x| (x, false)));
        }
        Ok(())
    }

    fn last(&mut self, id: Id, before: Id) -> Result<Given> {
        let p = self.p;
        if let Some(&x) = self.known.lasts.get(&before) {
            return Ok(x);
        }
        if let Some(x) = self.in_a_table(id)? {
            return Ok(x);
        }
        let along = index(p, before);
        let count = self.count(limit(p, along), id)?;
        let (group, is_alone) = group(p, before);
        if !is_alone {
            return self.step_of(before, count);
        }
        let written = self.so_far();
        let (held, body) = self.steps_here(&group, count)?;
        // What a recursion holds is written before its next value, so only now is it known whether this one follows from a table.
        // Real numbers are no places.
        let is_found = held.iter().any(|&(x, is_uncertain, _)| is_uncertain && self.p.known(x).kind == Kind::Whole && !self.doubtful.contains(&x));
        let (held, body) = if is_found {
            self.doubtful.extend(&group);
            self.back_to(written);
            self.steps_here(&group, count)?
        } else {
            (held, body)
        };
        self.lines.push(body);
        // A trial that does another number of steps ends with another number.
        if self.is_uncertain(count) {
            self.uncertain.extend(held.iter().map(|x| (x.2, true)));
        }
        self.known.lasts.extend(held.iter().map(|&(x, _, var)| (x, Given::Var(var))));
        Ok(self.known.lasts[&before])
    }

    /// The steps of these recursions, one after the other in this thread. For each one, whether its next value follows from a table
    /// that keeps a value, and where it holds its number.
    fn steps_here(&mut self, group: &[Id], count: Given) -> Result<(Vec<(Id, bool, Var)>, Line)> {
        let p = self.p;
        let along = index(p, group[0]);
        let mut held = vec![];
        for &x in group {
            let Step::Before { start, .. } = p.step(x) else { unreachable!("a group holds recursions") };
            let of = self.of(x);
            let start = self.valued(*start, of)?;
            let var = self.code.var(of);
            self.set(var, start);
            if self.doubtful.contains(&x) || p.known(x).kind != Kind::Whole {
                self.uncertain.insert(var, true);
            }
            held.push((x, var));
        }
        let step = self.step(count);
        let (outer, times) = (self.held.clone(), self.times);
        self.held.extend(held.iter().map(|&(x, var)| (x, Given::Var(var))));
        self.times *= self.most(Extent::Of(limit(p, along))).max(1.0);
        let body = self.with_places(&[(along, step.into())], |w| {
            w.apart(|w| {
                let mut all = vec![];
                for &(x, var) in &held {
                    // Each one is kept apart, because the next value of one can be the value before of another.
                    let next = w.valued(next(w.p, x), w.code.types[var.0 as usize])?;
                    let new = w.code.var(w.code.type_of(next));
                    if held.len() > 1 { w.set(new, next); }
                    all.push((x, var, if held.len() > 1 { new.into() } else { next }));
                }
                Ok(all.into_iter().map(|(x, var, next)| {
                    w.set(var, next);
                    (x, w.is_uncertain(next), var)
                }).collect())
            })
        });
        (self.held, self.times) = (outer, times);
        let (body, held) = body?;
        Ok((held, Line::Repeat { index: step, count, body }))
    }
    /// What counts the steps of a loop. When a trial can do too many of them, each place that follows from it is looked at.
    fn step(&mut self, count: Given) -> Var {
        let step = self.code.var(Type::Natural);
        if self.is_loose(count) {
            self.uncertain.insert(step, true);
        }
        step
    }
    /// How far the code is written.
    fn so_far(&self) -> SoFar {
        SoFar { types: self.code.types.len(), head: self.head.len(), lines: self.lines.len(), tables: self.tables.len(), sizes: self.sizes.len(), fault: self.fault, uncertain: self.uncertain.clone(), known: self.known.clone() }
    }
    /// Forgets what was written since.
    fn back_to(&mut self, there: SoFar) {
        self.code.types.truncate(there.types);
        self.head.truncate(there.head);
        self.lines.truncate(there.lines);
        self.tables.truncate(there.tables);
        self.addresses.truncate(there.tables);
        self.sizes.truncate(there.sizes);
        self.extents.truncate(there.sizes);
        (self.fault, self.uncertain, self.known) = (there.fault, there.uncertain, there.known);
    }

    /// How many steps a recursion has, or how large a table is. A limit that is not a size is a fault of the step `by`.
    fn count(&mut self, limit: Id, by: Id) -> Result<Given> {
        let count = self.calculated_count(limit, by)?;
        if matches!(count, Given::Var(_)) {
            self.counts.push((count, limit));
        }
        Ok(count)
    }
    fn calculated_count(&mut self, limit: Id, by: Id) -> Result<Given> {
        let x = self.value(limit)?;
        if self.code.type_of(x) == Type::Natural {
            return Ok(self.held_back(limit, x));
        }
        let to = self.code.var(Type::Natural);
        self.set(to, Given::Natural(0));
        let high = self.p.known(limit).range.high;
        // A trial can go past all the numbers that the limit can be.
        let most = if self.is_loose(x) && high < u32::MAX as f64 { Given::Natural(high.max(0.0) as u64 + 1) } else { self.extent(Extent::Most) };
        let condition = self.is_inside(x, most)?;
        let yes = self.apart(|w| {
            let x = w.turned(x, Type::Natural);
            w.set(to, x);
            Ok(())
        })?.0;
        let no = self.apart(|w| {
            let most = w.extent(Extent::Most);
            let most = w.turned(most, Type::Wide);
            w.fail([Given::Wide(by.0 as f64 + 1.0), x, most]);
            Ok(())
        })?.0;
        self.lines.push(Line::If { condition, yes, no });
        Ok(to.into())
    }

    /// The same number, or one that this step can be when a trial went past all of them. A trial that repeats something billions of
    /// times, because it went under 0, says nothing of how long a run takes.
    fn held_back(&mut self, id: Id, x: Given) -> Given {
        let high = self.p.known(id).range.high;
        if !self.is_loose(x) || high >= u32::MAX as f64 {
            return x;
        }
        let to = self.code.var(Type::Natural);
        self.set(to, x);
        let condition = self.call("less_natural", &[Given::Natural(high as u64), x]);
        let nearest = Given::Natural(nearest(self.p, id) as u64);
        self.lines.push(Line::If { condition, yes: vec![Line::Set { to, from: nearest }], no: vec![] });
        to.into()
    }

    /// Reads a value from the table where it is calculated once.
    fn once(&mut self, value: Id, level: usize) -> Result<Given> {
        let p = self.p;
        let free = &p.known(value).free;
        let mut conditions = vec![];
        for around in &self.around {
            let needs = &p.known(around.condition).free;
            let is_here = needs.iter().zip(&around.places).all(|(i, place)| free.contains(i) && self.places.get(i).copied() == *place);
            if is_here && self.level_of(around.condition).is_some_and(|x| self.parts.around(level).contains(&x)) && !conditions.contains(&(around.condition, around.is)) {
                conditions.push((around.condition, around.is));
            }
        }
        let fixed = self.parts.fixed(level);
        let made = self.parts.ask(Made::Once { value, conditions, fixed, order: vec![] }, level);
        let at: Vec<Given> = indices(p, &made).iter().map(|i| self.places[i]).collect();
        let can_fail = self.parts.need(&made, level)?;
        let sizes = directions(p, &made);
        let is_loose = at.iter().any(|x| self.is_loose(*x));
        let place = self.flat(&at, &sizes);
        self.read_looked(Table::Made(made.clone()), place, self.of(value), can_fail.then_some(made), is_loose)
    }

    /// The value where all the conditions are as said, and 0 elsewhere.
    fn when(&mut self, conditions: &[(Id, bool)], value: Id) -> Result<Given> {
        let Some((&(condition, is), rest)) = conditions.split_first() else { return self.value(value) };
        let is_true = self.truth(condition)?;
        let to = self.code.var(self.of(value));
        let zero = self.turned(Given::Natural(0), self.of(value));
        self.set(to, zero);
        let places = self.p.known(condition).free.iter().map(|i| self.places.get(i).copied()).collect();
        self.of_table.push(Around { truth: is_true, condition, is, places });
        let lines = self.apart(|w| {
            let x = w.when(rest, value)?;
            w.set(to, x);
            Ok(())
        })?.0;
        let (yes, no) = if is { (lines, vec![]) } else { (vec![], lines) };
        self.lines.push(Line::If { condition: is_true, yes, no });
        Ok(to.into())
    }

    /// The next value of a recursion, from the table where the recursion made step by step already has it.
    fn next_of(&mut self, id: Id) -> Result<Option<Given>> {
        let Some(&before) = self.parts.nexts.get(&id) else { return Ok(None) };
        let is_inside = self.parts.around(self.level).into_iter().any(|x| self.parts.levels[x].group.contains(&before));
        if is_inside || self.is_made_here(id) || self.held.contains_key(&before) || self.level_of(before).is_none() {
            return Ok(None);
        }
        let Some(&step) = self.places.get(&index(self.p, before)) else { return Ok(None) };
        let after = self.call("add_natural", &[step, Given::Natural(1)]);
        self.step_of(before, after).map(Some)
    }

    /// A recursion made step by step, before this step.
    fn step_of(&mut self, id: Id, step: Given) -> Result<Given> {
        let p = self.p;
        // The steps before are already there for what is made step by step around.
        let around = self.parts.around(self.level).into_iter().find(|&x| self.parts.levels[x].group.contains(&id));
        let level = match around {
            Some(level) => self.parts.levels[level].parent,
            None => self.level_of(id),
        };
        let level = level.ok_or(NotYet(id, "a recursion with its own table inside of what one thread calculates"))?;
        let fixed = self.parts.fixed(level);
        let made = Made::Steps { before: id, fixed: fixed.clone() };
        let can_fail = self.parts.need(&made, level)?;
        let along = index(p, id);
        let mut at = vec![step];
        at.extend(p.known(id).free.iter().filter(|&&i| i != along && !fixed.contains(&i)).map(|i| self.places[i]));
        // The size of the first direction does not change where a number is.
        let mut sizes = vec![Extent::Step(along)];
        sizes.extend(directions(p, &made));
        let is_loose = at.iter().any(|x| self.is_loose(*x));
        let place = self.flat(&at, &sizes);
        self.read_looked(Table::Made(made.clone()), place, self.of(id), can_fail.then_some(made), is_loose)
    }

    // ---- Tables

    fn flat(&mut self, at: &[Given], sizes: &[Extent]) -> Given {
        let mut place = at.first().copied().unwrap_or(Given::Natural(0));
        for (&x, &size) in at.iter().zip(sizes).skip(1) {
            let size = self.extent(size);
            let row = self.call("multiply_natural", &[place, size]);
            place = self.call("add_natural", &[row, x]);
        }
        place
    }

    /// How many numbers a table has, when a thread can have another size for it: one that failed, or one that a trial calculates
    /// from numbers that nobody calculated. Such a thread can have places outside of the table.
    fn uncertain_room(&mut self, table: &Table, is_loose: bool) -> Option<Given> {
        let (all, steps) = match table {
            Table::Made(made @ Made::Steps { before, .. }) => (directions(self.p, made), Some(room(self.p, limit(self.p, index(self.p, *before))))),
            Table::Made(made) => (directions(self.p, made), None),
            _ => return None,
        };
        let is_uncertain = |x: &Extent| matches!(x, Extent::Of(id) | Extent::Largest(id) if !is_real(self.p, *id));
        if !is_loose && !all.iter().chain(&steps).any(is_uncertain) {
            return None;
        }
        let mut count = Given::Natural(1);
        if let Some(steps) = steps {
            let steps = self.extent(steps);
            count = self.call("add_natural", &[steps, count]);
        }
        for size in all {
            let size = self.extent(size);
            count = self.call("multiply_natural", &[count, size]);
        }
        Some(count)
    }

    fn read(&mut self, table: Table, place: Given, of: Type, faults: Option<Made>) -> Result<Given> {
        self.read_looked(table, place, of, faults, false)
    }
    /// The same, where the place has to be looked at when it `is_loose`.
    fn read_looked(&mut self, table: Table, place: Given, of: Type, faults: Option<Made>, is_loose: bool) -> Result<Given> {
        let is_made = matches!(table, Table::Made(_));
        let x = self.read_in_the_room(table, place, of, faults, is_loose)?;
        if is_made && let Given::Var(x) = x {
            self.uncertain.insert(x, false);
        }
        Ok(x)
    }
    fn read_in_the_room(&mut self, table: Table, place: Given, of: Type, faults: Option<Made>, is_loose: bool) -> Result<Given> {
        let Some(count) = self.uncertain_room(&table, is_loose) else { return self.read_there(table, place, of, faults) };
        let to = self.code.var(of);
        let nearest = self.turned(Given::Wide(nearest(self.p, held(&table).expect("only these have such a room"))), of);
        self.set(to, nearest);
        let condition = self.call("less_natural", &[place, count]);
        let yes = self.apart(|w| {
            let x = w.read_there(table, place, of, faults)?;
            w.set(to, x);
            Ok(())
        })?.0;
        self.lines.push(Line::If { condition, yes, no: vec![] });
        Ok(to.into())
    }
    fn read_there(&mut self, table: Table, place: Given, of: Type, faults: Option<Made>) -> Result<Given> {
        let piece = match store_of(self.p, &table) {
            Store::Real(Format::Real4) => "read_real_4",
            Store::Real(Format::Real8) => "read_real_8",
            Store::Real(Format::Real16) => "read_real_16",
            Store::Real(Format::Bfloat16) => "read_bfloat_16",
            Store::Real(Format::Real32) => "read_real_32",
            Store::Natural => "read_natural",
            Store::Wide => "read_wide",
        };
        let from = self.table(table);
        let x = self.call(piece, &[from, place]);
        if let Some(made) = faults {
            let from = [0, 1, 2].map(|k| self.table(Table::Faults(made.clone(), k)));
            let step = self.call("read_wide", &[from[0], place]);
            let condition = self.call("is_not_zero_wide", &[step]);
            let yes = self.apart(|w| {
                let [place, size] = [1, 2].map(|k| w.call("read_wide", &[from[k], place]));
                w.fail([step, place, size]);
                Ok(())
            })?.0;
            self.lines.push(Line::If { condition, yes, no: vec![] });
        }
        Ok(self.turned(x, of))
    }

    fn fault_vars(&mut self) -> [Var; 3] {
        *self.fault.get_or_insert_with(|| {
            let all = [(); 3].map(|()| self.code.var(Type::Wide));
            self.head.extend(all.map(|to| Line::Set { to, from: Given::Wide(0.0) }));
            all
        })
    }
    /// Keeps the first fault that this thread meets.
    fn fail(&mut self, fault: [Given; 3]) {
        let vars = self.fault_vars();
        let condition = self.call("is_not_zero_wide", &[vars[0].into()]);
        let no = vars.into_iter().zip(fault).map(|(to, from)| Line::Set { to, from }).collect();
        self.lines.push(Line::If { condition, yes: vec![], no });
    }

    /// The number of a table. `by` is the step that reads it.
    fn element(&mut self, by: Id, table: Id, at: &[At]) -> Result<Given> {
        let p = self.p;
        let of = self.of(table);
        match p.step(table) {
            Step::Copy { of: from, .. } => {
                let x = self.element(by, *from, at)?;
                Ok(self.turned(x, of))
            }
            Step::Before { start, .. } => {
                let sizes: Vec<Extent> = (0..at.len() as u32).map(|k| Extent::Kept(table, k)).collect();
                let is_kept = self.extent(Extent::IsKept(table));
                if p.known(*start).sizes.is_empty() {
                    return self.element_or(by, table, *start, is_kept, at, &sizes, of, None, Table::Kept(table));
                }
                // The first run reads the start, and the others read what was kept.
                let to = self.code.var(of);
                let no = self.apart(|w| {
                    let x = w.element(by, *start, at)?;
                    let x = w.turned(x, of);
                    w.set(to, x);
                    Ok(())
                })?.0;
                let yes = self.apart(|w| {
                    // What was kept can be smaller than what this run asks.
                    let known: Vec<Dim> = sizes.iter().map(|&x| Dim::Is(x)).collect();
                    let x = w.checked(by, table, at, &known, |w, places| {
                        let place = w.flat(places, &sizes);
                        w.read(Table::Kept(table), place, of, None)
                    })?;
                    w.set(to, x);
                    Ok(())
                })?.0;
                self.lines.push(Line::If { condition: is_kept, yes, no });
                Ok(to.into())
            }
            Step::Replace { table: old, by: rows, places } => {
                let made = Made::Whole(table);
                if self.whole != Some(table) && p.known(table).free.is_empty() && self.level_of(table) == Some(0) {
                    let can_fail = self.parts.need(&made, 0)?;
                    let sizes = sizes(p, table);
                    let faults = can_fail.then(|| made.clone());
                    // Where nobody wrote, there is the start.
                    if let Some(start) = self.start_of(table) {
                        return self.element_or(by, table, start, Given::Natural(1), at, &sizes, of, faults, Table::Made(made));
                    }
                    let known: Vec<Dim> = p.known(table).sizes.iter().zip(&sizes).map(|(x, &size)| if let Size::Of(x) = x { Dim::Of(*x) } else { Dim::Is(size) }).collect();
                    return self.checked(by, table, at, &known, |w, places| {
                        let place = w.flat(places, &sizes);
                        w.read(Table::Made(made), place, of, faults)
                    });
                }
                let all = &p.known(table).sizes;
                let known: Vec<Dim> = all.iter().map(|&x| of_size(x).map_or(Dim::Any, Dim::Of)).collect();
                self.checked(by, table, at, &known, |w, here| {
                    let at: Vec<At> = here.iter().zip(at).zip(all).map(|((&place, x), &size)| At { place, id: x.id, under: of_size(size) }).collect();
                    w.written(by, table, [*old, *rows], places, &at, of)
                })
            }
            Step::ForAll { value, indices } => {
                let known: Vec<Dim> = indices.iter().map(|&i| Dim::Of(limit(p, i))).collect();
                let cells = indices.iter().map(|&i| self.most(Extent::Of(limit(p, i)))).product();
                self.checked(by, table, at, &known, |w, places| {
                    if p.known(table).free.is_empty() && w.level_of(table) == Some(0) && w.parts.has_table(table, cells, w.times, true) {
                        let made = Made::Whole(table);
                        let can_fail = w.parts.need(&made, 0)?;
                        let place = w.flat(places, &sizes(p, table));
                        return w.read(Table::Made(made.clone()), place, of, can_fail.then_some(made));
                    }
                    let all: Vec<_> = indices.iter().copied().zip(places.iter().copied()).collect();
                    w.with_places(&all, |w| w.value(*value))
                })
            }
            Step::Given { sizes, .. } | Step::Constant { sizes, .. } => {
                let known: Vec<Dim> = sizes.iter().map(|&x| Dim::Of(x)).collect();
                self.checked(by, table, at, &known, |w, places| {
                    let extents: Vec<Extent> = sizes.iter().map(|&x| Extent::Of(x)).collect();
                    let place = w.flat(places, &extents);
                    w.read(Table::Numbers(table), place, of, None)
                })
            }
            _ => unreachable!("a program that ended never uses a number as a table"),
        }
    }

    /// The number that a growing table has where nobody wrote. None when the table does not grow.
    fn start_of(&self, table: Id) -> Option<Id> {
        match self.p.step(table) {
            Step::Replace { table, .. } | Step::Copy { of: table, .. } => self.start_of(*table),
            Step::Before { start, .. } if self.p.known(*start).sizes.is_empty() => Some(*start),
            _ => None,
        }
    }

    /// The number at a place of a table where rows are written. Every row has to be inside of the table.
    fn written(&mut self, by: Id, table: Id, [old, rows]: [Id; 2], places: &[Id], at: &[At], of: Type) -> Result<Given> {
        let p = self.p;
        let of_row = |place| At { place, id: None, under: of_size(p.known(places[0]).sizes[0]) };
        let count = self.rows(places[0])?;
        let sizes: Vec<Option<Given>> = p.known(table).sizes[..places.len()].iter().map(|&x| of_size(x).map(|x| self.count(x, table)).transpose()).collect::<Result<_>>()?;
        // The last row written there, plus 1.
        let (found, row) = (self.code.var(Type::Natural), self.step(count));
        self.set(found, Given::Natural(0));
        let body = self.apart(|w| {
            let mut is_here = Given::Natural(1);
            for (k, &of) in places.iter().enumerate() {
                let x = w.element(by, of, &[of_row(row.into())])?;
                let is_natural = w.code.type_of(x) == Type::Natural;
                let (x, y) = (w.turned(x, Type::Wide), w.turned(at[k].place, Type::Wide));
                let is_right = match sizes[k] {
                    Some(size) => Some(w.is_inside(x, size)?),
                    None if is_natural => None,
                    None => Some(w.call("less_wide", &[Given::Wide(-1.0), x])),
                };
                if let Some(condition) = is_right {
                    let no = w.apart(|w| {
                        let size = w.turned(sizes[k].unwrap_or(Given::Natural(u32::MAX as u64)), Type::Wide);
                        w.fail([Given::Wide(table.0 as f64 + 1.0), x, size]);
                        Ok(())
                    })?.0;
                    w.lines.push(Line::If { condition, yes: vec![], no });
                }
                let is_same = w.call("equal_wide", &[x, y]);
                is_here = if k == 0 { is_same } else { w.call("multiply_natural", &[is_here, is_same]) };
            }
            let next = w.apart(|w| {
                let x = w.call("add_natural", &[row.into(), Given::Natural(1)]);
                w.set(found, x);
                Ok(())
            })?.0;
            w.lines.push(Line::If { condition: is_here, yes: next, no: vec![] });
            Ok(())
        })?.0;
        self.lines.push(Line::Repeat { index: row, count, body });
        let to = self.code.var(of);
        let yes = self.apart(|w| {
            let row = w.call("subtract_natural", &[found.into(), Given::Natural(1)]);
            let mut there = vec![of_row(row)];
            there.extend(&at[places.len()..]);
            let x = w.element(by, rows, &there)?;
            let x = w.turned(x, of);
            w.set(to, x);
            Ok(())
        })?.0;
        let no = self.apart(|w| {
            let x = w.element(by, old, at)?;
            let x = w.turned(x, of);
            w.set(to, x);
            Ok(())
        })?.0;
        self.lines.push(Line::If { condition: found.into(), yes, no });
        Ok(to.into())
    }

    /// How many rows a table of places has.
    fn rows(&mut self, table: Id) -> Result<Given> {
        let p = self.p;
        match (p.known(table).sizes[0], p.step(table)) {
            (Size::Of(size), _) => self.count(size, table),
            (Size::Endless, Step::Before { .. }) => Ok(self.extent(Extent::Kept(table, 0))),
            (Size::Endless, Step::Copy { of, .. }) => self.rows(*of),
            (Size::Endless, Step::Replace { .. }) if p.known(table).free.is_empty() && self.level_of(table) == Some(0) => {
                self.parts.need(&Made::Whole(table), 0)?;
                Ok(self.extent(Extent::Grown(table, 0)))
            }
            // The farthest row that is written, or what there was before.
            (Size::Endless, Step::Replace { table: old, places, .. }) => {
                let to = self.code.var(Type::Natural);
                let (before, count) = (self.rows(*old)?, self.rows(places[0])?);
                let row = self.step(count);
                self.set(to, before);
                let body = self.apart(|w| {
                    let place = w.element(table, places[0], &[At { place: row.into(), id: None, under: of_size(p.known(places[0]).sizes[0]) }])?;
                    let place = w.turned(place, Type::Natural);
                    let is_far = w.call("less_natural", &[place, to.into()]);
                    let no = w.apart(|w| {
                        let x = w.call("add_natural", &[place, Given::Natural(1)]);
                        w.set(to, x);
                        Ok(())
                    })?.0;
                    w.lines.push(Line::If { condition: is_far, yes: vec![], no });
                    Ok(())
                })?.0;
                self.lines.push(Line::Repeat { index: row, count, body });
                Ok(to.into())
            }
            _ => unreachable!("only what is kept or written has no limit"),
        }
    }

    /// Where the rows of a first place start, in a table whose rows follow each other.
    fn start(&mut self, table: Id, first: Given) -> Result<Given> {
        let x = self.read(Table::Starts(table), first, Type::Wide, None)?;
        Ok(self.turned(x, Type::Natural))
    }

    /// The places of a thread, in a table whose rows follow each other. The first one says which row, among all of them.
    fn row(&mut self, table: Id, firsts: usize, all: Vec<Given>) -> Vec<Given> {
        let sizes: Vec<Extent> = sizes(self.p, table)[..firsts].to_vec();
        let row = all[0];
        // The last first place that starts at this row or before it has the row.
        let (low, high) = (self.code.var(Type::Natural), self.code.var(Type::Natural));
        let count = self.product(&sizes);
        self.set(low, Given::Natural(0));
        self.set(high, count);
        let (index, count) = (self.code.var(Type::Natural), self.extent(Extent::Halvings(table)));
        let body = self.apart(|w| {
            let sum = w.call("add_natural", &[low.into(), high.into()]);
            let middle = w.call("quotient_natural", &[sum, Given::Natural(2)]);
            let start = w.start(table, middle)?;
            let condition = w.call("less_natural", &[row, start]);
            let (yes, no) = (vec![Line::Set { to: high, from: middle }], vec![Line::Set { to: low, from: middle }]);
            w.lines.push(Line::If { condition, yes, no });
            Ok(())
        });
        let body = body.expect("a table of starts is always read").0;
        self.lines.push(Line::Repeat { index, count, body });
        let start = self.start(table, low.into()).expect("a table of starts is always read");
        let mut found = vec![self.call("subtract_natural", &[row, start])];
        let mut left = low.into();
        for &size in sizes.iter().skip(1).rev() {
            let size = self.extent(size);
            found.push(self.call("remainder_natural", &[left, size]));
            left = self.call("quotient_natural", &[left, size]);
        }
        found.push(left);
        found.reverse();
        found.extend(&all[1..]);
        found
    }

    /// Reads a table where the condition holds and where something was written. Elsewhere it is the start.
    #[allow(clippy::too_many_arguments, reason = "each one is a different thing that the two callers know")]
    fn element_or(&mut self, by: Id, step: Id, start: Id, condition: Given, at: &[At], sizes: &[Extent], of: Type, faults: Option<Made>, table: Table) -> Result<Given> {
        let known: Vec<Dim> = self.p.known(step).sizes.iter().map(|x| if let Size::Of(x) = x { Dim::Of(*x) } else { Dim::Any }).collect();
        self.checked(by, step, at, &known, |w, places| {
            let start = w.valued(start, of)?;
            let to = w.code.var(of);
            w.set(to, start);
            let read = |w: &mut Self, places: &[Given]| {
                let place = w.flat(places, sizes);
                let x = w.read(table.clone(), place, of, faults.clone())?;
                w.set(to, x);
                Ok(())
            };
            let at: Vec<At> = places.iter().map(|&place| At { place, id: None, under: None }).collect();
            let Some(firsts) = firsts(w.p, step) else {
                let all: Vec<Given> = sizes.iter().map(|&x| w.extent(x)).collect();
                w.if_inside(condition, &at, &all, vec![], &read)?;
                return Ok(to.into());
            };
            // The rows of the first places are looked for before the row itself.
            let all: Vec<Given> = sizes[..firsts].iter().map(|&x| w.extent(x)).collect();
            w.if_inside(condition, &at[..firsts], &all, vec![], &|w: &mut Self, places: &[Given]| {
                let first = w.flat(places, &sizes[..firsts]);
                let start = w.start(step, first)?;
                let next = w.call("add_natural", &[first, Given::Natural(1)]);
                let end = w.start(step, next)?;
                let mut all = vec![w.call("subtract_natural", &[end, start])];
                all.extend(sizes[firsts + 1..].iter().map(|&x| w.extent(x)));
                w.if_inside(Given::Natural(1), &at[firsts..], &all, vec![], &|w: &mut Self, places: &[Given]| {
                    let mut places = places.to_vec();
                    places[0] = w.call("add_natural", &[start, places[0]]);
                    let place = w.flat(&places, &sizes[firsts..]);
                    let x = w.read(table.clone(), place, of, faults.clone())?;
                    w.set(to, x);
                    Ok(())
                })
            })?;
            Ok(to.into())
        })
    }

    /// Does `then` with the places as naturals, when all of them are inside.
    fn if_inside(&mut self, condition: Given, at: &[At], sizes: &[Given], mut places: Vec<Given>, then: &impl Fn(&mut Self, &[Given]) -> Result<()>) -> Result<()> {
        let yes = self.apart(|w| {
            let Some(&At { place, .. }) = at.get(places.len()) else { return then(w, &places) };
            let size = sizes[places.len()];
            if w.code.type_of(place) == Type::Natural {
                places.push(place);
                let is_inside = w.call("less_natural", &[place, size]);
                return w.if_inside(is_inside, at, sizes, places, then);
            }
            let (inside, to) = (w.is_inside(place, size)?, w.code.var(Type::Natural));
            places.push(to.into());
            let yes = w.apart(|w| {
                let place = w.turned(place, Type::Natural);
                w.set(to, place);
                w.if_inside(Given::Natural(1), at, sizes, places, then)
            })?.0;
            w.lines.push(Line::If { condition: inside, yes, no: vec![] });
            Ok(())
        })?.0;
        self.lines.push(Line::If { condition, yes, no: vec![] });
        Ok(())
    }

    /// Whether a wide place is from 0 to size − 1.
    fn is_inside(&mut self, place: Given, size: Given) -> Result<Given> {
        let to = self.code.var(Type::Natural);
        self.set(to, Given::Natural(0));
        let condition = self.call("less_wide", &[Given::Wide(-1.0), place]);
        let yes = self.apart(|w| {
            let size = w.turned(size, Type::Wide);
            let x = w.call("less_wide", &[place, size]);
            w.set(to, x);
            Ok(())
        })?.0;
        self.lines.push(Line::If { condition, yes, no: vec![] });
        Ok(to.into())
    }

    /// Does `then` with the places in this table, as naturals where the size is known. When one is outside, the fault is kept
    /// and the value is one that the table can hold, because what follows can be a place that is inside for all of these.
    fn checked(&mut self, by: Id, table: Id, at: &[At], sizes: &[Dim], then: impl FnOnce(&mut Self, &[Given]) -> Result<Given>) -> Result<Given> {
        let (p, of) = (self.p, self.of(table));
        let types: Vec<Type> = at.iter().map(|x| self.code.type_of(x.place)).collect();
        let is_written_so = matches!(p.step(by), Step::At { places, .. } if places.len() == at.len() && places.iter().zip(at).all(|(x, y)| y.id == Some(*x)));
        // The program can say it only thanks to conditions, and a table can be made without them.
        let is_around = |x: &(Id, bool)| {
            let is_here = |around: &Around| (around.condition, around.is) == *x && !self.is_uncertain(around.truth) && p.known(x.0).free.iter().zip(&around.places).all(|(i, place)| self.places.get(i).copied() == *place);
            self.around.iter().chain(&self.of_table).any(is_here)
        };
        let is_always_inside = is_written_so && self.parts.is_inside_when[by.at()].as_ref().is_some_and(|all| all.iter().all(is_around));
        // The number that a table keeps is at most the right one, so it is inside when the right one is. Nothing is known of what
        // follows from it.
        let is_sure: Vec<bool> = (0..at.len()).map(|k| match sizes[k] {
            Dim::Of(_) if self.is_loose(at[k].place) => false,
            _ if is_always_inside => true,
            Dim::Of(size) => at[k].id.is_some_and(|place| is_inside(p, place, size)) || at[k].under.is_some_and(|under| is_same(p, under, size)),
            Dim::Is(_) => false,
            Dim::Any => types[k] == Type::Natural,
        }).collect();
        if is_sure.iter().all(|x| *x) {
            let places: Vec<Given> = at.iter().map(|x| self.turned(x.place, Type::Natural)).collect();
            return then(self, &places);
        }
        let is_right = self.code.var(Type::Natural);
        self.set(is_right, Given::Natural(1));
        let mut places = vec![];
        for (k, x) in at.iter().enumerate() {
            if is_sure[k] {
                places.push(self.turned(x.place, Type::Natural));
                continue;
            }
            let size = match sizes[k] {
                Dim::Of(size) => self.count(size, by)?,
                Dim::Is(size) => self.extent(size),
                Dim::Any => Given::Natural(u32::MAX as u64),
            };
            // The table has its own room, whatever this thread thinks that its size is.
            let room = match sizes[k] {
                Dim::Of(of) if self.is_loose(size) => Some(self.extent(room(p, of))),
                _ => None,
            };
            let to = self.code.var(if let Dim::Any = sizes[k] { Type::Wide } else { Type::Natural });
            let condition = match sizes[k] {
                Dim::Any => self.call("less_wide", &[Given::Wide(-1.0), x.place]),
                _ if types[k] == Type::Natural => self.call("less_natural", &[x.place, size]),
                _ => self.is_inside(x.place, size)?,
            };
            let condition = match room {
                Some(room) => {
                    let is_there = match types[k] {
                        Type::Natural => self.call("less_natural", &[x.place, room]),
                        _ => self.is_inside(x.place, room)?,
                    };
                    self.call("multiply_natural", &[condition, is_there])
                }
                None => condition,
            };
            let zero = self.turned(Given::Natural(0), self.code.type_of(to.into()));
            self.set(to, zero);
            let yes = self.apart(|w| {
                let place = w.turned(x.place, w.code.type_of(to.into()));
                w.set(to, place);
                Ok(())
            })?.0;
            let no = self.apart(|w| {
                w.set(is_right, Given::Natural(0));
                // Only a thread that fails reads it.
                w.sizes.push(Extent::Rank(by));
                w.extents.push(Given::Natural(0));
                let rank = w.call("size", &[Given::Natural(w.sizes.len() as u64 - 1)]);
                let fault = [w.turned(rank, Type::Wide), w.turned(x.place, Type::Wide), w.turned(size, Type::Wide)];
                w.fail(fault);
                Ok(())
            })?.0;
            self.lines.push(Line::If { condition, yes, no });
            places.push(to.into());
        }
        let to = self.code.var(of);
        let nearest = self.turned(Given::Wide(nearest(p, table)), of);
        self.set(to, nearest);
        let yes = self.apart(|w| {
            let x = then(w, &places)?;
            let x = w.turned(x, of);
            w.set(to, x);
            Ok(())
        })?.0;
        self.lines.push(Line::If { condition: is_right.into(), yes, no: vec![] });
        Ok(to.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runtime::assembler::parts::{Does, Item, Kernels};
    use trognon_program::Writing;

    /// A loop has as many turns as a table has places, and the program calculates this number. The launch already has it as a
    /// size, so the loop reads it there: whether a thread can stop early is then known before the threads start.
    #[test]
    fn a_loop_reads_its_turns_from_the_sizes_of_the_launch() {
        let mut w = Writing::new();
        let (given, two, one, zero) = (w.at_most(100), w.number(2.0), w.number(1.0), w.number(0.0));
        let size = w.two(Two::Add, given, one);
        let (z, i) = (w.within(two), w.within(size));
        let same = w.size_of(i);
        let j = w.within(same);
        let before = w.before(j, zero);
        let term = w.two(Two::Multiply, i, j);
        let next = w.two(Two::Add, before, term);
        w.next(before, next);
        let last = w.last(before);
        let value = w.two(Two::Add, last, z);
        let result = w.for_all(value, &[z, i]);
        let p = w.end().unwrap();
        let mut written = Default::default();
        let parts = Parts::new(&p, &[Made::Whole(result)], &|_, _| false, Kernels::NONE, &mut written).unwrap();

        fn find<'l>(lines: &'l [Line], turns: &mut Vec<Given>, sizes: &mut Vec<Given>) {
            for line in lines {
                match line {
                    Line::Repeat { count, body, .. } => {
                        turns.push(*count);
                        find(body, turns, sizes);
                    }
                    Line::If { yes, no, .. } => [yes, no].into_iter().for_each(|x| find(x, turns, sizes)),
                    Line::Call { to: Some(to), piece, .. } if *piece == "size" => sizes.push((*to).into()),
                    _ => {}
                }
            }
        }
        let (mut turns, mut sizes) = (vec![], vec![]);
        for item in &parts.items {
            let Item::Part(part) = item else { panic!("nothing is made step by step") };
            let Does::Code(code) = &part.does else { panic!("there is no kernel") };
            find(&code.lines, &mut turns, &mut sizes);
        }
        assert_eq!(turns.len(), 1);
        assert!(sizes.contains(&turns[0]), "the loop calculates its turns again: {turns:?}, and the sizes are {sizes:?}");
    }
}
