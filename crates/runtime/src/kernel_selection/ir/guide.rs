//! What a kernel calculates, as a writing whose tables are unknown, and where such a writing is equal to a part of a program.
//!
//! It knows a kernel only as a program with examples of its sizes, which its description gives (ADR 0061).

use crate::kernel_selection::ir::{
    graph::{Found, Graph, Inside, Name, Op, Rule, Shape, Slot, Use},
    maths::{Reach, maths},
};
use std::collections::{BTreeMap, BTreeSet, btree_map::Entry};
use trognon_user_program::{Id, One, Program, Step, Two};

/// The maths of a kernel.
pub struct Kernel<'a> {
    pub program: &'a Program,
    pub results: Vec<Gives>,
    /// The sizes that somebody can choose.
    pub sizes: Vec<Id>,
    /// The sizes that follow from a count: the size, then the count, which is this many times larger.
    pub times: Vec<(Id, Id, u64)>,
    /// What the description answers to values for these sizes: every size and count, or None when it refuses them.
    pub accepts: &'a dyn Fn(&Sizes) -> Option<Sizes>,
}
pub type Sizes = BTreeMap<Id, u64>;

/// A result of a kernel.
#[derive(Debug, Clone)]
pub struct Gives {
    pub value: Id,
    /// The indices that say where it goes.
    pub along: Vec<Id>,
    pub places: Vec<Id>,
    /// The sizes of its table.
    pub sizes: Vec<Length>,
}

/// How far something goes in a kernel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Length {
    Is(u64),
    /// The value of this size.
    Of(Id),
    /// It changes from one place to another.
    Changes,
}

/// What a size is when it is not free. It changes which places of a table are the same.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Layout {
    Free,
    One(Id),
    /// The first size is the second one.
    Same(Id, Id),
}

/// A writing with a hole for each table and each size of a kernel.
#[derive(Debug, Clone)]
pub struct Guide {
    /// For each result, its writing and its free indices.
    pub results: Vec<(Shape, Vec<Name>)>,
    /// The kernel stops a number at a size, by their numbers in its program: first the size, then the table of the number. It
    /// fits only when the size is at least as large as every number of this table, because the program does not stop there.
    pub at_least: BTreeSet<(Name, Name)>,
    /// The guide holds only for these sizes.
    pub layout: Layout,
    /// The indices of each of these tables, in the order in which a fit gives them.
    pub on: BTreeMap<Name, Vec<Name>>,
    /// How the numbers of each table that can hold any function of its indices follow each other.
    pub orders: BTreeMap<Name, Order>,
    /// The same for each result. None when some places of its table have no number of the result.
    pub goes: Vec<Option<Order>>,
}

/// For each direction of a table, how long it is, then its indices with their limits, the one that moves the slowest first.
/// The next number of the table is always that of the next indices.
pub type Order = Vec<(Length, Vec<(Name, Length)>)>;

/// Where a kernel is equal to a part of a program.
#[derive(Debug, Clone)]
pub struct Fit {
    /// For each result, the index of the kernel that each index of the program goes along.
    pub along: Vec<Vec<Name>>,
    /// What each table and each size of the kernel is, by its number in the program of the kernel.
    ///
    /// With a table come the indices of the program at which its value stands, in the order of the guide.
    pub holes: BTreeMap<Name, (Vec<Slot>, Use)>,
    /// The table of the program behind each table of the kernel that has to be read as it is.
    pub tables: BTreeMap<Name, u32>,
}

/// A place where a table is read: the places, and the indices around it with their limits.
struct Read<'a> {
    table: Name,
    places: Vec<&'a Shape>,
    around: Vec<(Name, Limit<'a>)>,
}
#[derive(Clone)]
enum Limit<'a> {
    Of(Id),
    Shape(&'a Shape),
}

