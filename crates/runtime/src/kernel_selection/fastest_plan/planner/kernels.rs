//! Puts the kernels in the program, and says whether one serves for the sizes of a run.

use super::{Extent, Given, Made, Room, Planner, Stop, Table, Written};
use crate::kernel_selection::fastest_plan::cases::encoded;
use crate::kernel_selection::fastest_plan::kernels::{Compiled, MOST};
use std::{collections::{HashMap, HashSet}, sync::Arc};
use crate::kernel_selection::kernel_descriptions::{Values, Way, sizes::size};
use crate::kernel_selection::basic_operations::parts::{self, Does, Item, Origins, Parts, Placed, Store};
use crate::kernel_selection::matching::guide::Guide;
use crate::kernel_selection::requests::KernelWork;
use crate::kernel_selection::matching::place::{self, More, Searches, Wanted};
use crate::kernel_selection::matching::rules::rules;
use trognon_user_program::{Id, Inside, Set, Size, Step};

/// What has to be true for a kernel to serve, beside what [`Placed`] says. Its values are in [`Placed::sizes`], one after the
/// other: the sizes of the kernel, those that `names` names, both sides of each pair that has to be the same, then pairs of a
/// size and of the largest number of a table, which must not be over it.
pub(super) struct Used {
    pub kernel: Arc<Compiled>,
    names: Vec<String>,
    same: usize,
    /// Each table whose numbers say how far the kernel goes, and the size that they never go over.
    pub at_least: Vec<(Table, String)>,
    /// The kernel, its guide and the rank of this place among those that they found. Two values that ask the same question have
    /// the same answers.
    pub answer: (usize, usize, usize),
}

/// What the description of a kernel says for sizes that it accepts.
pub(super) struct Accepted {
    /// The value of everything that it names, with what the kernel needs.
    pub work: KernelWork,
    /// How many pieces there are, and whether one launch can do them all.
    pub count: u64,
    pub is_one: bool,
}

/// A table of the program that a kernel could make.
#[derive(Clone)]
struct Wish {
    made: Made,
    value: Id,
    along: Vec<Id>,
}

impl Planner {
    /// Finds every place of the program where one of these kernels fits (ADR 0060). It is called before the first run.
    pub async fn use_kernels(&mut self, kernels: &[Arc<Compiled>]) {
        // A table that is changed in place, or several tables made at once, have no place in a plan yet.
        let usable: Vec<&Arc<Compiled>> = kernels.iter().filter(|x| x.known.what.results.len() == 1 && x.known.of.tables.values().all(|x| x.way != Way::Change)).collect();
        if usable.is_empty() {
            return;
        }
        let wishes = self.wishes();
        let (p, rules) = (&self.program, rules());
        let reach = Guide::reach(usable.iter().flat_map(|x| &x.known.guides), MOST);
        let (mut more, mut found) = (More::new(p), vec![]);
        let mut searches = Searches::new(p, &rules, reach);
        let mut questions: HashMap<Id, Vec<usize>> = HashMap::new();
        for wish in &wishes {
            let wanted = Wanted { value: wish.value, along: &wish.along, has_any_order: matches!(wish.made, Made::Once { .. }) };
            let (question, search) = searches.of(vec![wanted]);
            questions.entry(wish.value).or_default().push(question);
            for (n, kernel) in usable.iter().enumerate() {
                for (g, guide) in kernel.known.guides.iter().enumerate() {
                    let all = kernel.known.with(|of| search.places(of, guide, &mut more));
                    found.extend(all.into_iter().enumerate().filter_map(|(k, x)| Some((wish, *kernel, guarded(p, wish.value, x, &mut more)?, (n, g, k)))));
                }
            }
        }
        let Ok(program) = more.writing.end() else {
            debug_assert!(false, "the tables of a kernel are made of pieces of a right program");
            return;
        };
        let (mut placed, mut used): (Vec<Placed>, Vec<Used>) = (vec![], vec![]);
        for (wish, kernel, x, answer) in found {
            // A table that the kernel knows by heart is a constant with exactly these numbers.
            let mut is_known = true;
            for (name, id) in &kernel.known.what.tables {
                let table = &kernel.known.of.tables[name];
                let Some(numbers) = &table.numbers else { continue };
                let there = x.tables.get(id).filter(|x| matches!(program.step(**x), Step::Constant { set, .. } if *set == table.set));
                is_known &= match there {
                    Some(x) => self.asks.is_constant(*x, encoded(table.set, numbers)).await,
                    None => false,
                };
            }
            if !is_known {
                continue;
            }
            if let Some((mine, how)) = whole(&program, wish, kernel, &x, answer)
                // Two kernels can do the same calculation, and only their times tell them apart.
                && !placed.iter().zip(&used).any(|x| *x.0 == mine && x.1.kernel.content == kernel.content)
            {
                placed.push(mine);
                used.push(how);
            }
        }
        (self.program, self.placed, self.used, self.questions, self.written) = (program, placed, used, questions, Written::default());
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
        let Some((placed, used)) = whole(&self.program, &wish, kernel, &x, (0, 0, 0)) else { return false };
        (self.placed, self.used, self.written) = (vec![placed], vec![used], Written::default());
        true
    }

