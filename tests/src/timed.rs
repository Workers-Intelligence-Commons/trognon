//! Hardware that takes one piece of work at a time from all the tests of a machine, because it is shared with the screen,
//! and that notes how long each piece took.

use std::{
    fs::File,
    sync::{Arc, Mutex},
    time::Duration,
};
use trognon::kernel_selection::basic_operations::Code;
use trognon::hardware::backend::{Backend, Done, Kernel};
use trognon::kernel_selection::requests::{Failure, KernelWork, Launch, Memory, Prepared};

/// The time of each piece that was sent, in order.
pub type Times = Arc<Mutex<Vec<Duration>>>;

pub struct Timed {
    on: Box<dyn Backend>,
    times: Times,
    /// Locked while a piece runs, by whichever program of tests sends it.
    alone: Option<File>,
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
        (Timed { on, times: times.clone(), alone: None }, times)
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
    fn free_memory(&mut self, memory: Memory) {
        self.on.free_memory(memory);
    }
    fn write(&mut self, to: Memory, start: u64, bytes: &[u8]) -> Result<(), Failure> {
        self.on.write(to, start, bytes)
    }
    fn read(&mut self, from: Memory, start: u64, bytes: &mut [u8]) -> Result<(), Failure> {
        self.on.read(from, start, bytes)
    }
    fn prepare(&mut self, code: &Code) -> Result<Prepared, Failure> {
        self.on.prepare(code)
    }
    fn prepare_kernel(&mut self, kernel: &Kernel) -> Result<Prepared, Failure> {
        self.on.prepare_kernel(kernel)
    }
    fn pieces(&self, of: &KernelWork) -> Option<u64> {
        self.on.pieces(of)
    }
    fn at_once(&self, of: &KernelWork, first: u64, most: u64) -> u64 {
        self.on.at_once(of, first, most)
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
}
