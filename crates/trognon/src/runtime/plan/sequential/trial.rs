//! Measures the ways to calculate a program, the first time that it runs (ADR 0062).
//!
//! A way says whether a value has a table of its own or is calculated each time that it is needed. Each way is measured
//! with the sizes at their minimum, in the middle and at their maximum. Between two of them the time follows a straight
//! line. A part runs alone, with tables full of one number, and is measured for all the places where it is the same.

use super::{apart::Apart, Choice, Does, Extent, Kernels, Given, Item, Made, Parts, Plan, Ready, Room, Sequential, Step, Stop, Table, Ways, Work, first_choice, longest_of, Wrote};
use crate::runtime::plan::{
    backend::Failure,
    chosen::{Chosen, changes, ways as ways_from},
    facts::{self, Facts},
    fingerprint::fingerprint,
    processor,
};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    sync::Arc,
    time::Duration,
};
use crate::runtime::assembler::parts::{self, Store};
use trognon_program::{Id, Set};

/// A part with these sizes and this number of threads: always the same work.
type Key = (usize, Vec<u64>, u64);

/// Seconds, or more than that when the part was given up.
#[derive(Clone, Copy)]
enum Time {
    Is(f64),
    Over(f64),
}

/// The trials with some sizes.
#[derive(Default)]
pub(super) struct Try {
    pub(super) given: Given,
    pub(super) room: Room,
    times: HashMap<Key, Time>,
    /// The seconds of each item that was measured, by its address.
    items: HashMap<usize, f64>,
    /// The seconds to calculate each size that only the hardware can say.
    asked: HashMap<Made, f64>,
    /// The fastest settings of each kernel, or 0 when none serves.
    settings: HashMap<usize, u32>,
}

impl Try {
    fn size(&self) -> u64 {
        size_of(&self.given)
    }
}

/// How large a run is: all the sizes that it gives, multiplied.
fn size_of(given: &Given) -> u64 {
    given.sizes.values().fold(1, |all, &x| all.saturating_mul(x as u64))
}

/// A faster plan: its ways, its seconds, the addresses of its items, and the values whose way changed.
type Better = (Ways, f64, HashSet<usize>, Vec<usize>);

/// The program around a part that is searched alone, when what the part takes has to leave room for the rest.
pub(super) struct Whole {
    pub all: Vec<Made>,
    pub ways: Ways,
    /// Which of these ways are those of the part.
    pub mine: Vec<usize>,
}

/// Whether trying every way of this many values asks for no more trials than changing them by one and by two after each
/// improvement, which is about the cube of how many they are.
pub(super) fn is_small(count: usize) -> bool {
    1u64.checked_shl(count as u32).is_some_and(|x| x <= (count as u64 + 1).pow(3))
}

/// Forgets what was judged with a value whose parts are among those that changed from `before` to `after`.
fn forget(judged: &mut HashSet<Vec<usize>>, changed: &[HashSet<usize>], before: &HashSet<usize>, after: &HashSet<usize>, values: &[usize]) {
    let parts: HashSet<usize> = before.symmetric_difference(after).copied().collect();
    let is_touched: Vec<bool> = changed.iter().enumerate().map(|(k, x)| values.contains(&k) || !x.is_disjoint(&parts)).collect();
    judged.retain(|all| all.iter().all(|&k| !is_touched[k]));
}

impl Sequential {
    /// Everything that the choice depends on, but the memory. What is not here must not change a choice.
    fn facts(&self, all: &[Made]) -> Facts {
        let mut found = vec![("trognon.version", env!("CARGO_PKG_VERSION").into()), ("trognon.content", env!("TROGNON_CONTENT").into())];
        found.extend(self.backend.facts());
        found.extend(facts::of_system());
        found.push(("program", fingerprint([format!("{:?}", self.program.steps()).as_bytes()])));
        found.push(("results", fingerprint([format!("{all:?}").as_bytes()])));
        let kernels: Vec<&[u8]> = self.used.iter().map(|x| x.kernel.content.as_bytes()).collect();
        found.push(("kernels", fingerprint(kernels)));
        found.push(("launch.longest", format!("{} us", self.longest.as_micros())));
        facts::cleaned(found)
    }

    /// Does this, and leaves none of the plans that it tried. Without a table, a value is calculated again everywhere it
    /// serves, so the code of a try can grow without end. It is given up when it is longer than those of the first plan by
    /// more than what this machine prepares at once.
    pub(super) fn tried<T>(&mut self, all: &[Made], search: impl FnOnce(&mut Sequential) -> Result<T, Stop>) -> Result<T, Stop> {
        let before: HashSet<_> = self.plans.keys().cloned().collect();
        // The search writes it again with each of its choices, and this can be longer.
        let first = self.write(all, &[])?;
        let again = self.write(all, &first.choices)?;
        self.written.longest = Some(longest_of(&first.items).max(longest_of(&again.items)) + self.at_once);
        // A plan can take all the room there is, so it would not fit any more when the search itself takes a little of it.
        self.room_there = Some(self.available());
        let found = search(self);
        self.room_there = None;
        self.written.longest = None;
        self.plans.retain(|x, _| before.contains(x));
        found
    }

