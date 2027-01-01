//! Everything that acts on the hardware: it takes memory there, prepares codes, sends work and says how long it took. It decides
//! nothing of what has to be calculated (ADR 0074).

use super::{Stop, kernels::next_groups};
use crate::kernel_selection::plan::{
    backend::{self, Backend, Failure, Launch, Memory, Prepared, Threads},
    constants::{Constants, sent},
    kernels::Compiled,
};
use crate::kernel_selection::assembler::Code;
use trognon_user_program::Id;
use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
    time::{Duration, Instant, SystemTime},
};

/// What a launch is for.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Aim {
    /// The numbers are for the person.
    Run,
    /// Only the time serves, and past this one it is of no use. The numbers are not those of the person.
    Measure(Duration),
}

/// How large a launch is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pace {
    pub threads: u32,
    /// The most steps of each thread.
    pub steps: u32,
}
/// What is looked for to do more steps in the same time.
#[derive(Clone, Copy, PartialEq)]
pub enum Search {
    FewerThreads,
    MoreThreads,
    Done,
}
pub const FIRST: Pace = Pace { threads: 1, steps: 1 };
/// What the driver is given.
enum Source {
    Code(Arc<Code>),
    /// The kernel, and what comes after it.
    Kernel { kernel: Arc<Compiled>, setting: u32, next: Option<Arc<Code>> },
}

pub struct OnHardware {
    backend: Box<dyn Backend>,
    /// How long it can be kept busy at once (ADR 0064).
    pub longest: Duration,
    constants: Constants,
    /// Each code, and what is ready of it: with naturals of 32 bits, then with those of 64 bits. None once no plan uses it.
    codes: Vec<Option<(Source, [Option<Prepared>; 2])>>,
    /// The rank of each code, and of each kernel with its settings.
    ranks: HashMap<Arc<Code>, usize>,
    ranks_of_kernels: HashMap<(String, u32, Option<Arc<Code>>), usize>,
    /// How many launches had a kernel joined with what comes next.
    pub joined: usize,
}

impl OnHardware {
    pub fn new(backend: Box<dyn Backend>, longest: Duration) -> OnHardware {
        OnHardware { backend, longest, constants: Constants::default(), codes: vec![], ranks: HashMap::new(), ranks_of_kernels: HashMap::new(), joined: 0 }
    }

    /// The bytes that a run can have, when what never changes leaves.
    pub fn available(&self) -> u64 {
        self.backend.free_bytes().saturating_add(self.constants.there())
    }

    /// Everything that the hardware and its driver say of themselves.
    pub fn facts(&self) -> Vec<(&'static str, String)> {
        self.backend.facts()
    }
    /// The most bytes that one memory can have.
    pub fn largest_memory(&self) -> u64 {
        self.backend.largest_memory()
    }
    /// The most groups that one launch can have in each direction.
    pub fn most_groups(&self) -> [u32; 3] {
        self.backend.most_groups()
    }

    pub fn new_memory(&mut self, bytes: u64) -> Result<Memory, Stop> {
        self.with_room(bytes, |on| on.new_memory(bytes))
    }
    /// New memory with these numbers in it.
    pub fn sent(&mut self, numbers: &[u8], bytes: u64) -> Result<Memory, Stop> {
        self.with_room(bytes, |on| sent(on, numbers, bytes))
    }
    /// Writes these 8 bytes again and again.
    pub fn fill(&mut self, memory: Memory, bytes: u64, with: [u8; 8]) -> Result<(), Stop> {
        // Only so that the processor does not hold a whole table.
        let all = with.repeat(bytes.min(1 << 24).div_ceil(8) as usize);
        for start in (0..bytes).step_by(all.len()) {
            self.backend.write(memory, start, &all[..all.len().min((bytes - start) as usize)])?;
        }
        Ok(())
    }
    pub fn read(&mut self, from: Memory, bytes: &mut [u8]) -> Result<(), Stop> {
        Ok(self.backend.read(from, 0, bytes)?)
    }
    pub fn free(&mut self, all: impl IntoIterator<Item = Memory>) {
        all.into_iter().for_each(|x| self.backend.free_memory(x));
    }

