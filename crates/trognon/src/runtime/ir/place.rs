//! Puts a kernel in a program: which table each table of the kernel is, and how large each of its sizes is.
//!
//! A table that the program does not have yet is added to it. It is written only with what the person wrote, never with an
//! equal writing that the search found (ADR 0060). There is one exception: a constant that multiplies or divides a sum goes
//! inside it.

use crate::runtime::ir::{
    graph::{Arg, Class, Graph, Inside, Name, Op, Shape, Slot, Use},
    guide::{Fit, Guide, Kernel, Layout, Length, Order},
    maths::{Piece, Reach, maths_and_pieces},
    one_sum::{Done, Joined, one_sum},
};
use std::{
    collections::{BTreeMap, HashMap},
    sync::{Arc, OnceLock},
};
use trognon_program::{Id, One, Program, Size, Step, Two, Writing};

/// A kernel in a program.
#[derive(Debug, Clone, PartialEq)]
pub struct Placed {
    /// The step that says the value of each size of the kernel, by the number of the size there.
    pub sizes: BTreeMap<Id, Id>,
    /// The table of the program that the kernel reads for each of its tables.
    pub tables: BTreeMap<Id, Id>,
    /// The step of the program whose values are in this table, for each table of the kernel that is not one of the program.
    pub from: BTreeMap<Id, Id>,
    /// The kernel is right only when both steps of each pair have the same value.
    pub same: Vec<(Id, Id)>,
    /// The size of each pair has to be at least as large as every number of the table.
    pub at_least: Vec<(Id, Id)>,
    /// For each value, its indices in the order in which the kernel writes it. Empty when this is the order that was asked for.
    pub orders: Vec<Vec<Id>>,
}

/// A value that a kernel can give, with its indices in the order in which its table has them.
pub struct Wanted<'a> {
    pub value: Id,
    pub along: &'a [Id],
    /// Nobody needs this order, so a kernel can write its numbers in another one.
    pub has_any_order: bool,
}

/// The indices that must have a single place, then the order in which each value is written.
type Orders = (Vec<Id>, Vec<Vec<Id>>);

/// A part of the program, by its rank, with the names that nothing in it binds.
struct Sorted {
    rank: usize,
    names: OnceLock<Vec<Name>>,
}

/// The values of a program that a kernel can give together, ready to be compared with guides.
pub struct Search<'a> {
    program: &'a Program,
    wanted: Vec<Wanted<'a>>,
    /// It is the same for all the values that are written the same way.
    graph: Arc<Graph>,
    values: Vec<(Use, Vec<Slot>)>,
    /// Every part of these values, with what it is in the graph.
    pieces: Vec<(Piece, Use)>,
    /// The index of the program behind each name.
    indices: BTreeMap<Name, Id>,
    slots: BTreeMap<Name, Slot>,
    joined: Vec<Joined>,
    /// The rows of each table that is read at more places than a row and a column.
    rows: Vec<Row>,
    /// The table of the program behind each table of the graph, when the graph was made for another value.
    tables: HashMap<u32, u32>,
    /// The parts of the program with each value, once the graph is whole.
    by_class: OnceLock<HashMap<Class, Vec<Sorted>>>,
}

/// A read of a table at three places or more, seen as a read at a row and a column. The numbers of the table follow each other in
/// the same order.
struct Row {
    table: Id,
    /// The read, as the program writes it.
    read: Shape,
    /// The places that say which row it is, the one that moves the slowest first, and how far each one goes in the table after the
    /// first one.
    places: Vec<Shape>,
    each: Vec<Id>,
    /// The number of the row.
    at: Use,
}
/// A read at three places or more: the table, the read, the places that say the row with how far each one goes after the first
/// one, then the number of the row and the same read at this row.
struct ByRow {
    table: Id,
    read: Shape,
    places: Vec<Shape>,
    each: Vec<Id>,
    row: Shape,
    same: Shape,
}
fn by_rows(p: &Program, shape: &Shape, all: &mut Vec<ByRow>) {
    let Shape::Node { op, args, .. } = shape else { return };
    let inside = || args.iter().filter_map(|x| if let Inside::Shape(x) = x { Some(x) } else { None });
    inside().for_each(|x| by_rows(p, x, all));
    let Op::Table(id) = *op else { return };
    let places: Vec<Shape> = inside().cloned().collect();
    // What the search does not follow is also written as a table, and has no sizes.
    if places.len() < 3 || p.known(Id(id)).sizes.len() != places.len() || all.iter().any(|x| x.read == *shape) {
        return;
    }
    let node = |op: Op, args: Vec<Shape>| Shape::Node { op, bound: vec![], args: args.into_iter().map(Inside::Shape).collect() };
    let size = |x: &Size| {
        let Size::Of(id) = x else { return None };
        match p.step(*id) {
            Step::Number(x) => Some((*id, node((*x).into(), vec![]))),
            Step::AtMost(_) => Some((*id, node(Op::Fixed(id.0), vec![]))),
            _ => None,
        }
    };
    let (column, rows) = places.split_last().expect("there are three");
    let Some(sizes) = p.known(Id(id)).sizes[1..rows.len()].iter().map(size).collect::<Option<Vec<_>>>() else { return };
    let (each, sizes): (Vec<Id>, Vec<Shape>) = sizes.into_iter().unzip();
    let next = |row, (x, size): (&Shape, Shape)| node(Two::Add.into(), vec![node(Two::Multiply.into(), vec![row, size]), x.clone()]);
    let row = rows[1..].iter().zip(sizes).fold(rows[0].clone(), next);
    let same = node(*op, vec![row.clone(), column.clone()]);
    all.push(ByRow { table: Id(id), read: shape.clone(), places: rows.to_vec(), each, row, same });
}