    /// The fastest ways for the sizes of this run.
    pub(super) fn fastest(&mut self, given: &Given, all: &[Made]) -> Result<Ways, Stop> {
        if !self.found.contains_key(all) {
            let cache = self.cache.clone().filter(|x| x.is_wanted());
            let facts = cache.as_ref().map(|_| self.facts(all)).unwrap_or_default();
            let known = cache.as_ref().and_then(|x| x.find(&facts, self.available()));
            let chosen = match known {
                Some(chosen) => chosen,
                None => {
                    let chosen = match self.tried(all, |x| x.measure(all)) {
                        // Whatever the search met, the first plan serves (ADR 0064).
                        Err(Stop::NotYet(_)) => Chosen::default(),
                        found => found?,
                    };
                    if let Some(cache) = cache.filter(|_| !chosen.ways.is_empty()) {
                        cache.add(&facts, &chosen);
                    }
                    chosen
                }
            };
            self.found.insert(all.to_vec(), chosen);
        }
        Ok(self.found[all].at(size_of(given)))
    }

    /// The first ways that fit, when those that serve before anything is measured do not. A value without a table is
    /// calculated again each time, so the tables that spare the fewest calculations for their size leave first.
    pub(super) fn leaner(&mut self, given: &Given, all: &[Made]) -> Result<Option<Ways>, Stop> {
        let mut x = Try { given: given.clone(), ..Try::default() };
        let Parts { choices, .. } = Parts::new(&self.program, all, &first_choice, Kernels::NONE, &mut self.written)?;
        let mut stored: Vec<(Id, f64)> = choices.into_iter().filter(|&(id, counts)| first_choice(id, counts)).map(|(id, counts)| (id, counts.times / counts.cells)).collect();
        stored.sort_by(|a, b| a.1.total_cmp(&b.1).then(a.0.cmp(&b.0)));
        let without = |count: usize| -> Ways { stored[..count].iter().map(|x| (Choice::Table(x.0), 0)).collect() };
        let mut is_fit = |new: &mut Sequential, count: usize| match new.plan(all, &without(count)) {
            Ok(mut plan) => new.fits(&mut plan, &mut x, all, &mut { u64::MAX }),
            // This way cannot be prepared.
            Err(_) => Ok(false),
        };
        // Few at first, because each one that leaves can make the code of the others longer.
        let (mut low, mut high) = (0, 1.min(stored.len()));
        while high > low && !is_fit(self, high)? {
            (low, high) = (high, (high * 2).min(stored.len()));
        }
        if high == low {
            return Ok(None);
        }
        while low + 1 < high {
            let middle = (low + high) / 2;
            if is_fit(self, middle)? { high = middle } else { low = middle }
        }
        Ok(Some(without(high)))
    }

    /// The fastest ways that fit for a run of this size, when those chosen for all the sizes do not.
    pub(super) fn smallest(&mut self, given: &Given, all: &[Made]) -> Result<Ways, Stop> {
        let of_this_run = || Try { given: given.clone(), ..Try::default() };
        let ways = self.plan(all, &[])?.choices;
        let mut ways = self.that_fit(ways, of_this_run(), all)?;
        let mut plan = self.plan(all, &ways)?;
        if self.fits(&mut plan, &mut of_this_run(), all, &mut { u64::MAX })? {
            let apart = self.apart(all, &ways)?;
            if let Some(found) = self.search_parts(&apart, &ways, &ways, &mut of_this_run(), all, &mut { u64::MAX })? {
                ways = found;
            }
        }
        self.smallest.insert((all.to_vec(), size_of(given)), (ways.clone(), self.available()));
        Ok(ways)
    }
    /// The same, when they were already looked for. With more memory than then, others can be faster.
    pub(super) fn known_smallest(&self, given: &Given, all: &[Made]) -> Option<Ways> {
        if self.smallest.is_empty() {
            return None;
        }
        self.smallest.get(&(all.to_vec(), size_of(given))).filter(|x| self.available() <= x.1).map(|x| x.0.clone())
    }

