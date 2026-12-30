//! Puts the kernels in the program, and says whether one serves for the sizes of a run.

use super::{Ends, Extent, Given, Made, Plan, Room, Sequential, Stop, Table, first_choice};
use crate::runtime::plan::{cases::encoded, kernels::{Compiled, MOST}};
use std::{cell::RefCell, collections::{HashMap, HashSet}, hash::{Hash, Hasher}, sync::Arc};
use crate::runtime::assembler::{
    description::{Values, Way, value},
    parts::{self, Does, Item, Kernels, Parts, Placed, Store},
};
use crate::runtime::ir::{
    graph::Rule,
    guide::{Fit, Guide},
    maths::Reach,
    place::{self, Asked, More, Search, Wanted},
    rules::rules,
};
use trognon_program::{Id, Set, Step};

/// What has to be true for a kernel to serve, beside what [`Placed`] says. Its values are in [`Placed::sizes`], one after the
/// other: the sizes of the kernel, those that `names` names, both sides of each pair that has to be the same, then pairs of a
/// size and of the largest number of a table, which must not be over it.
pub(super) struct Used {
    pub kernel: Arc<Compiled>,
    names: Vec<String>,
    same: usize,
    /// Each table whose numbers say how far the kernel goes, and the size that they never go over.
    pub at_least: Vec<(Table, String)>,
    /// What the description said the last time. Most runs have the same sizes as the one before.
    last: RefCell<Option<(Asking, Option<Arc<Accepted>>)>>,
}
/// The setting of a kernel and all the sizes that it was asked for.
type Asking = (u32, Vec<u64>);

/// What the description of a kernel says for sizes that it accepts.
pub(super) struct Accepted {
    /// The value of everything that it names.
    pub values: Values,
    pub groups: [u32; 3],
    /// How many numbers each table has at least. None when nobody can say it.
    counts: Vec<Option<u64>>,
}

/// A table of the program that a kernel could make.
#[derive(Clone)]
struct Wish {
    made: Made,
    value: Id,
    along: Vec<Id>,
}

impl Wish {
    fn wanted(&self) -> Vec<Wanted<'_>> {
        vec![Wanted { value: self.value, along: &self.along, has_any_order: matches!(self.made, Made::Once { .. }) }]
    }
}

type Fits<'a> = Vec<(&'a Arc<Compiled>, &'a Guide, Vec<Fit>)>;

/// Where the guides of these kernels fit this value, or None when none does.
fn fits<'a>(p: &'a trognon_program::Program, wish: &'a Wish, kernels: &[&'a Arc<Compiled>], rules: &[Rule], reach: Reach) -> Option<(Search<'a>, Fits<'a>)> {
    let mut search = Search::new(p, wish.wanted(), rules, reach);
    let mut found = vec![];
    for kernel in kernels {
        for guide in &kernel.known.guides {
            let all = search.fits(guide);
            if !all.is_empty() {
                found.push((*kernel, guide, all));
            }
        }
    }
    (!found.is_empty()).then_some((search, found))
}

