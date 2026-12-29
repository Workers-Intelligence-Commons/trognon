//! Searches the fastest ways of a large program part by part (ADR 0062).
//!
//! The time of a plan is the sum of its parts, and the tables that a person wrote are in every plan. So what is chosen inside
//! of one of them changes nothing in the others, and each one can be searched alone. The time of a search then follows the
//! size of the program, and not its square.
//!
//! What this does not see: a kernel never reads outside of a table, so the tables that read its own have less to check. This
//! time counts for them, and not for the choice of the kernel.

use super::{Choice, Made, Sequential, Stop, Table, Ways, trial::{Try, Whole, is_small}, value_of};
use crate::runtime::assembler::parts::Elsewhere;
use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    sync::Arc,
};
use trognon_program::Id;

/// Tables whose ways are chosen together.
#[derive(Default)]
struct Group {
    tables: HashSet<Made>,
    /// Those that every plan makes.
    wanted: Vec<Made>,
    /// Which choices are theirs.
    ways: Vec<usize>,
    /// The tables of other groups that they read.
    reads: HashSet<Made>,
}

/// The groups of a program, and whether each table can have faults in the first plan.
#[derive(Default)]
pub(super) struct Apart {
    /// Those that share nothing, then each table that can leave the plan with those that read it.
    groups: Vec<Group>,
    /// How many share nothing.
    alone: usize,
    readers: HashMap<Made, Vec<usize>>,
    /// The tables that kernels of several groups need and that the first plan does not make, whether each one can have
    /// faults, and these groups.
    shared: Vec<(Made, bool, Vec<usize>)>,
    made: Arc<HashMap<Made, bool>>,
}

/// The ways of the present plan, how much longer the other way of each value takes, and the tables that are there.
#[derive(Clone)]
struct Now {
    ways: Ways,
    more: Vec<f64>,
    there: Arc<HashMap<Made, bool>>,
}

/// What has to stay together: each one leads to another of the same set, or to itself.
struct Sets(Vec<usize>);

impl Sets {
    fn of(&mut self, mut k: usize) -> usize {
        while self.0[k] != k {
            self.0[k] = self.0[self.0[k]];
            k = self.0[k];
        }
        k
    }
    fn join(&mut self, a: usize, b: usize) {
        let (a, b) = (self.of(a), self.of(b));
        self.0[a.max(b)] = a.min(b);
    }
}