    /// The fastest settings of each kernel for these sizes, each one measured alone: they change neither what it reads nor what
    /// it gives.
    fn settle(&mut self, x: &mut Try, ways: &Ways) -> Result<(), Stop> {
        for (choice, _) in ways {
            if let Choice::Kernel(rank) = choice {
                self.settle_one(x, *rank)?;
            }
        }
        Ok(())
    }
    fn settle_one(&mut self, x: &mut Try, rank: usize) -> Result<(), Stop> {
        if x.settings.contains_key(&rank) {
            return Ok(());
        }
        let mut best = (0, f64::INFINITY);
        for setting in 1..=self.used[rank].kernel.settings.len() as u32 {
            let items = [Item::Part(Arc::new(self.placed[rank].part(rank, setting)))];
            // How far a table that the kernel reads goes can depend on what the runs keep.
            let read = self.placed[rank].tables.iter().filter_map(|x| if let Table::Made(made) = x { Some(made) } else { None });
            let (_, asked) = self.sizes_of(&items, read);
            match self.ask(&asked, &mut x.room, &x.given) {
                Ok(()) => {}
                Err(Stop::Hardware(failure)) => return Err(Stop::Hardware(failure)),
                Err(_) => break,
            }
            if self.values_of(rank, setting, &x.room, &x.given)?.is_none() {
                continue;
            }
            let mut work = self.ready(&items).all;
            match self.prepare(&work) {
                Ok(()) => {}
                Err(Stop::Hardware(Failure::Lacks(_) | Failure::Refused)) => continue,
                Err(stop) => return Err(stop),
            }
            // The first one that serves is known even when there is no room to measure it.
            let time = self.time_of(&mut work, x, best.1)?.unwrap_or(f64::INFINITY);
            if best.0 == 0 || time < best.1 {
                best = (setting, time);
            }
        }
        x.settings.insert(rank, best.0);
        Ok(())
    }
    /// The settings of this kernel for a run whose sizes those that were chosen do not accept, or 0 when none does.
    pub(super) fn other_settings(&mut self, rank: usize, given: &Given) -> Result<u32, Stop> {
        let key = (rank, size_of(given));
        if let Some(x) = self.others.get(&key) {
            return Ok(*x);
        }
        let mut x = Try { given: given.clone(), ..Try::default() };
        self.settle_one(&mut x, rank)?;
        self.others.insert(key, x.settings[&rank]);
        Ok(x.settings[&rank])
    }

    /// The bytes that a run can have, when what never changes leaves the hardware.
    pub(super) fn available(&self) -> u64 {
        self.room_there.unwrap_or_else(|| self.backend.free_bytes().saturating_add(self.constants.can_leave()))
    }

    /// The search part by part. The code of a part can be too long with the ways of the others, and then the search on the whole
    /// program leaves these ways out.
    fn search_parts(&mut self, apart: &Apart, first: &Ways, near: &Ways, x: &mut Try, all: &[Made], most: &mut u64) -> Result<Option<Ways>, Stop> {
        match self.search_apart(apart, first, near, x, all, most) {
            Err(Stop::NotYet(_)) => Ok(self.search(first, near, x, all, most)?.map(|x| x.0)),
            found => found,
        }
    }

    fn measure(&mut self, all: &[Made]) -> Result<Chosen, Stop> {
        let ways = self.plan(all, &[])?.choices;
        if ways.is_empty() {
            return Ok(Chosen::default());
        }
        let ways = self.that_fit(ways, self.invented(0.0), all)?;
        let mut first = self.plan(all, &ways)?;
        let mut most = u64::MAX;
        let mut tries = self.tries(&mut first, all, &mut most)?;
        // The fastest plan at each size.
        let mut plans: Vec<Ways> = vec![];
        let mut fastest = ways.clone();
        let apart = self.apart(all, &ways)?;
        for (k, x) in tries.iter_mut().enumerate() {
            // A plan that cannot be measured at a size says nothing there, nor at the larger ones.
            let Some(found) = self.search_parts(&apart, &ways, &fastest, x, all, &mut most)? else {
                tries.truncate(k);
                break;
            };
            fastest = found;
            plans.push(fastest.clone());
            processor::give_back_freed();
        }
        let Some(last) = tries.last_mut() else { return Ok(Chosen::default()) };
        let mut plan = self.plan(all, &fastest)?;
        let least = self.bytes_of(&mut plan, last, all)?.unwrap_or(0);
        let sizes: Vec<u64> = tries.iter().map(Try::size).collect();
        // The choices of a plan serve together, so all of them change at the same size. Apart, a kernel could end before the
        // one that takes its place begins.
        let mut starts = vec![0];
        for k in 1..plans.len() {
            let mut more = [0.0; 2];
            for (more, x) in more.iter_mut().zip(&mut tries[k - 1..=k]) {
                let [before, after] = [k - 1, k].map(|k| self.total(all, &plans[k], x, f64::INFINITY).map(|x| x.and_then(|x| x.0).unwrap_or(f64::INFINITY)));
                *more = after? - before?;
            }
            let start = match changes(&sizes[k - 1..=k], &more)[..] {
                [_, (start, _)] => start,
                [(_, true)] => sizes[k - 1] + 1,
                _ => sizes[k],
            };
            starts.push(start);
        }
        let of = |k: usize, (choice, way): (Choice, u32)| {
            let others: Vec<(u64, bool)> = starts.iter().zip(&plans).map(|(start, plan)| (*start, (plan[k].1 > 0) != (way > 0))).collect();
            let used: Vec<u32> = plans.iter().map(|x| x[k].1).collect();
            (choice, ways_from(&starts, &others, way > 0, &used))
        };
        let ways = ways.iter().enumerate().map(|(k, x)| of(k, *x)).collect();
        Ok(Chosen { ways, memory: (least, most) })
    }