/// The value of a writing that reads no table, or None.
fn value(shape: &Shape, names: &BTreeMap<Name, f64>, sizes: &BTreeMap<Id, u64>) -> Option<f64> {
    let Shape::Node { op, args, .. } = shape else { return None };
    let x = |k: usize| match &args[k] {
        Inside::Name(name) => names.get(name).copied(),
        Inside::Shape(shape) => value(shape, names, sizes),
    };
    let one = |f: fn(f64) -> f64| x(0).map(f);
    let two = |f: fn(f64, f64) -> f64| Some(f(x(0)?, x(1)?));
    match *op {
        Op::Index => x(0),
        Op::Number(bits) => Some(f64::from_bits(bits)),
        Op::Fixed(id) => sizes.get(&Id(id)).map(|x| *x as f64),
        Op::If => if x(0)? != 0.0 { x(1) } else { x(2) },
        op if op == One::Floor.into() => one(f64::floor),
        op if op == Two::Add.into() => two(|a, b| a + b),
        op if op == Two::Subtract.into() => two(|a, b| a - b),
        op if op == Two::Multiply.into() => two(|a, b| a * b),
        op if op == Two::Divide.into() => two(|a, b| a / b),
        op if op == Two::Less.into() => two(|a, b| f64::from(a < b)),
        op if op == Two::Equal.into() => two(|a, b| f64::from(a == b)),
        _ => None,
    }
}

/// The most that a number of steps can be. The smaller of two numbers is known when one of them is.
fn largest(shape: &Shape, names: &BTreeMap<Name, f64>, sizes: &BTreeMap<Id, u64>) -> Option<f64> {
    if let Some(x) = value(shape, names, sizes) {
        return Some(x);
    }
    let Shape::Node { op: Op::If, args, .. } = shape else { return None };
    let [Inside::Shape(Shape::Node { op, args: compared, .. }), yes, no] = &args[..] else { return None };
    if *op != Two::Less.into() || compared[..] != [yes.clone(), no.clone()] {
        return None;
    }
    let Inside::Shape(no) = no else { return None };
    value(no, names, sizes)
}