impl Sequential {
    /// Finds every place of the program where one of these kernels fits (ADR 0060). It is called before the first run.
    pub fn use_kernels(&mut self, kernels: &[Arc<Compiled>]) {
        // A table that is changed in place, or several tables made at once, have no place in a plan yet.
        let usable: Vec<&Arc<Compiled>> = kernels.iter().filter(|x| x.known.what.results.len() == 1 && x.known.of.tables.values().all(|x| x.way != Way::Change)).collect();
        if usable.is_empty() {
            return;
        }
        let wishes = self.wishes();
        let (p, rules) = (&self.program, rules());
        let reach = Guide::reach(usable.iter().flat_map(|x| &x.known.guides), MOST);
        let (mut more, mut found) = (More::new(p), vec![]);
        let is_always_inside = p.is_always_inside();
        // Models repeat the same maths with other tables, so it is searched once. Two keys with the same fingerprint are compared
        // whole before one takes what the other one found.
        let mut alike: HashMap<u128, Vec<&Wish>> = HashMap::new();
        for (wish, key) in wishes.iter().zip(on_all_cores(&wishes, |x| short(&Asked::new(p, &x.wanted(), reach).key(p, &x.wanted()).said))) {
            alike.entry(key).or_default().push(wish);
        }
        let mut alike: Vec<Vec<&Wish>> = alike.into_values().collect();
        alike.sort_by_key(|x| (x[0].value, x[0].along.clone()));
        let asked = |x: &Wish| {
            let asked = Asked::new(p, &x.wanted(), reach);
            let key = asked.key(p, &x.wanted());
            (asked, key)
        };
        // A search takes memory, so only those that run together are held.
        for some in alike.chunks(cores()) {
            for (wishes, one) in some.iter().zip(on_all_cores(some, |x| fits(p, x[0], &usable, &rules, reach))) {
                let Some((search, all)) = one else { continue };
                let mine = asked(wishes[0]).1;
                let mut take = |wish: &Wish, search: &Search, all: &Fits| {
                    for (kernel, guide, fits) in all {
                        let all = kernel.known.with(|of| search.places_of(fits.clone(), of, guide, &mut more));
                        found.extend(all.into_iter().filter_map(|x| Some((wish.clone(), Arc::clone(kernel), guarded(p, &is_always_inside, wish.value, x, &mut more)?))));
                    }
                };
                take(wishes[0], &search, &all);
                for some in wishes[1..].chunks(cores()) {
                    let there = on_all_cores(some, |x| {
                        let wish: &Wish = x;
                        let (asked, theirs) = asked(wish);
                        if theirs.said == mine.said { search.alike(wish.wanted(), asked, &mine, &theirs) } else { None }
                    });
                    for (wish, there) in some.iter().zip(there) {
                        match there {
                            Some(search) => take(wish, &search, &all),
                            // Only their fingerprints are the same.
                            None => fits(p, wish, &usable, &rules, reach).iter().for_each(|x| take(wish, &x.0, &x.1)),
                        }
                    }
                }
            }
        }
        // What is remembered names a kernel by its rank, so the order is that of the program.
        found.sort_by_key(|x| (x.0.value, x.0.along.clone()));
        // The search is over and still holds all that it made.
        self.constants.look();
        let Ok(program) = more.writing.end() else {
            debug_assert!(false, "the tables of a kernel are made of pieces of a right program");
            return;
        };
        let (constants, backend) = (&self.constants, &mut self.backend);
        let (mut placed, mut used): (Vec<Placed>, Vec<Used>) = (vec![], vec![]);
        for (wish, kernel, x) in found {
            // A table that the kernel knows by heart is a constant with exactly these numbers.
            let is_known = |(name, id): (&String, &Id)| {
                let table = &kernel.known.of.tables[name];
                let Some(numbers) = &table.numbers else { return true };
                let there = x.tables.get(id).filter(|x| matches!(program.step(**x), Step::Constant { set, .. } if *set == table.set));
                there.is_some_and(|x| constants.is(&mut **backend, *x, &encoded(table.set, numbers)))
            };
            if !kernel.known.what.tables.iter().all(is_known) {
                continue;
            }
            if let Some((mine, how)) = whole(&program, &wish, &kernel, &x)
                // Two kernels can do the same calculation, and only their times tell them apart.
                && !placed.iter().zip(&used).any(|x| *x.0 == mine && x.1.kernel.content == kernel.content)
            {
                placed.push(mine);
                used.push(how);
            }
        }
        self.program = program;
        self.ends = Arc::new(Ends::of(&self.program));
        self.place(placed, used);
        crate::runtime::plan::processor::give_back_freed();
    }

    /// The same for a kernel whose program is this one: what its description says that it calculates. Nothing has to be looked
    /// for, so nothing says that its places are inside of the tables. False when no plan can use it.
    pub fn use_alone(&mut self, kernel: &Arc<Compiled>) -> bool {
        let what = &kernel.known.what;
        let [result] = &what.results[..] else { return false };
        if result.places != result.along || kernel.known.of.tables.values().any(|x| x.way == Way::Change) {
            return false;
        }
        let itself = |x: &Id| (*x, *x);
        let x = place::Placed { sizes: what.sizes.values().map(itself).collect(), tables: what.tables.values().map(itself).collect(), from: Default::default(), same: vec![], at_least: vec![], orders: vec![] };
        let wish = Wish { made: Made::Whole(result.all), value: result.value, along: result.along.clone() };
        let Some((placed, used)) = whole(&self.program, &wish, kernel, &x) else { return false };
        self.place(vec![placed], vec![used]);
        true
    }

