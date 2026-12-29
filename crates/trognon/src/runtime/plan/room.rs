//! The memory of a piece of hardware, for all the programs that run on it (ADR 0054).

use crate::runtime::plan::backend::{Backend, Done, Failure, Kernel, Launch, Memory, Prepared};
use std::{
    collections::HashMap,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering::Relaxed},
    },
    time::{Duration, Instant},
};
use crate::runtime::assembler::Code;

/// What Trognon takes on one piece of hardware, and the most that it can take.
#[derive(Debug)]
pub struct Share {
    limit: AtomicU64,
    used: AtomicU64,
    /// How many programs take memory there.
    programs: AtomicU64,
}

impl Default for Share {
    fn default() -> Share {
        Share { limit: AtomicU64::new(u64::MAX), used: AtomicU64::new(0), programs: AtomicU64::new(0) }
    }
}

impl Share {
    pub fn set_limit(&self, bytes: u64) {
        self.limit.store(bytes, Relaxed);
    }
    pub fn used(&self) -> u64 {
        self.used.load(Relaxed)
    }
}

/// Hardware whose tables are counted in a share.
pub struct Counted {
    on: Box<dyn Backend>,
    share: Arc<Share>,
    bytes: HashMap<Memory, u64>,
    /// How long the driver took to give each one.
    times: HashMap<Memory, Duration>,
    /// What nobody uses any more and that was not given back, the oldest one first. A run often needs the same sizes as the one
    /// before, and asking the driver again takes long. No number in it is read again (ADR 0054). Beside each one, the run that
    /// left it.
    empty: Vec<(Memory, u64)>,
    run: u64,
    /// What the hardware took by itself, as it is counted in the share.
    extra: u64,
}

impl Counted {
    pub fn new(on: Box<dyn Backend>, share: Arc<Share>) -> Counted {
        share.programs.fetch_add(1, Relaxed);
        Counted { on, share, bytes: HashMap::new(), times: HashMap::new(), empty: vec![], run: 0, extra: 0 }
    }
    fn empty_bytes(&self) -> u64 {
        self.empty.iter().map(|x| self.bytes[&x.0]).sum()
    }
    /// One that is empty and has exactly this size.
    fn empty_of(&mut self, bytes: u64) -> Option<Memory> {
        let k = self.empty.iter().rposition(|x| self.bytes[&x.0] == bytes)?;
        Some(self.empty.remove(k).0)
    }
    fn give_back(&mut self, memory: Memory) {
        self.on.free_memory(memory);
        self.times.remove(&memory);
        self.share.used.fetch_sub(self.bytes.remove(&memory).unwrap_or(0), Relaxed);
    }
    fn rest_empty(&mut self) {
        std::mem::take(&mut self.empty).into_iter().for_each(|x| self.give_back(x.0));
    }
    /// Gives back what is empty while more is taken than the limit, which can change at any time.
    fn respect_limit(&mut self) {
        while !self.empty.is_empty() && self.share.used() > self.share.limit.load(Relaxed) {
            let oldest = self.empty.remove(0).0;
            self.give_back(oldest);
        }
        if self.extra > 0 && self.share.used() > self.share.limit.load(Relaxed) {
            self.free_extra();
        }
    }
    /// Counts what the hardware takes by itself now, of which `counted` bytes already are.
    fn count_extra(&mut self, counted: u64) {
        self.extra = self.on.extra().0;
        // It never takes more than what was counted for it.
        self.share.used.fetch_sub(counted.saturating_sub(self.extra), Relaxed);
    }
    fn take(&mut self, bytes: u64) -> Result<Memory, Failure> {
        if bytes > self.on.free_bytes() {
            return Err(Failure::NoRoom);
        }
        self.take_free(bytes)
    }
    /// The same, when the hardware has these bytes.
    fn take_free(&mut self, bytes: u64) -> Result<Memory, Failure> {
        // Another program can take memory at the same time.
        let limit = self.share.limit.load(Relaxed);
        let more = |used: u64| used.checked_add(bytes).filter(|&x| x <= limit);
        self.share.used.try_update(Relaxed, Relaxed, more).map_err(|_| Failure::NoRoom)?;
        let start = Instant::now();
        let memory = self.on.new_memory(bytes).inspect_err(|_| {
            self.share.used.fetch_sub(bytes, Relaxed);
        })?;
        self.bytes.insert(memory, bytes);
        self.times.insert(memory, start.elapsed());
        Ok(memory)
    }
}