fn reads<'a>(shape: &'a Shape, around: &[(Name, Limit<'a>)], all: &mut Vec<Read<'a>>) {
    let Shape::Node { op, bound, args } = shape else { return };
    let shapes: Vec<&Shape> = args.iter().filter_map(|x| if let Inside::Shape(x) = x { Some(x) } else { None }).collect();
    if let Op::Table(table) = op {
        all.push(Read { table: *table, places: shapes.clone(), around: around.to_vec() });
    }
    for (k, x) in shapes.iter().enumerate() {
        if *op == Op::Recursion && (k == 1 || k == 2) {
            let mut inside = around.to_vec();
            if k == 2 {
                inside.push((bound[0], Limit::Shape(shapes[0])));
            }
            // The places of the last function come after the next value, then the limits.
            let across = &bound[2..];
            inside.extend(across.iter().enumerate().map(|(i, name)| (*name, Limit::Shape(shapes[3 + across.len() + i]))));
            reads(x, &inside, all);
        } else {
            reads(x, around, all);
        }
    }
}

/// Both sides of an operation.
fn sides(shape: &Shape, op: Two) -> Option<[&Shape; 2]> {
    match shape {
        Shape::Node { op: here, args, .. } if *here == op.into() => match &args[..] {
            [Inside::Shape(a), Inside::Shape(b)] => Some([a, b]),
            _ => None,
        },
        _ => None,
    }
}

/// The indices of a place that counts them one after the other without a hole, and how many places there are in each
/// example. None for another place.
fn turn(place: &Shape, limits: &BTreeMap<Name, Length>, layout: Layout, examples: &[Sizes]) -> Option<(Vec<Name>, Vec<f64>)> {
    let known = |x: &Shape| examples.iter().map(|sizes| value(x, &BTreeMap::new(), sizes)).collect::<Option<Vec<f64>>>();
    if let Shape::Node { op: Op::Index, args, .. } = place {
        let Inside::Name(name) = args[0] else { return None };
        let length = |sizes: &Sizes| match limits.get(&name)? {
            Length::Is(x) => Some(*x as f64),
            Length::Of(id) => sizes.get(id).map(|x| *x as f64),
            Length::Changes => None,
        };
        return Some((vec![name], examples.iter().map(length).collect::<Option<_>>()?));
    }
    // The rank of an index in groups of one, or of all of them.
    if let Shape::Node { op, args, .. } = place
        && *op == One::Floor.into()
        && let Inside::Shape(inside) = &args[0]
        && let Some([a, Shape::Node { op: Op::Fixed(size), .. }]) = sides(inside, Two::Divide)
    {
        return match layout {
            Layout::One(x) if x.0 == *size => turn(a, limits, layout, examples),
            // An index under one of two equal sizes, divided by the other one, is always 0.
            Layout::Same(x, y) if [x.0, y.0].contains(size) => {
                let (names, _) = turn(a, limits, layout, examples)?;
                let is_under = |name: &Name| matches!(limits.get(name), Some(Length::Of(id)) if [x, y].contains(id));
                (matches!(a, Shape::Node { op: Op::Index, .. }) && names.iter().all(is_under)).then(|| (vec![], vec![1.0; examples.len()]))
            }
            _ => None,
        };
    }
    if sides(place, Two::Add).is_none() && sides(place, Two::Multiply).is_none() {
        return None;
    }
    // Terms, each one so many times what it counts. The smallest one moves by 1, and the next ones by all of those before.
    let (mut terms, mut left) = (vec![], vec![place]);
    while let Some(x) = left.pop() {
        match sides(x, Two::Add) {
            Some([a, b]) => left.extend([a, b]),
            None => terms.push(x),
        }
    }
    let mut each = vec![];
    for x in terms {
        let (what, by) = match sides(x, Two::Multiply) {
            Some([a, b]) => match (known(a), known(b)) {
                (_, Some(by)) => (a, by),
                (Some(by), _) => (b, by),
                _ => return None,
            },
            None => (x, vec![1.0; examples.len()]),
        };
        let (names, count) = turn(what, limits, layout, examples)?;
        each.push((by, count, names));
    }
    // Of two terms that move by the same, the one that takes a single value is first.
    let all = |x: &[f64]| x.iter().sum::<f64>();
    each.sort_by(|a, b| all(&a.0).total_cmp(&all(&b.0)).then(all(&a.1).total_cmp(&all(&b.1))));
    let (mut names, mut length) = (vec![], vec![1.0; examples.len()]);
    for (by, count, mine) in each {
        if by != length {
            return None;
        }
        length.iter_mut().zip(count).for_each(|(all, x)| *all *= x);
        names.splice(0..0, mine);
    }
    Some((names, length))
}

/// Every choice of indices under these limits.
fn each(limits: Vec<u64>) -> impl Iterator<Item = Vec<u64>> {
    (0..limits.iter().product::<u64>()).map(move |mut k| {
        let mut at = vec![0; limits.len()];
        for (x, limit) in at.iter_mut().zip(&limits).rev() {
            (*x, k) = (k % limit, k / limit);
        }
        at
    })
}

type Places = BTreeMap<Vec<u64>, Vec<u64>>;

impl Read<'_> {
    /// The indices that the place depends on, and the place for each of their values in each example. None when two values
    /// read the same place, or when the place depends on what a table holds.
    fn kind(&self, of: &Kernel, examples: &[Sizes]) -> Option<(Vec<Name>, Vec<Places>)> {
        // The most that each index can reach. A number of steps can depend on the indices around it.
        let limits = |sizes: &Sizes| -> Option<BTreeMap<Name, u64>> {
            let mut all: Vec<(Name, u64)> = vec![];
            for (name, limit) in &self.around {
                let most = match limit {
                    Limit::Of(id) => match of.program.step(*id) {
                        Step::Number(x) => *x as u64,
                        _ => *sizes.get(id)?,
                    },
                    Limit::Shape(x) => {
                        let needed: Vec<(Name, u64)> = all.iter().copied().filter(|y| x.names(y.0)).collect();
                        let most = each(needed.iter().map(|x| x.1).collect()).map(|at| {
                            let names = needed.iter().zip(&at).map(|(x, y)| (x.0, *y as f64)).collect();
                            largest(x, &names, sizes)
                        });
                        most.collect::<Option<Vec<f64>>>()?.into_iter().fold(0.0, f64::max) as u64
                    }
                };
                all.push((*name, most));
            }
            Some(all.into_iter().collect())
        };
        // The place does not depend on an index that it does not name.
        let around: Vec<&(Name, Limit)> = self.around.iter().filter(|x| self.places.iter().any(|y| y.names(x.0))).collect();
        let mut tries = vec![];
        for sizes in examples {
            let limits = limits(sizes)?;
            let mut all: Vec<(Vec<u64>, Vec<u64>)> = vec![];
            for at in each(around.iter().map(|x| limits[&x.0]).collect()) {
                let names = around.iter().zip(&at).map(|(x, y)| (x.0, *y as f64)).collect();
                let place: Option<Vec<u64>> = self.places.iter().map(|x| value(x, &names, sizes).map(|x| x as u64)).collect();
                all.push((at, place?));
            }
            tries.push(all);
        }
        // An index matters when the place changes while the others stay.
        let matters = |k: usize| {
            tries.iter().any(|all| {
                let mut seen: BTreeMap<Vec<u64>, &Vec<u64>> = BTreeMap::new();
                all.iter().any(|(at, place)| {
                    let mut others = at.clone();
                    others[k] = 0;
                    *seen.entry(others).or_insert(place) != place
                })
            })
        };
        let kept: Vec<usize> = (0..around.len()).filter(|&k| matters(k)).collect();
        let mut found = vec![];
        for all in &tries {
            let places: Places = all.iter().map(|(at, place)| (kept.iter().map(|&k| at[k]).collect(), place.clone())).collect();
            if places.values().collect::<BTreeSet<_>>().len() < places.len() {
                return None;
            }
            found.push(places);
        }
        Some((kept.iter().map(|&k| around[k].0).collect(), found))
    }
}