impl Sequential {
    /// The groups of a program, from its first plan.
    pub(super) fn apart(&mut self, all: &[Made], ways: &Ways) -> Result<Apart, Stop> {
        let first = self.write(all, ways)?;
        let mut tables: Vec<Made> = vec![];
        let mut rank: HashMap<Made, usize> = HashMap::new();
        for (made, _) in first.used.iter().flat_map(|x| &x.makes) {
            rank.entry(made.clone()).or_insert_with(|| {
                tables.push(made.clone());
                tables.len() - 1
            });
        }
        let count = tables.len();
        let mut sets = Sets((0..count + ways.len()).collect());
        let choice: HashMap<Id, usize> = ways.iter().enumerate().filter_map(|(k, x)| if let Choice::Table(id) = x.0 { Some((id, count + k)) } else { None }).collect();
        // Which tables hold each value to choose, and which ones read each table.
        let mut inside: HashMap<Id, Vec<usize>> = HashMap::new();
        let mut reads: Vec<HashSet<usize>> = vec![HashSet::new(); count];
        let mut readers = reads.clone();
        for piece in &first.used {
            let mine: Vec<usize> = piece.makes.iter().map(|x| rank[&x.0]).collect();
            let Some(&one) = mine.first() else { continue };
            mine.iter().for_each(|x| sets.join(one, *x));
            for (id, ..) in &piece.choices {
                inside.entry(*id).or_default().push(one);
                choice.get(id).into_iter().for_each(|x| sets.join(one, *x));
            }
            for read in piece.needs.iter().filter_map(|x| rank.get(&x.0)) {
                reads[one].insert(*read);
                readers[*read].insert(one);
            }
            // Its code is not the same when this table comes before it.
            piece.seen.iter().filter(|x| !x.1).filter_map(|x| rank.get(&x.0)).for_each(|x| sets.join(one, *x));
        }
        // A table that depends on a choice is not in every plan.
        let is_chosen: Vec<bool> = tables.iter().map(|x| !all.contains(x) && !matches!(x, Made::Whole(id) if !choice.contains_key(id))).collect();
        // Without its table, such a value is calculated in what reads it, which then reads what it reads.
        let across = |from: usize, next: &[HashSet<usize>]| {
            let (mut found, mut seen, mut left) = (HashSet::new(), HashSet::from([from]), vec![from]);
            while let Some(k) = left.pop() {
                for &k in next[k].iter().filter(|k| seen.insert(**k)) {
                    if is_chosen[k] {
                        left.push(k);
                    } else {
                        found.insert(k);
                    }
                }
            }
            found
        };
        for k in (0..count).filter(|k| is_chosen[*k]) {
            readers[k].iter().for_each(|x| sets.join(k, *x));
        }
        let always: Vec<HashSet<usize>> = (0..count).map(|k| across(k, &reads)).collect();
        let above: Vec<HashSet<usize>> = (0..count).map(|k| across(k, &readers)).collect();

        let mut kernels: HashMap<usize, Vec<usize>> = HashMap::new();
        for (k, (choice, _)) in ways.iter().enumerate() {
            let Choice::Kernel(kernel) = choice else { continue };
            let gives = &self.placed[*kernel].gives;
            let owners = rank.get(gives).map(|x| vec![*x]).or_else(|| inside.get(&value_of(gives)?).cloned()).unwrap_or_default();
            owners.iter().for_each(|x| sets.join(*x, count + k));
            let owners: HashSet<usize> = owners.into_iter().flat_map(|x| if is_chosen[x] { above[x].clone() } else { [x].into() }).collect();
            owners.into_iter().for_each(|x| kernels.entry(x).or_default().push(k));
        }
        // What a kernel reads can be new, and what it does not read can be of no use any more.
        let chosen: HashSet<Made> = tables.iter().zip(&is_chosen).filter(|x| *x.1).map(|x| x.0.clone()).collect();
        let known: HashMap<Made, bool> = first.made.iter().filter(|x| rank.contains_key(x.0)).map(|x| (x.0.clone(), *x.1)).collect();
        let known = Arc::new(known);
        let mut new: BTreeMap<usize, (Made, bool, Vec<usize>)> = BTreeMap::new();
        let mut rank_of_new: HashMap<Made, usize> = HashMap::new();
        let mut unread: Vec<HashSet<usize>> = vec![HashSet::new(); count];
        let kernels: BTreeMap<usize, Vec<usize>> = kernels.into_iter().collect();
        for (&owner, kernels) in &kernels {
            let each = kernels.iter().map(|k| vec![*k]);
            for some in each.chain((kernels.len() > 1).then(|| kernels.clone())) {
                let mut ways: Ways = ways.iter().map(|x| if matches!(x.0, Choice::Kernel(_)) { (x.0, 0) } else { *x }).collect();
                some.iter().for_each(|k| ways[*k].1 = 1);
                self.written.elsewhere = Elsewhere { all: known.clone(), but: chosen.iter().chain([&tables[owner]]).cloned().collect() };
                let found = self.write(&tables[owner..=owner], &ways);
                self.written.elsewhere = Elsewhere::default();
                // A plan that cannot be written is never taken.
                let Ok(found) = found else { continue };
                let read: HashSet<usize> = found.used.iter().flat_map(|x| &x.needs).filter_map(|x| rank.get(&x.0.in_any_order())).copied().collect();
                unread[owner].extend(always[owner].difference(&read));
                for piece in &found.used {
                    piece.choices.iter().filter_map(|x| choice.get(&x.0)).for_each(|x| sets.join(owner, *x));
                    for (made, can_fail) in piece.makes.iter().filter(|x| !rank.contains_key(&x.0.in_any_order())) {
                        let next = rank_of_new.len();
                        let k = *rank_of_new.entry(made.clone()).or_insert(next);
                        new.entry(k).or_insert_with(|| (made.clone(), *can_fail, vec![])).2.push(owner);
                    }
                }
            }
        }
        // A table that all its readers can stop reading leaves with them.
        let mut can_leave = vec![false; count];
        loop {
            let leaves = |k: &usize| !is_chosen[*k] && !can_leave[*k] && !all.contains(&tables[*k]) && !above[*k].is_empty() && above[*k].iter().all(|x| can_leave[*x] || unread[*x].contains(k));
            let leaving: Vec<usize> = (0..count).filter(leaves).collect();
            if leaving.is_empty() {
                break;
            }
            leaving.into_iter().for_each(|k| can_leave[k] = true);
        }
        let mut groups: BTreeMap<usize, Group> = BTreeMap::new();
        for k in 0..ways.len() {
            groups.entry(sets.of(count + k)).or_default().ways.push(k);
        }
        for (k, table) in tables.iter().enumerate() {
            let Some(group) = groups.get_mut(&sets.of(k)) else { continue };
            group.tables.insert(table.clone());
            group.reads.extend(reads[k].iter().map(|x| tables[*x].clone()));
            if !is_chosen[k] {
                group.wanted.push(table.clone());
            }
        }
        // Then each table that can leave, with those that have to leave it.
        let mut together: Vec<Group> = vec![];
        for k in (0..count).filter(|k| can_leave[*k]) {
            let some: BTreeSet<usize> = above[k].iter().chain([&k]).map(|x| sets.of(*x)).collect();
            let mut all = Group::default();
            for one in some.iter().filter_map(|x| groups.get(x)) {
                all.tables.extend(one.tables.iter().cloned());
                all.reads.extend(one.reads.iter().cloned());
                all.wanted.extend(one.wanted.iter().filter(|x| **x != tables[k]).cloned());
                all.ways.extend(&one.ways);
            }
            // A table without a choice is in no group.
            all.tables.insert(tables[k].clone());
            all.reads.extend(reads[k].iter().map(|x| tables[*x].clone()));
            all.ways.sort_unstable();
            together.push(all);
        }
        let alone = groups.len();
        let at: HashMap<usize, usize> = groups.keys().enumerate().map(|(k, x)| (*x, k)).collect();
        let shared = new.into_values().map(|(made, can_fail, owners)| {
            let users: BTreeSet<usize> = owners.into_iter().filter_map(|x| at.get(&sets.of(x)).copied()).collect();
            (made, can_fail, users.into_iter().collect::<Vec<usize>>())
        });
        let shared: Vec<_> = shared.filter(|x| x.2.len() > 1).collect();
        let mut groups: Vec<Group> = groups.into_values().chain(together).collect();
        let mut readers: HashMap<Made, Vec<usize>> = HashMap::new();
        for group in &mut groups {
            group.reads.retain(|x| !group.tables.contains(x));
        }
        for (k, group) in groups.iter().enumerate() {
            group.reads.iter().for_each(|x| readers.entry(x.clone()).or_default().push(k));
        }
        Ok(Apart { groups, alone, readers, shared, made: known })
    }