    /// The minimum, the middle and the maximum. The maximum is that of the program, or the largest that fits. `most` is
    /// what a larger one needs.
    fn tries(&mut self, plan: &mut Plan, all: &[Made], most: &mut u64) -> Result<Vec<Try>, Stop> {
        let mut found = vec![self.invented(0.0)];
        if !self.fits(plan, &mut found[0], all, most)? {
            return Ok(vec![]);
        }
        let mut last = self.invented(1.0);
        let mut part = 1.0;
        if last.given.sizes != found[0].given.sizes && !self.fits(plan, &mut last, all, most)? {
            let (mut low, mut high) = ((0.0, self.invented(0.0)), (1.0, last));
            loop {
                let middle = (low.0 + high.0) / 2.0;
                let mut x = self.invented(middle);
                if x.given.sizes == low.1.given.sizes || x.given.sizes == high.1.given.sizes {
                    break;
                }
                // Only the maximum of the program says that more memory would serve.
                if self.fits(plan, &mut x, all, &mut { u64::MAX })? { low = (middle, x) } else { high = (middle, x) }
            }
            (part, last) = low;
        }
        let mut middle = self.invented(part / 2.0);
        if self.fits(plan, &mut middle, all, &mut { u64::MAX })? {
            found.push(middle);
        }
        found.push(last);
        // The sizes that are the same are tried once.
        found.dedup_by(|a, b| a.given.sizes == b.given.sizes);
        Ok(found)
    }

    /// The same ways, but for this choice. A kernel that begins to serve takes the place of those that make the same table.
    fn other(&self, ways: &Ways, k: usize, settings: &HashMap<usize, u32>) -> Ways {
        let mut ways = ways.clone();
        let new = match ways[k] {
            (Choice::Table(_), 0) => 1,
            // One that does not serve has settings that are refused.
            (Choice::Kernel(rank), 0) => {
                let gives = &self.placed[rank].gives;
                ways.iter_mut().filter(|x| matches!(x.0, Choice::Kernel(other) if self.placed[other].gives == *gives)).for_each(|x| x.1 = 0);
                settings[&rank].max(1)
            }
            _ => 0,
        };
        ways[k].1 = new;
        ways
    }

    /// The bytes that a plan needs, with room for what one part reads and never changes. None when a size has no answer.
    fn bytes_of(&mut self, plan: &mut Plan, x: &mut Try, all: &[Made]) -> Result<Option<u64>, Stop> {
        let found = self.ask(&plan.asked, &mut x.room, &x.given).and_then(|_| match self.unfit(plan, &x.room, &x.given)? {
            Some(rank) => Err(Stop::Unfit(rank)),
            None => Ok(()),
        });
        let found = found.and_then(|_| self.needed(plan, &mut x.room, &x.given, all));
        match found {
            Ok(needed) => {
                let constants = needed.constants.iter().map(|x| self.constants.needed(x)).max().unwrap_or(0);
                Ok(Some(needed.all.saturating_add(constants)))
            }
            Err(Stop::Hardware(failure)) => Err(Stop::Hardware(failure)),
            Err(_) => Ok(None),
        }
    }
    /// Whether a plan fits. When it does not, `most` is not more than what it needs.
    pub(super) fn fits(&mut self, plan: &mut Plan, x: &mut Try, all: &[Made], most: &mut u64) -> Result<bool, Stop> {
        let bytes = self.bytes_of(plan, x, all)?;
        let is_fit = bytes.is_some_and(|x| x <= self.available());
        if !is_fit {
            *most = bytes.unwrap_or(u64::MAX).min(*most);
        }
        Ok(is_fit)
    }

    /// The same for ways that a search found. None when they cannot be prepared. The bytes of a part of a program say nothing, so
    /// when only a part is searched, the whole plan with these ways is looked at.
    fn has_room(&mut self, ways: &Ways, x: &mut Try, all: &[Made], most: &mut u64) -> Result<Option<bool>, Stop> {
        if self.written.elsewhere.is_empty() {
            let Ok(mut plan) = self.plan(all, ways) else { return Ok(None) };
            return self.fits(&mut plan, x, all, most).map(Some);
        }
        let Some(mut whole) = self.whole.take() else { return Ok(Some(true)) };
        let elsewhere = std::mem::take(&mut self.written.elsewhere);
        for (k, way) in whole.mine.iter().zip(ways) {
            whole.ways[*k] = *way;
        }
        let found = self.has_room(&whole.ways, x, &whole.all, most);
        self.written.elsewhere = elsewhere;
        self.whole = Some(whole);
        found
    }