    /// The tables of the program, and the values that could have one.
    fn wishes(&mut self) -> Vec<Wish> {
        let p = &self.program;
        let mut all: Vec<Made> = vec![];
        // A table that depends on an index around it is never made whole.
        for id in p.ids().filter(|x| !p.known(*x).sizes.is_empty() && p.known(*x).free.is_empty() && !matches!(p.step(*x), Step::Given { .. } | Step::Constant { .. } | Step::Before { .. })) {
            // What the base cannot do yet, a kernel is not asked for.
            let Ok(Parts { made, choices, .. }) = Parts::new(p, &[Made::Whole(id)], &first_choice, Kernels::NONE, &mut self.written) else { continue };
            let once = |id: &Id| if p.known(*id).sizes.is_empty() { Made::Once { value: *id, conditions: vec![], fixed: vec![], order: vec![] } } else { Made::Whole(*id) };
            all.extend(made.into_keys().chain(choices.keys().map(once)));
        }
        self.written.forget();
        let mut seen = HashSet::new();
        let mut all: Vec<Wish> = all
            .into_iter()
            .filter(|x| seen.insert(x.clone()))
            .filter_map(|made| {
                let (value, along) = match &made {
                    Made::Whole(id) => match p.step(*id) {
                        Step::ForAll { value, indices } => (*value, indices.clone()),
                        _ => return None,
                    },
                    Made::Once { value, conditions, fixed, .. } if conditions.is_empty() && fixed.is_empty() => (*value, parts::indices(p, &made)),
                    _ => return None,
                };
                (!along.is_empty()).then_some(Wish { made, value, along })
            })
            .collect();
        // Always in the same order, because what is remembered names a kernel by its rank.
        all.sort_by_key(|x| (x.value, x.along.clone(), matches!(x.made, Made::Whole(_))));
        all
    }

    /// The kernels that this plan uses and that do not serve for these sizes.
    pub(super) fn unfit(&self, plan: &Plan, room: &Room, given: &Given) -> Result<Option<usize>, Stop> {
        for item in &plan.items {
            if let Item::Part(part) = item
                && let Does::Kernel { rank, setting } = part.does
                && self.values_of(rank, setting, room, given)?.is_none()
            {
                return Ok(Some(rank));
            }
        }
        Ok(None)
    }

    /// What the description of this kernel says for the sizes of this run. None when it cannot do them.
    pub(super) fn values_of(&self, rank: usize, setting: u32, room: &Room, given: &Given) -> Result<Option<Arc<Accepted>>, Stop> {
        let (placed, used) = (&self.placed[rank], &self.used[rank]);
        let all = placed.sizes.iter().map(|&x| self.extent(x, room, given)).collect::<Result<Vec<u64>, Stop>>()?;
        let of = &used.kernel.known.of;
        let asking = (setting, all);
        let known = used.last.borrow().as_ref().filter(|x| x.0 == asking).map(|x| x.1.clone());
        let found = known.unwrap_or_else(|| {
            let found = used.accepts(setting, &asking.1).map(Arc::new);
            *used.last.borrow_mut() = Some((asking, found.clone()));
            found
        });
        let Some(accepted) = found else { return Ok(None) };
        // The kernel stays inside of the tables that its description has, so each table here has at least as many numbers.
        for ((name, table), &count) in of.order.iter().zip(&placed.tables).zip(&accepted.counts) {
            // A kernel can read what is not there when it has nothing to give.
            let is_for_nothing = count == Some(0) && of.tables[name].way == Way::Give;
            if is_for_nothing || count.is_none_or(|x| self.size_of(table, room, given).map_or(true, |y| x > y.0)) {
                return Ok(None);
            }
        }
        Ok(Some(accepted))
    }
}