    /// The same as `search`, part by part. The search on the whole program comes after only when nothing that was
    /// found can be taken.
    pub(super) fn search_apart(&mut self, apart: &Apart, first: &Ways, near: &Ways, x: &mut Try, all: &[Made], most: &mut u64) -> Result<Option<Ways>, Stop> {
        if apart.groups.len() < 2 {
            return Ok(self.search(first, near, x, all, most)?.map(|x| x.0));
        }
        // The tables of the present plan. It starts from the first one, so every group begins with its first ways. What several
        // groups could share counts as there, and the whole plan says if it is worth its time.
        let mut now = Now { ways: first.clone(), more: vec![f64::INFINITY; first.len()], there: apart.made.clone() };
        Arc::make_mut(&mut now.there).extend(apart.shared.iter().map(|x| (x.0.clone(), x.1)));
        let mut waiting: BTreeSet<usize> = (0..apart.groups.len()).collect();
        let mut best: Option<(Now, f64)> = None;
        while !waiting.is_empty() {
            let mut next = BTreeSet::new();
            while let Some(k) = waiting.pop_first() {
                let from = if best.is_none() && k < apart.alone { near } else { &now.ways }.clone();
                let Some(changed) = self.search_group(apart, k, first, &from, x, &mut now)? else { return Ok(self.search(first, near, x, all, most)?.map(|x| x.0)) };
                next.extend(changed.into_iter().filter(|x| !waiting.contains(x)));
            }
            let Some((Some(time), _)) = self.total(all, &now.ways, x, f64::INFINITY)? else { break };
            if best.as_ref().is_some_and(|x| x.1 <= time) {
                break;
            }
            // What nothing took is not there.
            let made = self.write(all, &now.ways)?.made;
            let there = Arc::make_mut(&mut now.there);
            for (table, ..) in apart.shared.iter().filter(|x| !made.contains_key(&x.0)) {
                there.remove(table);
            }
            best = Some((now.clone(), time));
            waiting = next;
        }
        for (table, _, users) in &apart.shared {
            let Some((kept, time)) = best.as_ref().filter(|x| x.0.there.contains_key(table)) else { continue };
            let (mut now, time) = (kept.clone(), *time);
            Arc::make_mut(&mut now.there).remove(table);
            let mut is_worth = false;
            for &k in users {
                let from = now.ways.clone();
                if self.search_group(apart, k, first, &from, x, &mut now)?.is_none() {
                    is_worth = true;
                } else {
                    // One that makes it for itself alone gains more than its time.
                    is_worth = self.made_by(apart, k, &now)?.contains_key(table);
                }
                if is_worth {
                    break;
                }
            }
            if !is_worth
                && let Some((Some(without), _)) = self.total(all, &now.ways, x, time)?
                && without < time
            {
                best = Some((now, without));
            }
        }
        if let Some((now, _)) = best
            && let Some(now) = self.that_has_room(apart, now, first, x, all, most)?
        {
            return Ok(Some(now.ways));
        }
        Ok(self.search(first, near, x, all, most)?.map(|x| x.0))
    }