/// What a value reads, in the order in which it is met: what each one is, and its number.
type Met = Vec<(u8, u32)>;
const TABLE: u8 = 4;
const FIXED: u8 = 6;
const NAME: u8 = 17;

/// How a value is written. Two values with the same `said` are written the same way, and what one reads takes the place of
/// what the other one reads.
#[derive(PartialEq)]
pub struct Key {
    pub said: Vec<u64>,
    met: Met,
}

/// The maths of values that a kernel can give together.
pub struct Asked {
    all: Vec<(Shape, Vec<Piece>, BTreeMap<Name, Id>)>,
    /// A name that nothing has yet.
    next: Name,
}

impl Asked {
    /// `reach` is that of the guides.
    pub fn new(program: &Program, wanted: &[Wanted], reach: Reach) -> Asked {
        let (mut all, mut next) = (vec![], program.steps().len() as Name);
        for x in wanted {
            let (shape, pieces, bound) = maths_and_pieces(program, x.value, reach, next);
            next = bound.keys().fold(next, |all, name| all.max(name + 2));
            all.push((shape, pieces, bound));
        }
        Asked { all, next }
    }

    /// What says whether a kernel fits: two values with the same key are written the same way, but for which tables and which
    /// indices they read.
    pub fn key(&self, program: &Program, wanted: &[Wanted]) -> Key {
        struct Reader<'a> {
            program: &'a Program,
            said: Vec<u64>,
            /// Each table, number of a run and name has the rank at which it is met.
            met: HashMap<(u8, u32), u64>,
            order: Met,
        }
        impl Reader<'_> {
            fn meet(&mut self, kind: u8, x: u32) -> bool {
                let rank = self.met.len() as u64;
                let there = *self.met.entry((kind, x)).or_insert(rank);
                if there == rank {
                    self.order.push((kind, x));
                }
                self.said.extend([kind as u64, there]);
                there == rank
            }
            fn size(&mut self, id: Id) {
                match self.program.step(id) {
                    Step::Number(x) => self.said.extend([0, x.to_bits()]),
                    Step::Two(what, a, b) => {
                        self.said.extend([1, *what as u64]);
                        [a, b].into_iter().for_each(|x| self.size(*x));
                    }
                    Step::One(what, a) => {
                        self.said.extend([2, *what as u64]);
                        self.size(*a);
                    }
                    _ => {
                        self.meet(3, id.0);
                    }
                }
            }
            fn limit(&mut self, index: u32) {
                if let Some(Step::Index { limit }) = self.program.steps().get(index as usize) {
                    self.size(*limit);
                }
            }
            fn of(&mut self, shape: &Shape) {
                let Shape::Node { op, bound, args } = shape else { return };
                match op {
                    Op::Table(x) => {
                        let known = self.program.known(Id(*x));
                        if self.meet(TABLE, *x) {
                            // A kernel reads only what is written in its format, and only a table that is there as it is.
                            let kind = match known.kind {
                                trognon_program::Kind::Whole => 0,
                                trognon_program::Kind::Written => 1,
                                trognon_program::Kind::Real(of) => 2 + of as u64,
                            };
                            let is_there = matches!(self.program.step(Id(*x)), Step::Given { .. } | Step::Constant { .. });
                            self.said.extend([kind, is_there as u64, known.sizes.len() as u64]);
                            for size in &known.sizes {
                                match size {
                                    Size::Of(x) => self.size(*x),
                                    Size::Endless => self.said.push(5),
                                }
                            }
                        }
                    }
                    Op::Fixed(x) => drop(self.meet(FIXED, *x)),
                    Op::Number(x) => self.said.extend([7, *x]),
                    Op::One(x) => self.said.extend([8, *x as u64]),
                    Op::Two(x) => self.said.extend([9, *x as u64]),
                    Op::Unknown(x) => self.said.extend([10, *x as u64]),
                    Op::Index => self.said.push(11),
                    Op::Before => self.said.push(12),
                    Op::Inverse => self.said.push(13),
                    Op::Opposite => self.said.push(14),
                    Op::If => self.said.push(15),
                    Op::Recursion => self.said.push(16),
                }
                self.said.extend([bound.len() as u64, args.len() as u64]);
                for x in bound {
                    self.meet(NAME, *x);
                }
                for x in args.iter() {
                    match x {
                        Inside::Name(x) => {
                            if self.meet(NAME, *x) {
                                self.limit(*x);
                            }
                        }
                        Inside::Shape(x) => self.of(x),
                    }
                }
            }
        }
        let mut key = Reader { program, said: vec![], met: HashMap::new(), order: vec![] };
        for (x, (shape, ..)) in wanted.iter().zip(&self.all) {
            key.said.push(x.along.len() as u64);
            for index in x.along {
                key.meet(NAME, index.0);
                key.limit(index.0);
            }
            key.of(shape);
        }
        Key { said: key.said, met: key.order }
    }
}

