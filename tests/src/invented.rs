//! Hardware whose times are known, so that the right choice can be found by trying them all.

use crate::{LONGEST, Random, author::given};
use std::{
    collections::{HashMap, HashSet, hash_map::DefaultHasher},
    hash::{Hash, Hasher},
    sync::{Arc, Mutex},
    time::Duration,
};
use trognon::kernel_selection::basic_operations::Code;
use trognon::hardware::backend::{Backend, Done, Kernel};
use trognon::hardware::groups;
use trognon::kernel_selection::kernel_descriptions::sizes::size;
use trognon::kernel_selection::trees::Tree;
use trognon::kernel_selection::requests::{Failure, KernelWork, Launch, Memory, Prepared, Threads};
use trognon::kernel_selection::fastest_plan::planner::Given;
use trognon_user_program::{Id, Program, Set, Step};

/// Hardware that calculates nothing. What it takes to run is added in `spent`.
pub struct Invented {
    seed: u64,
    speeds: Vec<u64>,
    memories: HashMap<Memory, u64>,
    next: u64,
    pub spent: Arc<Mutex<Duration>>,
    /// The code of each kernel that it received.
    pub sent: Arc<Mutex<Vec<Vec<u8>>>>,
    /// The codes that are prepared and not freed.
    pub ready: Arc<Mutex<HashSet<Prepared>>>,
    /// How many values the threads of the longest code hold.
    pub longest: Arc<Mutex<usize>>,
}

impl Invented {
    /// Another seed gives other speeds.
    pub fn new(seed: u64) -> Invented {
        Invented { seed, speeds: vec![], memories: HashMap::new(), next: 0, spent: Arc::default(), sent: Arc::default(), ready: Arc::default(), longest: Arc::default() }
    }
    /// From 1 to 1000 nanoseconds for each thread or each piece.
    fn speed(&mut self, code: impl Hash) -> Prepared {
        let mut hasher = DefaultHasher::new();
        (self.seed, code).hash(&mut hasher);
        self.speeds.push(1 + hasher.finish() % 1000);
        let code = Prepared(self.speeds.len() - 1);
        self.ready.lock().unwrap().insert(code);
        code
    }
}

impl Backend for Invented {
    fn longest(&self) -> Duration {
        LONGEST
    }
    fn facts(&self) -> Vec<(&'static str, String)> {
        vec![]
    }
    fn free_bytes(&self) -> u64 {
        u64::MAX
    }
    fn largest_memory(&self) -> u64 {
        1 << 40
    }
    fn new_memory(&mut self, bytes: u64) -> Result<Memory, Failure> {
        self.next += 1;
        self.memories.insert(Memory(self.next), bytes);
        Ok(Memory(self.next))
    }
    fn free_memory(&mut self, memory: Memory) {
        self.memories.remove(&memory).expect("a memory leaves once");
    }
    fn write(&mut self, _: Memory, _: u64, _: &[u8]) -> Result<(), Failure> {
        Ok(())
    }
    fn read(&mut self, _: Memory, _: u64, bytes: &mut [u8]) -> Result<(), Failure> {
        bytes.fill(0);
        Ok(())
    }
    fn prepare(&mut self, code: &Code) -> Result<Prepared, Failure> {
        let mut longest = self.longest.lock().unwrap();
        *longest = longest.max(code.types.len());
        drop(longest);
        Ok(self.speed(code))
    }
    fn prepare_kernel(&mut self, kernel: &Kernel) -> Result<Prepared, Failure> {
        self.sent.lock().unwrap().push(kernel.code.to_vec());
        Ok(self.speed((kernel.code, kernel.settings)))
    }
    /// It starts its kernels in its own way: the word `rows_at_a_time` of a description says how many rows a piece does. The kernels that
    /// are written for other hardware have their groups.
    fn pieces(&self, of: &KernelWork) -> Option<u64> {
        let own = of.needs.iter().filter_map(Tree::call).find(|x| x.0 == "rows_at_a_time");
        own.map_or_else(|| groups::count(of), |(_, given)| Some(of.values["rows"].div_ceil(size(&given[0], &of.values).ok()?)))
    }
    fn at_once(&self, _: &KernelWork, _: u64, most: u64) -> u64 {
        most
    }
    fn free_prepared(&mut self, code: Prepared) {
        assert!(self.ready.lock().unwrap().remove(&code), "a code leaves once");
    }
    fn run(&mut self, stages: &[Vec<Launch>]) -> Result<Done, Failure> {
        assert!(stages.iter().flatten().all(|x| self.ready.lock().unwrap().contains(&x.code)), "a code that runs is still there");
        let time = |x: &Launch| match &x.threads {
            Threads::Each { first, end } => Duration::from_nanos(self.speeds[x.code.0] * (end - first)),
            Threads::Kernel { first, end, .. } => Duration::from_nanos(self.speeds[x.code.0] * (end - first)),
        };
        let times: Vec<Duration> = stages.iter().map(|x| x.iter().map(time).sum()).collect();
        *self.spent.lock().unwrap() += times.iter().sum::<Duration>();
        Ok(Done { times, outside: None, is_finished: true })
    }
}

/// What the program needs at its largest size.
pub fn largest(p: &Program) -> Given {
    let mut random = Random(1);
    let mut all = Given::default();
    for id in p.ids() {
        if let Step::AtMost(most) = p.step(id) {
            all.sizes.insert(id, *most);
        }
    }
    for id in p.ids() {
        let Step::Given { set, sizes } = p.step(id) else { continue };
        let size = |x: &Id| if let Step::Number(x) = p.step(*x) { *x as usize } else { all.sizes[x] as usize };
        let bytes = given(&mut random, Set::clone(set), sizes.iter().map(size).product()).0;
        all.tables.insert(id, bytes);
    }
    all
}