    /// The fastest ways found at these sizes, and how much longer the other way of each value takes than the first one. It is
    /// below 0 when the other way is taken, and infinite when it is refused. The search starts from `near`, the fastest ways
    /// at other sizes, because few of them change with the size.
    pub(super) fn search(&mut self, first: &Ways, near: &Ways, x: &mut Try, all: &[Made], most: &mut u64) -> Result<Option<(Ways, Vec<f64>)>, Stop> {
        self.settle(x, first)?;
        // The settings of a kernel are those of these sizes, and it does not serve when none is accepted.
        let of_these_sizes = |&(choice, way): &(Choice, u32)| match choice {
            Choice::Kernel(rank) if way > 0 => (choice, x.settings[&rank]),
            _ => (choice, way),
        };
        let near: Ways = near.iter().map(of_these_sizes).collect();
        let mut now = first.clone();
        let Some((Some(mut best), mut items)) = self.total(all, &now, x, f64::INFINITY)? else { return Ok(None) };
        // At other sizes it can be much slower than the first ones, so it is given up as soon as it takes longer.
        if near != now
            && let Some((Some(time), new)) = self.total(all, &near, x, best)?
            && self.has_room(&near, x, all, most)? == Some(true)
        {
            (now, best, items) = (near, time, new);
        }
        let mut more = vec![f64::INFINITY; now.len()];
        // The items that change with each value. Two values that change the same one have to be judged together.
        let mut changed: Vec<HashSet<usize>> = vec![HashSet::new(); now.len()];
        // Those that would be faster with more memory. Any other one can make room for them.
        let mut refused: HashSet<usize> = HashSet::new();
        let mut waiting: VecDeque<usize> = (0..now.len()).collect();
        // Values that were changed together without making it faster. The time of a plan is the sum of its parts, so they
        // are not tried again before one of the parts that they change has changed.
        let mut judged: HashSet<Vec<usize>> = HashSet::new();
        let mut is_whole = true;
        loop {
            let Some(k) = waiting.pop_front() else {
                // No value alone makes it faster, so several are changed at once.
                let Some((ways, time, new, pair)) = self.together(&now, x, all, most, (best, &items), &changed, &refused, &mut judged)? else {
                    if is_whole {
                        break;
                    }
                    // A value can also count only inside of what another one would change, so all of them are tried once more.
                    (judged, is_whole) = (HashSet::new(), true);
                    continue;
                };
                is_whole = false;
                forget(&mut judged, &changed, &items, &new, &pair);
                for &k in &pair {
                    more[k] = if (ways[k].1 > 0) == (first[k].1 > 0) { time - best } else { best - time };
                }
                waiting.extend((0..now.len()).filter(|i| !pair.contains(i) && pair.iter().any(|&k| !changed[*i].is_disjoint(&changed[k]))));
                (now, best, items) = (ways, time, new);
                continue;
            };
            let ways = self.other(&now, k, &x.settings);
            let Some((time, new)) = self.total(all, &ways, x, best)? else { continue };
            changed[k] = items.symmetric_difference(&new).copied().collect();
            let Some(time) = time else { continue };
            let is_first = (now[k].1 > 0) == (first[k].1 > 0);
            if time >= best {
                more[k] = if is_first { time - best } else { best - time };
                continue;
            }
            let Some(is_fit) = self.has_room(&ways, x, all, most)? else { continue };
            if !is_fit {
                refused.insert(k);
                continue;
            }
            more[k] = if is_first { time - best } else { best - time };
            is_whole &= judged.is_empty();
            forget(&mut judged, &changed, &items, &new, &[k]);
            (now, best, items) = (ways, time, new);
            waiting.extend((0..now.len()).filter(|&i| i != k && !waiting.contains(&i) && !changed[i].is_disjoint(&changed[k])).collect::<Vec<_>>());
        }
        // The last time that a value was judged can be before others changed, so only the ways say which one is taken.
        for ((more, now), first) in more.iter_mut().zip(&now).zip(first) {
            let far = if more.is_finite() { more.abs() } else { f64::MAX };
            *more = if (now.1 > 0) != (first.1 > 0) { -far.max(f64::MIN_POSITIVE) } else if more.is_finite() { far } else { *more };
        }
        Ok(Some((now, more)))
    }

    /// A faster plan that fits, where the ways of several values change.
    #[allow(clippy::too_many_arguments)]
    fn together(&mut self, now: &Ways, x: &mut Try, all: &[Made], most: &mut u64, (best, items): (f64, &HashSet<usize>), changed: &[HashSet<usize>], refused: &HashSet<usize>, judged: &mut HashSet<Vec<usize>>) -> Result<Option<Better>, Stop> {
        // Values that share no part can be judged apart, unless one has to make room for another.
        let mut left: Vec<usize> = (0..now.len()).collect();
        while let Some(first) = left.pop() {
            let mut group = vec![first];
            let mut k = 0;
            while k < group.len() {
                let i = group[k];
                let is_tied = |j: &usize| !changed[i].is_disjoint(&changed[*j]) || !refused.is_empty();
                group.extend(left.iter().copied().filter(is_tied));
                left.retain(|j| !group.contains(j));
                k += 1;
            }
            group.sort_unstable();
            if is_small(group.len()) && !judged.contains(&group) {
                if let Some(better) = self.every(now, &group, x, all, most, best)? {
                    return Ok(Some(better));
                }
                judged.insert(group);
            }
        }
        if is_small(now.len()) {
            return Ok(None);
        }
        match self.pair(now, x, all, most, best, changed, refused, judged)? {
            None => self.chain(now, x, all, most, (best, items), changed),
            found => Ok(found),
        }
    }