/// Where a value is put: in a graph that it makes larger, or in one that already has a value written the same way.
enum At<'g> {
    New(&'g mut Graph),
    There { graph: &'g Graph, last: Slot, back: HashMap<(u8, u32), u32> },
}
/// Puts writings there. Each part that several of them share is put once.
struct Putting<'g> {
    at: At<'g>,
    /// What each part became, by the address of what it is made of. The part is kept, so that nothing else gets this address.
    done: HashMap<(*const Inside, Op), (Shape, Option<Use>)>,
}
impl Putting<'_> {
    fn slot(&mut self) -> Slot {
        match &mut self.at {
            At::New(graph) => graph.slot(),
            At::There { last, .. } => {
                *last += 1;
                *last
            }
        }
    }
    /// None when the graph does not have it. Every name of a program is another one, so it keeps the same slot everywhere.
    fn put(&mut self, shape: &Shape, names: &mut BTreeMap<Name, Slot>) -> Option<Use> {
        let Shape::Node { op, bound, args } = shape else { return None };
        let key = (args.as_ptr(), *op);
        if !args.is_empty()
            && let Some((same, there)) = self.done.get(&key)
            && matches!(same, Shape::Node { bound: x, args: y, .. } if x == bound && y.len() == args.len())
        {
            return there.clone();
        }
        for b in bound {
            if !names.contains_key(b) {
                let slot = self.slot();
                names.insert(*b, slot);
            }
        }
        let mut mine = Vec::with_capacity(args.len());
        for x in args.iter() {
            mine.push(match x {
                Inside::Name(x) => names.get(x).map(|x| Arg::Slot(*x)),
                Inside::Shape(x) => self.put(x, names).map(Arg::Use),
            });
        }
        let there = mine.into_iter().collect::<Option<Vec<Arg>>>().and_then(|args| {
            let bound = bound.iter().map(|b| names[b]).collect();
            match &mut self.at {
                At::New(graph) => Some(graph.put(*op, bound, args)),
                At::There { graph, back, .. } => {
                    // What the graph does not have gets a number that no step has, so that it is not taken for another one.
                    let there = |kind: u8, x: u32| back.get(&(kind, x)).copied().unwrap_or(u32::MAX);
                    let op = match *op {
                        Op::Table(x) => Op::Table(there(TABLE, x)),
                        Op::Fixed(x) => Op::Fixed(there(FIXED, x)),
                        op => op,
                    };
                    graph.there(op, bound, args)
                }
            }
        });
        if !args.is_empty() {
            self.done.insert(key, (shape.clone(), there.clone()));
        }
        there
    }
}