impl Used {
    /// What the description says for these sizes alone, which are in the order of [`Placed::sizes`].
    fn accepts(&self, setting: u32, all: &[u64]) -> Option<Accepted> {
        let of = &self.kernel.known.of;
        let (sizes, rest) = all.split_at(of.sizes.len());
        let (named, rest) = rest.split_at(self.names.len());
        let (same, at_least) = rest.split_at(2 * self.same);
        if all.iter().any(|x| *x > u32::MAX as u64) || same.chunks(2).any(|x| x[0] != x[1]) || at_least.chunks(2).any(|x| x[0] < x[1]) {
            return None;
        }
        let sizes: Values = of.sizes.iter().zip(sizes).map(|(x, y)| (x.0.clone(), *y)).collect();
        let chosen = self.kernel.settings.get((setting as usize).checked_sub(1)?)?;
        let values = of.accepted_with(&sizes, chosen)?;
        if self.names.iter().zip(named).any(|(name, y)| values[name] != *y) {
            return None;
        }
        let groups = self.kernel.how.groups_for(&values)?;
        let counts = of.order.iter().map(|name| of.tables[name].sizes.iter().try_fold(1u64, |all, x| all.checked_mul(value(x, &values)?))).collect();
        Some(Accepted { values, groups, counts })
    }
}

/// The tables of the kernel as those of a plan, when each one has the format that the kernel reads or writes.
fn whole(p: &trognon_program::Program, wish: &Wish, kernel: &Arc<Compiled>, x: &place::Placed) -> Option<(Placed, Used)> {
    let (of, what) = (&kernel.known.of, &kernel.known.what);
    let table = |id: Id| match p.step(id) {
        Step::Given { .. } | Step::Constant { .. } => Table::Numbers(id),
        _ => Table::Made(Made::Whole(id)),
    };
    let mut tables = vec![];
    for name in &of.order {
        let mine = match what.tables.get(name) {
            Some(id) => table(*x.tables.get(id)?),
            None => Table::Made(wish.made.clone()),
        };
        let store = match of.tables[name].set {
            Set::Real(format) => Store::Real(format),
            Set::Natural => Store::Natural,
        };
        if parts::store_of(p, &mine) != store {
            return None;
        }
        tables.push(mine);
    }
    let mut sizes: Vec<Extent> = vec![];
    for (name, _) in &of.sizes {
        sizes.push(Extent::Of(*x.sizes.get(&what.sizes[name])?));
    }
    let names: Vec<(&String, Id)> = what.sizes.iter().filter_map(|(name, id)| Some((name, *x.sizes.get(id)?))).collect();
    sizes.extend(names.iter().map(|x| Extent::Of(x.1)));
    sizes.extend(x.same.iter().flat_map(|x| [Extent::Of(x.0), Extent::Of(x.1)]));
    let mut at_least = vec![];
    for (size, there) in &x.at_least {
        at_least.push((table(*there), names.iter().find(|x| x.1 == *size)?.0.clone()));
        let Step::ForAll { value, .. } = p.step(*there) else { return None };
        if p.known(*value).range.high > p.known(*size).range.low {
            sizes.extend([Extent::Of(*size), Extent::Largest(*value)]);
        }
    }
    let used = Used { kernel: kernel.clone(), names: names.into_iter().map(|x| x.0.clone()).collect(), same: x.same.len(), at_least, last: RefCell::default() };
    Some((Placed { order: x.orders.first().cloned().unwrap_or_default(), gives: wish.made.clone(), tables, sizes }, used))
}

/// Many keys are held at once, and each one is as long as the maths of a value.
fn short(key: &[u64]) -> u128 {
    let half = |seed: u64| {
        let mut all = std::hash::DefaultHasher::new();
        (seed, key).hash(&mut all);
        all.finish() as u128
    };
    half(0) << 64 | half(1)
}
fn cores() -> usize {
    std::thread::available_parallelism().map_or(1, |x| x.get())
}
/// Does this for each one, on every core, and gives what was found in the same order.
fn on_all_cores<T: Sync, R: Send>(all: &[T], with: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let next = std::sync::atomic::AtomicUsize::new(0);
    let one = || {
        let mut mine = vec![];
        while let Some((k, x)) = Some(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed)).and_then(|k| Some((k, all.get(k)?))) {
            mine.push((k, with(x)));
        }
        mine
    };
    let mut found: Vec<(usize, R)> = std::thread::scope(|scope| {
        let threads: Vec<_> = (0..cores().min(all.len())).map(|_| scope.spawn(one)).collect();
        threads.into_iter().flat_map(|x| x.join().unwrap_or_else(|x| std::panic::resume_unwind(x))).collect()
    });
    found.sort_by_key(|x| x.0);
    found.into_iter().map(|x| x.1).collect()
}

