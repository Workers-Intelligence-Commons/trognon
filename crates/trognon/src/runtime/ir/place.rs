//! Puts a kernel in a program: which table each table of the kernel is, and how large each of its sizes is.
//!
//! A table that the program does not have yet is added to it. It is written only with what the person wrote, never with an
//! equal writing that the search found (ADR 0060). There is one exception: a constant that multiplies or divides a sum goes
//! inside it.

use crate::runtime::ir::{
    graph::{Found, Graph, Inside, Name, Op, Shape, Slot, Use},
    guide::{Fit, Guide, Kernel, Layout, Length, Order},
    maths::{Piece, maths_and_pieces},
};
use std::collections::{BTreeMap, HashMap};
use trognon_program::{Id, One, Program, Size, Step, Two, Writing};

/// A kernel in a program.
#[derive(Debug, Clone, PartialEq)]
pub struct Placed {
    /// The step that says the value of each size of the kernel, by the number of the size there.
    pub sizes: BTreeMap<Id, Id>,
    /// The table of the program that the kernel reads for each of its tables.
    pub tables: BTreeMap<Id, Id>,
    /// The kernel is right only when both steps of each pair have the same value.
    pub same: Vec<(Id, Id)>,
    /// The size of each pair has to be at least as large as every number of the table.
    pub at_least: Vec<(Id, Id)>,
}

/// A value that a kernel can give, with its indices in the order in which its table has them.
pub struct Wanted<'a> {
    pub value: Id,
    pub along: &'a [Id],
}

/// The values of a program that a kernel can give together, ready to be compared with guides.
pub struct Search<'a> {
    program: &'a Program,
    wanted: Vec<Wanted<'a>>,
    graph: Graph,
    values: Vec<(Use, Vec<Slot>)>,
    /// Every part of these values, with what it is in the graph.
    pieces: Vec<(Piece, Use)>,
    /// The index of the program behind each name.
    indices: BTreeMap<Name, Id>,
    slots: BTreeMap<Name, Slot>,
}