    /// The fastest plan that fits among all those where only these values change, when it is faster.
    fn every(&mut self, now: &Ways, group: &[usize], x: &mut Try, all: &[Made], most: &mut u64, best: f64) -> Result<Option<Better>, Stop> {
        let mut faster = vec![];
        for some in 1..1u64 << group.len() {
            let values: Vec<usize> = group.iter().enumerate().filter(|(k, _)| some >> k & 1 == 1).map(|x| *x.1).collect();
            let ways = values.iter().fold(now.clone(), |ways, &k| self.other(&ways, k, &x.settings));
            // When no plan fits yet, most of these do not either. A plan that needs little memory can be very slow, so only
            // those that fit are measured.
            if best.is_infinite() {
                if self.has_room(&ways, x, all, most)? != Some(true) {
                    continue;
                }
            }
            if let Some((Some(time), items)) = self.total(all, &ways, x, best)?
                && time < best
            {
                faster.push((ways, time, items, values));
            }
        }
        faster.sort_by(|a, b| a.1.total_cmp(&b.1));
        for better in faster {
            if self.has_room(&better.0, x, all, most)? == Some(true)
            {
                return Ok(Some(better));
            }
        }
        Ok(None)
    }

    /// A faster plan that fits, where the ways of two values change. They have to share a part, or one of them has to make
    /// room for the other.
    #[allow(clippy::too_many_arguments)]
    fn pair(&mut self, now: &Ways, x: &mut Try, all: &[Made], most: &mut u64, best: f64, changed: &[HashSet<usize>], refused: &HashSet<usize>, judged: &mut HashSet<Vec<usize>>) -> Result<Option<Better>, Stop> {
        for i in 0..now.len() {
            for j in i + 1..now.len() {
                if changed[i].is_disjoint(&changed[j]) && !refused.contains(&i) && !refused.contains(&j) {
                    continue;
                }
                if judged.contains(&vec![i, j]) {
                    continue;
                }
                let ways = self.other(&self.other(now, i, &x.settings), j, &x.settings);
                let Some((Some(time), items)) = self.total(all, &ways, x, best)?.filter(|x| x.0.is_some_and(|time| time < best)) else {
                    judged.insert(vec![i, j]);
                    continue;
                };
                if self.has_room(&ways, x, all, most)? == Some(true) {
                    return Ok(Some((ways, time, items, vec![i, j])));
                }
            }
        }
        Ok(None)
    }

    /// A faster plan that fits, where the ways of more than two values change. Each value changes once, the one that gives the
    /// fastest plan first, even when this plan is slower than the one before. One of the plans on the way can be the fastest.
    /// It ends when the new parts alone would take as long as the whole plan that they have to beat.
    fn chain(&mut self, now: &Ways, x: &mut Try, all: &[Made], most: &mut u64, (best, items): (f64, &HashSet<usize>), changed: &[HashSet<usize>]) -> Result<Option<Better>, Stop> {
        let (mut ways, mut done): (Ways, Vec<usize>) = (now.clone(), vec![]);
        let (mut time, mut items) = (best, items.clone());
        // How much longer the plan takes with each value changed, and the parts that change. It is the same while they stay.
        let mut known: HashMap<usize, (Time, HashSet<usize>)> = HashMap::new();
        while done.len() < now.len() {
            let mut next: Option<(f64, usize)> = None;
            for k in (0..now.len()).filter(|k| !done.contains(k) && (done.is_empty() || done.iter().any(|&i| !changed[i].is_disjoint(&changed[*k])))) {
                let most = next.map_or(2.0 * best, |x| x.0);
                let more = match known.get(&k) {
                    Some((Time::Is(more), _)) => *more,
                    Some((Time::Over(more), _)) if time + more >= most => continue,
                    _ => {
                        let found = self.total(all, &self.other(&ways, k, &x.settings), x, most)?;
                        let touched = found.as_ref().map_or_else(|| changed[k].clone(), |x| items.symmetric_difference(&x.1).copied().collect());
                        let more = match found {
                            Some((Some(found), _)) => Time::Is(found - time),
                            Some((None, _)) => Time::Over(most - time),
                            None => Time::Over(f64::INFINITY),
                        };
                        known.insert(k, (more, touched));
                        let Time::Is(more) = more else { continue };
                        more
                    }
                };
                if time + more < most {
                    next = Some((time + more, k));
                }
            }
            let Some((_, k)) = next else { break };
            ways = self.other(&ways, k, &x.settings);
            let Some((Some(found), new)) = self.total(all, &ways, x, f64::INFINITY)? else { break };
            known.retain(|_, x| items.symmetric_difference(&new).all(|item| !x.1.contains(item)));
            (time, items) = (found, new);
            done.push(k);
            if time < best
                && self.has_room(&ways, x, all, most)? == Some(true)
            {
                return Ok(Some((ways, time, items, done)));
            }
        }
        Ok(None)
    }

