//! Measures the ways to calculate a program, the first time that it runs (ADR 0062).
//!
//! A way says whether a value has a table of its own or is calculated each time that it is needed. Each way is measured
//! with the sizes at their minimum, in the middle and at their maximum. Between two of them the time follows a straight
//! line. A part runs alone, with tables full of one number, and is measured for all the places where it is the same.

use super::{Does, Extent, Given, Item, Made, Parts, Plan, Planner, Ready, Room, Step, Stop, Table, Ways, Work, layout::Layout, longest_of};
use crate::kernel_selection::requests::{Aim, Failure};
use crate::kernel_selection::fastest_plan::chosen::{Chosen, Facts, changes, cleaned};
use crate::kernel_selection::fastest_plan::fingerprint::fingerprint;
use std::{
    collections::{HashMap, HashSet, VecDeque},
    sync::Arc,
    time::Duration,
};
use crate::kernel_selection::basic_operations::parts::{self, Origin, Origins, Store, To};
use crate::kernel_selection::basic_operations::rewrite::{Changed, Pieces};
use trognon_user_program::{Id, Set};

/// A part with these sizes and this number of threads: always the same work.
type Key = (usize, Vec<u64>, u64);

/// Seconds, or more than that when the part was given up.
#[derive(Clone, Copy)]
enum Time {
    Is(f64),
    Over(f64),
}

/// The seconds as whole nanoseconds, which is how the clock gives them. Their sum does not depend on the order.
fn nanoseconds(time: f64) -> i64 {
    (time * 1e9).round() as i64
}
fn seconds(time: i64) -> f64 {
    time as f64 / 1e9
}

/// The plan that the next tries change a little.
struct Near {
    ways: HashMap<Id, Origin>,
    pieces: Pieces,
    /// The addresses of its items, and how many pieces ask for each size that only the hardware can say.
    items: HashSet<usize>,
    asked: HashMap<Made, usize>,
    nanoseconds: i64,
}

/// The seconds of a try, when it is not given up, and the addresses of its items.
type Total = (Option<f64>, HashSet<usize>);

/// The trials with some sizes.
#[derive(Default)]
struct Try {
    given: Given,
    room: Room,
    times: HashMap<Key, Time>,
    /// The seconds of each item that was measured, by its address.
    items: HashMap<usize, f64>,
    /// The seconds to calculate each size that only the hardware can say.
    asked: HashMap<Made, f64>,
    /// The fastest settings of each kernel, or 0 when none serves.
    settings: HashMap<usize, u32>,
    near: Option<Near>,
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

/// Whether trying every way of these values, when each one can change to this many others, asks for no more trials than changing
/// them by one and by two after each improvement, which is about the cube of how many changes there are.
fn is_small(others: &[usize]) -> bool {
    let most = (others.iter().sum::<usize>() as u64 + 1).saturating_pow(3);
    others.iter().try_fold(1u64, |all, &x| all.checked_mul(x as u64 + 1)).is_some_and(|x| x <= most)
}

/// Forgets what was judged with a value whose parts are among those that changed from `before` to `after`.
fn forget(judged: &mut HashSet<Vec<usize>>, changed: &[HashSet<usize>], before: &HashSet<usize>, after: &HashSet<usize>, values: &[usize]) {
    let parts: HashSet<usize> = before.symmetric_difference(after).copied().collect();
    let is_touched: Vec<bool> = changed.iter().enumerate().map(|(k, x)| values.contains(&k) || !x.is_disjoint(&parts)).collect();
    judged.retain(|all| all.iter().all(|&k| !is_touched[k]));
}

impl Planner {
    /// Everything that the choice depends on, but the memory. What is not here must not change a choice.
    fn facts(&self, all: &[Made]) -> Facts {
        let mut found = vec![("trognon.version", env!("CARGO_PKG_VERSION").into()), ("trognon.content", env!("TROGNON_CONTENT").into())];
        found.extend(self.limits.facts.iter().cloned());
        found.push(("program", fingerprint([format!("{:?}", self.program.steps()).as_bytes()])));
        found.push(("results", fingerprint([format!("{all:?}").as_bytes()])));
        let kernels: Vec<&[u8]> = self.used.iter().map(|x| x.kernel.content.as_bytes()).collect();
        found.push(("kernels.places", kernels.len().to_string()));
        found.push(("kernels", fingerprint(kernels)));
        found.push(("launch.longest", format!("{} us", self.limits.longest.as_micros())));
        cleaned(found)
    }

    /// Does this, and leaves none of the plans that it tried. Without a table, a value is calculated again everywhere it
    /// serves, so the code of a try can grow without end. It is given up when it is longer than those of the first plan by
    /// more than what this machine prepares at once.
    pub(super) async fn tried<T>(&mut self, all: &[Made], search: impl AsyncFnOnce(&mut Planner) -> Result<T, Stop>) -> Result<T, Stop> {
        let before: HashSet<_> = self.plans.keys().cloned().collect();
        // The search writes it again with each of its choices, and this can be longer.
        let first = self.write(all, &[])?;
        let again = self.write(all, &first.2)?;
        self.written.longest = Some(longest_of(&first.0).max(longest_of(&again.0)) + self.at_once);
        let found = search(self).await;
        self.written.longest = None;
        self.plans.retain(|x, _| before.contains(x));
        found
    }

