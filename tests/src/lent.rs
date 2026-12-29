//! Hardware that stays open between two tests, because opening it takes much longer than most programs.

use std::{
    collections::HashSet,
    sync::Mutex,
};
use trognon::runtime::assembler::Code;
use trognon::runtime::plan::backend::{Backend, Done, Failure, Kernel, Launch, Memory, Prepared};

/// What is open and that nobody uses, by the name of its kind.
static IDLE: Mutex<Vec<(&'static str, Box<dyn Backend>)>> = Mutex::new(vec![]);

pub struct Lent {
    kind: &'static str,
    /// Always there until it is given back.
    on: Option<Box<dyn Backend>>,
    memories: HashSet<Memory>,
    codes: HashSet<Prepared>,
    /// Hardware that failed is not lent again.
    has_failed: bool,
}

impl Lent {
    pub fn new(kind: &'static str, open: impl FnOnce() -> Result<Box<dyn Backend>, Failure>) -> Result<Lent, Failure> {
        let mut idle = IDLE.lock().unwrap();
        let known = idle.iter().position(|x| x.0 == kind).map(|k| idle.swap_remove(k).1);
        drop(idle);
        let on = Some(known.map_or_else(open, Ok)?);
        Ok(Lent { kind, on, memories: HashSet::new(), codes: HashSet::new(), has_failed: false })
    }
    fn on(&mut self) -> &mut dyn Backend {
        &mut **self.on.as_mut().unwrap()
    }
    fn noted<T>(&mut self, found: Result<T, Failure>) -> Result<T, Failure> {
        self.has_failed |= found.is_err();
        found
    }
}

impl Drop for Lent {
    /// What the test did not free leaves with it, as when the hardware is closed.
    fn drop(&mut self) {
        let mut on = self.on.take().unwrap();
        if self.has_failed || std::thread::panicking() {
            return;
        }
        self.memories.drain().for_each(|x| on.free_memory(x));
        self.codes.drain().for_each(|x| on.free_prepared(x));
        IDLE.lock().unwrap().push((self.kind, on));
    }
}

impl Backend for Lent {
    fn longest(&self) -> std::time::Duration {
        self.on.as_ref().unwrap().longest()
    }
    fn facts(&self) -> Vec<(&'static str, String)> {
        self.on.as_ref().unwrap().facts()
    }
    fn free_bytes(&self) -> u64 {
        self.on.as_ref().unwrap().free_bytes()
    }
    fn largest_memory(&self) -> u64 {
        self.on.as_ref().unwrap().largest_memory()
    }
    fn new_memory(&mut self, bytes: u64) -> Result<Memory, Failure> {
        let found = self.on().new_memory(bytes);
        self.memories.extend(found.iter());
        self.noted(found)
    }
    fn new_memory_beside(&mut self, bytes: u64) -> Result<Memory, Failure> {
        let found = self.on().new_memory_beside(bytes);
        self.memories.extend(found.iter());
        if let Err(Failure::NoRoom) = found { found } else { self.noted(found) }
    }
    fn free_memory(&mut self, memory: Memory) {
        self.memories.remove(&memory);
        self.on().free_memory(memory);
    }
    fn write(&mut self, to: Memory, start: u64, bytes: &[u8]) -> Result<(), Failure> {
        let found = self.on().write(to, start, bytes);
        self.noted(found)
    }
    fn read(&mut self, from: Memory, start: u64, bytes: &mut [u8]) -> Result<(), Failure> {
        let found = self.on().read(from, start, bytes);
        self.noted(found)
    }
    fn prepare(&mut self, code: &Code) -> Result<Prepared, Failure> {
        let found = self.on().prepare(code);
        self.codes.extend(found.iter());
        self.noted(found)
    }
    fn prepare_kernel(&mut self, kernel: &Kernel) -> Result<Prepared, Failure> {
        let found = self.on().prepare_kernel(kernel);
        self.codes.extend(found.iter());
        // Hardware that lacks something still works.
        if matches!(found, Err(Failure::Lacks(_))) { found } else { self.noted(found) }
    }
    fn most_groups(&self) -> [u32; 3] {
        self.on.as_ref().expect("it is there until the end").most_groups()
    }
    fn free_prepared(&mut self, code: Prepared) {
        self.codes.remove(&code);
        self.on().free_prepared(code);
    }
    fn run(&mut self, stages: &[Vec<Launch>]) -> Result<Done, Failure> {
        let found = self.on().run(stages);
        self.noted(found)
    }
    fn run_ended(&mut self) {
        self.on().run_ended();
    }
    fn extra(&self) -> (u64, std::time::Duration) {
        self.on.as_ref().unwrap().extra()
    }
    fn more_extra(&self, stages: &[Vec<Launch>], needs_times: bool) -> u64 {
        self.on.as_ref().unwrap().more_extra(stages, needs_times)
    }
    fn limit_extra(&mut self, most: u64) {
        self.on().limit_extra(most);
    }
    fn free_extra(&mut self) {
        self.on().free_extra();
    }
    fn send(&mut self, stages: &[Vec<Launch>], needs_times: bool) -> Result<Option<Done>, Failure> {
        let found = self.on().send(stages, needs_times);
        self.noted(found)
    }
    fn finish(&mut self) -> Result<Option<Done>, Failure> {
        let found = self.on().finish();
        self.noted(found)
    }
}