/// The size that a number of steps never goes over, when it is `if number < size then number else size`.
fn most_of(shape: &Shape) -> Option<Id> {
    let Shape::Node { op: Op::If, args, .. } = shape else { return None };
    match &args[..] {
        [Inside::Shape(Shape::Node { op, args: compared, .. }), number, size] if *op == Two::Less.into() && compared[..] == [number.clone(), size.clone()] => match size {
            Inside::Shape(Shape::Node { op: Op::Fixed(size), .. }) => Some(Id(*size)),
            _ => None,
        },
        _ => None,
    }
}

/// The size and the table, when these are the arguments of `if number < size then number else size`.
fn stop(args: &[Inside]) -> Option<(Name, Name)> {
    let [Inside::Shape(Shape::Node { op, args: compared, .. }), number, size] = args else { return None };
    if *op != Two::Less.into() || compared[..] != [number.clone(), size.clone()] {
        return None;
    }
    match (size, number) {
        (Inside::Shape(Shape::Node { op: Op::Fixed(size), .. }), Inside::Shape(Shape::Node { op: Op::Unknown(table), .. })) => Some((*size, *table)),
        _ => None,
    }
}

/// Puts the indices that matter in place of the places, where a table can hold any function of them. Such a table is unknown
/// until the writing is the shortest. The order is that of [`reads`].
fn free_places<'a>(shape: &Shape, kinds: &mut impl Iterator<Item = &'a Option<Vec<Name>>>) -> Shape {
    let Shape::Node { op, bound, args } = shape else { return shape.clone() };
    let kind = if let Op::Table(table) = op { kinds.next().expect("one for each read").as_ref().map(|x| (*table, x)) } else { None };
    let args = args.iter().map(|x| if let Inside::Shape(x) = x { Inside::Shape(free_places(x, kinds)) } else { x.clone() }).collect();
    match kind {
        Some((table, names)) => Shape::Node { op: Op::Unknown(table), bound: vec![], args: names.iter().map(|x| Inside::Shape(index(*x))).collect() },
        None => Shape::Node { op: *op, bound: bound.clone(), args },
    }
}