    pub fn add_constant(&mut self, id: Id, numbers: &[u8], bytes: u64) -> Result<(), Stop> {
        Ok(self.constants.add(&mut *self.backend, id, numbers, bytes)?)
    }
    /// Whether this constant has exactly these bytes.
    pub fn is_constant(&mut self, id: Id, bytes: &[u8]) -> bool {
        self.constants.is(&mut *self.backend, id, bytes)
    }
    /// Makes sure that a run finds `needed` bytes, and room to copy the constants that each of its launches reads.
    pub fn make_room(&mut self, needed: u64, launches: &[Vec<Id>]) -> Result<(), Stop> {
        Ok(self.constants.make_room(&mut *self.backend, needed, launches)?)
    }
    /// Copies to the hardware the constants that a launch reads and that are not there.
    pub fn bring(&mut self, all: &[Id]) -> Result<(), Stop> {
        Ok(self.constants.bring(&mut *self.backend, all)?)
    }
    pub fn constants(&self) -> &Constants {
        &self.constants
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

    /// The layers of a model often have the same codes, and a driver takes long to prepare one.
    pub fn rank_of(&mut self, code: &Code) -> usize {
        if let Some(rank) = self.ranks.get(code) {
            return *rank;
        }
        let code = Arc::new(code.clone());
        self.codes.push(Some((Source::Code(code.clone()), [None; 2])));
        self.ranks.insert(code, self.codes.len() - 1);
        self.codes.len() - 1
    }
    /// Two places can have the same kernel with the same settings, and the same code after it.
    pub fn rank_of_kernel(&mut self, kernel: &Arc<Compiled>, setting: u32, next: Option<Arc<Code>>) -> usize {
        *self.ranks_of_kernels.entry((kernel.content.clone(), setting, next.clone())).or_insert_with(|| {
            self.codes.push(Some((Source::Kernel { kernel: kernel.clone(), setting, next }, [None; 2])));
            self.codes.len() - 1
        })
    }
    /// Frees the codes that are not among these ones.
    pub fn forget_codes(&mut self, used: &HashSet<usize>) {
        self.ranks.retain(|_, rank| used.contains(rank));
        self.ranks_of_kernels.retain(|_, rank| used.contains(rank));
        for (_, code) in self.codes.iter_mut().enumerate().filter(|x| !used.contains(&x.0)) {
            let ready = code.take().map(|x| x.1).unwrap_or_default();
            ready.into_iter().flatten().for_each(|x| self.backend.free_prepared(x));
        }
    }
    pub fn prepared(&mut self, rank: usize, is_large: bool) -> Result<Prepared, Stop> {
        let (source, ready) = self.codes[rank].as_mut().expect("a code stays while a plan uses it");
        let is_large = is_large && !matches!(source, Source::Kernel { next: None, .. });
        if let Some(prepared) = ready[is_large as usize] {
            return Ok(prepared);
        }
        let prepared = match source {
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
        };
        Ok(*ready[is_large as usize].insert(prepared))
    }
    /// How long the driver takes to prepare this code, which has in it a number that the driver never saw.
    pub fn time_to_prepare(&mut self, code: impl FnOnce(f32) -> Code) -> Result<Duration, Stop> {
        let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default();
        let code = code(1.0 + now.subsec_nanos() as f32 / 1e9);
        let start = Instant::now();
        let prepared = self.backend.prepare(&code)?;
        let time = start.elapsed();
        self.backend.free_prepared(prepared);
        Ok(time)
    }

    /// Runs one launch, and says how long it took and whether its threads are done.
    fn once(&mut self, launch: Launch, aim: Aim) -> Result<(Duration, bool), Stop> {
        self.send(vec![launch], aim)
    }
    pub fn send(&mut self, launches: Vec<Launch>, aim: Aim) -> Result<(Duration, bool), Stop> {
        self.joined += launches.iter().filter(|x| x.next.is_some()).count();
        let done = self.backend.run(&[launches])?;
        match done.outside {
            // The numbers of a trial are not those of the person.
            Some(outside) if aim == Aim::Run => Err(Stop::Outside(outside)),
            _ => Ok((done.times.iter().sum(), done.is_finished)),
        }
    }

    /// Sends pieces that grow until each one takes between a quarter and a half of the longest time. Gives the time of all.
    /// A trial stops at the first piece of that length, and calculates the time from it.
    pub fn in_pieces(&mut self, launch: Launch, (count, groups): (u64, Option<[u32; 3]>), pace: &mut Pace, aim: Aim) -> Result<Duration, Stop> {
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
                return Ok(time.mul_f64(count as f64 / (end - first) as f64));
            }
            if time > self.longest / 2 {
                pace.threads = (pace.threads / 2).max(1);
            } else if time < self.longest / 4 && (groups.is_some() || end - first == pace.threads as u64) {
                pace.threads = pace.threads.saturating_mul(2);
            }
            first = end;
        }
        Ok(all)
    }

    /// The same for threads that can stop. A thread alone can be too long, and fewer threads do not make it shorter. So
    /// each launch does some steps of some threads, and more threads can start while others are not done.
    pub fn in_steps(&mut self, mut launch: Launch, count: u64, pace: &mut Pace, aim: Aim) -> Result<Duration, Stop> {
        let (mut first, mut old, mut all) = (0, 0, Duration::ZERO);
        let mut search = Search::FewerThreads;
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
                    return Ok(all.mul_f64(count as f64 / first as f64));
                }
                if all > most {
                    return Ok(all);
                }
            }
            // When all threads are done, some of them stopped early, so the time says little of the speed.
            let speed = (!is_finished).then(|| (end - first) as f64 * pace.steps as f64 / time.as_secs_f64().max(1e-9));
            if time > self.longest / 2 {
                if let Some((old_pace, _)) = before.take() {
                    *pace = old_pace;
                    search = search.after();
                } else if pace.steps > 1 {
                    pace.steps /= 2;
                } else {
                    pace.threads = (pace.threads / 2).max(1);
                }
            } else if let (Some((old_pace, old_speed)), Some(speed)) = (before, speed) {
                before = None;
                if speed <= old_speed {
                    *pace = old_pace;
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
                    Search::FewerThreads if pace.threads > 1 => Pace { threads: pace.threads / 2, steps: pace.steps.saturating_mul(2) },
                    Search::MoreThreads if pace.steps > 1 && end < count => Pace { threads: pace.threads.saturating_mul(2), steps: pace.steps / 2 },
                    _ => {
                        search = search.after();
                        continue;
                    }
                };
                before = Some((*pace, speed));
                *pace = tried;
            }
        }
        // The work ended before this try was judged, and the next run would begin with it.
        if let Some((old_pace, _)) = before {
            *pace = old_pace;
        }
        Ok(all)
    }
}

impl Search {
    pub fn after(self) -> Search {
        if self == Search::FewerThreads { Search::MoreThreads } else { Search::Done }
    }
}
