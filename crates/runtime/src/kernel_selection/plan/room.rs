//! The memory of a piece of hardware, for all the programs that run on it (ADR 0054).

use crate::kernel_selection::plan::backend::{Backend, Done, Failure, Kernel, Launch, Memory, Prepared};
use std::{
    collections::HashMap,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering::Relaxed},
    },
};
use crate::kernel_selection::assembler::Code;

/// What Trognon takes on one piece of hardware, and the most that it can take.
#[derive(Debug)]
pub struct Share {
    limit: AtomicU64,
    used: AtomicU64,
}

impl Default for Share {
    fn default() -> Share {
        Share { limit: AtomicU64::new(u64::MAX), used: AtomicU64::new(0) }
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
}

impl Counted {
    pub fn new(on: Box<dyn Backend>, share: Arc<Share>) -> Counted {
        Counted { on, share, bytes: HashMap::new() }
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
        self.on.free_bytes().min(self.share.limit.load(Relaxed).saturating_sub(self.share.used()))
    }
    fn largest_memory(&self) -> u64 {
        self.on.largest_memory()
    }
    fn new_memory(&mut self, bytes: u64) -> Result<Memory, Failure> {
        if bytes > self.on.free_bytes() {
            return Err(Failure::NoRoom);
        }
        // Another program can take memory at the same time.
        let limit = self.share.limit.load(Relaxed);
        let more = |used: u64| used.checked_add(bytes).filter(|&x| x <= limit);
        self.share.used.try_update(Relaxed, Relaxed, more).map_err(|_| Failure::NoRoom)?;
        let memory = self.on.new_memory(bytes).inspect_err(|_| {
            self.share.used.fetch_sub(bytes, Relaxed);
        })?;
        self.bytes.insert(memory, bytes);
        Ok(memory)
    }
    fn free_memory(&mut self, memory: Memory) {
        self.on.free_memory(memory);
        self.share.used.fetch_sub(self.bytes.remove(&memory).unwrap_or(0), Relaxed);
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
    fn most_groups(&self) -> [u32; 3] {
        self.on.most_groups()
    }
    fn free_prepared(&mut self, code: Prepared) {
        self.on.free_prepared(code);
    }
    fn run(&mut self, stages: &[Vec<Launch>]) -> Result<Done, Failure> {
        self.on.run(stages)
    }
}

impl Drop for Counted {
    fn drop(&mut self) {
        // The hardware takes back all the memory of a program that goes away.
        self.share.used.fetch_sub(self.bytes.values().sum(), Relaxed);
    }
}