    /// These ways, or others that need less memory until a run fits.
    fn that_fit(&mut self, mut ways: Ways, mut x: Try, all: &[Made]) -> Result<Ways, Stop> {
        self.settle(&mut x, &ways)?;
        let settings = x.settings.clone();
        let mut bytes = |new: &mut Sequential, ways: &Ways| match new.plan(all, ways) {
            Ok(mut plan) => new.bytes_of(&mut plan, &mut x, all).map(|x| x.unwrap_or(u64::MAX)),
            Err(_) => Ok(u64::MAX),
        };
        let mut least = bytes(self, &ways)?;
        if least > self.available() && is_small(ways.len()) {
            let group: Vec<usize> = (0..ways.len()).collect();
            return Ok(self.every(&ways, &group, &mut x, all, &mut { u64::MAX }, f64::INFINITY)?.map_or(ways, |x| x.0));
        }
        while least > self.available() {
            let mut better = None;
            for k in 0..ways.len() {
                let ways = self.other(&ways, k, &settings);
                let found = bytes(self, &ways)?;
                if found < least {
                    (least, better) = (found, Some(ways));
                }
            }
            let Some(better) = better else { break };
            ways = better;
        }
        Ok(ways)
    }

    /// The seconds that a plan takes, when it is at most `most`, and the addresses of its items. None when it cannot be
    /// prepared.
    pub(super) fn total(&mut self, all: &[Made], ways: &Ways, x: &mut Try, most: f64) -> Result<Option<(Option<f64>, HashSet<usize>)>, Stop> {
        let Ok(Wrote { items, made, .. }) = self.write(all, ways) else { return Ok(None) };
        let addresses = items.iter().map(Item::address).collect();
        let new: Vec<Item> = items.iter().filter(|item| !x.items.contains_key(&item.address())).cloned().collect();
        let (_, asked) = self.sizes_of(&items, made.keys());
        match self.ask(&asked, &mut x.room, &x.given) {
            Ok(()) => {}
            Err(Stop::Hardware(failure)) => return Err(Stop::Hardware(failure)),
            Err(_) => return Ok(None),
        }
        let is_unfit = |item: &Item| match item {
            Item::Part(part) => match part.does {
                Does::Kernel { rank, setting } => Ok(self.values_of(rank, setting, &x.room, &x.given)?.is_none()),
                Does::Code(_) => Ok(false),
            },
            Item::Steps(_) => Ok(false),
        };
        if items.iter().map(is_unfit).collect::<Result<Vec<bool>, Stop>>()?.contains(&true) {
            return Ok(None);
        }
        let mut time: f64 = items.iter().filter_map(|item| x.items.get(&item.address())).sum();
        // Each run asks the hardware again for the sizes that only it can calculate.
        for asked in asked {
            time += match x.asked.get(&asked) {
                Some(time) => *time,
                None => {
                    let Some((Some(found), _)) = self.total(std::slice::from_ref(&asked), &vec![], x, f64::INFINITY)? else { return Ok(None) };
                    x.asked.insert(asked, found);
                    found
                }
            };
        }
        for (item, work) in new.iter().zip(&mut self.ready(&new).all) {
            let found = match self.time_of(std::slice::from_mut(work), x, most - time) {
                Err(Stop::Hardware(Failure::Lacks(_) | Failure::Refused)) => return Ok(None),
                found => found?,
            };
            let Some(found) = found else { return Ok(Some((None, addresses))) };
            x.items.insert(item.address(), found);
            time += found;
        }
        Ok(Some(((time <= most).then_some(time), addresses)))
    }

    /// The seconds that this work takes. None when it takes more than `most`, or when a part has no room.
    fn time_of(&mut self, work: &mut [Work], x: &mut Try, most: f64) -> Result<Option<f64>, Stop> {
        let mut all = 0.0;
        for work in work {
            let time = match work {
                Work::Part(ready) => self.time_of_part(ready, x, most - all)?,
                // One step in the middle counts for all of them.
                Work::Steps { along, count, starts, nexts } => {
                    let count = self.extent(*count, &x.room, &x.given)?;
                    let starts = self.time_of(&mut starts.all, x, most - all)?;
                    x.room.steps.insert(*along, count.div_ceil(2));
                    match starts {
                        Some(starts) if count > 0 => self.time_of(&mut nexts.all, x, (most - all - starts) / count as f64)?.map(|x| starts + x * count as f64),
                        starts => starts,
                    }
                }
            };
            let Some(time) = time else { return Ok(None) };
            all += time;
            if all > most {
                return Ok(None);
            }
        }
        Ok(Some(all))
    }