impl Backend for Counted {
    fn longest(&self) -> std::time::Duration {
        self.on.longest()
    }
    fn facts(&self) -> Vec<(&'static str, String)> {
        self.on.facts()
    }
    fn free_bytes(&self) -> u64 {
        // What is empty is given back as soon as something else needs the room.
        let empty = self.empty_bytes();
        let used = self.share.used().saturating_sub(empty).saturating_sub(self.extra);
        self.on.free_bytes().saturating_add(empty).saturating_add(self.extra).min(self.share.limit.load(Relaxed).saturating_sub(used))
    }
    fn largest_memory(&self) -> u64 {
        self.on.largest_memory()
    }
    fn new_memories(&mut self, all: &[u64]) -> Result<Vec<Memory>, Failure> {
        self.respect_limit();
        let mut found: Vec<Option<Memory>> = all.iter().map(|&x| self.empty_of(x)).collect();
        let missing = all.iter().zip(&found).filter(|x| x.1.is_none()).fold(0u64, |sum, x| sum.saturating_add(*x.0));
        // The driver takes long to say how much is free, so it is asked once for all of them.
        let mut failure = (missing > 0 && missing > self.on.free_bytes()).then_some(Failure::NoRoom);
        for (memory, &bytes) in found.iter_mut().zip(all).filter(|x| x.0.is_none()) {
            if failure.is_none() {
                match self.take_free(bytes) {
                    Ok(new) => *memory = Some(new),
                    Err(x) => failure = Some(x),
                }
            }
        }
        let found = found.into_iter().flatten();
        if let Some(failure) = failure {
            found.for_each(|x| self.free_memory(x));
            return Err(failure);
        }
        Ok(found.collect())
    }
    fn new_memory(&mut self, bytes: u64) -> Result<Memory, Failure> {
        self.respect_limit();
        if let Some(memory) = self.empty_of(bytes) {
            return Ok(memory);
        }
        loop {
            match self.take(bytes) {
                Err(Failure::NoRoom) if !self.empty.is_empty() => {
                    let oldest = self.empty.remove(0).0;
                    self.give_back(oldest);
                }
                Err(Failure::NoRoom) if self.extra > 0 => self.free_extra(),
                found => return found,
            }
        }
    }
    fn new_memory_beside(&mut self, bytes: u64) -> Result<Memory, Failure> {
        // The share counts only what is on the hardware.
        self.on.new_memory_beside(bytes)
    }
    fn free_memory(&mut self, memory: Memory) {
        // Another program cannot take back what this one holds, so nothing stays empty when there are several. The memory of the
        // processor is not counted, and is given back at once.
        if self.bytes.contains_key(&memory) && self.share.programs.load(Relaxed) == 1 {
            self.empty.push((memory, self.run));
            self.respect_limit();
            return;
        }
        if self.share.programs.load(Relaxed) > 1 {
            self.rest_empty();
        }
        self.give_back(memory);
    }
    fn run_ended(&mut self) {
        let (now, old): (Vec<_>, Vec<_>) = std::mem::take(&mut self.empty).into_iter().partition(|x| x.1 == self.run);
        self.empty = now;
        old.into_iter().for_each(|x| self.give_back(x.0));
        self.run += 1;
        self.on.run_ended();
        self.count_extra(self.extra);
    }
    /// Holding them longer than it takes to ask for them again costs the others more than it saves here.
    fn rests_after(&self) -> Duration {
        self.empty.iter().map(|x| self.times[&x.0]).sum::<Duration>().saturating_add(self.on.extra().1)
    }
    fn rest(&mut self) {
        self.rest_empty();
        self.free_extra();
    }
    fn extra(&self) -> (u64, Duration) {
        self.on.extra()
    }
    fn free_extra(&mut self) {
        self.on.free_extra();
        self.count_extra(self.extra);
    }
    fn write(&mut self, to: Memory, start: u64, bytes: &[u8]) -> Result<(), Failure> {
        self.on.write(to, start, bytes)
    }
    fn read(&mut self, from: Memory, start: u64, bytes: &mut [u8]) -> Result<(), Failure> {
        self.on.read(from, start, bytes)
    }
    fn copy(&mut self, from: Memory, to: Memory, bytes: u64) -> Result<(), Failure> {
        self.on.copy(from, to, bytes)
    }
    fn prepare(&mut self, code: &Code) -> Result<Prepared, Failure> {
        self.on.prepare(code)
    }
    fn prepare_kernel(&mut self, kernel: &Kernel) -> Result<Prepared, Failure> {
        self.on.prepare_kernel(kernel)
    }
    fn most_groups(&self) -> [u32; 3] {
        self.on.most_groups()
    }
    fn free_prepared(&mut self, code: Prepared) {
        self.on.free_prepared(code);
        self.count_extra(self.extra);
    }
    fn run(&mut self, stages: &[Vec<Launch>]) -> Result<Done, Failure> {
        self.on.run(stages)
    }
    fn send(&mut self, stages: &[Vec<Launch>], needs_times: bool) -> Result<Option<Done>, Failure> {
        // It is counted before it is taken, because another program can take memory at the same time.
        let (more, limit) = (self.on.more_extra(stages, needs_times), self.share.limit.load(Relaxed));
        let counted = self.share.used.try_update(Relaxed, Relaxed, |used| used.checked_add(more).filter(|&x| x <= limit));
        let most = self.extra + if counted.is_ok() { more } else { 0 };
        self.on.limit_extra(most);
        let found = self.on.send(stages, needs_times);
        self.count_extra(most);
        found
    }
    fn finish(&mut self) -> Result<Option<Done>, Failure> {
        self.on.finish()
    }
}