    /// This plan when it fits. Otherwise the groups that gain the least time for each byte that they add take their first ways
    /// again, as few of them as possible. None when that is not enough.
    fn that_has_room(&mut self, apart: &Apart, now: Now, first: &Ways, x: &mut Try, all: &[Made], most: &mut u64) -> Result<Option<Now>, Stop> {
        let mut fits = |new: &mut Sequential, x: &mut Try, now: &Now| match new.plan(all, &now.ways) {
            Ok(mut plan) => new.fits(&mut plan, x, all, most),
            Err(_) => Ok(false),
        };
        if fits(self, x, &now)? {
            return Ok(Some(now));
        }
        // The whole search tries every plan of a small program, so it finds the best one that fits.
        if is_small(first.len()) {
            return Ok(None);
        }
        let mut worth: Vec<(bool, f64, usize)> = vec![];
        for k in 0..apart.alone {
            let group = &apart.groups[k];
            if group.ways.iter().all(|k| now.ways[*k] == first[*k]) {
                continue;
            }
            let wanted: Vec<Made> = group.wanted.iter().filter(|x| now.there.contains_key(x)).cloned().collect();
            let mut found = vec![];
            for ways in [first, &now.ways] {
                let ways: Ways = group.ways.iter().map(|k| ways[*k]).collect();
                // What it shares with other groups costs memory too.
                let mut there = now.there.clone();
                for (table, ..) in &apart.shared {
                    Arc::make_mut(&mut there).remove(table);
                }
                self.written.elsewhere = Elsewhere { all: there, but: group.tables.clone() };
                let made = self.write(&wanted, &ways).map(|x| x.made);
                let time = self.total(&wanted, &ways, x, f64::INFINITY);
                self.written.elsewhere = Elsewhere::default();
                let mut bytes = 0u64;
                for table in made?.into_keys() {
                    bytes = bytes.saturating_add(self.size_of(&Table::Made(table), &x.room, &x.given)?.1);
                }
                found.push((time?.and_then(|x| x.0).unwrap_or(f64::INFINITY), bytes));
            }
            let (gain, more) = (found[0].0 - found[1].0, found[1].1.saturating_sub(found[0].1));
            worth.push((more == 0, if more == 0 { gain } else { gain / more as f64 }, k));
        }
        // Two plans with the same tables can need another room, because this depends on which ones are there together. So the
        // groups that add no bytes come last, and are not left out.
        worth.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)).then(a.2.cmp(&b.2)));
        let without = |count: usize| {
            let mut now = now.clone();
            for k in worth[..count].iter().flat_map(|x| &apart.groups[x.2].ways) {
                (now.ways[*k], now.more[*k]) = (first[*k], f64::INFINITY);
            }
            now
        };
        let (mut low, mut high) = (0, worth.len());
        let mut found = without(high);
        if high == 0 || !fits(self, x, &found)? {
            return Ok(None);
        }
        while high - low > 1 {
            let middle = low.midpoint(high);
            let now = without(middle);
            if fits(self, x, &now)? { (high, found) = (middle, now) } else { low = middle }
        }
        self.under_the_limit(apart, found, first, x, all, most).map(Some)
    }

    /// A plan that fits and is at least as fast as this one, which fits too. A group can use the room that the others leave, so each
    /// one is searched again, and it takes a way only when the whole plan has room for it.
    fn under_the_limit(&mut self, apart: &Apart, mut best: Now, first: &Ways, x: &mut Try, all: &[Made], most: &mut u64) -> Result<Now, Stop> {
        let Some((Some(mut time), _)) = self.total(all, &best.ways, x, f64::INFINITY)? else { return Ok(best) };
        best.there = Arc::new(self.write(all, &best.ways)?.made);
        loop {
            let before = time;
            for (k, group) in apart.groups.iter().enumerate() {
                let mut now = best.clone();
                self.whole = Some(Whole { all: all.to_vec(), ways: now.ways.clone(), mine: group.ways.clone() });
                let found = self.search_group(apart, k, first, &best.ways, x, &mut now);
                self.whole = None;
                if found?.is_none() || now.ways == best.ways {
                    continue;
                }
                // The other groups can make other tables because of this one, so the whole plan is judged.
                if let Some((Some(new), _)) = self.total(all, &now.ways, x, time)?
                    && new < time
                    && self.plan(all, &now.ways).is_ok_and(|mut plan| self.fits(&mut plan, x, all, most) == Ok(true))
                {
                    now.there = Arc::new(self.write(all, &now.ways)?.made);
                    (best, time) = (now, new);
                }
            }
            if time >= before {
                return Ok(best);
            }
        }
    }

    /// The tables that this group makes in the present plan.
    fn made_by(&mut self, apart: &Apart, k: usize, now: &Now) -> Result<HashMap<Made, bool>, Stop> {
        let group = &apart.groups[k];
        let wanted: Vec<Made> = group.wanted.iter().filter(|x| now.there.contains_key(x)).cloned().collect();
        let ways: Ways = group.ways.iter().map(|k| now.ways[*k]).collect();
        self.written.elsewhere = Elsewhere { all: now.there.clone(), but: group.tables.clone() };
        let found = self.write(&wanted, &ways);
        self.written.elsewhere = Elsewhere::default();
        Ok(found?.made)
    }

    /// Searches one group, and gives the groups that read a table that is not the same any more. None when it has no time.
    fn search_group(&mut self, apart: &Apart, k: usize, first: &Ways, near: &Ways, x: &mut Try, now: &mut Now) -> Result<Option<BTreeSet<usize>>, Stop> {
        let group = &apart.groups[k];
        // What left the plan is not wanted back.
        let wanted: Vec<Made> = group.wanted.iter().filter(|x| now.there.contains_key(x)).cloned().collect();
        if wanted.is_empty() {
            return Ok(Some(BTreeSet::new()));
        }
        let of = |all: &Ways| -> Ways { group.ways.iter().map(|k| all[*k]).collect() };
        self.written.elsewhere = Elsewhere { all: now.there.clone(), but: group.tables.clone() };
        let found = self.search(&of(first), &of(near), x, &wanted, &mut { u64::MAX });
        self.written.elsewhere = Elsewhere::default();
        let Some((ways, far)) = found? else { return Ok(None) };
        for ((k, way), far) in group.ways.iter().zip(ways).zip(far) {
            (now.ways[*k], now.more[*k]) = (way, far);
        }
        let made = self.made_by(apart, k, now)?;
        let there = Arc::make_mut(&mut now.there);
        let mut touched = BTreeSet::new();
        for table in &group.tables {
            let new = made.get(table).copied();
            let old = if let Some(can_fail) = new { there.insert(table.clone(), can_fail) } else { there.remove(table) };
            if old != new {
                touched.extend(apart.readers.get(table).into_iter().flatten().copied().filter(|x| *x != k));
            }
        }
        Ok(Some(touched))
    }
}