/// Whether indices and sizes alone say this place, without a number that a table holds.
fn is_counted(p: &trognon_program::Program, id: Id) -> bool {
    match p.step(id) {
        Step::Index { .. } | Step::Number(_) | Step::AtMost(_) => true,
        Step::One(..) | Step::Two(..) => p.step(id).uses().into_iter().all(|x| is_counted(p, x)),
        _ => false,
    }
}

/// This kernel there, when it reads inside of its tables whatever the program is given. What a table of the kernel is made of
/// is checked when the base makes it. The other places that the program reads are those of the kernel. When indices and sizes
/// say them, they are inside for all the sizes that the kernel accepts, and the plan compares these with the table before each
/// run. The others stay inside as long as the whole numbers in a table of the kernel are not too large, so this table gets a
/// limit.
fn guarded(p: &trognon_program::Program, is_always_inside: &[bool], value: Id, mut x: place::Placed, more: &mut More) -> Option<place::Placed> {
    let (mut left, mut seen, mut risky, mut met) = (vec![value], HashSet::new(), vec![], vec![]);
    while let Some(id) = left.pop() {
        if !seen.insert(id) {
            continue;
        }
        if let Some((table, _)) = x.from.iter().find(|y| *y.1 == id) {
            met.push((*table, id));
            continue;
        }
        // The kernel reads this table where it is. What the table is made of is checked when it is made.
        let as_it_is = |table: &Id| x.tables.iter().any(|(mine, there)| there == table && !x.from.contains_key(mine));
        if let Step::At { table, places } = p.step(id) {
            let is_read = as_it_is(table);
            if !is_always_inside[id.at()] && !(is_read && places.iter().all(|x| is_counted(p, *x))) {
                for (place, size) in places.iter().zip(&p.known(*table).sizes) {
                    let trognon_program::Size::Of(size) = size else { return None };
                    risky.push((*place, *size));
                }
            }
            if is_read {
                left.extend(places);
                continue;
            }
        }
        if !p.is_along_runs(id) {
            left.extend(p.step(id).uses());
        }
    }
    if risky.is_empty() {
        return Some(x);
    }
    met.retain(|x| p.known(x.1).kind == trognon_program::Kind::Whole);
    let [(table, step)] = met[..] else { return None };
    let is_enough = |most: u64| risky.iter().all(|x| p.is_inside(x.0, x.1, &[(step, trognon_program::Range::new(0.0, most as f64))]));
    // The largest one that is right. A number that a kernel reads has 32 bits.
    let (mut low, mut high) = (0, u32::MAX as u64);
    if !is_enough(low) {
        return None;
    }
    while low < high {
        let middle = (low + high).div_ceil(2);
        if is_enough(middle) { low = middle } else { high = middle - 1 }
    }
    let old = x.tables[&table];
    let new = more.at_most(old, &more.sizes_of(old)?, low);
    x.tables.insert(table, new);
    x.at_least.iter_mut().filter(|x| x.1 == old).for_each(|x| x.1 = new);
    Some(x)
}