impl Drop for Counted {
    fn drop(&mut self) {
        // The hardware takes back all the memory of a program that goes away.
        self.share.used.fetch_sub(self.bytes.values().sum::<u64>() + self.extra, Relaxed);
        self.share.programs.fetch_sub(1, Relaxed);
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::runtime::plan::backend::Threads;

    /// Hardware with a lot of memory, that takes 100 bytes by itself each time that something is sent, when it can.
    #[derive(Default)]
    pub(crate) struct Takes {
        /// Whether it fails as a mistake of Trognon would.
        pub(crate) panics: bool,
        /// How many memories it gives before it has no room, when there is a limit.
        pub(crate) gives: Option<u64>,
        next: u64,
        extra: u64,
        most: u64,
    }
    const EACH: u64 = 100;
    impl Backend for Takes {
        fn facts(&self) -> Vec<(&'static str, String)> {
            vec![]
        }
        fn longest(&self) -> Duration {
            Duration::MAX
        }
        fn free_bytes(&self) -> u64 {
            1 << 40
        }
        fn largest_memory(&self) -> u64 {
            u64::MAX
        }
        fn new_memory(&mut self, _: u64) -> Result<Memory, Failure> {
            if self.gives.is_some_and(|x| self.next >= x) {
                return Err(Failure::NoRoom);
            }
            self.next += 1;
            Ok(Memory(self.next))
        }
        fn free_memory(&mut self, _: Memory) {}
        fn write(&mut self, _: Memory, _: u64, _: &[u8]) -> Result<(), Failure> {
            Ok(())
        }
        fn read(&mut self, _: Memory, _: u64, _: &mut [u8]) -> Result<(), Failure> {
            Ok(())
        }
        fn prepare(&mut self, _: &Code) -> Result<Prepared, Failure> {
            assert!(!self.panics, "a mistake made on purpose");
            Err(Failure::Refused)
        }
        fn prepare_kernel(&mut self, _: &Kernel) -> Result<Prepared, Failure> {
            Err(Failure::Refused)
        }
        fn free_prepared(&mut self, _: Prepared) {}
        fn most_groups(&self) -> [u32; 3] {
            [1; 3]
        }
        fn run(&mut self, _: &[Vec<Launch>]) -> Result<Done, Failure> {
            Ok(Done { times: vec![], ends: vec![], outside: None, is_finished: true })
        }
        fn extra(&self) -> (u64, Duration) {
            (self.extra, Duration::from_nanos(self.extra))
        }
        fn more_extra(&self, _: &[Vec<Launch>], _: bool) -> u64 {
            EACH
        }
        fn limit_extra(&mut self, most: u64) {
            self.most = most;
        }
        fn free_extra(&mut self) {
            self.extra = 0;
        }
        fn send(&mut self, stages: &[Vec<Launch>], _: bool) -> Result<Option<Done>, Failure> {
            if self.extra + EACH <= self.most {
                self.extra += EACH;
            }
            self.run(stages).map(Some)
        }
    }

    /// The limit of the software holds for everything that Trognon takes, and a table comes before what only makes it faster
    /// (ADR 0054).
    #[test]
    fn what_the_hardware_takes_by_itself_is_under_the_limit() {
        let share = Arc::new(Share::default());
        let new = || Counted::new(Box::new(Takes::default()), share.clone());
        let work = [vec![Launch { code: Prepared(0), tables: vec![], sizes: vec![], threads: Threads::Each { first: 0, end: 1 } }]];
        let (mut one, mut other) = (new(), new());
        share.set_limit(1000);
        let table = one.new_memory(650).unwrap();
        for _ in 0..3 {
            one.send(&work, false).unwrap();
            other.send(&work, false).unwrap();
            assert!(share.used() <= 1000);
            assert_eq!(share.used(), 650 + one.extra().0 + other.extra().0, "something is not counted, or is counted twice");
        }
        assert_eq!(one.extra().0 + other.extra().0, 300, "what fits is taken");

        // A table needs the room.
        assert_eq!(one.free_bytes(), 350 - other.extra().0);
        let last = one.new_memory(350 - other.extra().0).unwrap();
        assert_eq!((one.extra().0, share.used()), (0, 1000));
        one.free_memory(last);
        one.send(&work, false).unwrap();
        one.free_memory(table);
        assert_eq!(one.extra().0, EACH, "a table that leaves does not make the next runs slower");
        one.rest();
        assert_eq!(share.used(), other.extra().0, "a program that rests holds what it can do without");

        // The limit goes down.
        share.set_limit(10);
        other.new_memory(10).unwrap();
        assert_eq!((other.extra().0, share.used()), (0, 10));
        other.send(&work, false).unwrap();
        assert_eq!(share.used(), 10);
        drop(other);
        drop(one);
        assert_eq!(share.used(), 0);
    }

    /// Several memories are taken together or not at all, and those that were taken before the failure serve again.
    #[test]
    fn memories_that_do_not_all_fit_are_given_back() {
        for (limit, gives) in [(1000, None), (u64::MAX, Some(2))] {
            let share = Arc::new(Share::default());
            let mut on = Counted::new(Box::new(Takes { gives, ..Takes::default() }), share.clone());
            share.set_limit(limit);
            assert_eq!(on.new_memories(&[]).unwrap(), []);
            let first = on.new_memory(400).unwrap();
            on.free_memory(first);
            assert!(matches!(on.new_memories(&[400, 300, 301]), Err(Failure::NoRoom)));
            let there = on.new_memories(&[400]).expect("what was given back serves again");
            assert!(share.used() <= 700, "{} bytes are still counted", share.used());
            there.into_iter().for_each(|x| on.free_memory(x));
            on.rest();
            assert_eq!(share.used(), 0, "a memory is lost");
        }
    }
}