impl<'a> Search<'a> {
    pub fn new(program: &'a Program, wanted: Vec<Wanted<'a>>, rules: &[crate::runtime::ir::graph::Rule], most: usize) -> Search<'a> {
        let mut graph = Graph::new();
        let (mut names, mut indices) = (Found::default(), BTreeMap::new());
        for x in wanted.iter().flat_map(|x| x.along) {
            names.names.entry(x.0).or_insert_with(|| graph.slot());
            indices.insert(x.0, *x);
        }
        let (mut values, mut pieces, mut next) = (vec![], vec![], program.steps().len() as Name);
        for x in &wanted {
            let (shape, mine, bound) = maths_and_pieces(program, x.value, most, next);
            for (name, id) in bound {
                next = next.max(name + 2);
                names.names.insert(name, graph.slot());
                indices.insert(name, id);
            }
            values.push((graph.build(&shape, &names), x.along.iter().map(|x| names.names[&x.0]).collect()));
            for piece in mine {
                if piece.shape.is_closed() {
                    let at = graph.build(&piece.shape, &names);
                    pieces.push((piece, at));
                }
            }
        }
        graph.settle();
        graph.grow(rules, most);
        Search { program, wanted, graph, values, pieces, indices, slots: names.names }
    }

    pub fn fits(&mut self, guide: &Guide) -> Vec<Fit> {
        guide.fits(&mut self.graph, &self.values)
    }

    /// Every way to put a kernel there. The tables that it needs are added to `more`, which goes on with the program.
    pub fn places(&mut self, of: &Kernel, guide: &Guide, more: &mut More) -> Vec<Placed> {
        let fits = self.fits(guide);
        let mut all: Vec<Placed> = vec![];
        for fit in fits {
            if let Some(found) = self.place(of, guide, &fit, more)
                && !all.contains(&found)
            {
                all.push(found);
            }
        }
        all
    }

    fn place(&self, of: &Kernel, guide: &Guide, fit: &Fit, more: &mut More) -> Option<Placed> {
        let p = self.program;
        let mut known = Known::default();
        match guide.layout {
            Layout::Free => {}
            Layout::One(x) => {
                let one = more.number(1.0);
                known.is(Length::Of(x), one);
            }
            Layout::Same(..) => {}
        }
        for (((goes, along), wanted), result) in guide.goes.iter().zip(&fit.along).zip(&self.wanted).zip(&of.results) {
            // The table of the program has the numbers in the order in which the kernel writes them.
            let there = |x: &Name| wanted.along.iter().zip(along).filter(|y| y.1 == x).map(|y| *y.0).collect::<Vec<Id>>();
            let goes = goes.as_ref()?;
            let order: Vec<Id> = goes.iter().flat_map(|x| &x.1).flat_map(|x| there(&x.0)).collect();
            if order != wanted.along {
                return None;
            }
            for (length, indices) in goes {
                let mut all = vec![];
                for (name, limit) in indices {
                    let mine = there(name).iter().map(|x| self.limit(*x)).collect::<Option<Vec<Id>>>()?;
                    let count = more.product(&mine);
                    known.is(*limit, count);
                    all.extend(mine);
                }
                let count = more.product(&all);
                known.is(*length, count);
            }
            // An index of the kernel that nothing of the program goes along has one place.
            for x in result.along.iter().filter(|x| !along.contains(&x.0)) {
                if let Step::Index { limit } = of.program.step(*x) {
                    let one = more.number(1.0);
                    known.is(of.length(*limit), one);
                }
            }
        }
        let mut tables = BTreeMap::new();
        for (&table, &there) in &fit.tables {
            let there = Id(there);
            if !matches!(p.step(there), Step::Given { .. } | Step::Constant { .. }) {
                return None;
            }
            let Step::Given { sizes, .. } = of.program.step(Id(table)) else { return None };
            for (mine, size) in sizes.iter().zip(&p.known(there).sizes) {
                let Size::Of(size) = size else { return None };
                known.is(of.length(*mine), *size);
            }
            tables.insert(Id(table), there);
        }
        let is_table = |name: &Name| matches!(of.program.step(Id(*name)), Step::Given { .. });
        for (name, (_, hole)) in fit.holes.iter().filter(|x| !is_table(x.0)) {
            known.is(Length::Of(Id(*name)), self.size(hole, more)?);
        }
        for (name, (on, hole)) in fit.holes.iter().filter(|x| is_table(x.0)) {
            let (order, names) = (guide.orders.get(name)?, guide.on.get(name)?);
            // The slots of a fit follow the indices of the guide. One that the results go along stands for several.
            let mut slots: BTreeMap<Name, Vec<Slot>> = BTreeMap::new();
            let mut left = on.iter().copied();
            for x in names {
                let is_result = of.results.iter().any(|y| y.along.contains(&Id(*x)));
                let count = if is_result { fit.along.iter().zip(&of.results).find(|y| y.1.along.contains(&Id(*x)))?.0.iter().filter(|y| *y == x).count() } else { 1 };
                slots.insert(*x, left.by_ref().take(count).collect());
            }
            tables.insert(Id(*name), self.table(hole, order, &slots, more, &mut known)?);
        }
        if let Layout::Same(a, b) = guide.layout {
            for (a, b) in [(a, b), (b, a)] {
                if let Some(x) = known.sizes.get(&a).copied() {
                    known.is(Length::Of(b), x);
                }
            }
        }
        let at_least = guide.at_least.iter().map(|(size, table)| Some((*known.sizes.get(&Id(*size))?, *tables.get(&Id(*table))?))).collect::<Option<_>>()?;
        if !of.sizes.iter().all(|x| known.sizes.contains_key(x)) {
            return None;
        }
        let Known { sizes, mut same, only } = known;
        for (x, there) in only {
            match p.steps().get(there.at()) {
                Some(Step::Number(y)) if *y == x as f64 => {}
                Some(Step::Number(_)) => return None,
                _ => same.push((more.number(x as f64), there)),
            }
        }
        same.sort_unstable();
        same.dedup();
        Some(Placed { sizes, tables, same, at_least })
    }

    /// The limit of an index of the program, when it is the same everywhere.
    fn limit(&self, index: Id) -> Option<Id> {
        match self.program.step(index) {
            Step::Index { limit } if self.program.known(*limit).free.is_empty() => Some(*limit),
            _ => None,
        }
    }

    /// The step that gives this number, which depends on no index.
    fn size(&self, hole: &Use, more: &mut More) -> Option<Id> {
        let there = self.pieces.iter().filter(|x| self.graph.between(&x.1, hole).is_some());
        let there = there.filter(|x| x.0.scope.is_empty() && self.program.known(x.0.step).free.is_empty());
        match there.map(|x| x.0.step).min() {
            Some(step) => Some(step),
            None => self.graph.number(hole).map(|x| more.number(x)),
        }
    }

    /// The table of the program that holds this value in this order.
    fn table(&self, hole: &Use, order: &Order, slots: &BTreeMap<Name, Vec<Slot>>, more: &mut More, known: &mut Known) -> Option<Id> {
        let mut found = self.written(hole, slots);
        // Without a constant, or with one that goes inside of the sum.
        let mut factor = None;
        if found.is_empty() {
            let mut sides: Vec<(Two, [Use; 2])> = [Two::Multiply, Two::Divide].iter().flat_map(|of| self.graph.sides(hole, *of).into_iter().map(|x| (*of, x))).collect();
            sides.extend(sides.clone().into_iter().filter(|x| x.0 == Two::Multiply).map(|(of, [a, b])| (of, [b, a])));
            (factor, found) = sides.into_iter().find_map(|(of, [a, b])| {
                let found = self.written(&a, slots);
                let by = self.constant(&b, more).filter(|_| !found.is_empty())?;
                Some((Some((of, by)), found))
            })?;
        }
        let all: Vec<Slot> = order.iter().flat_map(|x| &x.1).flat_map(|x| slots[&x.0].iter().copied()).collect();
        // A table that is there already costs no time and no memory.
        for (piece, at) in found.iter().filter(|_| factor.is_none()) {
            if let Some(table) = self.as_it_is(piece, at, &all, order, slots, more, known) {
                return Some(table);
            }
        }
        let (piece, at) = found.iter().min_by_key(|x| (x.0.scope.len(), x.0.step))?;
        // A value can stay the same along an index of the kernel. The program then says how far it goes only for a result.
        let mut limits: BTreeMap<Slot, Id> = BTreeMap::new();
        for (name, limit) in order.iter().flat_map(|x| &x.1) {
            for slot in &slots[name] {
                let index = at.iter().chain(&self.slots).find(|x| x.1 == slot);
                let mine = match (index, limit) {
                    (Some((name, _)), _) => self.limit(self.indices[name])?,
                    (None, Length::Of(size)) => *known.sizes.get(size)?,
                    (None, Length::Is(x)) => more.number(*x as f64),
                    (None, Length::Changes) => return None,
                };
                limits.insert(*slot, mine);
            }
        }
        let mine: BTreeMap<Slot, Id> = limits.iter().enumerate().map(|(k, (slot, limit))| (*slot, more.index(*limit, k))).collect();
        let names = at.iter().map(|(name, slot)| (*name, mine[slot])).collect();
        let mut value = more.copy(piece, &names)?;
        if let Some((of, by)) = factor {
            value = more.two(of, value, by);
        }
        for (length, indices) in order {
            let mut counts = vec![];
            for (name, limit) in indices {
                let mine: Vec<Id> = slots[name].iter().map(|x| limits[x]).collect();
                let count = more.product(&mine);
                known.is(*limit, count);
                counts.extend(mine);
            }
            let count = more.product(&counts);
            known.is(*length, count);
        }
        let indices: Vec<Id> = all.iter().map(|x| mine[x]).collect();
        Some(more.table(value, &indices))
    }

    /// The parts of the program with this value, each with the slot of every name that it depends on.
    fn written(&self, hole: &Use, slots: &BTreeMap<Name, Vec<Slot>>) -> Vec<(&Piece, BTreeMap<Name, Slot>)> {
        let there = |(piece, at): &'_ (Piece, Use)| {
            let to = self.graph.between(at, hole)?;
            let names = piece.shape.open_names();
            let at = names.into_iter().map(|name| {
                let slot = *to.get(self.slots.get(&name)?)?;
                slots.values().flatten().any(|x| *x == slot).then_some((name, slot))
            });
            Some(at.collect::<Option<BTreeMap<_, _>>>()?)
        };
        self.pieces.iter().filter_map(|x| Some((&x.0, there(x)?))).collect()
    }

    /// The table that this piece reads, when its numbers follow each other as the kernel wants.
    #[allow(clippy::too_many_arguments)]
    fn as_it_is(&self, piece: &Piece, at: &BTreeMap<Name, Slot>, all: &[Slot], order: &Order, slots: &BTreeMap<Name, Vec<Slot>>, more: &mut More, known: &mut Known) -> Option<Id> {
        let p = self.program;
        let Step::At { table, .. } = p.step(piece.step) else { return None };
        if !matches!(p.step(*table), Step::Given { .. } | Step::Constant { .. }) {
            return None;
        }
        let Shape::Node { op: Op::Table(_), args, .. } = &piece.shape else { return None };
        let slot = |x: &Inside| match x {
            Inside::Shape(Shape::Node { op: Op::Index, args, .. }) => match args[0] {
                Inside::Name(name) => at.get(&name).copied(),
                _ => None,
            },
            _ => None,
        };
        if args.iter().map(slot).collect::<Option<Vec<Slot>>>()? != all {
            return None;
        }
        let sizes = p.known(*table).sizes.iter().map(|x| if let Size::Of(x) = x { Some(*x) } else { None }).collect::<Option<Vec<Id>>>()?;
        let size = |slot: &Slot| all.iter().position(|x| x == slot).map(|k| sizes[k]);
        for (k, (length, indices)) in order.iter().enumerate() {
            let here: Vec<Slot> = indices.iter().flat_map(|x| slots[&x.0].iter().copied()).collect();
            for (name, limit) in indices {
                let limits = slots[name].iter().map(|x| {
                    let name = at.iter().find(|y| y.1 == x)?.0;
                    self.limit(self.indices[name])
                });
                match limits.collect::<Option<Vec<Id>>>() {
                    Some(limits) => {
                        let count = more.product(&limits);
                        known.is(*limit, count);
                        // The indices after the first one say how far the next number is, so they go along the whole table.
                        for (slot, limit) in slots[name].iter().zip(&limits).filter(|x| *x.0 != all[0]) {
                            known.equal(size(slot)?, *limit);
                        }
                    }
                    // How far it goes changes, and the kernel knows it from another table. It never leaves this one.
                    None => {
                        let count = more.product(&slots[name].iter().map(&size).collect::<Option<Vec<Id>>>()?);
                        known.is(*limit, count);
                    }
                }
            }
            let count = more.product(&here.iter().map(&size).collect::<Option<Vec<Id>>>()?);
            // A first direction that is longer than what the kernel reads changes nothing.
            if k > 0 || !known.has(*length) {
                known.is(*length, count);
            }
        }
        Some(*table)
    }

    /// The step of a number that no table and no index changes.
    fn constant(&self, x: &Use, more: &mut More) -> Option<Id> {
        if let Some(x) = self.graph.number(x) {
            return Some(more.number(x));
        }
        let there = self.pieces.iter().filter(|y| self.graph.between(&y.1, x).is_some() && y.0.scope.is_empty());
        there.map(|x| x.0.step).filter(|x| is_constant(self.program, *x)).min()
    }
}