    fn time_of_part(&mut self, ready: &mut Ready, x: &mut Try, most: f64) -> Result<Option<f64>, Stop> {
        let (count, _) = self.size_of_work(&ready.part, &x.room, &x.given)?;
        // The rank of a step only names it in an error, and it is the one difference between two layers of a model.
        let of = |&size: &Extent| if let Extent::Rank(_) = size { Ok(0) } else { self.extent(size, &x.room, &x.given) };
        let sizes = ready.part.sizes.iter().map(of).collect::<Result<Vec<u64>, Stop>>()?;
        let key = (ready.code, sizes, count);
        match x.times.get(&key) {
            Some(Time::Is(time)) => return Ok(Some(*time)),
            Some(Time::Over(time)) if *time >= most => return Ok(None),
            _ => {}
        }
        let done = self.alone(ready, x, most);
        self.trial = None;
        for memory in x.room.all.drain(..) {
            self.backend.free_memory(memory);
        }
        x.room.tables.clear();
        x.room.held = None;
        let time = match done {
            Ok(time) if time.as_secs_f64() <= most => Time::Is(time.as_secs_f64()),
            Ok(time) => Time::Over(time.as_secs_f64()),
            Err(Stop::NoRoom) => Time::Over(f64::INFINITY),
            Err(stop) => return Err(stop),
        };
        x.times.insert(key, time);
        Ok(if let Time::Is(time) = time { Some(time) } else { None })
    }

    /// The shortest time of a part that runs with its own tables only.
    fn alone(&mut self, ready: &mut Ready, x: &mut Try, most: f64) -> Result<Duration, Stop> {
        let Try { given, room, .. } = x;
        let mut tables = vec![];
        room.is_large = self.is_always_large;
        for &extent in ready.part.sizes.iter().chain(&ready.part.threads) {
            // The largest natural says what the code holds, and not how large something is.
            room.is_large |= extent != Extent::Most && self.extent(extent, room, given)? > u32::MAX as u64;
        }
        for table in &ready.part.tables {
            let (count, bytes) = self.size_of(table, room, given)?;
            room.is_large |= count > u32::MAX as u64;
            let is_there = match table {
                Table::Numbers(id) => self.constants.has(*id),
                Table::Kept(_) => true,
                _ => false,
            };
            if !is_there {
                tables.push((table.clone(), bytes));
            }
        }
        for (table, bytes) in tables {
            let memory = self.with_room(bytes, |on| on.new_memory(bytes))?;
            room.all.push(memory);
            if let Table::Starts(_) = table {
                let starts = self.read_first(&table, room, given)?;
                self.backend.write(memory, 0, &starts)?;
                room.tables.insert(table, (memory, 0));
                continue;
            }
            // Nobody calculated it, so it holds a number that it can hold. A kernel does nothing when each number that says how far
            // it goes is 0.
            let number = parts::held(&table).map_or(0.0, |id| parts::nearest(&self.program, id));
            let mut filled = match parts::store_of(&self.program, &table) {
                Store::Natural => (number as u32).to_le_bytes().repeat(2),
                Store::Wide => number.to_le_bytes().to_vec(),
                Store::Real(_) => vec![0; 8],
            };
            if let Does::Kernel { rank, setting } = ready.part.does
                && let Some((_, size)) = self.used[rank].at_least.iter().find(|x| x.0 == table)
                && let Some(accepted) = self.values_of(rank, setting, room, given)?
            {
                filled = (accepted.values[size] as u32).to_le_bytes().repeat(2);
            } else if let Table::Numbers(id) = table {
                // The sizes of this part follow from these numbers, so it reads the same ones.
                self.backend.write(memory, 0, &given.tables[&id])?;
                room.tables.insert(table, (memory, 0));
                continue;
            }
            room.tables.insert(table, (memory, 0));
            // Only so that the processor does not hold a whole table.
            let all: Vec<u8> = filled.repeat(bytes.min(1 << 24).div_ceil(8) as usize);
            for start in (0..bytes).step_by(all.len()) {
                self.backend.write(memory, start, &all[..all.len().min((bytes - start) as usize)])?;
            }
        }
        let held: u64 = ready.held.iter().map(|&of| super::bytes(self.count(&ready.part.threads, room, given).unwrap_or(0), super::bits(of, room.is_large))).sum();
        if held > 0 {
            let memory = self.with_room(held, |on| on.new_memory(held))?;
            room.all.push(memory);
            room.held = Some(memory);
        }
        self.trial = Some(Duration::try_from_secs_f64(most.max(0.0)).unwrap_or(Duration::MAX));
        // Hardware that was at rest is slower at first, and so is a code that never ran. So the part runs again while it gets
        // faster.
        let mut shortest = self.launch(ready, room, given)?;
        loop {
            let time = self.launch(ready, room, given)?;
            if time >= shortest {
                return Ok(shortest);
            }
            shortest = time;
        }
    }

    /// What a run gives when each size is at this part of its way, by factors, from 1 to its maximum.
    fn invented(&self, part: f64) -> Try {
        let p = &self.program;
        let mut given = Given::default();
        for id in p.ids() {
            if let Step::AtMost(most) = p.step(id) {
                given.sizes.insert(id, (*most as f64).powf(part).round() as u32);
            }
        }
        for id in p.ids() {
            if let Step::Given { set, sizes } = p.step(id) {
                let count: f64 = sizes.iter().map(|&x| parts::size(p, x, &given.sizes).unwrap_or(0.0)).product();
                let bits = match set {
                    Set::Real(format) => format.bits() as u64,
                    Set::Natural => 32,
                };
                given.tables.insert(id, vec![0; (count as u64 * bits).div_ceil(8) as usize]);
            }
        }
        Try { given, ..Try::default() }
    }
}