impl<'a> Search<'a> {
    /// `reach` is that of the guides.
    pub fn new(program: &'a Program, wanted: Vec<Wanted<'a>>, rules: &[crate::runtime::ir::graph::Rule], reach: Reach) -> Search<'a> {
        let asked = Asked::new(program, &wanted, reach);
        Search::of(program, wanted, asked, rules)
    }
    pub fn of(program: &'a Program, wanted: Vec<Wanted<'a>>, asked: Asked, rules: &[crate::runtime::ir::graph::Rule]) -> Search<'a> {
        let mut graph = Graph::new();
        let mut search = Search::put(program, wanted, asked, At::New(&mut graph), BTreeMap::new(), &[]).expect("a new value is always put");
        graph.settle();
        graph.grow_enough(rules);
        search.graph = Arc::new(graph);
        search
    }

    /// The same search for another value that is written the same way: `mine` and `theirs` say the same. Nothing is searched
    /// again.
    pub fn alike(&self, wanted: Vec<Wanted<'a>>, asked: Asked, mine: &Key, theirs: &Key) -> Option<Search<'a>> {
        debug_assert!(mine.said == theirs.said, "both values are written the same way");
        let pairs = || mine.met.iter().zip(&theirs.met);
        let slots = pairs().filter(|x| x.0.0 == NAME).filter_map(|(a, b)| Some((b.1, *self.slots.get(&a.1)?))).collect();
        let ready: Vec<Slot> = self.joined.iter().map(|x| self.slots[&x.name]).collect();
        let at = At::There { graph: &self.graph, last: self.graph.last_slot(), back: pairs().map(|(a, b)| (*b, a.1)).collect() };
        let mut search = Search::put(self.program, wanted, asked, at, slots, &ready)?;
        search.graph = self.graph.clone();
        search.tables = pairs().filter(|x| x.0.0 == TABLE).map(|(a, b)| (a.1, b.1)).collect();
        Some(search)
    }

    /// Puts these values there. `names` are the slots of those that are known, and `ready` those of the joined indices.
    fn put(program: &'a Program, wanted: Vec<Wanted<'a>>, asked: Asked, at: At, mut names: BTreeMap<Name, Slot>, ready: &[Slot]) -> Option<Search<'a>> {
        let mut to = Putting { at, done: HashMap::new() };
        let mut indices = BTreeMap::new();
        for x in wanted.iter().flat_map(|x| x.along) {
            names.entry(x.0).or_insert_with(|| to.slot());
            indices.insert(x.0, *x);
        }
        let (mut values, mut pieces, mut joined, mut rows) = (vec![], vec![], vec![], vec![]);
        let mut next = asked.next;
        for (x, (shape, mine, bound)) in wanted.iter().zip(asked.all) {
            for (name, id) in bound {
                names.entry(name).or_insert_with(|| to.slot());
                indices.insert(name, id);
            }
            let value = to.put(&shape, &mut names)?;
            let mut more = vec![];
            if let Some((shape, new)) = one_sum(&shape, &mut next) {
                for x in new {
                    let mut done = Done::default();
                    names.insert(x.name, ready.get(joined.len()).copied().unwrap_or_else(|| to.slot()));
                    // A part that holds the whole sum has the same value with either index, so it is not written again.
                    for piece in mine.iter().chain(&more).filter(|y| [x.outer, x.inner].iter().any(|name| y.shape.depends_on(*name))).cloned().collect::<Vec<_>>() {
                        let mut scope: BTreeMap<Id, Shape> = piece.scope.iter().map(|(id, y)| (*id, x.put_in(y, &mut done))).collect();
                        for name in [x.outer, x.inner] {
                            if let Some(id) = indices.get(&name) {
                                scope.entry(*id).or_insert_with(|| x.put_in(&Shape::Node { op: Op::Index, bound: vec![], args: [Inside::Name(name)].into() }, &mut done));
                            }
                        }
                        more.push(Piece { shape: x.put_in(&piece.shape, &mut done), step: piece.step, scope: scope.into_iter().collect() });
                    }
                    joined.push(x);
                }
                let same = to.put(&shape, &mut names);
                if let (At::New(graph), Some(same)) = (&mut to.at, same) {
                    graph.join(&value, &same);
                }
            }
            let mut reads = vec![];
            by_rows(program, &shape, &mut reads);
            for ByRow { table, read, places, each, row, same } in reads {
                let both = (to.put(&read, &mut names), to.put(&same, &mut names));
                if let (At::New(graph), (Some(a), Some(b))) = (&mut to.at, both) {
                    graph.join(&a, &b);
                }
                if let Some(at) = to.put(&row, &mut names) {
                    rows.push(Row { table, read, places, each, at });
                }
            }
            values.push((value, x.along.iter().map(|x| names[&x.0]).collect()));
            for piece in mine.into_iter().chain(more) {
                // A piece that is written in another way in the graph can only hide a place.
                if piece.shape.is_closed()
                    && let Some(at) = to.put(&piece.shape, &mut names)
                {
                    pieces.push((piece, at));
                }
            }
        }
        Some(Search { program, wanted, graph: Arc::default(), values, pieces, indices, slots: names, joined, tables: HashMap::new(), rows, by_class: OnceLock::new() })
    }

    /// How many parts of the values the search looks at.
    pub fn parts(&self) -> usize {
        self.pieces.len()
    }

    pub fn fits(&mut self, guide: &Guide) -> Vec<Fit> {
        self.by_class = OnceLock::new();
        guide.fits(Arc::make_mut(&mut self.graph), &self.values)
    }

    /// The parts of the program with this value. They are sorted once, because each table of each place asks for some.
    fn pieces_of(&self, x: &Use) -> impl Iterator<Item = &Sorted> {
        let all = self.by_class.get_or_init(|| {
            let mut all: HashMap<Class, Vec<Sorted>> = HashMap::new();
            for (rank, (_, at)) in self.pieces.iter().enumerate() {
                all.entry(self.graph.class(at)).or_default().push(Sorted { rank, names: OnceLock::new() });
            }
            all
        });
        all.get(&self.graph.class(x)).into_iter().flatten()
    }

    /// Every way to put a kernel there. The tables that it needs are added to `more`, which goes on with the program.
    pub fn places(&mut self, of: &Kernel, guide: &Guide, more: &mut More) -> Vec<Placed> {
        let fits = self.fits(guide);
        self.places_of(fits, of, guide, more)
    }
    /// The same, when the fits are known.
    pub fn places_of(&self, fits: Vec<Fit>, of: &Kernel, guide: &Guide, more: &mut More) -> Vec<Placed> {
        let mut all: Vec<Placed> = vec![];
        for fit in fits {
            for (single, orders) in self.single(guide, &fit) {
                if let Some(found) = self.place(of, guide, &fit, &single, orders, more)
                    && !all.contains(&found)
                {
                    all.push(found);
                }
            }
        }
        all
    }

    /// The indices of the program that must have a single place, so that the kernel writes its numbers in the order of the
    /// program. An index with a single place moves nothing, so it can stand anywhere. Each answer needs all of its indices, and
    /// there is none when the orders stay different. A value that can have any order takes the one of the kernel.
    fn single(&self, guide: &Guide, fit: &Fit) -> Vec<Orders> {
        let (mut orders, mut new) = (vec![], vec![]);
        for ((goes, along), wanted) in guide.goes.iter().zip(&fit.along).zip(&self.wanted) {
            let Some(goes) = goes else { return vec![] };
            let there = |x: Name| wanted.along.iter().zip(along).filter(move |y| *y.1 == x).map(|y| *y.0);
            let mine: Vec<Id> = goes.iter().flat_map(|x| &x.1).flat_map(|x| there(x.0)).collect();
            let has_all = mine.len() == wanted.along.len() && wanted.along.iter().all(|x| mine.contains(x));
            if wanted.has_any_order && has_all && mine != wanted.along {
                new.push(mine);
            } else {
                new.push(vec![]);
                orders.push((mine, wanted.along));
            }
        }
        let is_enough = |single: &[Id]| orders.iter().all(|(a, b)| a.iter().filter(|x| !single.contains(x)).eq(b.iter().filter(|x| !single.contains(x))));
        if is_enough(&[]) {
            return vec![(vec![], new)];
        }
        let can_be = |x: &Id| self.limit(*x).is_some_and(|x| !matches!(self.program.step(x), Step::Number(y) if *y != 1.0));
        let all: Vec<Id> = orders.iter().flat_map(|x| x.1).copied().filter(can_be).collect();
        if !is_enough(&all) {
            return vec![];
        }
        let mut found = vec![];
        for first in 0..all.len() {
            let mut left = all.clone();
            for x in all.iter().cycle().skip(first).take(all.len()) {
                let without: Vec<Id> = left.iter().copied().filter(|y| y != x).collect();
                if is_enough(&without) {
                    left = without;
                }
            }
            if !found.contains(&left) {
                found.push(left);
            }
        }
        found.into_iter().map(|x| (x, new.clone())).collect()
    }

    /// `single` are the indices of the program that have a single place there.
    fn place(&self, of: &Kernel, guide: &Guide, fit: &Fit, single: &[Id], orders: Vec<Vec<Id>>, more: &mut More) -> Option<Placed> {
        let p = self.program;
        let mut known = Known::default();
        for x in single {
            known.is(Length::Is(1), self.limit(*x)?);
        }
        match guide.layout {
            Layout::Free => {}
            Layout::One(x) => {
                let one = more.number(1.0);
                known.is(Length::Of(x), one);
            }
            Layout::Same(..) => {}
        }
        for (((goes, along), wanted), result) in guide.goes.iter().zip(&fit.along).zip(&self.wanted).zip(&of.results) {
            let there = |x: &Name| wanted.along.iter().zip(along).filter(|y| y.1 == x).map(|y| *y.0).collect::<Vec<Id>>();
            let goes = goes.as_ref()?;
            for x in result.along.iter().filter(|x| goes.iter().flat_map(|y| &y.1).all(|y| y.0 != x.0)) {
                if let Step::Index { limit } = of.program.step(*x) {
                    let limits = there(&x.0).iter().map(|x| self.limit(*x)).collect::<Option<Vec<Id>>>()?;
                    let count = more.product(&limits);
                    known.is(of.length(*limit), count);
                }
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
        let (mut tables, mut from) = (BTreeMap::new(), BTreeMap::new());
        for (&table, &there) in &fit.tables {
            let there = Id(self.tables.get(&there).copied().unwrap_or(there));
            let Step::Given { sizes, .. } = of.program.step(Id(table)) else { return None };
            if sizes.len() == 2 && p.known(there).sizes.len() > 2 {
                // It is read by rows. The plan refuses the kernel when the table has fewer rows than this.
                let row = self.rows.iter().find(|x| x.table == there)?;
                let count = self.first_size(row, more)?;
                let count = row.each.iter().fold(count, |all, x| more.two(Two::Multiply, all, *x));
                known.is(of.length(sizes[0]), count);
                let Some(Size::Of(size)) = p.known(there).sizes.last() else { return None };
                known.is(of.length(sizes[1]), *size);
                tables.insert(Id(table), there);
                continue;
            }
            // A table that the program makes for each value of an index around it is never there as a whole.
            if !p.known(there).free.is_empty() {
                return None;
            }
            for (k, (mine, size)) in sizes.iter().zip(&p.known(there).sizes).enumerate() {
                match size {
                    Size::Of(size) => known.is(of.length(*mine), *size),
                    // What the kernel calculates says how many rows it reads. The plan refuses it when the table has fewer.
                    Size::Endless if k == 0 => {}
                    Size::Endless => return None,
                }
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
            let (table, step) = self.table(hole, order, &slots, more, &mut known)?;
            tables.insert(Id(*name), table);
            from.extend(step.map(|x| (Id(*name), x)));
        }
        if let Layout::Same(a, b) = guide.layout {
            for (a, b) in [(a, b), (b, a)] {
                if let Some(x) = known.sizes.get(&a).copied() {
                    known.is(Length::Of(b), x);
                }
            }
        }
        // The count is compared with the one of the program before each run, so a quotient that is not whole is refused there.
        for (size, count, by) in &of.times {
            if let (false, Some(count)) = (known.sizes.contains_key(size), known.sizes.get(count).copied()) {
                let by = more.number(*by as f64);
                let whole = more.two(Two::Divide, count, by);
                known.sizes.insert(*size, more.floor(whole));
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
        Some(Placed { sizes, tables, from, same, at_least, orders })
    }

    /// How far the index behind this name goes, when it is the same everywhere.
    fn far(&self, name: Name, more: &mut More) -> Option<Id> {
        match self.joined.iter().find(|x| x.name == name) {
            Some(x) => {
                let both = [self.far(x.outer, more)?, self.far(x.inner, more)?];
                Some(more.product(&both))
            }
            None => self.limit(*self.indices.get(&name)?),
        }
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
        let there = self.pieces_of(hole).map(|x| &self.pieces[x.rank]).filter(|x| x.0.scope.is_empty() && self.program.known(x.0.step).free.is_empty());
        match there.map(|x| x.0.step).min() {
            Some(step) => Some(step),
            None => self.graph.number(hole).map(|x| more.number(x)),
        }
    }

    /// The table of the program that holds this value in this order. When it is a new one, also the step that it is made of.
    fn table(&self, hole: &Use, order: &Order, slots: &BTreeMap<Name, Vec<Slot>>, more: &mut More, known: &mut Known) -> Option<(Id, Option<Id>)> {
        let mut found = self.written(hole, slots);
        if found.is_empty()
            && let Some(rows) = self.table_of_rows(hole, order, slots, more, known)
        {
            return Some(rows);
        }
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
            if let Some(found) = self.as_it_is(piece, at, &all, order, slots, more, known) {
                return Some(found);
            }
            if let Some(table) = self.already_made(piece, at, &all, order, slots, more, known) {
                return Some((table, Some(piece.step)));
            }
        }
        let (piece, at) = found.first()?;
        // A value can stay the same along an index of the kernel. The program then says how far it goes only for a result.
        let mut limits: BTreeMap<Slot, Id> = BTreeMap::new();
        for (name, limit) in order.iter().flat_map(|x| &x.1) {
            for slot in &slots[name] {
                let index = at.iter().chain(&self.slots).find(|x| x.1 == slot);
                let mine = match (index, limit) {
                    (Some((name, _)), _) => self.far(*name, more)?,
                    (None, Length::Of(size)) => *known.sizes.get(size)?,
                    (None, Length::Is(x)) => more.number(*x as f64),
                    (None, Length::Changes) => return None,
                };
                limits.insert(*slot, mine);
            }
        }
        let own = self.own_indices(piece, at, &limits);
        let index = |(k, (slot, limit)): (usize, (&Slot, &Id))| (*slot, own.as_ref().and_then(|x| x.get(slot).copied()).unwrap_or_else(|| more.index(*limit, k)));
        let mine: BTreeMap<Slot, Id> = limits.iter().enumerate().map(index).collect();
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
        Some((more.table(value, &indices), Some(piece.step)))
    }

    /// How far the first place of a table goes, as a kernel that reads it by rows is told. When nothing limits the table, it is how
    /// far the program reads, and the plan refuses the kernel when the table has fewer.
    fn first_size(&self, row: &Row, more: &mut More) -> Option<Id> {
        match (self.program.known(row.table).sizes[0], &row.places[0]) {
            (Size::Of(size), _) => Some(size),
            (Size::Endless, Shape::Node { op: Op::Index, args, .. }) if let Inside::Name(name) = args[0] => self.far(name, more),
            _ => None,
        }
    }

    /// A table with the number of each row that the program reads. The base looks at each place that says the row, because a
    /// kernel does not (ADR 0053).
    fn table_of_rows(&self, hole: &Use, order: &Order, slots: &BTreeMap<Name, Vec<Slot>>, more: &mut More, known: &mut Known) -> Option<(Id, Option<Id>)> {
        let (row, to) = self.rows.iter().find_map(|x| Some((x, self.graph.between(&x.at, hole)?)))?;
        let read = self.pieces.iter().find(|x| x.0.shape == row.read && matches!(self.program.step(x.0.step), Step::At { table, .. } if *table == row.table))?.0.step;
        let names: std::collections::BTreeSet<Name> = row.places.iter().flat_map(Shape::open_names).collect();
        let at: BTreeMap<Name, Slot> = names.into_iter().map(|name| Some((name, *to.get(self.slots.get(&name)?)?))).collect::<Option<_>>()?;
        let all: Vec<Slot> = order.iter().flat_map(|x| &x.1).flat_map(|x| slots[&x.0].iter().copied()).collect();
        // Each direction of this table is an index of the program.
        if at.values().any(|x| !all.contains(x)) {
            return None;
        }
        // The row can stay the same along some of them.
        let limits: BTreeMap<Slot, Id> = all.iter().map(|slot| Some((*slot, self.far(*at.iter().chain(&self.slots).find(|x| x.1 == slot)?.0, more)?))).collect::<Option<_>>()?;
        let mine: BTreeMap<Slot, Id> = limits.iter().enumerate().map(|(k, (slot, limit))| (*slot, more.index(*limit, k))).collect();
        let names: BTreeMap<Name, Id> = at.iter().map(|(name, slot)| (*name, mine[slot])).collect();
        // The kernel knows one size for this table, so every read of it is looked at with this one.
        let told = self.rows.iter().find(|x| x.table == row.table)?;
        let sizes: Vec<Id> = [self.first_size(told, more)?].into_iter().chain(row.each.iter().copied()).collect();
        let mut places = vec![];
        for (x, size) in row.places.iter().zip(sizes) {
            let piece = &self.pieces.iter().find(|y| y.0.shape == *x)?.0;
            let place = more.copy(piece, &names)?;
            places.push(more.under(place, size));
        }
        let value = row.each.iter().zip(&places[1..]).fold(places[0], |all, (each, x)| {
            let before = more.two(Two::Multiply, all, *each);
            more.two(Two::Add, before, *x)
        });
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
        let mut table = more.table(value, &indices);
        if self.program.known(row.table).sizes[0] == Size::Endless {
            // Nothing says how many rows there can be, and a kernel reads their numbers in 32 bits. How many numbers are right
            // has to fit in 32 bits too.
            let sizes: Vec<Id> = all.iter().map(|x| limits[x]).collect();
            table = more.at_most(table, &sizes, u32::MAX as u64 - 1);
        }
        Some((table, Some(read)))
    }

    /// The index of the program that goes along each slot, when a table of this piece can be written with them. What is inside is
    /// then what the person wrote, so it can use the tables and the kernels that the rest of the program has. None when another
    /// step has to stand for one of its indices, or when one of them goes less far or farther than the table.
    fn own_indices(&self, piece: &Piece, at: &BTreeMap<Name, Slot>, limits: &BTreeMap<Slot, Id>) -> Option<BTreeMap<Slot, Id>> {
        let p = self.program;
        let same = |a: Id, b: Id| a == b || matches!((p.step(a), p.step(b)), (Step::Number(x), Step::Number(y)) if x == y);
        let mut own = BTreeMap::new();
        for &id in &p.known(piece.step).free {
            let Step::Index { limit } = p.step(id) else { return None };
            let name = match piece.scope.iter().find(|x| x.0 == id).map(|x| &x.1) {
                None => id.0,
                Some(Shape::Node { op: Op::Index, args, .. }) => if let Some(Inside::Name(name)) = args.first() { *name } else { return None },
                Some(_) => return None,
            };
            let Some(slot) = at.get(&name) else {
                // The same number of the run for the whole table.
                if matches!(p.step(*limit), Step::Runs) { continue } else { return None }
            };
            // `limits` can name a step that was added, which the program does not have.
            if limits.get(slot).is_none_or(|x| x.0 as usize >= p.ids().count() || !same(*x, *limit)) || own.insert(*slot, id).is_some() {
                return None;
            }
        }
        Some(own)
    }

    /// The parts of the program with this value, each with the slot of every name that it depends on. The best one is first.
    fn written(&self, hole: &Use, slots: &BTreeMap<Name, Vec<Slot>>) -> Vec<(&Piece, BTreeMap<Name, Slot>)> {
        let there = |x: &'_ Sorted| {
            let to = self.graph.between(&self.pieces[x.rank].1, hole)?;
            let at = x.names.get_or_init(|| self.pieces[x.rank].0.shape.open_names()).iter().map(|&name| {
                let slot = *to.get(self.slots.get(&name)?)?;
                slots.values().flatten().any(|x| *x == slot).then_some((name, slot))
            });
            Some(at.collect::<Option<BTreeMap<_, _>>>()?)
        };
        let mut found: Vec<(&Piece, BTreeMap<Name, Slot>)> = self.pieces_of(hole).filter_map(|x| Some((&self.pieces[x.rank].0, there(x)?))).collect();
        // The same maths with other indices has the same value, but these indices can go less far or farther.
        found.sort_by_key(|(piece, at)| (at.iter().filter(|x| self.slots.get(x.0) != Some(x.1)).count(), piece.scope.len(), piece.step));
        found
    }

    /// The table of the program that this piece reads, when its numbers follow each other as the kernel wants. Of a table that
    /// the program makes, also the step of the piece.
    #[allow(clippy::too_many_arguments)]
    fn as_it_is(&self, piece: &Piece, at: &BTreeMap<Name, Slot>, all: &[Slot], order: &Order, slots: &BTreeMap<Name, Vec<Slot>>, more: &mut More, known: &mut Known) -> Option<(Id, Option<Id>)> {
        let p = self.program;
        let Step::At { table, places } = p.step(piece.step) else { return None };
        let (directions, step) = match (p.step(*table), &piece.shape) {
            (Step::Given { .. } | Step::Constant { .. }, Shape::Node { op: Op::Table(_), args, .. }) => {
                (args.iter().map(|x| if let Inside::Shape(x) = x { Some(x.clone()) } else { None }).collect::<Option<Vec<Shape>>>()?, None)
            }
            // The piece has the maths of the table in it.
            (Step::ForAll { .. }, _) if p.known(*table).free.is_empty() => (self.directions(piece, places)?, Some(piece.step)),
            _ => return None,
        };
        Some((self.in_order(*table, &directions, at, all, order, slots, more, known)?, step))
    }

    /// The table that the program already makes of this piece, when its numbers follow each other as the kernel wants. A copy
    /// would be calculated again, and no kernel is looked for in it.
    #[allow(clippy::too_many_arguments)]
    fn already_made(&self, piece: &Piece, at: &BTreeMap<Name, Slot>, all: &[Slot], order: &Order, slots: &BTreeMap<Name, Vec<Slot>>, more: &mut More, known: &mut Known) -> Option<Id> {
        // The kernel would wait for what it makes.
        if self.wanted.iter().any(|x| x.value == piece.step) {
            return None;
        }
        let there: Vec<Id> = more.made_of.get(&piece.step)?.clone();
        there.into_iter().find_map(|x| {
            let Step::ForAll { indices, .. } = self.program.step(x) else { return None };
            self.in_order(x, &self.directions(piece, indices)?, at, all, order, slots, more, known)
        })
    }

    /// What stands for each of these indices of the program in this piece.
    fn directions(&self, piece: &Piece, indices: &[Id]) -> Option<Vec<Shape>> {
        let one = |index: &Id| match self.program.step(*index) {
            Step::Index { .. } => Some(piece.scope.iter().find(|x| x.0 == *index).map_or_else(|| Shape::Node { op: Op::Index, bound: vec![], args: [Inside::Name(index.0)].into() }, |x| x.1.clone())),
            _ => None,
        };
        indices.iter().map(one).collect()
    }

    /// This table, read at these places, when they are the slots that the kernel wants and its sizes can be those of the kernel.
    #[allow(clippy::too_many_arguments)]
    fn in_order(&self, table: Id, places: &[Shape], at: &BTreeMap<Name, Slot>, all: &[Slot], order: &Order, slots: &BTreeMap<Name, Vec<Slot>>, more: &mut More, known: &mut Known) -> Option<Id> {
        let p = self.program;
        let all_sizes = p.known(table).sizes.iter().map(|x| if let Size::Of(x) = x { Some(*x) } else { None }).collect::<Option<Vec<Id>>>()?;
        let (mut here, mut sizes, mut left) = (vec![], vec![], places.iter().zip(&all_sizes));
        let mut whole = vec![];
        while let Some((place, size)) = left.next() {
            if let Shape::Node { op: Op::Index, args, .. } = place
                && let Inside::Name(name) = args[0]
            {
                here.push(*at.get(&name)?);
                sizes.push(*size);
                continue;
            }
            // Two directions that follow each other are one long direction, when the second one is read as far as it goes.
            let (next, inner) = left.next()?;
            let joined = self.joined.iter().find(|x| x.both() == [place.clone(), next.clone()])?;
            here.push(*at.get(&joined.name)?);
            whole.push((*inner, self.far(joined.inner, more)?));
            sizes.push(more.product(&[*size, *inner]));
        }
        if here != all {
            return None;
        }
        whole.into_iter().for_each(|(a, b)| known.equal(a, b));
        let size = |slot: &Slot| all.iter().position(|x| x == slot).map(|k| sizes[k]);
        for (k, (length, indices)) in order.iter().enumerate() {
            let here: Vec<Slot> = indices.iter().flat_map(|x| slots[&x.0].iter().copied()).collect();
            for (name, limit) in indices {
                let limits = slots[name].iter().map(|x| {
                    let name = at.iter().find(|y| y.1 == x)?.0;
                    self.far(*name, more)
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
        Some(table)
    }

    /// The step of a number that no table and no index changes.
    fn constant(&self, x: &Use, more: &mut More) -> Option<Id> {
        if let Some(x) = self.graph.number(x) {
            return Some(more.number(x));
        }
        let there = self.pieces_of(x).map(|y| &self.pieces[y.rank]).filter(|y| y.0.scope.is_empty());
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
    pub(super) fn open_names(&self) -> Vec<Name> {
        fn of(shape: &Shape, inside: &mut Vec<Name>, all: &mut Vec<Name>) {
            let Shape::Node { bound, args, .. } = shape else { return };
            let count = inside.len();
            inside.extend(bound);
            for x in args.iter() {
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
    floors: HashMap<Id, Id>,
    tables: HashMap<(Id, Vec<Id>), Id>,
    copies: HashMap<(Id, Vec<(Id, Id)>), Id>,
    /// The tables that the program makes of each value.
    made_of: HashMap<Id, Vec<Id>>,
}

impl<'a> More<'a> {
    pub fn new(program: &'a Program) -> More<'a> {
        let numbers = program.ids().filter_map(|id| if let Step::Number(x) = program.step(id) { Some((x.to_bits(), id)) } else { None });
        let mut made_of: HashMap<Id, Vec<Id>> = HashMap::new();
        for id in program.ids().filter(|x| program.known(*x).free.is_empty()) {
            if let Step::ForAll { value, .. } = program.step(id) {
                made_of.entry(*value).or_default().push(id);
            }
        }
        More { program, writing: Writing::after(program), numbers: numbers.collect(), indices: HashMap::new(), twos: HashMap::new(), floors: HashMap::new(), tables: HashMap::new(), copies: HashMap::new(), made_of }
    }

    fn number(&mut self, x: f64) -> Id {
        *self.numbers.entry(x.to_bits()).or_insert_with(|| self.writing.number(x))
    }
    fn two(&mut self, what: Two, a: Id, b: Id) -> Id {
        *self.twos.entry((what as u8, a, b)).or_insert_with(|| self.writing.two(what, a, b))
    }
    fn floor(&mut self, a: Id) -> Id {
        *self.floors.entry(a).or_insert_with(|| self.writing.one(One::Floor, a))
    }
    fn index(&mut self, limit: Id, rank: usize) -> Id {
        *self.indices.entry((limit, rank)).or_insert_with(|| self.writing.within(limit))
    }
    fn table(&mut self, value: Id, indices: &[Id]) -> Id {
        *self.tables.entry((value, indices.to_vec())).or_insert_with(|| self.writing.for_all(value, indices))
    }
    /// This whole number, where one that is not under `size` is a fault like any place outside of a table: it is read in the table
    /// of the numbers under `size`.
    fn under(&mut self, number: Id, size: Id) -> Id {
        let place = self.index(size, 0);
        let all = self.table(place, &[place]);
        self.writing.read(all, &[number])
    }
    /// This table of whole numbers, where one that is larger than `most` is a fault.
    pub fn at_most(&mut self, table: Id, sizes: &[Id], most: u64) -> Id {
        let count = self.number(most as f64 + 1.0);
        // One that was added is written once, with this check in it.
        let added = self.tables.iter().find(|x| *x.1 == table).map(|x| x.0.clone());
        let (there, indices) = added.unwrap_or_else(|| {
            let indices: Vec<Id> = sizes.iter().enumerate().map(|(k, x)| self.index(*x, k + 1)).collect();
            (self.writing.read(table, &indices), indices)
        });
        let there = self.under(there, count);
        self.table(there, &indices)
    }
    /// The sizes of a table that was added, or that the program makes.
    pub fn sizes_of(&self, table: Id) -> Option<Vec<Id>> {
        let Some(((_, indices), _)) = self.tables.iter().find(|x| *x.1 == table) else {
            return self.program.known(table).sizes.iter().map(|x| if let Size::Of(x) = x { Some(*x) } else { None }).collect();
        };
        let limits = self.indices.iter().map(|x| (*x.1, x.0.0)).collect::<HashMap<Id, Id>>();
        let of = |x: &Id| limits.get(x).copied().or_else(|| if let Step::Index { limit } = self.program.step(*x) { Some(*limit) } else { None });
        indices.iter().map(of).collect()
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
        // An index that nothing stands for has no value in a table of its own.
        let is_free = |id: &Id| !scope.contains_key(id) && !matches!(self.program.step(*id), Step::Index { limit } if matches!(self.program.step(*limit), Step::Runs));
        if self.program.known(piece.step).free.iter().any(is_free) {
            return None;
        }
        if self.program.known(piece.step).free.iter().all(|x| scope.get(x).is_none_or(|y| x == y)) {
            return Some(piece.step);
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