fn is_constant(p: &Program, id: Id) -> bool {
    match p.step(id) {
        Step::Number(_) | Step::AtMost(_) => true,
        Step::One(..) | Step::Two(..) => p.step(id).uses().into_iter().all(|x| is_constant(p, x)),
        _ => false,
    }
}

/// What is known of the sizes of a kernel.
#[derive(Default)]
struct Known {
    sizes: BTreeMap<Id, Id>,
    same: Vec<(Id, Id)>,
    /// The steps that must have the only value with which the kernel is written.
    only: Vec<(u64, Id)>,
}
impl Known {
    fn has(&self, length: Length) -> bool {
        matches!(length, Length::Of(id) if self.sizes.contains_key(&id))
    }
    fn equal(&mut self, a: Id, b: Id) {
        if a != b {
            self.same.push((a.min(b), a.max(b)));
        }
    }
    fn is(&mut self, length: Length, value: Id) {
        match length {
            Length::Of(id) => {
                let there = *self.sizes.entry(id).or_insert(value);
                self.equal(there, value);
            }
            Length::Is(x) => self.only.push((x, value)),
            Length::Changes => {}
        }
    }
}

impl Shape {
    /// The names that nothing in the writing binds.
    fn open_names(&self) -> Vec<Name> {
        fn of(shape: &Shape, inside: &mut Vec<Name>, all: &mut Vec<Name>) {
            let Shape::Node { bound, args, .. } = shape else { return };
            let count = inside.len();
            inside.extend(bound);
            for x in args {
                match x {
                    Inside::Name(x) if !inside.contains(x) && !all.contains(x) => all.push(*x),
                    Inside::Name(_) => {}
                    Inside::Shape(x) => of(x, inside, all),
                }
            }
            inside.truncate(count);
        }
        let mut all = vec![];
        of(self, &mut vec![], &mut all);
        all
    }
    /// Whether each value before a step is inside of its recursion.
    fn is_closed(&self) -> bool {
        fn of(shape: &Shape, inside: &mut Vec<Name>) -> bool {
            let Shape::Node { op, bound, args } = shape else { return true };
            if let (Op::Before, Some(Inside::Name(x))) = (op, args.first())
                && !inside.contains(x)
            {
                return false;
            }
            let count = inside.len();
            inside.extend(bound);
            let is_closed = args.iter().all(|x| if let Inside::Shape(x) = x { of(x, inside) } else { true });
            inside.truncate(count);
            is_closed
        }
        of(self, &mut vec![])
    }
}