/// The next groups to launch, from the one with this rank, and how many they are. The groups follow each other along the
/// first direction, then along the second one.
pub(super) fn next_groups(all: [u32; 3], first: u64, most: u64, limits: [u32; 3]) -> ([u32; 3], [u32; 3]) {
    let [x, y, _] = all.map(u64::from);
    let from = [first % x, first / x % y, first / (x * y)];
    let clamp = |k: usize, count: u64| count.min(all[k] as u64 - from[k]).min(limits[k] as u64).max(1);
    let is_line = from[0] == 0 && most >= x && x <= limits[0] as u64;
    let is_plane = is_line && from[1] == 0 && most >= x * y && y <= limits[1] as u64;
    let count = [clamp(0, most), if is_line { clamp(1, most / x) } else { 1 }, if is_plane { clamp(2, most / (x * y)) } else { 1 }];
    (from.map(|x| x as u32), count.map(|x| x as u32))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A kernel takes rows of a table of 8 rows, whose numbers are in a table that the program is given. Gives the program with
    /// the tables that were added, the table of these numbers, and the one that the kernel reads in its place. `is_kept` says
    /// that the program itself only reads the rows that are there.
    fn rows_of_a_kernel(is_kept: bool) -> (trognon_program::Program, Id, Option<Id>) {
        let mut w = trognon_program::Writing::new();
        let [count, eight, four, zero] = [32.0, 8.0, 4.0, 0.0].map(|x| w.number(x));
        let given = w.given(trognon_program::Set::Natural, &[count]);
        let table = w.given(trognon_program::Set::Real(trognon_program::Format::Real32), &[eight, four]);
        let (i, k) = (w.within(count), w.within(four));
        let (rows, row) = if is_kept {
            // Whatever is given, the rest of its division by 8 is one of the rows.
            let there = w.read(given, &[i]);
            let part = w.two(trognon_program::Two::Divide, there, eight);
            let part = w.one(trognon_program::One::Floor, part);
            let part = w.two(trognon_program::Two::Multiply, eight, part);
            let rest = w.two(trognon_program::Two::Subtract, there, part);
            let rows = w.for_all(rest, &[i]);
            (rows, rest)
        } else {
            (given, w.read(given, &[i]))
        };
        let read = w.read(table, &[row, k]);
        let before = w.before(k, zero);
        let next = w.two(trognon_program::Two::Add, before, read);
        w.next(before, next);
        let value = w.last(before);
        w.for_all(value, &[i]);
        let p = w.end().unwrap();
        let mut more = More::new(&p);
        let of_kernel = Id(0);
        let x = place::Placed { sizes: Default::default(), tables: [(of_kernel, rows)].into(), from: [(of_kernel, row)].into(), same: vec![], at_least: vec![], orders: vec![] };
        let found = guarded(&p, &p.is_always_inside(), value, x, &mut more).map(|x| x.tables[&of_kernel]);
        (more.writing.end().unwrap(), rows, found)
    }

    /// The code of a kernel does not look at its places, so what tells it which rows to read is looked at before (ADR 0053).
    #[test]
    fn the_rows_that_a_kernel_takes_are_looked_at() {
        let (p, rows, found) = rows_of_a_kernel(false);
        let found = found.expect("the kernel can serve");
        assert_ne!(found, rows, "nothing looks at the numbers of the rows");
        // Each number is read again in a table that has as many places as there are rows, so a larger one is a fault.
        let Step::ForAll { value, .. } = p.step(found) else { panic!("it is a table that Trognon makes") };
        let Step::At { table, places } = p.step(*value) else { panic!("its numbers are read again") };
        let [trognon_program::Size::Of(size)] = p.known(*table).sizes[..] else { panic!("it has one size") };
        assert!(matches!(p.step(size), Step::Number(x) if *x == 8.0), "a row that is not there is accepted, or one that is there is refused");
        assert!(matches!(p.step(places[0]), Step::At { table, .. } if *table == rows));

        // Nothing is added where the program already keeps them inside.
        let (_, rows, found) = rows_of_a_kernel(true);
        assert_eq!(found, Some(rows));
    }

    #[test]
    fn every_group_is_launched_once() {
        for all in [[1, 1, 1], [7, 1, 1], [3, 5, 1], [4, 3, 5], [1, 6, 4]] {
            for most in [1, 2, 3, 5, 8, 12, 100] {
                for limits in [[100; 3], [2, 100, 100], [100, 2, 3]] {
                    let mut seen = HashSet::new();
                    let (mut first, count) = (0, all.iter().map(|x| *x as u64).product::<u64>());
                    while first < count {
                        let (from, many) = next_groups(all, first, most, limits);
                        assert!((0..3).all(|k| many[k] <= limits[k]) && many.iter().map(|x| *x as u64).product::<u64>() <= most);
                        for z in 0..many[2] {
                            for y in 0..many[1] {
                                for x in 0..many[0] {
                                    let at = [from[0] + x, from[1] + y, from[2] + z];
                                    assert!((0..3).all(|k| at[k] < all[k]) && seen.insert(at), "{all:?} {most} {limits:?} {at:?}");
                                }
                            }
                        }
                        first += many.iter().map(|x| *x as u64).product::<u64>();
                    }
                    assert_eq!(seen.len() as u64, count);
                }
            }
        }
    }
}
