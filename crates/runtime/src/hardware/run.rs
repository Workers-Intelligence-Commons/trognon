//! Runs the programs: it takes each one from a state to the next, and answers what the part that decides asks (ADR 0074).

use crate::hardware::backend::{self, Backend};
use crate::hardware::memory::{Constants, sent};
use crate::hardware::remembered_choices::Cache;
use crate::hardware::system;
use crate::kernel_selection::basic_operations::Code;
use crate::kernel_selection::fastest_plan::chosen::{Chosen, Facts};
use crate::kernel_selection::fastest_plan::kernels::Compiled;
use crate::kernel_selection::fastest_plan::planner::{Given, Planner, Start, Stop, Ways};
use crate::kernel_selection::life::{After, Fusion, Ready, Search, Unusable};
use crate::kernel_selection::requests::{Aim, Answers, Failure, Launch, Limits, Memory, Pace, Prepared, Source, Threads};
use std::{
    collections::HashMap,
    mem::replace,
    ops::{Deref, DerefMut},
    panic::{AssertUnwindSafe, catch_unwind},
    sync::Arc,
    time::{Duration, Instant, SystemTime},
};
use trognon_user_program::{Id, Program};

/// Where a program can be between two calls. It is in the other states only during one.
enum State {
    Search(Search),
    Ready(Ready),
    Unusable(Unusable),
}

/// A program that ended well, with its hardware.
pub struct Sequential {
    state: State,
    /// None once the program is unusable.
    on: Option<OnHardware>,
}

/// Goes from one state to the next until the run is done.
fn run(mut fusion: Fusion, on: &mut OnHardware) -> (Ready, Result<Vec<Vec<u8>>, Stop>) {
    loop {
        fusion = match fusion.next() {
            After::Measure(x) => x.measure(on),
            After::Failed(ready, stop) => return (ready, Err(stop)),
            After::Ready(ready, found) => match ready.run(found).end(on) {
                (ready, Ok(done)) => return (ready, done),
                (ready, Err(again)) => ready.fuse(again),
            },
        };
    }
}

impl Sequential {
    pub fn new(program: Program, backend: Box<dyn Backend>, longest: Duration, constants: &HashMap<Id, &[u8]>) -> Result<Sequential, Stop> {
        let mut on = OnHardware { cache: None, backend, longest, constants: Constants::default() };
        let mut planner = Planner::new(program, on.limits());
        for id in planner.constants() {
            let numbers = constants.get(&id).ok_or(Stop::NotGiven(id))?;
            let bytes = planner.add_constant(id, numbers)?;
            on.constants.add(&mut *on.backend, id, numbers, bytes)?;
        }
        Ok(Sequential { state: State::Search(Search::new(planner)), on: Some(on) })
    }
    /// A program that cannot run, for this reason.
    pub fn unusable(why: Stop) -> Sequential {
        Sequential { state: State::Unusable(Unusable::new(why)), on: None }
    }

    /// Does this work, which gives the next state. When Trognon itself fails in the middle of it, nobody knows what the program
    /// holds, and the runs still have to end with an error, because the software waits for them (ADR 0053).
    fn with<T>(&mut self, work: impl FnOnce(State, &mut OnHardware) -> (State, T)) -> Result<T, Stop> {
        if let State::Unusable(x) = &self.state {
            return Err(x.why());
        }
        let on = self.on.as_mut().expect("only an unusable program has no hardware");
        let state = replace(&mut self.state, State::Unusable(Unusable::new(Stop::Broken)));
        match catch_unwind(AssertUnwindSafe(|| work(state, on))) {
            Ok((state, found)) => {
                self.state = state;
                Ok(found)
            }
            Err(_) => {
                // Giving its memory back can fail too.
                let _ = catch_unwind(AssertUnwindSafe(|| drop(self.on.take())));
                Err(Stop::Broken)
            }
        }
    }

    /// Finds every place of the program where one of these kernels fits (ADR 0060). It is called before the first run.
    pub fn use_kernels(&mut self, kernels: &[Arc<Compiled>]) {
        // What fails here is said by each run.
        let _ = self.with(|state, on| match state {
            State::Search(x) => (State::Search(x.with(kernels, on)), ()),
            _ => unreachable!("the kernels are looked for before the first run"),
        });
    }
    /// Remembers there what the trials find, and looks there before them.
    pub fn remember_in(&mut self, cache: Arc<Cache>) {
        self.on.iter_mut().for_each(|x| x.cache = Some(cache.clone()));
    }