/// Changes each node, from the inside.
fn change(shape: &Shape, to: &mut dyn FnMut(Shape) -> Shape) -> Shape {
    let Shape::Node { op, bound, args } = shape else { return to(shape.clone()) };
    let args = args.iter().map(|x| if let Inside::Shape(x) = x { Inside::Shape(change(x, to)) } else { x.clone() }).collect();
    to(Shape::Node { op: *op, bound: bound.clone(), args })
}
fn index(name: Name) -> Shape {
    Shape::Node { op: Op::Index, bound: vec![], args: [Inside::Name(name)].into() }
}

/// The indices of each table that is read, in the order of the reads. None when this table has to be read as it is.
type Kinds = Vec<Option<Vec<Name>>>;

impl Kernel<'_> {
    /// Small sizes that the kernel accepts with this layout. For two sizes, there is an example where the first one is larger
    /// and another where it is smaller, when the kernel accepts them, because some places meet only then.
    fn examples(&self, layout: Layout) -> Vec<Sizes> {
        // The fewest values with which an index moves, and with which three sizes can all differ.
        const VALUES: std::ops::RangeInclusive<u64> = 2..=4;
        let mut all = vec![Sizes::new()];
        for id in &self.sizes {
            all = all.iter().flat_map(|x| VALUES.map(move |y| x.iter().map(|(a, b)| (*a, *b)).chain([(*id, y)]).collect())).collect();
        }
        all.sort_by_key(|x| x.values().sum::<u64>());
        let (mut seen, mut found) = (BTreeSet::new(), vec![]);
        for mut sizes in all {
            match layout {
                Layout::Free => {}
                Layout::One(a) => drop(sizes.insert(a, 1)),
                Layout::Same(a, b) => drop(sizes.insert(a, sizes[&b])),
            }
            let pairs = || self.sizes.iter().flat_map(|a| self.sizes.iter().map(move |b| (*a, *b))).filter(|(a, b)| sizes[a] > sizes[b]);
            if !found.is_empty() && pairs().all(|x| seen.contains(&x)) {
                continue;
            }
            if let Some(all) = (self.accepts)(&sizes) {
                seen.extend(pairs());
                found.push(all);
            }
        }
        found
    }

    /// The value of a size of this kernel.
    pub fn length(&self, id: Id) -> Length {
        match self.program.step(id) {
            Step::Number(x) => Length::Is(*x as u64),
            _ if self.program.known(id).free.is_empty() => Length::Of(id),
            _ => Length::Changes,
        }
    }

    /// How the indices of these places follow each other, or None when a place of the table has no value of them.
    fn order(&self, places: &[Shape], sizes: &[Length], around: &[(Name, Limit)], layout: Layout, examples: &[Sizes]) -> Option<Order> {
        let limits: BTreeMap<Name, Length> = around
            .iter()
            .map(|(name, x)| (*name, match x {
                Limit::Of(id) => self.length(*id),
                Limit::Shape(Shape::Node { op: Op::Fixed(id), .. }) => Length::Of(Id(*id)),
                Limit::Shape(Shape::Node { op: Op::Number(bits), .. }) => Length::Is(f64::from_bits(*bits) as u64),
                Limit::Shape(x) => most_of(x).map_or(Length::Changes, Length::Of),
            }))
            .collect();
        let of = |(k, (place, size)): (usize, (&Shape, &Length))| {
            let names = match place {
                // It moves by one, however far it goes. Only the next directions say where a number is.
                Shape::Node { op: Op::Index, args, .. } if k == 0 => match args[0] {
                    Inside::Name(name) => vec![name],
                    _ => return None,
                },
                _ => {
                    let (names, length) = turn(place, &limits, layout, examples)?;
                    let whole = |(sizes, x): (&Sizes, &f64)| match size {
                        Length::Is(size) => *size as f64 == *x,
                        Length::Of(id) => sizes.get(id).is_some_and(|size| *size as f64 == *x) || self.is_free(*id),
                        Length::Changes => false,
                    };
                    if k > 0 && !examples.iter().zip(&length).all(whole) {
                        return None;
                    }
                    names
                }
            };
            // An index with a single value moves nothing.
            let is_one = |x: &Name| matches!(layout, Layout::One(one) if limits[x] == Length::Of(one));
            Some((*size, names.into_iter().filter(|x| !is_one(x)).map(|x| (x, limits[&x])).collect()))
        };
        places.iter().zip(sizes).enumerate().map(of).collect()
    }
    fn table(&self, id: Id) -> Vec<Length> {
        match self.program.step(id) {
            Step::Given { sizes, .. } => sizes.iter().map(|x| self.length(*x)).collect(),
            _ => vec![Length::Changes; self.program.known(id).sizes.len()],
        }
    }
    /// Whether this size is chosen apart from the others. A table can then be as long as its indices ask.
    fn is_free(&self, size: Id) -> bool {
        self.sizes.contains(&size)
    }

    fn kinds(&self, reads: &[Read], examples: &[Sizes]) -> Kinds {
        let mut known: BTreeMap<Name, Option<Vec<Places>>> = BTreeMap::new();
        let mut kinds: Vec<_> = reads.iter().map(|x| x.kind(self, examples)).collect();
        for (read, kind) in reads.iter().zip(&mut kinds) {
            // Every read of a table has to say the same function of its indices.
            let Some((names, places)) = kind else {
                known.insert(read.table, None);
                continue;
            };
            match known.entry(read.table) {
                Entry::Vacant(there) => drop(there.insert(Some(places.clone()))),
                Entry::Occupied(there) if there.get().as_ref() == Some(places) => {}
                Entry::Occupied(mut there) => {
                    let both = there.get().as_ref().and_then(|x| together(x, places));
                    *there.get_mut() = both.map(|(order, all)| {
                        *names = order.iter().map(|&k| names[k]).collect();
                        all
                    });
                }
            }
        }
        reads.iter().zip(kinds).map(|(read, kind)| known[&read.table].as_ref().and(kind).map(|x| x.0)).collect()
    }
}