/// What stands for a step in a copy.
type Scope = BTreeMap<Id, Id>;

/// Steps that go after those of a program. What was already written is taken again.
pub struct More<'a> {
    program: &'a Program,
    pub writing: Writing,
    numbers: HashMap<u64, Id>,
    indices: HashMap<(Id, usize), Id>,
    twos: HashMap<(u8, Id, Id), Id>,
    tables: HashMap<(Id, Vec<Id>), Id>,
    copies: HashMap<(Id, Vec<(Id, Id)>), Id>,
}

impl<'a> More<'a> {
    pub fn new(program: &'a Program) -> More<'a> {
        let numbers = program.ids().filter_map(|id| if let Step::Number(x) = program.step(id) { Some((x.to_bits(), id)) } else { None });
        More { program, writing: Writing::after(program), numbers: numbers.collect(), indices: HashMap::new(), twos: HashMap::new(), tables: HashMap::new(), copies: HashMap::new() }
    }

    fn number(&mut self, x: f64) -> Id {
        *self.numbers.entry(x.to_bits()).or_insert_with(|| self.writing.number(x))
    }
    fn two(&mut self, what: Two, a: Id, b: Id) -> Id {
        *self.twos.entry((what as u8, a, b)).or_insert_with(|| self.writing.two(what, a, b))
    }
    fn index(&mut self, limit: Id, rank: usize) -> Id {
        *self.indices.entry((limit, rank)).or_insert_with(|| self.writing.within(limit))
    }
    fn table(&mut self, value: Id, indices: &[Id]) -> Id {
        *self.tables.entry((value, indices.to_vec())).or_insert_with(|| self.writing.for_all(value, indices))
    }
    fn product(&mut self, all: &[Id]) -> Id {
        match all {
            [] => self.number(1.0),
            [first, rest @ ..] => rest.iter().fold(*first, |all, x| self.two(Two::Multiply, all, *x)),
        }
    }

    /// The step of a piece, where each name is this index.
    fn copy(&mut self, piece: &Piece, names: &BTreeMap<Name, Id>) -> Option<Id> {
        let mut scope: Scope = self.program.known(piece.step).free.iter().filter_map(|id| Some((*id, *names.get(&id.0)?))).collect();
        for (id, shape) in &piece.scope {
            scope.insert(*id, self.shape(shape, names)?);
        }
        self.again(piece.step, &scope)
    }

    /// The step of a writing that the program has in place of an index.
    fn shape(&mut self, shape: &Shape, names: &BTreeMap<Name, Id>) -> Option<Id> {
        let Shape::Node { op, args, .. } = shape else { return None };
        if let (Op::Index, Inside::Name(name)) = (op, args.first().unwrap_or(&Inside::Name(0))) {
            return names.get(name).copied();
        }
        let all = args.iter().map(|x| if let Inside::Shape(x) = x { self.shape(x, names) } else { None }).collect::<Option<Vec<Id>>>()?;
        let one = |k: u8| [One::Exp, One::Log, One::Sin, One::Cos, One::Floor].into_iter().find(|x| *x as u8 == k);
        let two = |k: u8| [Two::Add, Two::Subtract, Two::Multiply, Two::Divide, Two::Less, Two::Equal].into_iter().find(|x| *x as u8 == k);
        Some(match (*op, &all[..]) {
            (Op::Number(bits), []) => self.number(f64::from_bits(bits)),
            (Op::Fixed(id), []) => Id(id),
            (Op::One(k), [a]) => self.writing.one(one(k)?, *a),
            (Op::Two(k), [a, b]) => self.two(two(k)?, *a, *b),
            (Op::If, [a, b, c]) => self.writing.choose(*a, *b, *c),
            (Op::Table(id), places) if self.program.known(Id(id)).sizes.len() == places.len() && !places.is_empty() => self.writing.read(Id(id), places),
            _ => return None,
        })
    }

    /// A copy of a step where other steps stand for some indices, or the step itself when none of them changes it.
    fn again(&mut self, id: Id, scope: &Scope) -> Option<Id> {
        let p = self.program;
        if let Some(x) = scope.get(&id) {
            return Some(*x);
        }
        let free = &p.known(id).free;
        // The value of a recursion before a step depends on this step.
        let matters = |x: &Id| match p.step(*x) {
            Step::Before { index, .. } => free.contains(index),
            _ => free.contains(x),
        };
        let mine: Scope = scope.iter().filter(|x| matters(x.0)).map(|x| (*x.0, *x.1)).collect();
        if mine.is_empty() {
            return Some(id);
        }
        let key = (id, mine.iter().map(|x| (*x.0, *x.1)).collect::<Vec<_>>());
        if let Some(x) = self.copies.get(&key) {
            return Some(*x);
        }
        let limit = |index: Id| match p.step(index) {
            Step::Index { limit } => *limit,
            _ => unreachable!("only an index has a limit"),
        };
        let new = match p.step(id) {
            Step::SizeOf { index } => self.again(limit(*index), &mine)?,
            Step::One(what, a) => {
                let a = self.again(*a, &mine)?;
                self.writing.one(*what, a)
            }
            Step::Two(what, a, b) => {
                let (a, b) = (self.again(*a, &mine)?, self.again(*b, &mine)?);
                self.two(*what, a, b)
            }
            Step::If { condition, yes, no } => {
                let (a, b, c) = (self.again(*condition, &mine)?, self.again(*yes, &mine)?, self.again(*no, &mine)?);
                self.writing.choose(a, b, c)
            }
            // The value before the step i is the one after i steps.
            Step::Before { index, .. } if !p.is_along_runs(id) => {
                let count = *mine.get(index)?;
                self.recursion(id, count, &mine)?
            }
            Step::Last { before } => {
                let count = self.again(limit(index_of(p, *before)), &mine)?;
                self.recursion(*before, count, &mine)?
            }
            Step::At { table, places } => {
                let places = places.iter().map(|x| self.again(*x, &mine)).collect::<Option<Vec<Id>>>()?;
                let table = self.again(*table, &mine)?;
                self.writing.read(table, &places)
            }
            Step::ForAll { value, indices } => {
                // The value of a recursion at every place of this table is not one value.
                if mine.keys().any(|x| matches!(p.step(*x), Step::Before { .. })) {
                    return None;
                }
                let inside: Scope = mine.iter().filter(|x| !indices.contains(x.0)).map(|x| (*x.0, *x.1)).collect();
                if indices.iter().any(|x| p.known(limit(*x)).free.iter().any(|x| inside.contains_key(x))) {
                    return None;
                }
                let value = self.again(*value, &inside)?;
                self.writing.for_all(value, indices)
            }
            _ => return None,
        };
        self.copies.insert(key, new);
        Some(new)
    }

    fn recursion(&mut self, before: Id, count: Id, scope: &Scope) -> Option<Id> {
        let Step::Before { index, start, next: Some(next) } = self.program.step(before) else { return None };
        let start = self.again(*start, scope)?;
        let along = self.writing.within(count);
        let new = self.writing.before(along, start);
        let mut inside = scope.clone();
        inside.insert(*index, along);
        inside.insert(before, new);
        let next = self.again(*next, &inside)?;
        self.writing.next(new, next);
        Some(self.writing.last(new))
    }
}

fn index_of(p: &Program, before: Id) -> Id {
    match p.step(before) {
        Step::Before { index, .. } => *index,
        _ => unreachable!("only a recursion has one"),
    }
}
