//! Puts the kernels in the program, and says whether one serves for the sizes of a run.

use super::{Extent, Given, Made, Plan, Room, Sequential, Stop, Table, Written, first_choice};
use crate::runtime::plan::kernels::{Compiled, MOST};
use std::{collections::HashSet, sync::Arc};
use crate::runtime::assembler::{
    description::{Values, Way, value},
    parts::{self, Does, Item, Kernels, Parts, Placed, Store},
};
use crate::runtime::ir::{
    place::{self, More, Search, Wanted},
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
}

/// A table of the program that a kernel could make.
struct Wish {
    made: Made,
    value: Id,
    along: Vec<Id>,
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
        let (mut more, mut found) = (More::new(p), vec![]);
        for wish in &wishes {
            let mut search = Search::new(p, vec![Wanted { value: wish.value, along: &wish.along }], &rules, MOST);
            for kernel in &usable {
                for guide in &kernel.known.guides {
                    let all = kernel.known.with(|of| search.places(of, guide, &mut more));
                    found.extend(all.into_iter().map(|x| (wish, *kernel, x)));
                }
            }
        }
        let Ok(program) = more.writing.end() else {
            debug_assert!(false, "the tables of a kernel are made of pieces of a right program");
            return;
        };
        let fails = parts::can_fail(&program);
        let (mut placed, mut used): (Vec<Placed>, Vec<Used>) = (vec![], vec![]);
        for (wish, kernel, x) in found {
            let is_right = |id: &Id| match program.step(*id) {
                Step::ForAll { value, .. } => !fails[value.at()],
                _ => true,
            };
            if !x.tables.values().all(is_right) {
                continue;
            }
            if let Some((mine, how)) = whole(&program, wish, kernel, &x)
                // Two kernels can do the same calculation, and only their times tell them apart.
                && !placed.iter().zip(&used).any(|x| *x.0 == mine && x.1.kernel.content == kernel.content)
            {
                placed.push(mine);
                used.push(how);
            }
        }
        (self.program, self.placed, self.used, self.written) = (program, placed, used, Written::default());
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
        let x = place::Placed { sizes: what.sizes.values().map(itself).collect(), tables: what.tables.values().map(itself).collect(), same: vec![], at_least: vec![] };
        let wish = Wish { made: Made::Whole(result.all), value: result.value, along: result.along.clone() };
        let Some((placed, used)) = whole(&self.program, &wish, kernel, &x) else { return false };
        (self.placed, self.used, self.written) = (vec![placed], vec![used], Written::default());
        true
    }

    /// The tables of the program, and the values that could have one, where nothing can be read outside.
    fn wishes(&mut self) -> Vec<Wish> {
        let p = &self.program;
        let fails = parts::can_fail(p);
        let mut all: Vec<Made> = vec![];
        for id in p.ids().filter(|x| !p.known(*x).sizes.is_empty() && !matches!(p.step(*x), Step::Given { .. } | Step::Constant { .. } | Step::Before { .. })) {
            // What the base cannot do yet, a kernel is not asked for.
            let Ok(Parts { made, choices, .. }) = Parts::new(p, &[Made::Whole(id)], &first_choice, Kernels::NONE, &mut self.written) else { continue };
            let once = |id: &Id| if p.known(*id).sizes.is_empty() { Made::Once { value: *id, conditions: vec![], fixed: vec![] } } else { Made::Whole(*id) };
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
                    Made::Once { value, conditions, fixed } if conditions.is_empty() && fixed.is_empty() => (*value, parts::indices(p, &made)),
                    _ => return None,
                };
                (!along.is_empty() && !fails[value.at()]).then_some(Wish { made, value, along })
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

    /// The value of everything that the description of this kernel names. None when it cannot do these sizes.
    pub(super) fn values_of(&self, rank: usize, setting: u32, room: &Room, given: &Given) -> Result<Option<Values>, Stop> {
        let (placed, used) = (&self.placed[rank], &self.used[rank]);
        let all = placed.sizes.iter().map(|&x| self.extent(x, room, given)).collect::<Result<Vec<u64>, Stop>>()?;
        let of = &used.kernel.known.of;
        let (sizes, rest) = all.split_at(of.sizes.len());
        let (named, rest) = rest.split_at(used.names.len());
        let (same, at_least) = rest.split_at(2 * used.same);
        if all.iter().any(|x| *x > u32::MAX as u64) || same.chunks(2).any(|x| x[0] != x[1]) || at_least.chunks(2).any(|x| x[0] < x[1]) {
            return Ok(None);
        }
        let sizes: Values = of.sizes.iter().zip(sizes).map(|(x, y)| (x.0.clone(), *y)).collect();
        let Some(chosen) = (setting as usize).checked_sub(1).and_then(|k| used.kernel.settings.get(k)) else { return Ok(None) };
        let values = of.accepted_with(&sizes, chosen);
        let Some(values) = values.filter(|x| used.names.iter().zip(named).all(|(name, y)| x[name] == *y) && used.kernel.how.groups_for(x).is_some()) else { return Ok(None) };
        // The kernel stays inside of the tables that its description has, so each table here has at least as many numbers.
        for (name, table) in of.order.iter().zip(&placed.tables) {
            let count = of.tables[name].sizes.iter().try_fold(1u64, |all, x| all.checked_mul(value(x, &values)?));
            // A kernel can read what is not there when it has nothing to give.
            let is_for_nothing = count == Some(0) && of.tables[name].way == Way::Give;
            if is_for_nothing || count.is_none_or(|x| self.size_of(table, room, given).map_or(true, |y| x > y.0)) {
                return Ok(None);
            }
        }
        Ok(Some(values))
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
    let used = Used { kernel: kernel.clone(), names: names.into_iter().map(|x| x.0.clone()).collect(), same: x.same.len(), at_least };
    Some((Placed { gives: wish.made.clone(), tables, sizes }, used))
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