    /// The fastest ways for the sizes of this run.
    pub(super) async fn fastest(&mut self, given: &Given, all: &[Made]) -> Result<Ways, Stop> {
        if !self.found.contains_key(all) {
            let facts = if self.asks.is_remembering().await { Some(self.facts(all)) } else { None };
            let known = match &facts {
                Some(facts) => self.asks.remembered(facts.clone()).await,
                None => None,
            };
            let chosen = match known {
                Some(chosen) => chosen,
                None => {
                    let chosen = match self.tried(all, async |x: &mut Planner| x.measure(all).await).await {
                        // Whatever the search met, the first plan serves (ADR 0064).
                        Err(Stop::NotYet(_)) => Chosen::default(),
                        found => found?,
                    };
                    if let Some(facts) = facts.filter(|_| !chosen.ways.is_empty()) {
                        self.asks.remember(facts, chosen.clone()).await;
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
    pub(super) async fn leaner(&mut self, given: &Given, all: &[Made]) -> Result<Option<Ways>, Stop> {
        let mut x = Try { given: given.clone(), ..Try::default() };
        let Parts { choices, .. } = Parts::new(&self.program, all, Origins::FIRST, &mut self.written)?;
        let mut stored: Vec<(Id, f64)> = choices.into_iter().filter(|x| x.1.has_table_at_first()).map(|(id, counts)| (id, counts.times / counts.cells)).collect();
        stored.sort_by(|a, b| a.1.total_cmp(&b.1).then(a.0.cmp(&b.0)));
        let without = |count: usize| -> Ways { stored[..count].iter().map(|x| (x.0, Origin::Again)).collect() };
        let mut is_fit = async |new: &mut Planner, count: usize| match new.plan(all, &without(count)) {
            Ok(mut plan) => new.fits(&mut plan, &mut x, all, &mut { u64::MAX }).await,
            // This way cannot be prepared.
            Err(_) => Ok(false),
        };
        // Few at first, because each one that leaves can make the code of the others longer.
        let (mut low, mut high) = (0, 1.min(stored.len()));
        while high > low && !is_fit(self, high).await? {
            (low, high) = (high, (high * 2).min(stored.len()));
        }
        if high == low {
            return Ok(None);
        }
        while low + 1 < high {
            let middle = (low + high) / 2;
            if is_fit(self, middle).await? { high = middle } else { low = middle }
        }
        Ok(Some(without(high)))
    }

    /// The fastest ways that fit for a run of this size, when those chosen for all the sizes do not.
    pub(super) async fn smallest(&mut self, given: &Given, all: &[Made]) -> Result<Ways, Stop> {
        let of_this_run = || Try { given: given.clone(), ..Try::default() };
        let ways = self.plan(all, &[])?.choices;
        let mut ways = self.that_fit(ways, of_this_run(), all).await?;
        let mut plan = self.plan(all, &ways)?;
        if self.fits(&mut plan, &mut of_this_run(), all, &mut { u64::MAX }).await?
            && let Some(found) = self.search(&ways, &ways, &mut of_this_run(), all, &mut { u64::MAX }).await?
        {
            ways = found;
        }
        self.smallest.insert((all.to_vec(), size_of(given)), (ways.clone(), self.asks.available().await));
        Ok(ways)
    }
    /// The same, when they were already looked for. With more memory than then, others can be faster.
    pub(super) async fn known_smallest(&self, given: &Given, all: &[Made]) -> Option<Ways> {
        if self.smallest.is_empty() {
            return None;
        }
        let available = self.asks.available().await;
        self.smallest.get(&(all.to_vec(), size_of(given))).filter(|x| available <= x.1).map(|x| x.0.clone())
    }

    /// The fastest settings of each kernel for these sizes, each one measured alone: they change neither what it reads nor what
    /// it gives.
    async fn settle(&mut self, x: &mut Try, ways: &Ways) -> Result<(), Stop> {
        for rank in 0..self.placed.len() {
            if ways.iter().any(|x| self.placed[rank].gives.value() == Some(x.0)) {
                self.settle_one(x, rank).await?;
            }
        }
        Ok(())
    }
    async fn settle_one(&mut self, x: &mut Try, rank: usize) -> Result<(), Stop> {
        if x.settings.contains_key(&rank) {
            return Ok(());
        }
        let mut best = (0, f64::INFINITY);
        for setting in 1..=self.used[rank].kernel.settings.len() as u32 {
            let items = [Item::Part(Arc::new(self.placed[rank].part(rank, setting)))];
            // How far a table that the kernel reads goes can depend on what the runs keep.
            let read = self.placed[rank].tables.iter().filter_map(|x| if let Table::Made(made) = x { Some(made) } else { None });
            let (_, asked) = self.sizes_of(&items, read);
            match self.ask(&asked, &mut x.room, &x.given).await {
                Ok(()) => {}
                Err(Stop::Hardware(failure)) => return Err(Stop::Hardware(failure)),
                Err(_) => break,
            }
            match self.accept(&items, &mut x.room, &x.given).await {
                Err(Stop::Unfit(_)) => continue,
                found => found?,
            }
            let mut work = self.ready(&items).all;
            match Box::pin(self.prepare(&work)).await {
                Ok(()) => {}
                Err(Stop::Hardware(Failure::Lacks(_) | Failure::Refused)) => continue,
                Err(stop) => return Err(stop),
            }
            // The first one that serves is known even when there is no room to measure it.
            let time = Box::pin(self.time_of(&mut work, x, best.1)).await?.unwrap_or(f64::INFINITY);
            if best.0 == 0 || time < best.1 {
                best = (setting, time);
            }
        }
        x.settings.insert(rank, best.0);
        Ok(())
    }
    /// The settings of this kernel for a run whose sizes those that were chosen do not accept, or 0 when none does.
    pub(super) async fn other_settings(&mut self, rank: usize, given: &Given) -> Result<u32, Stop> {
        let key = (rank, size_of(given));
        if let Some(x) = self.others.get(&key) {
            return Ok(*x);
        }
        let mut x = Try { given: given.clone(), ..Try::default() };
        self.settle_one(&mut x, rank).await?;
        self.others.insert(key, x.settings[&rank]);
        Ok(x.settings[&rank])
    }

    async fn measure(&mut self, all: &[Made]) -> Result<Chosen, Stop> {
        let ways = self.plan(all, &[])?.choices;
        if ways.is_empty() {
            return Ok(Chosen::default());
        }
        let ways = self.that_fit(ways, self.invented(0.0), all).await?;
        let mut first = self.plan(all, &ways)?;
        let mut most = u64::MAX;
        let mut tries = self.tries(&mut first, all, &mut most).await?;
        // The fastest plan at each size.
        let mut plans: Vec<Ways> = vec![];
        let mut fastest = ways.clone();
        for (k, x) in tries.iter_mut().enumerate() {
            // A plan that cannot be measured at a size says nothing there, nor at the larger ones.
            let Some(found) = self.search(&ways, &fastest, x, all, &mut most).await? else {
                tries.truncate(k);
                break;
            };
            fastest = found;
            plans.push(fastest.clone());
        }
        let Some(last) = tries.last_mut() else { return Ok(Chosen::default()) };
        let mut plan = self.plan(all, &fastest)?;
        let least = self.bytes_of(&mut plan, last, all).await?.unwrap_or(0);
        let sizes: Vec<u64> = tries.iter().map(Try::size).collect();
        // The choices of a plan serve together, so all of them change at the same size. Apart, a kernel could end before the
        // one that takes its place begins.
        let mut starts = vec![0];
        for k in 1..plans.len() {
            let mut more = [0.0; 2];
            for (more, x) in more.iter_mut().zip(&mut tries[k - 1..=k]) {
                let mut times = [0.0; 2];
                for (time, k) in times.iter_mut().zip([k - 1, k]) {
                    *time = self.total(all, &plans[k], x, f64::INFINITY).await?.and_then(|x| x.0).unwrap_or(f64::INFINITY);
                }
                *more = times[1] - times[0];
            }
            let start = match changes(&sizes[k - 1..=k], &more)[..] {
                [_, (start, _)] => start,
                [(_, true)] => sizes[k - 1] + 1,
                _ => sizes[k],
            };
            starts.push(start);
        }
        let plans: Vec<(u64, Ways)> = starts.into_iter().zip(plans).collect();
        Ok(Chosen::new(&plans, (least, most)))
    }

    /// The minimum, the middle and the maximum. The maximum is that of the program, or the largest that fits. `most` is
    /// what a larger one needs.
    async fn tries(&mut self, plan: &mut Plan, all: &[Made], most: &mut u64) -> Result<Vec<Try>, Stop> {
        let mut found = vec![self.invented(0.0)];
        if !self.fits(plan, &mut found[0], all, most).await? {
            return Ok(vec![]);
        }
        let mut last = self.invented(1.0);
        let mut part = 1.0;
        if last.given.sizes != found[0].given.sizes && !self.fits(plan, &mut last, all, most).await? {
            let (mut low, mut high) = ((0.0, self.invented(0.0)), (1.0, last));
            loop {
                let middle = (low.0 + high.0) / 2.0;
                let mut x = self.invented(middle);
                if x.given.sizes == low.1.given.sizes || x.given.sizes == high.1.given.sizes {
                    break;
                }
                // Only the maximum of the program says that more memory would serve.
                if self.fits(plan, &mut x, all, &mut { u64::MAX }).await? { low = (middle, x) } else { high = (middle, x) }
            }
            (part, last) = low;
        }
        let mut middle = self.invented(part / 2.0);
        if self.fits(plan, &mut middle, all, &mut { u64::MAX }).await? {
            found.push(middle);
        }
        found.push(last);
        // The sizes that are the same are tried once.
        found.dedup_by(|a, b| a.given.sizes == b.given.sizes);
        Ok(found)
    }

    /// Everything that this value can come from, when `settings` says which ones of each kernel serve.
    pub(super) fn origins(&self, id: Id, settings: impl Fn(usize) -> Vec<u32>) -> Vec<Origin> {
        let is_written = matches!(self.program.step(id), Step::ForAll { .. }) || self.written.cuts.contains(&id);
        let mut all = if is_written { vec![Origin::Table] } else { vec![Origin::Again, Origin::Table] };
        for (rank, _) in self.placed.iter().enumerate().filter(|x| x.1.gives.value() == Some(id)) {
            for setting in settings(rank) {
                let to: &[To] = if self.used[rank].kernel.joined.is_some() { &[To::Table, To::Next] } else { &[To::Table] };
                all.extend(to.iter().map(|&to| Origin::Kernel { rank, setting, to }));
            }
        }
        all
    }
    /// The same ways, but for this value, which comes from each of its other origins.
    fn others(&self, ways: &Ways, k: usize, settings: &HashMap<usize, u32>) -> Vec<Ways> {
        let (id, now) = ways[k];
        // A kernel that does not serve has no settings.
        let all = self.origins(id, |rank| settings.get(&rank).copied().filter(|x| *x > 0).into_iter().collect());
        let with = |origin: Origin| {
            let mut ways = ways.clone();
            ways[k].1 = origin;
            ways
        };
        all.into_iter().filter(|x| *x != now).map(with).collect()
    }
    /// The same change everywhere else where the program asks the same questions, and every value that changes with it. Which
    /// values stand together in another layer is a guess from their order, so only the time of this plan says whether it serves.
    fn everywhere(&self, before: &Ways, after: &Ways, values: &[usize], settings: &HashMap<usize, u32>) -> Option<(Ways, Vec<usize>)> {
        let mut alike: HashMap<&Vec<usize>, Vec<usize>> = HashMap::new();
        for (k, (id, _)) in before.iter().enumerate() {
            if let Some(questions) = self.questions.get(id) {
                alike.entry(questions).or_default().push(k);
            }
        }
        let like = |k: usize| alike.get(self.questions.get(&before[k].0)?);
        // The same origin, for another value.
        let there = |k: usize, origin: Origin| {
            let Origin::Kernel { rank, to, .. } = origin else { return Some(origin) };
            let is_whole = |x: usize| matches!(self.placed[x].gives, Made::Whole(_));
            let is_same = |x: &usize| self.placed[*x].gives.value() == Some(before[k].0) && self.used[*x].answer == self.used[rank].answer && is_whole(*x) == is_whole(rank);
            let rank = (0..self.placed.len()).find(is_same)?;
            Some(Origin::Kernel { rank, setting: settings.get(&rank).copied().filter(|x| *x > 0)?, to })
        };
        let first = like(values[0])?;
        let here = first.iter().position(|x| *x == values[0])?;
        let (mut ways, mut all) = (after.clone(), values.to_vec());
        for other in (0..first.len()).filter(|x| *x != here) {
            let mut moved = vec![];
            for &k in values {
                let Some(like) = like(k).filter(|x| x.len() % first.len() == 0) else { break };
                let (Some(rank), each) = (like.iter().position(|x| *x == k), like.len() / first.len()) else { break };
                let Some(&to) = (rank + other * each).checked_sub(here * each).and_then(|x| like.get(x)) else { break };
                match there(to, after[k].1) {
                    Some(origin) if there(to, before[k].1) == Some(before[to].1) && !all.contains(&to) => moved.push((to, origin)),
                    _ => break,
                }
            }
            if moved.len() == values.len() {
                moved.iter().for_each(|x| ways[x.0].1 = x.1);
                all.extend(moved.iter().map(|x| x.0));
            }
        }
        (all.len() > values.len()).then_some((ways, all))
    }
    /// This faster plan, or the one that makes the same change everywhere when it is faster still.
    async fn replay(&mut self, now: &Ways, found: Better, x: &mut Try, all: &[Made], most: &mut u64) -> Result<Better, Stop> {
        if let Some((ways, values)) = self.everywhere(now, &found.0, &found.3, &x.settings)
            && let Some((Some(time), items)) = self.total(all, &ways, x, found.1).await?
            && time < found.1
            && let Ok(mut plan) = self.plan(all, &ways)
            && self.fits(&mut plan, x, all, most).await?
        {
            return Ok((ways, time, items, values));
        }
        Ok(found)
    }
    fn is_small(&self, ways: &Ways, values: &[usize], settings: &HashMap<usize, u32>) -> bool {
        is_small(&values.iter().map(|&k| self.others(ways, k, settings).len()).collect::<Vec<_>>())
    }

    async fn layout_for(&mut self, plan: &mut Plan, x: &mut Try, all: &[Made]) -> Result<Layout, Stop> {
        self.asked_for(&plan.asked, &plan.items, x).await?;
        self.layout(plan, &mut x.room, &x.given, all).await
    }
    /// The bytes that a plan needs, with room for what one part reads and never changes. None when a size has no answer.
    async fn bytes_of(&mut self, plan: &mut Plan, x: &mut Try, all: &[Made]) -> Result<Option<u64>, Stop> {
        match self.layout_for(plan, x, all).await {
            Ok(layout) => Ok(Some(layout.most)),
            Err(Stop::Hardware(failure)) => Err(Stop::Hardware(failure)),
            Err(_) => Ok(None),
        }
    }
    /// Whether a plan fits. When it does not, `most` is not more than what it needs.
    async fn fits(&mut self, plan: &mut Plan, x: &mut Try, all: &[Made], most: &mut u64) -> Result<bool, Stop> {
        let bytes = self.bytes_of(plan, x, all).await?;
        let available = self.asks.available().await;
        let is_fit = bytes.is_some_and(|x| x <= available);
        if !is_fit {
            *most = bytes.unwrap_or(u64::MAX).min(*most);
        }
        Ok(is_fit)
    }

    /// The fastest ways found at these sizes. The search starts from `near`, the fastest ways at other sizes, because few of them
    /// change with the size.
    async fn search(&mut self, first: &Ways, near: &Ways, x: &mut Try, all: &[Made], most: &mut u64) -> Result<Option<Ways>, Stop> {
        self.settle(x, first).await?;
        // The settings of a kernel are those of these sizes, and it does not serve when none is accepted.
        let of_these_sizes = |&(id, origin): &(Id, Origin)| match origin {
            Origin::Kernel { rank, to, .. } => match x.settings[&rank] {
                0 => (id, Origin::Table),
                setting => (id, Origin::Kernel { rank, setting, to }),
            },
            _ => (id, origin),
        };
        let near: Ways = near.iter().map(of_these_sizes).collect();
        let mut now = first.clone();
        let Some((Some(mut best), mut items)) = self.total(all, &now, x, f64::INFINITY).await? else { return Ok(None) };
        // At other sizes it can be much slower than the first ones, so it is given up as soon as it takes longer.
        if near != now
            && let Some((Some(time), new)) = self.total(all, &near, x, best).await?
            && let Ok(mut plan) = self.plan(all, &near)
            && self.fits(&mut plan, x, all, most).await?
        {
            (now, best, items) = (near, time, new);
        }
        self.stay_near(&now, x, all).await?;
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
                let Some((ways, time, new, pair)) = self.together(&now, x, all, most, (best, &items), &changed, &refused, &mut judged).await? else {
                    if is_whole {
                        break;
                    }
                    // A value can also count only inside of what another one would change, so all of them are tried once more.
                    (judged, is_whole) = (HashSet::new(), true);
                    self.stay_near(&now, x, all).await?;
                    continue;
                };
                is_whole = false;
                let (ways, time, new, pair) = self.replay(&now, (ways, time, new, pair), x, all, most).await?;
                self.stay_near(&ways, x, all).await?;
                forget(&mut judged, &changed, &items, &new, &pair);
                waiting.extend((0..now.len()).filter(|i| !pair.contains(i) && pair.iter().any(|&k| !changed[*i].is_disjoint(&changed[k]))));
                (now, best, items) = (ways, time, new);
                continue;
            };
            let mut touched: Option<HashSet<usize>> = None;
            let mut better: Option<(Ways, f64, HashSet<usize>)> = None;
            for ways in self.others(&now, k, &x.settings) {
                let least = better.as_ref().map_or(best, |x| x.1);
                let Some((time, new)) = self.total(all, &ways, x, least).await? else { continue };
                touched.get_or_insert_default().extend(items.symmetric_difference(&new));
                let Some(time) = time.filter(|x| *x < least) else { continue };
                let Ok(mut plan) = self.plan(all, &ways) else { continue };
                if !self.fits(&mut plan, x, all, most).await? {
                    refused.insert(k);
                    continue;
                }
                better = Some((ways, time, new));
            }
            changed[k] = touched.unwrap_or_else(|| std::mem::take(&mut changed[k]));
            let Some((ways, time, new)) = better else { continue };
            is_whole &= judged.is_empty();
            let (ways, time, new, values) = self.replay(&now, (ways, time, new, vec![k]), x, all, most).await?;
            self.stay_near(&ways, x, all).await?;
            forget(&mut judged, &changed, &items, &new, &values);
            (now, best, items) = (ways, time, new);
            // What the others became by following this value was not tried against their other ways.
            let is_touched = |i: &usize| *i != k && (values.contains(i) || values.iter().any(|&k| !changed[*i].is_disjoint(&changed[k])));
            let more: Vec<usize> = (0..now.len()).filter(|i| !waiting.contains(i)).filter(is_touched).collect();
            waiting.extend(more);
        }
        Ok(Some(now))
    }

    /// A faster plan that fits, where the ways of several values change.
    #[allow(clippy::too_many_arguments)]
    async fn together(&mut self, now: &Ways, x: &mut Try, all: &[Made], most: &mut u64, (best, items): (f64, &HashSet<usize>), changed: &[HashSet<usize>], refused: &HashSet<usize>, judged: &mut HashSet<Vec<usize>>) -> Result<Option<Better>, Stop> {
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
            if self.is_small(now, &group, &x.settings) && !judged.contains(&group) {
                if let Some(better) = self.every(now, &group, x, all, most, best).await? {
                    return Ok(Some(better));
                }
                judged.insert(group);
            }
        }
        if self.is_small(now, &(0..now.len()).collect::<Vec<_>>(), &x.settings) {
            return Ok(None);
        }
        match self.pair(now, x, all, most, best, changed, refused, judged).await? {
            None => self.chain(now, x, all, most, (best, items), changed).await,
            found => Ok(found),
        }
    }

    /// The fastest plan that fits among all those where only these values change, when it is faster.
    async fn every(&mut self, now: &Ways, group: &[usize], x: &mut Try, all: &[Made], most: &mut u64, best: f64) -> Result<Option<Better>, Stop> {
        let mut faster = vec![];
        let mut every = vec![(now.clone(), vec![])];
        for &k in group {
            let more: Vec<(Ways, Vec<usize>)> = every.iter().flat_map(|(ways, values)| {
                let values = [&values[..], &[k]].concat();
                self.others(ways, k, &x.settings).into_iter().map(move |x| (x, values.clone()))
            }).collect();
            every.extend(more);
        }
        for (ways, values) in every.into_iter().skip(1) {
            // When no plan fits yet, most of these do not either. A plan that needs little memory can be very slow, so only
            // those that fit are measured.
            if best.is_infinite() {
                let Ok(mut plan) = self.plan(all, &ways) else { continue };
                if !self.fits(&mut plan, x, all, most).await? {
                    continue;
                }
            }
            if let Some((Some(time), items)) = self.total(all, &ways, x, best).await?
                && time < best
            {
                faster.push((ways, time, items, values));
            }
        }
        faster.sort_by(|a, b| a.1.total_cmp(&b.1));
        for better in faster {
            if let Ok(mut plan) = self.plan(all, &better.0)
                && self.fits(&mut plan, x, all, most).await?
            {
                return Ok(Some(better));
            }
        }
        Ok(None)
    }

    /// A faster plan that fits, where the ways of two values change. They have to share a part, or one of them has to make
    /// room for the other.
    #[allow(clippy::too_many_arguments)]
    async fn pair(&mut self, now: &Ways, x: &mut Try, all: &[Made], most: &mut u64, best: f64, changed: &[HashSet<usize>], refused: &HashSet<usize>, judged: &mut HashSet<Vec<usize>>) -> Result<Option<Better>, Stop> {
        for i in 0..now.len() {
            for j in i + 1..now.len() {
                if changed[i].is_disjoint(&changed[j]) && !refused.contains(&i) && !refused.contains(&j) {
                    continue;
                }
                if judged.contains(&vec![i, j]) {
                    continue;
                }
                let mut is_faster = false;
                for ways in self.others(now, i, &x.settings).iter().flat_map(|ways| self.others(ways, j, &x.settings)).collect::<Vec<_>>() {
                    let Some((Some(time), items)) = self.total(all, &ways, x, best).await?.filter(|x| x.0.is_some_and(|time| time < best)) else { continue };
                    is_faster = true;
                    let Ok(mut plan) = self.plan(all, &ways) else { continue };
                    if self.fits(&mut plan, x, all, most).await? {
                        return Ok(Some((ways, time, items, vec![i, j])));
                    }
                }
                if !is_faster {
                    judged.insert(vec![i, j]);
                }
            }
        }
        Ok(None)
    }

    /// A faster plan that fits, where the ways of more than two values change. Each value changes once, the one that gives the
    /// fastest plan first, even when this plan is slower than the one before. One of the plans on the way can be the fastest.
    /// It ends when the new parts alone would take as long as the whole plan that they have to beat.
    async fn chain(&mut self, now: &Ways, x: &mut Try, all: &[Made], most: &mut u64, (best, items): (f64, &HashSet<usize>), changed: &[HashSet<usize>]) -> Result<Option<Better>, Stop> {
        let (mut ways, mut done): (Ways, Vec<usize>) = (now.clone(), vec![]);
        let (mut time, mut items) = (best, items.clone());
        // How much longer the plan takes with each value changed, and the parts that change. It is the same while they stay.
        let mut known: HashMap<(Id, Origin), (Time, HashSet<usize>)> = HashMap::new();
        while done.len() < now.len() {
            let mut next: Option<(f64, usize, Ways)> = None;
            let left = (0..now.len()).filter(|k| !done.contains(k) && (done.is_empty() || done.iter().any(|&i| !changed[i].is_disjoint(&changed[*k]))));
            for (k, new) in left.flat_map(|k| self.others(&ways, k, &x.settings).into_iter().map(move |x| (k, x))).collect::<Vec<_>>() {
                let most = next.as_ref().map_or(2.0 * best, |x| x.0);
                let more = match known.get(&new[k]) {
                    Some((Time::Is(more), _)) => *more,
                    Some((Time::Over(more), _)) if time + more >= most => continue,
                    _ => {
                        let found = self.total(all, &new, x, most).await?;
                        let touched = found.as_ref().map_or_else(|| changed[k].clone(), |x| items.symmetric_difference(&x.1).copied().collect());
                        let more = match found {
                            Some((Some(found), _)) => Time::Is(found - time),
                            Some((None, _)) => Time::Over(most - time),
                            None => Time::Over(f64::INFINITY),
                        };
                        known.insert(new[k], (more, touched));
                        let Time::Is(more) = more else { continue };
                        more
                    }
                };
                if time + more < most {
                    next = Some((time + more, k, new));
                }
            }
            let Some((_, k, faster)) = next else { break };
            ways = faster;
            self.stay_near(&ways, x, all).await?;
            let Some((Some(found), new)) = self.total(all, &ways, x, f64::INFINITY).await? else { break };
            known.retain(|_, x| items.symmetric_difference(&new).all(|item| !x.1.contains(item)));
            (time, items) = (found, new);
            done.push(k);
            if time < best
                && let Ok(mut plan) = self.plan(all, &ways)
                && self.fits(&mut plan, x, all, most).await?
            {
                return Ok(Some((ways, time, items, done)));
            }
        }
        Ok(None)
    }

    /// These ways, or others that need less memory until a run fits.
    async fn that_fit(&mut self, mut ways: Ways, mut x: Try, all: &[Made]) -> Result<Ways, Stop> {
        self.settle(&mut x, &ways).await?;
        let settings = x.settings.clone();
        let mut bytes = async |new: &mut Planner, ways: &Ways| match new.plan(all, ways) {
            Ok(mut plan) => new.bytes_of(&mut plan, &mut x, all).await.map(|x| x.unwrap_or(u64::MAX)),
            Err(_) => Ok(u64::MAX),
        };
        let mut least = bytes(self, &ways).await?;
        let group: Vec<usize> = (0..ways.len()).collect();
        if least > self.asks.available().await && self.is_small(&ways, &group, &settings) {
            return Ok(self.every(&ways, &group, &mut x, all, &mut { u64::MAX }, f64::INFINITY).await?.map_or(ways, |x| x.0));
        }
        while least > self.asks.available().await {
            let mut better = None;
            for ways in (0..ways.len()).flat_map(|k| self.others(&ways, k, &settings)).collect::<Vec<_>>() {
                let found = bytes(self, &ways).await?;
                if found < least {
                    (least, better) = (found, Some(ways));
                }
            }
            let Some(better) = better else { break };
            ways = better;
        }
        Ok(ways)
    }

    async fn asked_for(&mut self, asked: &[Made], items: &[Item], x: &mut Try) -> Result<(), Stop> {
        self.ask(asked, &mut x.room, &x.given).await?;
        self.accept(items, &mut x.room, &x.given).await
    }
    /// The seconds that a plan takes, when it is at most `most`, and the addresses of its items. None when it cannot be
    /// prepared.
    async fn total(&mut self, all: &[Made], ways: &Ways, x: &mut Try, most: f64) -> Result<Option<Total>, Stop> {
        if let Some(near) = x.near.take() {
            let found = self.total_near(&near, ways, x, most).await;
            x.near = Some(near);
            if let Some(found) = found? {
                debug_assert!(self.write(all, ways).is_ok_and(|x| x.0.iter().map(Item::address).collect::<HashSet<_>>() == found.1), "the parts that changed do not make the whole plan");
                return Ok(Some(found));
            }
        }
        self.total_of_all(all, ways, x, most).await
    }
    /// Makes the next tries start from these ways, whose parts are all measured.
    async fn stay_near(&mut self, ways: &Ways, x: &mut Try, all: &[Made]) -> Result<(), Stop> {
        x.near = None;
        let Some((Some(time), items)) = self.total_of_all(all, ways, x, f64::INFINITY).await? else { return Ok(()) };
        let ways: HashMap<Id, Origin> = ways.iter().copied().collect();
        let origins = Origins { chosen: &|id| ways.get(&id).copied(), placed: &self.placed, ..Origins::FIRST };
        let pieces = Pieces::new(all, Parts::new(&self.program, all, origins, &mut self.written)?);
        let mut asked = HashMap::new();
        pieces.all().flat_map(|piece| self.asked_by_piece(&piece)).for_each(|made| *asked.entry(made).or_default() += 1);
        x.near = Some(Near { ways, pieces, items, asked, nanoseconds: nanoseconds(time) });
        Ok(())
    }
    fn asked_by_piece(&self, piece: &Changed) -> Vec<Made> {
        self.sizes_of(piece.item.as_slice(), piece.makes.iter()).1
    }
    /// The same as [`Planner::total`], from the parts that change alone. None when they do not say it.
    async fn total_near(&mut self, near: &Near, ways: &Ways, x: &mut Try, most: f64) -> Result<Option<Total>, Stop> {
        let changed: HashMap<Id, Origin> = ways.iter().filter(|x| near.ways.get(&x.0) != Some(&x.1)).copied().collect();
        if ways.len() != near.ways.len() {
            return Ok(None);
        }
        let values: Vec<Id> = changed.keys().copied().collect();
        let origins = Origins { chosen: &|id| changed.get(&id).or_else(|| near.ways.get(&id)).copied(), placed: &self.placed, ..Origins::FIRST };
        let Some(change) = near.pieces.changed(&self.program, &values, origins, &mut self.written) else { return Ok(None) };
        let (mut time, mut addresses, mut asked) = (near.nanoseconds, near.items.clone(), near.asked.clone());
        for piece in &change.gone {
            if let Some(item) = &piece.item {
                addresses.remove(&item.address());
                time -= nanoseconds(x.items[&item.address()]);
            }
            self.asked_by_piece(piece).iter().for_each(|made| *asked.get_mut(made).expect("this piece asked for it") -= 1);
        }
        change.new.iter().flat_map(|piece| self.asked_by_piece(piece)).for_each(|made| *asked.entry(made).or_default() += 1);
        let items: Vec<Item> = change.new.into_iter().filter_map(|x| x.item).collect();
        addresses.extend(items.iter().map(Item::address));
        let needed: Vec<Made> = asked.iter().filter(|x| *x.1 > 0).map(|x| x.0.clone()).collect();
        match self.asked_for(&needed, &items, x).await {
            Ok(()) => {}
            Err(Stop::Hardware(failure)) => return Err(Stop::Hardware(failure)),
            Err(_) => return Ok(None),
        }
        for (made, count) in &asked {
            match (near.asked.contains_key(made), *count > 0) {
                (true, false) => time -= nanoseconds(x.asked[made]),
                (false, true) => {
                    let Some(found) = self.time_to_ask(made, x).await? else { return Ok(None) };
                    time += nanoseconds(found);
                }
                _ => {}
            }
        }
        Ok(self.with_items(&items, time, x, most).await?.map(|time| (time, addresses)))
    }
    /// The seconds to calculate a size that only the hardware can say.
    async fn time_to_ask(&mut self, asked: &Made, x: &mut Try) -> Result<Option<f64>, Stop> {
        if let Some(time) = x.asked.get(asked) {
            return Ok(Some(*time));
        }
        let Some((Some(found), _)) = Box::pin(self.total_of_all(std::slice::from_ref(asked), &vec![], x, f64::INFINITY)).await? else { return Ok(None) };
        x.asked.insert(asked.clone(), found);
        Ok(Some(found))
    }
    /// The seconds of these items after this time, when it is at most `most`. None when one of them cannot be prepared.
    async fn with_items(&mut self, items: &[Item], mut time: i64, x: &mut Try, most: f64) -> Result<Option<Option<f64>>, Stop> {
        let (known, new): (Vec<&Item>, Vec<&Item>) = items.iter().partition(|item| x.items.contains_key(&item.address()));
        time += known.iter().map(|item| nanoseconds(x.items[&item.address()])).sum::<i64>();
        let new: Vec<Item> = new.into_iter().cloned().collect();
        for (item, work) in new.iter().zip(&mut self.ready(&new).all) {
            let found = match Box::pin(self.time_of(std::slice::from_mut(work), x, most - seconds(time))).await {
                Err(Stop::Hardware(Failure::Lacks(_) | Failure::Refused)) => return Ok(None),
                found => found?,
            };
            let Some(found) = found else { return Ok(Some(None)) };
            x.items.insert(item.address(), found);
            time += nanoseconds(found);
        }
        Ok(Some(Some(seconds(time)).filter(|x| *x <= most)))
    }
    /// The same as [`Planner::total`], with the whole plan written.
    async fn total_of_all(&mut self, all: &[Made], ways: &Ways, x: &mut Try, most: f64) -> Result<Option<Total>, Stop> {
        let Ok((items, made, _)) = self.write(all, ways) else { return Ok(None) };
        let addresses = items.iter().map(Item::address).collect();
        let (_, asked) = self.sizes_of(&items, made.keys());
        match self.asked_for(&asked, &items, x).await {
            Ok(()) => {}
            Err(Stop::Hardware(failure)) => return Err(Stop::Hardware(failure)),
            Err(_) => return Ok(None),
        }
        let mut time = 0;
        // Each run asks the hardware again for the sizes that only it can calculate.
        for asked in &asked {
            let Some(found) = self.time_to_ask(asked, x).await? else { return Ok(None) };
            time += nanoseconds(found);
        }
        Ok(self.with_items(&items, time, x, most).await?.map(|time| (time, addresses)))
    }

    /// The seconds that this work takes. None when it takes more than `most`, or when a part has no room.
    async fn time_of(&mut self, work: &mut [Work], x: &mut Try, most: f64) -> Result<Option<f64>, Stop> {
        let mut all = 0.0;
        for work in work {
            let time = match work {
                Work::Part(ready) => self.time_of_part(ready, x, most - all).await?,
                // One step in the middle counts for all of them.
                Work::Steps { along, count, starts, nexts } => {
                    let count = self.extent(*count, &x.room, &x.given)?;
                    let starts = Box::pin(self.time_of(&mut starts.all, x, most - all)).await?;
                    x.room.steps.insert(*along, count.div_ceil(2));
                    match starts {
                        Some(starts) if count > 0 => Box::pin(self.time_of(&mut nexts.all, x, (most - all - starts) / count as f64)).await?.map(|x| starts + x * count as f64),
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

    async fn time_of_part(&mut self, ready: &mut Ready, x: &mut Try, most: f64) -> Result<Option<f64>, Stop> {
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
        let done = self.alone(ready, x, most).await;
        self.asks.free(std::mem::take(&mut x.room.all)).await;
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
    async fn alone(&mut self, ready: &mut Ready, x: &mut Try, most: f64) -> Result<Duration, Stop> {
        let Try { given, room, .. } = x;
        let mut tables = vec![];
        room.is_large = self.is_large();
        for &extent in ready.part.sizes.iter().chain(&ready.part.threads) {
            // The largest natural says what the code holds, and not how large something is.
            room.is_large |= extent != Extent::Most && self.extent(extent, room, given)? > u32::MAX as u64;
        }
        for table in &ready.part.tables {
            let (count, bytes) = self.size_of(table, room, given)?;
            room.is_large |= count > u32::MAX as u64;
            let is_there = match table {
                Table::Numbers(id) => self.constants.contains_key(id),
                Table::Kept(_) => true,
                _ => false,
            };
            if !is_there {
                tables.push((table.clone(), bytes));
            }
        }
        for (table, bytes) in tables {
            // How far a kernel goes, when this table says it. It does nothing when this is 0.
            let goes_to = match ready.part.does {
                Does::Kernel { rank, setting, .. } if ready.part.of_kernel().contains(&table) => match self.used[rank].at_least.iter().find(|x| x.0 == table) {
                    Some((_, size)) => Some(self.accepted(rank, setting, room)?.work.values[size] as u32),
                    None => None,
                },
                _ => None,
            };
            let memory = match &table {
                Table::Starts(_) => {
                    let starts = self.read_first(&table, room, given)?;
                    self.asks.new_memory_with(starts, bytes).await?
                }
                // The sizes of this part follow from these numbers, so it reads the same ones.
                Table::Numbers(id) if goes_to.is_none() => self.asks.new_memory_with(given.tables[id].clone(), bytes).await?,
                _ => self.asks.new_memory(bytes).await?,
            };
            room.all.push(memory);
            if goes_to.is_some() || !matches!(table, Table::Starts(_) | Table::Numbers(_)) {
                // Nobody calculated it, so it holds a number that it can hold.
                let number = parts::held(&table).map_or(0.0, |id| parts::nearest(&self.program, id));
                let two = |x: u32| (x as u64 | (x as u64) << 32).to_le_bytes();
                let with = match (goes_to, parts::store_of(&self.program, &table)) {
                    (Some(x), _) => two(x),
                    (None, Store::Natural) => two(number as u32),
                    (None, Store::Wide) => number.to_le_bytes(),
                    (None, Store::Real(_)) => [0; 8],
                };
                self.asks.fill(memory, bytes, with).await?;
            }
            room.tables.insert(table, (memory, 0));
        }
        let held: u64 = ready.held.iter().map(|&of| super::bytes(self.count(&ready.part.threads, room, given).unwrap_or(0), super::bits(of, room.is_large))).sum();
        if held > 0 {
            let memory = self.asks.new_memory(held).await?;
            room.all.push(memory);
            room.held = Some(memory);
        }
        let aim = Aim::Measure(Duration::try_from_secs_f64(most.max(0.0)).unwrap_or(Duration::MAX));
        // Hardware that was at rest is slower at first, and so is a code that never ran. So the part runs again while it gets
        // faster.
        let mut shortest = self.launch(ready, room, given, aim).await?;
        loop {
            let time = self.launch(ready, room, given, aim).await?;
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
