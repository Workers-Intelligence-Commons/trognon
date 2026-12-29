//! Hardware that takes one piece of work at a time from all the tests of a machine, because it is shared with the screen,
//! and that notes how long each piece took.

use std::{
    fs::File,
    sync::{Arc, Mutex, atomic::{AtomicUsize, Ordering}},
    time::Duration,
};
use trognon::runtime::assembler::Code;
use trognon::runtime::plan::backend::{Backend, Done, Failure, Kernel, Launch, Memory, Prepared};

/// The time of each piece that was sent, in order.
pub type Times = Arc<Mutex<Vec<Duration>>>;

pub struct Timed {
    on: Box<dyn Backend>,
    times: Times,
    /// Locked while a piece runs, by whichever program of tests sends it.
    alone: Option<File>,
    /// How many were sent and are not finished, and the most that there were at once.
    sent: usize,
    most: Arc<AtomicUsize>,
}

/// The same hardware, which waits until the pieces of the other tests are done.
pub fn alone(on: Box<dyn Backend>) -> Box<dyn Backend> {
    let file = std::env::temp_dir().join("trognon-tests-one-piece-at-a-time");
    // Windows locks only a file that can be read.
    let file = File::options().create(true).read(true).append(true).open(&file).unwrap_or_else(|x| panic!("{}: {x}", file.display()));
    Box::new(Timed { alone: Some(file), ..Timed::new(on).0 })
}

impl Timed {
    pub fn new(on: Box<dyn Backend>) -> (Timed, Times) {
        let times = Times::default();
        (Timed { on, times: times.clone(), alone: None, sent: 0, most: Arc::default() }, times)
    }
    /// The most pieces that were sent and not finished at the same time.
    pub fn most(&self) -> Arc<AtomicUsize> {
        self.most.clone()
    }
    /// The others wait while at least one piece is not finished.
    fn now(&mut self, sent: usize) {
        if self.sent == 0 && sent > 0 {
            self.alone.iter().for_each(|x| x.lock().expect("the system can lock a file"));
        }
        if self.sent > 0 && sent == 0 {
            self.alone.iter().for_each(|x| x.unlock().expect("the system can unlock a file"));
        }
        self.sent = sent;
        self.most.fetch_max(sent, Ordering::Relaxed);
    }
}

impl Backend for Timed {
    fn longest(&self) -> Duration {
        self.on.longest()
    }
    fn facts(&self) -> Vec<(&'static str, String)> {
        self.on.facts()
    }
    fn free_bytes(&self) -> u64 {
        self.on.free_bytes()
    }
    fn largest_memory(&self) -> u64 {
        self.on.largest_memory()
    }
    fn new_memory(&mut self, bytes: u64) -> Result<Memory, Failure> {
        self.on.new_memory(bytes)
    }
    fn new_memory_beside(&mut self, bytes: u64) -> Result<Memory, Failure> {
        self.on.new_memory_beside(bytes)
    }
    fn free_memory(&mut self, memory: Memory) {
        self.on.free_memory(memory);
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
    }
    fn run(&mut self, stages: &[Vec<Launch>]) -> Result<Done, Failure> {
        // Once one has the lock, a failure still has to give it back.
        self.alone.iter().for_each(|x| x.lock().expect("the system can lock a file"));
        let done = self.on.run(stages);
        self.alone.iter().for_each(|x| x.unlock().expect("the system can unlock a file"));
        let done = done?;
        self.times.lock().unwrap().push(done.times.iter().sum());
        Ok(done)
    }
    fn run_ended(&mut self) {
        self.on.run_ended();
    }
    fn extra(&self) -> (u64, Duration) {
        self.on.extra()
    }
    fn more_extra(&self, stages: &[Vec<Launch>], needs_times: bool) -> u64 {
        self.on.more_extra(stages, needs_times)
    }
    fn limit_extra(&mut self, most: u64) {
        self.on.limit_extra(most);
    }
    fn free_extra(&mut self) {
        self.on.free_extra();
    }
    fn send(&mut self, stages: &[Vec<Launch>], needs_times: bool) -> Result<Option<Done>, Failure> {
        self.now(self.sent + 1);
        let found = self.on.send(stages, needs_times);
        match &found {
            Ok(None) => {}
            Ok(Some(done)) => {
                self.times.lock().unwrap().push(done.times.iter().sum());
                self.now(self.sent - 1);
            }
            // Nothing that was sent is left after a failure.
            Err(_) => self.now(0),
        }
        found
    }
    fn finish(&mut self) -> Result<Option<Done>, Failure> {
        let found = self.on.finish();
        if let Ok(Some(done)) = &found {
            self.times.lock().unwrap().push(done.times.iter().sum());
        }
        self.now(if matches!(found, Ok(None)) { 0 } else { self.sent.saturating_sub(1) });
        found
    }
}