/// The places of two reads of one table together, and the order in which the indices of the second one are those of the first
/// one. One read can go less far than the other, so they only have to agree where they meet. None when they say two different
/// functions, or when two choices of the indices then read the same place.
fn together(a: &[Places], b: &[Places]) -> Option<(Vec<usize>, Vec<Places>)> {
    let count = |x: &[Places]| x.iter().flat_map(|x| x.keys()).map(Vec::len).next();
    let count = count(a).filter(|x| count(b) == Some(*x))?;
    orders(count).into_iter().find_map(|order| {
        let both = |(a, b): (&Places, &Places)| {
            let mut all = a.clone();
            for (at, place) in b {
                let at = order.iter().map(|&k| at[k]).collect();
                if all.entry(at).or_insert_with(|| place.clone()) != place {
                    return None;
                }
            }
            (all.values().collect::<BTreeSet<_>>().len() == all.len()).then_some(all)
        };
        let all = a.iter().zip(b).map(both).collect::<Option<_>>()?;
        Some((order, all))
    })
}
/// Every order of this many things. The first one changes nothing.
fn orders(count: usize) -> Vec<Vec<usize>> {
    (0..count).fold(vec![vec![]], |all, _| {
        all.into_iter().flat_map(|x: Vec<usize>| (0..count).filter(|k| !x.contains(k)).map(|k| [&x[..], &[k]].concat()).collect::<Vec<_>>()).collect()
    })
}