    /// Calculates one run, and gives the bytes of what is wanted. A run that fails leaves what is kept as it was.
    pub fn run(&mut self, given: &Given, wanted: &[Id]) -> Result<Vec<Vec<u8>>, Stop> {
        self.run_from(Start::Run(given, wanted))
    }
    /// The same with exactly these ways, whatever others would do.
    pub fn run_with(&mut self, given: &Given, wanted: &[Id], ways: &Ways) -> Result<Vec<Vec<u8>>, Stop> {
        self.run_from(Start::Exactly(given, wanted, ways))
    }
    fn run_from(&mut self, from: Start) -> Result<Vec<Vec<u8>>, Stop> {
        self.with(|state, on| {
            let fusion = match state {
                State::Search(x) => x.fuse(from),
                State::Ready(x) => x.fuse(from),
                State::Unusable(_) => unreachable!("nothing runs there"),
            };
            let (ready, found) = run(fusion, on);
            (State::Ready(ready), found)
        })?
    }

    /// The name of its state.
    pub fn state(&self) -> &'static str {
        match self.state {
            State::Search(_) => "search",
            State::Ready(_) => "ready",
            State::Unusable(_) => "unusable",
        }
    }
}

/// What decides for a program that can run.
impl Deref for Sequential {
    type Target = Planner;
    fn deref(&self) -> &Planner {
        match &self.state {
            State::Search(x) => x.planner(),
            State::Ready(x) => x.planner(),
            State::Unusable(x) => panic!("nobody decides for a program that cannot run: {:?}", x.why()),
        }
    }
}
impl DerefMut for Sequential {
    fn deref_mut(&mut self) -> &mut Planner {
        match &mut self.state {
            State::Search(x) => x.planner_to_change(),
            State::Ready(x) => x.planner_to_change(),
            State::Unusable(x) => panic!("nobody decides for a program that cannot run: {:?}", x.why()),
        }
    }
}

/// What is looked for to do more steps in the same time.
#[derive(Clone, Copy, PartialEq)]
enum Faster {
    FewerThreads,
    MoreThreads,
    Done,
}
struct OnHardware {
    /// Where the choices are remembered for the next time.
    cache: Option<Arc<Cache>>,
    backend: Box<dyn Backend>,
    /// How long it can be kept busy at once (ADR 0064).
    longest: Duration,
    constants: Constants,
}

impl OnHardware {
    /// What never changes of it.
    pub fn limits(&self) -> Limits {
        let facts = self.backend.facts().into_iter().chain(system::facts()).collect();
        Limits { longest: self.longest, largest_memory: self.backend.largest_memory(), most_groups: self.backend.most_groups(), facts }
    }

    /// Does this again with less on the hardware, as long as there is no room and something can leave.
    fn with_room(&mut self, bytes: u64, take: impl Fn(&mut dyn Backend) -> Result<Memory, Failure>) -> Result<Memory, Stop> {
        loop {
            match take(&mut *self.backend) {
                Err(Failure::NoRoom) => {
                    let missing = bytes.saturating_sub(self.backend.free_bytes());
                    if !self.constants.free_some(&mut *self.backend, missing, &[])? {
                        return Err(Stop::NoRoom);
                    }
                }
                found => return Ok(found?),
            }
        }
    }

    /// Runs one launch, and says how long it took and whether its threads are done.
    fn once(&mut self, launch: Launch, aim: Aim) -> Result<(Duration, bool), Stop> {
        self.send(vec![launch], aim)
    }
}