    /// The tables of the program, and the values that could have one.
    fn wishes(&mut self) -> Vec<Wish> {
        let p = &self.program;
        let mut all: Vec<Made> = vec![];
        // A table that depends on an index around it is never made whole.
        for id in p.ids().filter(|x| !p.known(*x).sizes.is_empty() && p.known(*x).free.is_empty() && !matches!(p.step(*x), Step::Given { .. } | Step::Constant { .. } | Step::Before { .. })) {
            // What the base cannot do yet, a kernel is not asked for.
            let Ok(Parts { made, choices, .. }) = Parts::new(p, &[Made::Whole(id)], Origins::FIRST, &mut self.written) else { continue };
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

    /// Asks the kernels of these items whether they serve for the sizes of this run, and keeps what they answer. It fails with
    /// the first one that does not.
    pub(super) async fn accept(&self, items: &[Item], room: &mut Room, given: &Given) -> Result<(), Stop> {
        for item in items {
            let Item::Part(part) = item else { continue };
            let Does::Kernel { rank, setting, next } = &part.does else { continue };
            // A kernel says a place in 32 bits to what comes next.
            let is_said = next.is_none() || self.size_of(&Table::Made(self.placed[*rank].gives.clone()), room, given)?.0 <= u32::MAX as u64 + 1;
            let accepted = if is_said { self.values_of(*rank, *setting, room, given).await? } else { None };
            room.accepted.insert((*rank, *setting), accepted.ok_or(Stop::Unfit(*rank))?);
        }
        Ok(())
    }

    /// What the description of this kernel says for the sizes of this run. None when it cannot do them.
    async fn values_of(&self, rank: usize, setting: u32, room: &Room, given: &Given) -> Result<Option<Accepted>, Stop> {
        let (placed, used) = (&self.placed[rank], &self.used[rank]);
        let all = placed.sizes.iter().map(|&x| self.extent(x, room, given)).collect::<Result<Vec<u64>, Stop>>()?;
        let of = &used.kernel.known.of;
        let Some((values, counts)) = used.accepts(setting, &all) else { return Ok(None) };
        // The kernel stays inside of the tables that its description has, so each table here has at least as many numbers.
        for ((name, table), &count) in of.order.iter().zip(&placed.tables).zip(&counts) {
            // A kernel can read what is not there when it has nothing to give.
            let is_for_nothing = count == Some(0) && of.tables[name].way == Way::Give;
            if is_for_nothing || count.is_none_or(|x| self.size_of(table, room, given).map_or(true, |y| x > y.0)) {
                return Ok(None);
            }
        }
        let work = KernelWork { needs: of.needs.clone(), values: Arc::new(values) };
        Ok(self.asks.pieces(work.clone()).await.map(|(count, is_one)| Accepted { work, count, is_one }))
    }
}

impl Used {
    /// What the description says for these sizes alone, which are in the order of [`Placed::sizes`]: the value of everything that it
    /// names, and how many numbers each table has at least, or None when nobody can say it.
    fn accepts(&self, setting: u32, all: &[u64]) -> Option<(Values, Vec<Option<u64>>)> {
        let of = &self.kernel.known.of;
        let (sizes, rest) = all.split_at(of.sizes.len());
        let (named, rest) = rest.split_at(self.names.len());
        let (same, at_least) = rest.split_at(2 * self.same);
        if all.iter().any(|x| *x > u32::MAX as u64) || same.chunks(2).any(|x| x[0] != x[1]) || at_least.chunks(2).any(|x| x[0] < x[1]) {
            return None;
        }
        let sizes: Values = of.sizes.iter().zip(sizes).map(|(x, y)| (x.clone(), *y)).collect();
        let chosen = self.kernel.settings.get((setting as usize).checked_sub(1)?)?;
        let values = of.accepted_with(&sizes, chosen)?;
        if self.names.iter().zip(named).any(|(name, y)| values[name] != *y) {
            return None;
        }
        let counts = of.order.iter().map(|name| of.tables[name].sizes.iter().try_fold(1u64, |all, x| all.checked_mul(size(x, &values).ok()?))).collect();
        Some((values, counts))
    }
}

/// The tables of the kernel as those of a plan, when each one has the format that the kernel reads or writes.
fn whole(p: &trognon_user_program::Program, wish: &Wish, kernel: &Arc<Compiled>, x: &place::Placed, answer: (usize, usize, usize)) -> Option<(Placed, Used)> {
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
    for name in &of.sizes {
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
    let used = Used { kernel: kernel.clone(), names: names.into_iter().map(|x| x.0.clone()).collect(), same: x.same.len(), at_least, answer };
    Some((Placed { order: x.orders.first().cloned().unwrap_or_default(), gives: wish.made.clone(), tables, sizes }, used))
}

/// This kernel there, when it reads inside of its tables whatever the program is given. What a table of the kernel is made of
/// is checked when the base makes it. The other places that the program reads are those of the kernel, and they stay inside
/// as long as the whole numbers in a table of the kernel are not too large, so this table gets a limit.
fn guarded(p: &trognon_user_program::Program, value: Id, mut x: place::Placed, more: &mut More) -> Option<place::Placed> {
    let (mut left, mut seen, mut risky, mut met) = (vec![value], HashSet::new(), vec![], vec![]);
    while let Some(id) = left.pop() {
        if !seen.insert(id) {
            continue;
        }
        if let Some((table, _)) = x.from.iter().find(|y| *y.1 == id) {
            met.push((*table, id));
            continue;
        }
        if let Step::At { table, places } = p.step(id) {
            for ((place, size), _) in places.iter().zip(&p.known(*table).sizes).zip(p.inside(id)).filter(|x| *x.1 == Inside::Unsure) {
                let Size::Of(size) = size else { return None };
                risky.push((*place, *size));
            }
        }
        if !p.is_along_runs(id) {
            left.extend(p.step(id).uses());
        }
    }
    if risky.is_empty() {
        return Some(x);
    }
    met.retain(|x| p.known(x.1).kind == trognon_user_program::Kind::Whole);
    let [(table, step)] = met[..] else { return None };
    let is_enough = |most: u64| risky.iter().all(|x| p.is_inside(x.0, x.1, &[(p.known(step).written, trognon_user_program::Range::new(0.0, most as f64))]));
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

#[cfg(test)]
mod tests {
    use super::*;

    /// A kernel takes rows of a table of 8 rows, whose numbers are in a table that the program is given. Gives the program with
    /// the tables that were added, the table of these numbers, and the one that the kernel reads in its place. `is_kept` says
    /// that the program itself only reads the rows that are there.
    fn rows_of_a_kernel(is_kept: bool) -> (trognon_user_program::Program, Id, Option<Id>) {
        let mut w = trognon_user_program::Writing::new();
        let [count, eight, four, zero] = [32.0, 8.0, 4.0, 0.0].map(|x| w.number(x));
        let given = w.given(trognon_user_program::Set::Natural, &[count]);
        let table = w.given(trognon_user_program::Set::Real(trognon_user_program::Format::Real32), &[eight, four]);
        let (i, k) = (w.within(count), w.within(four));
        let (rows, row) = if is_kept {
            // Whatever is given, the rest of its division by 8 is one of the rows.
            let there = w.read(given, &[i]);
            let part = w.two(trognon_user_program::Two::Divide, there, eight);
            let part = w.one(trognon_user_program::One::Floor, part);
            let part = w.two(trognon_user_program::Two::Multiply, eight, part);
            let rest = w.two(trognon_user_program::Two::Subtract, there, part);
            let rows = w.for_all(rest, &[i]);
            (rows, rest)
        } else {
            (given, w.read(given, &[i]))
        };
        let read = w.read(table, &[row, k]);
        let before = w.before(k, zero);
        let next = w.two(trognon_user_program::Two::Add, before, read);
        w.next(before, next);
        let value = w.last(before);
        w.for_all(value, &[i]);
        let p = w.end().unwrap();
        let mut more = More::new(&p);
        let of_kernel = Id(0);
        let x = place::Placed { sizes: Default::default(), tables: [(of_kernel, rows)].into(), from: [(of_kernel, row)].into(), same: vec![], at_least: vec![], orders: vec![] };
        let found = guarded(&p, value, x, &mut more).map(|x| x.tables[&of_kernel]);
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
        let [trognon_user_program::Size::Of(size)] = p.known(*table).sizes[..] else { panic!("it has one size") };
        assert!(matches!(p.step(size), Step::Number(x) if *x == 8.0), "a row that is not there is accepted, or one that is there is refused");
        assert!(matches!(p.step(places[0]), Step::At { table, .. } if *table == rows));

        // Nothing is added where the program already keeps them inside.
        let (_, rows, found) = rows_of_a_kernel(true);
        assert_eq!(found, Some(rows));
    }
}