impl Guide {
    /// The guides of a kernel, one for each layout of its tables that changes what they can hold.
    ///
    /// A table that never gives one number to two choices of the indices can hold any function of them, so the kernel can
    /// calculate with any function there. The other tables have to be read as they are.
    pub fn all(of: &Kernel, rules: &[Rule]) -> Vec<Guide> {
        let shapes: Vec<Shape> = of.results.iter().map(|x| maths(of.program, x.value, usize::MAX)).collect();
        let around = |free: &[Id]| -> Vec<(Name, Limit)> {
            let limit = |id: &Id| match of.program.step(*id) {
                Step::Index { limit } => (id.0, Limit::Of(*limit)),
                _ => unreachable!("a result goes along indices"),
            };
            free.iter().map(limit).collect()
        };
        let mut all = vec![];
        for (shape, x) in shapes.iter().zip(&of.results) {
            reads(shape, &around(&x.along), &mut all);
        }
        let layouts = [Layout::Free].into_iter().chain(of.sizes.iter().map(|x| Layout::One(*x)));
        let layouts = layouts.chain(of.sizes.iter().flat_map(|a| of.sizes.iter().filter(move |b| a != *b).map(|b| Layout::Same(*a, *b))));
        let (mut seen, mut guides): (Vec<Kinds>, _) = (vec![], vec![]);
        for layout in layouts {
            let examples = of.examples(layout);
            if examples.is_empty() {
                continue;
            }
            let kinds = of.kinds(&all, &examples);
            if !seen.contains(&kinds) {
                let mut guide = Guide::new(of, &shapes, &kinds, layout, rules);
                for (read, kind) in all.iter().zip(&kinds) {
                    let Some(names) = kind else { continue };
                    let places: Vec<Shape> = read.places.iter().map(|x| (*x).clone()).collect();
                    let Some(order) = of.order(&places, &of.table(Id(read.table)), &read.around, layout, &examples) else { continue };
                    if order.iter().map(|x| x.1.len()).sum::<usize>() == names.len() {
                        guide.on.entry(read.table).or_insert_with(|| names.clone());
                        guide.orders.entry(read.table).or_insert(order);
                    }
                }
                guide.goes = of
                    .results
                    .iter()
                    .map(|x| {
                        let places: Vec<Shape> = x.places.iter().map(|x| maths(of.program, *x, usize::MAX)).collect();
                        of.order(&places, &x.sizes, &around(&x.along), layout, &examples)
                    })
                    .collect();
                guides.push(guide);
                seen.push(kinds);
            }
        }
        guides
    }

    fn new(of: &Kernel, shapes: &[Shape], kinds: &Kinds, layout: Layout, rules: &[Rule]) -> Guide {
        let (mut results, mut at_least) = (vec![], BTreeSet::new());
        let mut kinds = kinds.iter();
        for (shape, Gives { along: free, .. }) in shapes.iter().zip(&of.results) {
            let shape = free_places(shape, &mut kinds);
            let shape = change(&shape, &mut |x| match x {
                Shape::Node { op: Op::If, bound, args } => match stop(&args) {
                    Some((size, table)) => {
                        at_least.insert((size, table));
                        let Inside::Shape(number) = &args[1] else { unreachable!("it was just looked at") };
                        number.clone()
                    }
                    None => Shape::Node { op: Op::If, bound, args },
                },
                x => x,
            });
            // Its shortest writing asks the least of the program.
            let mut graph = Graph::new();
            let mut names = Found::default();
            for x in free {
                names.names.insert(x.0, graph.slot());
            }
            let root = graph.build(&shape, &names);
            graph.settle();
            graph.grow_enough(rules);
            let back = names.names.iter().map(|(name, slot)| (*slot, *name)).collect();
            let shape = change(&graph.shortest(&root, &back), &mut |x| match x {
                Shape::Node { op: Op::Unknown(name), args, .. } => {
                    let on = args.iter().map(|x| match x {
                        Inside::Shape(Shape::Node { op: Op::Index, args, .. }) => match args[0] {
                            Inside::Name(name) => name,
                            _ => unreachable!("an index is a name"),
                        },
                        _ => unreachable!("only indices were put there"),
                    });
                    Shape::Hole { name, on: Some(on.collect()) }
                }
                Shape::Node { op: Op::Table(name), bound, args } => Shape::Node { op: Op::Unknown(name), bound, args },
                Shape::Node { op: Op::Fixed(name), .. } => Shape::Hole { name, on: Some(vec![]) },
                x => x,
            });
            results.push((shape, free.iter().map(|x| x.0).collect()));
        }
        Guide { results, at_least, layout, on: BTreeMap::new(), orders: BTreeMap::new(), goes: vec![] }
    }