impl Answers for OnHardware {
    /// What is remembered of these choices, and what they are remembered by.
    fn remembered(&mut self, facts: Facts) -> Option<Chosen> {
        let available = self.available();
        self.cache.as_ref()?.find(&facts, available)
    }
    fn remember(&mut self, facts: Facts, chosen: Chosen) {
        self.cache.iter().for_each(|x| x.add(&facts, &chosen));
    }
    /// Whether somebody asked to remember the choices.
    fn is_remembering(&mut self) -> bool {
        self.cache.as_ref().is_some_and(|x| x.is_wanted())
    }
    /// The bytes that a run can have, when what never changes leaves.
    fn available(&mut self) -> u64 {
        self.backend.free_bytes().saturating_add(self.constants.there())
    }
    fn new_memory(&mut self, bytes: u64) -> Result<Memory, Stop> {
        self.with_room(bytes, |on| on.new_memory(bytes))
    }
    /// New memory with these numbers in it.
    fn new_memory_with(&mut self, numbers: Vec<u8>, bytes: u64) -> Result<Memory, Stop> {
        self.with_room(bytes, |on| sent(on, &numbers, bytes))
    }
    /// Writes these 8 bytes again and again.
    fn fill(&mut self, memory: Memory, bytes: u64, with: [u8; 8]) -> Result<(), Stop> {
        // Only so that the processor does not hold a whole table.
        let all = with.repeat(bytes.min(1 << 24).div_ceil(8) as usize);
        for start in (0..bytes).step_by(all.len()) {
            self.backend.write(memory, start, &all[..all.len().min((bytes - start) as usize)])?;
        }
        Ok(())
    }
    fn read(&mut self, from: Memory, bytes: usize) -> Result<Vec<u8>, Stop> {
        let mut found = vec![0; bytes];
        self.backend.read(from, 0, &mut found)?;
        Ok(found)
    }
    fn free(&mut self, all: Vec<Memory>) {
        all.into_iter().for_each(|x| self.backend.free_memory(x));
    }
    /// Whether this constant has exactly these bytes.
    fn is_constant(&mut self, id: Id, bytes: Vec<u8>) -> bool {
        self.constants.is(&mut *self.backend, id, &bytes)
    }
    /// Makes sure that a run finds `needed` bytes, and room to copy the constants that each of its launches reads.
    fn make_room(&mut self, needed: u64, launches: Vec<Vec<Id>>) -> Result<(), Stop> {
        Ok(self.constants.make_room(&mut *self.backend, needed, &launches)?)
    }
    /// Copies to the hardware the constants that a launch reads and that are not there. Says where all of them are.
    fn bring(&mut self, all: Vec<Id>) -> Result<HashMap<Id, Memory>, Stop> {
        self.constants.bring(&mut *self.backend, &all)?;
        Ok(all.into_iter().map(|id| (id, self.constants.at(id).expect("it was just brought"))).collect())
    }
    fn prepare(&mut self, source: Source, is_large: bool) -> Result<Prepared, Stop> {
        Ok(match &source {
            Source::Code(code) => {
                self.backend.prepare(&Code { is_large, ..Code::clone(code) })?
            }
            Source::Kernel { kernel, setting, next } => {
                let next = next.as_ref().map(|x| Code { is_large, ..Code::clone(x) });
                let (of, k) = (&kernel.known.of, *setting as usize - 1);
                let settings: Vec<u32> = kernel.settings[k].values().map(|x| *x as u32).collect();
                self.backend.prepare_kernel(&backend::Kernel {
                    name: &of.kernel,
                    code: if next.is_some() { kernel.joined.as_ref().expect("only a kernel that can be joined is") } else { &kernel.code },
                    settings: &settings,
                    tables: of.order.len(),
                    sizes: of.sizes.len(),
                    threads: kernel.how.threads,
                    shared: kernel.shared[k],
                    together: kernel.how.together,
                    next: next.as_ref(),
                })?
            }
        })
    }
    fn free_prepared(&mut self, all: Vec<Prepared>) {
        all.into_iter().for_each(|x| self.backend.free_prepared(x));
    }
    /// How long the driver takes to prepare this code with a number that it never saw.
    fn time_to_prepare(&mut self, code: fn(usize, f32) -> Code, count: usize) -> Result<Duration, Stop> {
        let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default();
        let code = code(count, 1.0 + now.subsec_nanos() as f32 / 1e9);
        let start = Instant::now();
        let prepared = self.backend.prepare(&code)?;
        let time = start.elapsed();
        self.backend.free_prepared(prepared);
        Ok(time)
    }
    fn send(&mut self, launches: Vec<Launch>, aim: Aim) -> Result<(Duration, bool), Stop> {
        let done = self.backend.run(&[launches])?;
        match done.outside {
            // The numbers of a trial are not those of the person.
            Some(outside) if aim == Aim::Run => Err(Stop::Outside(outside)),
            _ => Ok((done.times.iter().sum(), done.is_finished)),
        }
    }
    /// Sends pieces that grow until each one takes between a quarter and a half of the longest time. Gives the time of all.
    /// A trial stops at the first piece of that length, and calculates the time from it.
    fn in_pieces(&mut self, launch: Launch, (count, groups): (u64, Option<[u32; 3]>), mut pace: Pace, aim: Aim) -> Result<(Duration, Pace), Stop> {
        let (mut first, mut all) = (0, Duration::ZERO);
        while first < count {
            let (threads, end) = match groups {
                Some(groups) => {
                    let (from, many) = next_groups(groups, first, pace.threads as u64, self.backend.most_groups());
                    (Threads::Groups { first: from, count: many }, first + many.iter().map(|x| *x as u64).product::<u64>())
                }
                None => {
                    let end = first.saturating_add(pace.threads as u64).min(count);
                    (Threads::Each { first, end }, end)
                }
            };
            let (time, _) = self.once(Launch { threads, ..launch.clone() }, aim)?;
            all += time;
            if aim != Aim::Run && end < count && time >= self.longest / 4 {
                return Ok((time.mul_f64(count as f64 / (end - first) as f64), pace));
            }
            if time > self.longest / 2 {
                pace.threads = (pace.threads / 2).max(1);
            } else if time < self.longest / 4 && (groups.is_some() || end - first == pace.threads as u64) {
                pace.threads = pace.threads.saturating_mul(2);
            }
            first = end;
        }
        Ok((all, pace))
    }
    /// The same for threads that can stop. A thread alone can be too long, and fewer threads do not make it shorter. So
    /// each launch does some steps of some threads, and more threads can start while others are not done.
    fn in_steps(&mut self, mut launch: Launch, count: u64, mut pace: Pace, aim: Aim) -> Result<(Duration, Pace), Stop> {
        let (mut first, mut old, mut all) = (0, 0, Duration::ZERO);
        let mut search = Faster::FewerThreads;
        // The pace before the last try, and how many steps it did each second.
        let mut before: Option<(Pace, f64)> = None;
        let own = launch.sizes.len();
        while first < count {
            let end = first.saturating_add(pace.threads as u64).min(count);
            launch.sizes.truncate(own);
            launch.sizes.extend([pace.steps as u64, old]);
            let (time, is_finished) = self.once(Launch { threads: Threads::Each { first, end }, ..launch.clone() }, aim)?;
            // What was left of threads that began before can be short, and says nothing of the next ones.
            let is_rest = is_finished && first < old;
            old = old.max(end);
            all += time;
            let is_whole = end - first == pace.threads as u64;
            if is_finished {
                first = end;
            }
            if let Aim::Measure(most) = aim {
                if first > 0 && first < count && time >= self.longest / 4 {
                    return Ok((all.mul_f64(count as f64 / first as f64), pace));
                }
                if all > most {
                    return Ok((all, pace));
                }
            }
            // When all threads are done, some of them stopped early, so the time says little of the speed.
            let speed = (!is_finished).then(|| (end - first) as f64 * pace.steps as f64 / time.as_secs_f64().max(1e-9));
            if time > self.longest / 2 {
                if let Some((old_pace, _)) = before.take() {
                    pace = old_pace;
                    search = search.after();
                } else if pace.steps > 1 {
                    pace.steps /= 2;
                } else {
                    pace.threads = (pace.threads / 2).max(1);
                }
            } else if let (Some((old_pace, old_speed)), Some(speed)) = (before, speed) {
                before = None;
                if speed <= old_speed {
                    pace = old_pace;
                    search = search.after();
                }
            } else if time < self.longest / 4 && !is_rest {
                before = None;
                if is_whole && end < count {
                    pace.threads = pace.threads.saturating_mul(2);
                } else if !is_finished {
                    pace.steps = pace.steps.saturating_mul(2);
                }
            } else if let Some(speed) = speed {
                let tried = match search {
                    Faster::FewerThreads if pace.threads > 1 => Pace { threads: pace.threads / 2, steps: pace.steps.saturating_mul(2) },
                    Faster::MoreThreads if pace.steps > 1 && end < count => Pace { threads: pace.threads.saturating_mul(2), steps: pace.steps / 2 },
                    _ => {
                        search = search.after();
                        continue;
                    }
                };
                before = Some((pace, speed));
                pace = tried;
            }
        }
        // The work ended before this try was judged, and the next run would begin with it.
        if let Some((old_pace, _)) = before {
            pace = old_pace;
        }
        Ok((all, pace))
    }
}

impl Faster {
    fn after(self) -> Faster {
        if self == Faster::FewerThreads { Faster::MoreThreads } else { Faster::Done }
    }
}

/// The next groups to launch, from the one with this rank, and how many they are. The groups follow each other along the
/// first direction, then along the second one.
fn next_groups(all: [u32; 3], first: u64, most: u64, limits: [u32; 3]) -> ([u32; 3], [u32; 3]) {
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
    use std::collections::HashSet;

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