    /// How far a search for these guides follows a program. A person can write the same thing in a longer way, by `most`
    /// operations. What stands for a hole is written again at each place of this hole, so it can be longer at each of them.
    pub fn reach<'a>(guides: impl IntoIterator<Item = &'a Guide>, most: usize) -> Reach {
        let all = guides.into_iter().flat_map(|x| &x.results).map(|x| (x.0.length(), x.0.reads()));
        let (length, reads) = all.fold((0, 0), |a, b| (a.0.max(b.0), a.1.max(b.1)));
        Reach { itself: length.saturating_add(most.saturating_mul(reads.max(1))), tables: length.saturating_add(most) }
    }

    /// Where this kernel is equal to these values, each with its free indices. One index of the kernel can stand for several
    /// of the program, or for none.
    pub fn fits(&self, graph: &mut Graph, values: &[(Use, Vec<u32>)]) -> Vec<Fit> {
        if values.len() != self.results.len() {
            return vec![];
        }
        let mut fits = vec![Fit { along: vec![], holes: BTreeMap::new(), tables: BTreeMap::new() }];
        let mut founds = vec![Found::default()];
        for ((shape, free), (x, mine)) in self.results.iter().zip(values) {
            let (mut next, mut next_founds) = (vec![], vec![]);
            let ways = if free.is_empty() { usize::from(mine.is_empty()) } else { free.len().pow(mine.len() as u32) };
            for mut way in 0..ways {
                let mut along = vec![];
                for _ in mine {
                    along.push(free[way % free.len()]);
                    way /= free.len();
                }
                // The slots of the program take names that nothing else has.
                let own = |k: usize| Name::MAX - k as Name;
                let mut is_possible = true;
                let shape = change(shape, &mut |x| match x {
                    Shape::Hole { name, on: Some(on) } => {
                        let all = |x: &Name| match free.contains(x) {
                            true => (0..mine.len()).filter(|&k| along[k] == *x).map(own).collect(),
                            false => vec![*x],
                        };
                        Shape::Hole { name, on: Some(on.iter().flat_map(all).collect()) }
                    }
                    Shape::Node { op: Op::Index, args, .. } if matches!(args[0], Inside::Name(x) if free.contains(&x)) => {
                        let Inside::Name(x) = args[0] else { unreachable!("it was just looked at") };
                        let all: Vec<usize> = (0..mine.len()).filter(|&k| along[k] == x).collect();
                        // The value of the index itself is used, so exactly one has to stand there.
                        is_possible &= all.len() == 1;
                        index(all.first().map_or(x, |&k| own(k)))
                    }
                    x => x,
                });
                if !is_possible {
                    continue;
                }
                for (fit, found) in fits.iter().zip(&founds) {
                    let mut found = found.clone();
                    found.names = mine.iter().enumerate().map(|(k, slot)| (own(k), *slot)).collect();
                    for found in graph.read(&shape, x, &found) {
                        let mut fit = fit.clone();
                        fit.along.push(along.clone());
                        fit.holes = found.holes.clone();
                        fit.tables = found.tables.clone();
                        next.push(fit);
                        next_founds.push(found);
                    }
                }
            }
            (fits, founds) = (next, next_founds);
        }
        fits
    }
}
