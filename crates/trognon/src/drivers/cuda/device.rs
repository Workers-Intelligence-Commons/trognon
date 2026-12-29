//! A graphics card, its memory and what runs on it.

use crate::drivers::cuda::{
    driver::{self, Address, Functions, Graphs, Node, Pointer},
    join::Pieces,
};
use std::{
    collections::{HashMap, VecDeque},
    ffi::{CStr, CString, c_char, c_void},
    ptr::null_mut,
    time::Duration,
};
use crate::runtime::assembler::Code;
use crate::runtime::plan::{
    backend::{Backend, Done, Failure, Kernel, Launch, Memory, Outside, Prepared, Threads},
    fingerprint::fingerprint,
    screen::longest,
};

type Result<T> = std::result::Result<T, Failure>;

fn check(code: i32) -> Result<()> {
    match code {
        driver::SUCCESS => Ok(()),
        driver::OUT_OF_MEMORY => Err(Failure::NoRoom),
        code if driver::BAD_CODE.contains(&code) => Err(Failure::Refused),
        code if driver::LOST.contains(&code) => Err(Failure::Lost),
        code => Err(Failure::Driver(code)),
    }
}

/// The layout of `mistake` in `base.cu`.
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Mistake {
    place: f64,
    size: f64,
    is_there: u32,
    step: u32,
    unfinished: u32,
    /// The bytes that C adds at the end.
    nothing: u32,
}

/// Some memory that the card reaches.
struct Room {
    address: Address,
    bytes: u64,
    /// Where the processor reaches it, when it is memory of the processor. Null when it is on the card.
    beside: Pointer,
}
impl Room {
    const NONE: Room = Room { address: 0, bytes: 0, beside: null_mut() };
}

pub struct Device {
    cu: &'static Functions,
    number: i32,
    context: Pointer,
    /// What is sent to one of them is done in order. The launches of a stage go to different ones, so that they
    /// can run at the same time. The first one gives the times.
    streams: Vec<Pointer>,
    /// How many threads the card runs as one. A group of the base has this many.
    warp: u32,
    most_threads: u32,
    most_shared: u32,
    most_groups: [u32; 3],
    longest: std::time::Duration,
    facts: Vec<(&'static str, String)>,
    base: Pieces,
    /// The same with naturals of 64 bits.
    large: Pieces,
    memories: HashMap<u64, Room>,
    next_memory: u64,
    /// Each code, and its entry.
    codes: Vec<Option<(Pointer, Pointer)>>,
    /// How many threads a group of each kernel has.
    threads: HashMap<usize, u32>,
    /// Beside the launches: one for what a batch reads first, and one for its mistake.
    comes: Pointer,
    goes: Pointer,
    /// What a batch needs, for each of those that can be sent and not finished.
    batches: [Batch; 2],
    /// Those that were sent and not finished, the oldest one first: which one it is, and how many launches each stage has.
    sent: VecDeque<(usize, Vec<usize>)>,
    /// The batches that are sent at once, by what they run. A run can have the same one several times, so the rank among them
    /// follows. How many there were in this run is beside.
    graphs: HashMap<(Vec<u64>, usize), Graph>,
    ranks: HashMap<Vec<u64>, usize>,
    /// The most bytes that the graphs can take together.
    most_extra: u64,
}

/// What the driver needs to launch one code.
#[derive(Clone, PartialEq)]
struct Call {
    entry: Pointer,
    groups: [u32; 3],
    threads: u32,
    /// The arguments, each one of 8 bytes. A kernel receives one structure, so all of them are one argument.
    numbers: Vec<u64>,
    is_kernel: bool,
}
impl Call {
    fn arguments(&mut self) -> Vec<*mut c_void> {
        let count = if self.is_kernel { 1 } else { self.numbers.len() };
        self.numbers.iter_mut().take(count).map(|x| x as *mut u64 as *mut c_void).collect()
    }
}

/// A batch that the card receives at once. The driver takes several times longer to send its launches one by one.
struct Graph {
    source: Pointer,
    ready: Pointer,
    /// Each launch, and what it was given the last time.
    nodes: Vec<(Pointer, Call)>,
    given: Room,
    codes: Vec<usize>,
    was_used: bool,
    /// How long it took to make.
    time: Duration,
}

struct Batch {
    events: Vec<Pointer>,
    /// The mistake of the batch, then what each launch reads first: where its tables are, and its sizes.
    given: Room,
    /// The same bytes in memory of the processor, from where the card takes them and where it says the mistake.
    here: Room,
}

// The driver lets any thread use these, and each function enters the context for itself.
unsafe impl Send for Device {}

/// While it lives, this thread speaks to the card. The software around finds its own context after it.
struct Inside(&'static Functions);
impl Drop for Inside {
    fn drop(&mut self) {
        unsafe { (self.0.leave)(&mut null_mut()) };
    }
}

/// What tells a card and its driver from others, and not from the same ones in another machine.
fn facts(cu: &Functions, card: i32, version: i32) -> Result<Vec<(&'static str, String)>> {
    let (mut name, mut bytes) = ([0; 256], 0);
    unsafe {
        check((cu.name)(name.as_mut_ptr(), name.len() as i32 - 1, card))?;
        check((cu.all_bytes)(&mut bytes, card))?;
    }
    let attribute = |what| {
        let mut x = 0;
        (unsafe { (cu.attribute)(&mut x, what, card) } == driver::SUCCESS).then_some(x)
    };
    let all = (1..driver::ATTRIBUTES).filter(|x| !driver::WHERE.contains(x) && *x != driver::IS_LIMITED).filter_map(|what| Some([what, attribute(what)?]));
    let abilities: Vec<u8> = all.flatten().flat_map(i32::to_le_bytes).collect();
    let [major, minor] = driver::GENERATION.map(|x| attribute(x).unwrap_or(0));
    Ok(vec![
        ("gpu.interface", "cuda".into()),
        ("gpu.model", unsafe { CStr::from_ptr(name.as_ptr()) }.to_string_lossy().into()),
        ("gpu.generation", format!("{major}.{minor}")),
        ("gpu.units", attribute(driver::UNITS).unwrap_or(0).to_string()),
        ("gpu.memory", format!("{bytes} bytes")),
        ("gpu.driver", format!("{} CUDA {version}", driver::version_of_driver().unwrap_or("unknown".into()))),
        ("gpu.abilities", fingerprint([&abilities[..]])),
    ])
}

impl Device {
    /// The graphics card with this number, from 0.
    pub fn open(number: usize) -> Result<Device> {
        let cu = driver::functions().ok_or(Failure::NoDevice)?;
        let (mut card, mut context) = (0, null_mut());
        let (mut warp, mut version) = (0, 0);
        let (mut place, mut is_limited) = ([0; 32], -1);
        let text = |x: &[c_char]| unsafe { CStr::from_ptr(x.as_ptr()) }.to_string_lossy().into_owned();
        unsafe {
            check((cu.device)(&mut card, number as i32)).map_err(|_| Failure::NoDevice)?;
            check((cu.attribute)(&mut warp, driver::WARP, card))?;
            check((cu.version)(&mut version))?;
            check((cu.place)(place.as_mut_ptr(), place.len() as i32 - 1, card))?;
            // What the driver does not say stays unknown.
            (cu.attribute)(&mut is_limited, driver::IS_LIMITED, card);
            check((cu.keep_context)(&mut context, card))?;
        }
        // A kernel that asks for more than the driver says is refused.
        let most = |what| {
            let mut x = 0;
            (unsafe { (cu.attribute)(&mut x, what, card) } == driver::SUCCESS).then_some(x as u32).unwrap_or(0)
        };
        // From here on, dropping it gives back what was taken.
        let mut opened = Device {
            cu,
            number: card,
            context,
            streams: vec![],
            warp: warp as u32,
            most_threads: most(driver::MOST_THREADS),
            most_shared: most(driver::MOST_SHARED),
            most_groups: driver::MOST_GROUPS.map(most),
            threads: HashMap::new(),
            longest: longest(&text(&place), (is_limited >= 0).then_some(is_limited != 0)),
            facts: facts(cu, card, version)?,
            base: Pieces::new(include_str!(concat!(env!("OUT_DIR"), "/cuda/base.ptx"))),
            large: Pieces::new(include_str!(concat!(env!("OUT_DIR"), "/cuda/large.ptx"))),
            memories: HashMap::new(),
            next_memory: 0,
            codes: vec![],
            comes: null_mut(),
            goes: null_mut(),
            batches: [(); 2].map(|()| Batch { events: vec![], given: Room::NONE, here: Room::NONE }),
            sent: VecDeque::new(),
            graphs: HashMap::new(),
            most_extra: u64::MAX,
            ranks: HashMap::new(),
        };
        let _inside = opened.inside()?;
        opened.enough(0, 1, 0)?;
        check(unsafe { (cu.new_stream)(&mut opened.comes, 0) })?;
        check(unsafe { (cu.new_stream)(&mut opened.goes, 0) })?;
        Ok(opened)
    }

    fn inside(&self) -> Result<Inside> {
        check(unsafe { (self.cu.enter)(self.context) })?;
        Ok(Inside(self.cu))
    }

    fn room(&self, bytes: u64) -> Result<Room> {
        let mut room = Room { address: 0, bytes: bytes.max(1), beside: null_mut() };
        check(unsafe { (self.cu.allocate)(&mut room.address, room.bytes as usize) })?;
        Ok(room)
    }

    /// The same in memory of the processor.
    fn room_beside(&self, bytes: u64) -> Result<Room> {
        let mut room = Room { address: 0, bytes: bytes.max(1), beside: null_mut() };
        // The driver says in several ways that the system does not give this memory.
        check(unsafe { (self.cu.allocate_beside)(&mut room.beside, room.bytes as usize, driver::FOR_THE_CARD) }).map_err(|_| Failure::NoRoom)?;
        if let Err(failure) = check(unsafe { (self.cu.address_beside)(&mut room.address, room.beside, 0) }) {
            self.give_back(room);
            return Err(failure);
        }
        Ok(room)
    }

    fn give_back(&self, room: Room) {
        unsafe { if room.beside.is_null() { (self.cu.free)(room.address) } else { (self.cu.free_beside)(room.beside) } };
    }

    /// Makes sure that there are this many streams and events.
    fn enough(&mut self, batch: usize, streams: usize, events: usize) -> Result<()> {
        while self.streams.len() < streams {
            let mut stream = null_mut();
            check(unsafe { (self.cu.new_stream)(&mut stream, 0) })?;
            self.streams.push(stream);
        }
        while self.batches[batch].events.len() < events {
            let mut event = null_mut();
            check(unsafe { (self.cu.new_event)(&mut event, 0) })?;
            self.batches[batch].events.push(event);
        }
        Ok(())
    }

    /// How to launch each code of these stages, when what they are given begins at `start`. None where there is nothing to do.
    fn calls(&self, stages: &[Vec<Launch>], places: &[(u64, u64)], start: Address) -> Vec<Vec<Option<Call>>> {
        let mut places = places.iter();
        let mut one = |launch: &Launch| {
            let (tables, sizes) = places.next().expect("one for each launch");
            let entry = self.codes[launch.code.0].expect("the code was freed").1;
            let call = match launch.threads {
                Threads::Each { first, end } => {
                    let groups = [u32::try_from(end - first).expect("a launch has fewer threads").div_ceil(self.warp), 1, 1];
                    Call { entry, groups, threads: self.warp, numbers: vec![start + tables, start + sizes, start, first, end], is_kernel: false }
                }
                Threads::Groups { count, first } => {
                    let mut numbers: Vec<u64> = launch.tables.iter().map(|(memory, before)| self.memories[&memory.0].address + before).collect();
                    let small: Vec<u32> = launch.sizes.iter().map(|x| u32::try_from(*x).expect("a kernel takes sizes of 32 bits")).chain(first).collect();
                    numbers.extend(small.chunks(2).map(|x| x[0] as u64 | (*x.get(1).unwrap_or(&0) as u64) << 32));
                    Call { entry, groups: count, threads: self.threads[&launch.code.0], numbers, is_kernel: true }
                }
            };
            (!call.groups.contains(&0)).then_some(call)
        };
        stages.iter().map(|x| x.iter().map(&mut one).collect()).collect()
    }

    /// The graph of these stages, ready to be launched, and where what it is given begins. A new one is made when none runs the
    /// same codes in the same stages.
    fn graph(&mut self, on: &Graphs, stages: &[Vec<Launch>], places: &[(u64, u64)], bytes: u64) -> Result<(Pointer, Address)> {
        let is_empty = |x: &Launch| matches!(x.threads, Threads::Each { first, end } if first == end) || matches!(x.threads, Threads::Groups { count, .. } if count.contains(&0));
        let mut kind = vec![];
        for stage in stages {
            kind.push(stage.len() as u64);
            kind.extend(stage.iter().flat_map(|x| [x.code.0 as u64, x.tables.len() as u64, x.sizes.len() as u64, is_empty(x) as u64]));
        }
        let rank = self.ranks.entry(kind.clone()).or_default();
        let key = (kind, *rank);
        *rank += 1;
        let node = |call: &mut Call, then: &mut dyn FnMut(&Node) -> i32| {
            let mut arguments = call.arguments();
            let node = Node {
                entry: call.entry, groups: call.groups, threads: [call.threads, 1, 1], shared: 0,
                arguments: arguments.as_mut_ptr(), extra: null_mut(), kernel: null_mut(), context: null_mut(),
            };
            check(then(&node))
        };
        if let Some(start) = self.graphs.get(&key).map(|x| x.given.address) {
            let calls = self.calls(stages, places, start);
            let graph = self.graphs.get_mut(&key).expect("it was just found");
            graph.was_used = true;
            for ((at, old), mut new) in graph.nodes.iter_mut().zip(calls.into_iter().flatten().flatten()) {
                if *old != new {
                    // What was sent before keeps what it had.
                    node(&mut new, &mut |x| unsafe { (on.change)(graph.ready, *at, x) })?;
                    *old = new;
                }
            }
            return Ok((graph.ready, start));
        }
        if self.extra().0.saturating_add(bytes.max(1)) > self.most_extra {
            return Err(Failure::NoRoom);
        }
        let begin = std::time::Instant::now();
        let given = self.room(bytes)?;
        let calls = self.calls(stages, places, given.address);
        let mut graph = Graph { source: null_mut(), ready: null_mut(), nodes: vec![], given, codes: stages.iter().flatten().map(|x| x.code.0).collect(), was_used: true, time: Duration::ZERO };
        let made = (|| {
            check(unsafe { (on.create)(&mut graph.source, 0) })?;
            // Each launch waits for those of the stage before.
            let mut before: Vec<Pointer> = vec![];
            for stage in calls {
                let mut now = vec![];
                for mut call in stage.into_iter().flatten() {
                    let mut at = null_mut();
                    node(&mut call, &mut |x| unsafe { (on.add)(&mut at, graph.source, before.as_ptr(), before.len(), x) })?;
                    graph.nodes.push((at, call));
                    now.push(at);
                }
                if !now.is_empty() {
                    before = now;
                }
            }
            check(unsafe { (on.make_ready)(&mut graph.ready, graph.source, 0) })
        })();
        let found = (graph.ready, graph.given.address);
        graph.time = begin.elapsed();
        if made.is_err() {
            self.free_graph(graph);
        } else {
            self.graphs.insert(key, graph);
        }
        made.map(|()| found)
    }
    fn free_graph(&self, graph: Graph) {
        if let Some(on) = driver::graphs() {
            unsafe {
                if !graph.ready.is_null() {
                    (on.free_ready)(graph.ready);
                }
                if !graph.source.is_null() {
                    (on.free)(graph.source);
                }
            }
        }
        self.give_back(graph.given);
    }
    /// Frees the graphs that are not to keep. Nothing that was sent is left.
    fn free_graphs(&mut self, is_kept: impl Fn(&Graph) -> bool) {
        let Ok(_inside) = self.inside() else { return };
        let (kept, old): (Vec<_>, Vec<_>) = std::mem::take(&mut self.graphs).into_iter().partition(|x| is_kept(&x.1));
        self.graphs = kept.into_iter().collect();
        old.into_iter().for_each(|x| self.free_graph(x.1));
    }

    /// Makes sure that this many bytes can be given to the launches.
    fn room_for_given(&mut self, batch: usize, bytes: u64) -> Result<()> {
        if self.batches[batch].given.bytes < bytes {
            let here = self.room_beside(bytes.next_power_of_two())?;
            let given = match self.room(bytes.next_power_of_two()) {
                Ok(given) => given,
                Err(failure) => {
                    self.give_back(here);
                    return Err(failure);
                }
            };
            let old = [std::mem::replace(&mut self.batches[batch].given, given), std::mem::replace(&mut self.batches[batch].here, here)];
            old.into_iter().filter(|x| x.address != 0).for_each(|x| self.give_back(x));
        }
        Ok(())
    }
}

/// The bytes of what these launches read first.
fn given_bytes(stages: &[Vec<Launch>]) -> u64 {
    let numbers: usize = stages.iter().flatten().map(|x| x.tables.len() + x.sizes.len()).sum();
    size_of::<Mistake>().next_multiple_of(8) as u64 + 8 * numbers as u64
}
/// One launch is not faster in a graph.
fn is_a_graph(stages: &[Vec<Launch>], needs_times: bool) -> bool {
    !needs_times && driver::graphs().is_some() && stages.iter().map(Vec::len).sum::<usize>() > 1
}

impl Backend for Device {
    fn longest(&self) -> Duration {
        self.longest
    }
    fn facts(&self) -> Vec<(&'static str, String)> {
        self.facts.clone()
    }

    fn free_bytes(&self) -> u64 {
        let (mut free, mut all) = (0, 0);
        match self.inside() {
            Ok(_inside) if unsafe { (self.cu.free_bytes)(&mut free, &mut all) } == driver::SUCCESS => free as u64,
            _ => 0,
        }
    }

    fn largest_memory(&self) -> u64 {
        u64::MAX
    }
    fn new_memory(&mut self, bytes: u64) -> Result<Memory> {
        let _inside = self.inside()?;
        let room = self.room(bytes)?;
        self.next_memory += 1;
        self.memories.insert(self.next_memory, room);
        Ok(Memory(self.next_memory))
    }

    fn new_memory_beside(&mut self, bytes: u64) -> Result<Memory> {
        let _inside = self.inside()?;
        let room = self.room_beside(bytes)?;
        self.next_memory += 1;
        self.memories.insert(self.next_memory, room);
        Ok(Memory(self.next_memory))
    }

    fn free_memory(&mut self, memory: Memory) {
        if let (Some(room), Ok(_inside)) = (self.memories.remove(&memory.0), self.inside()) {
            self.give_back(room);
        }
    }

    fn write(&mut self, to: Memory, start: u64, bytes: &[u8]) -> Result<()> {
        let room = &self.memories[&to.0];
        assert!(start + bytes.len() as u64 <= room.bytes, "the memory is too small");
        if !room.beside.is_null() {
            // Every run is over, so the card does not read it now.
            unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), room.beside.cast::<u8>().add(start as usize), bytes.len()) };
            return Ok(());
        }
        let _inside = self.inside()?;
        check(unsafe { (self.cu.write)(room.address + start, bytes.as_ptr().cast(), bytes.len()) })
    }

    fn read(&mut self, from: Memory, start: u64, bytes: &mut [u8]) -> Result<()> {
        let room = &self.memories[&from.0];
        assert!(start + bytes.len() as u64 <= room.bytes, "the memory is too small");
        if !room.beside.is_null() {
            unsafe { std::ptr::copy_nonoverlapping(room.beside.cast::<u8>().add(start as usize), bytes.as_mut_ptr(), bytes.len()) };
            return Ok(());
        }
        let _inside = self.inside()?;
        check(unsafe { (self.cu.read)(bytes.as_mut_ptr().cast(), room.address + start, bytes.len()) })
    }

    fn copy(&mut self, from: Memory, to: Memory, bytes: u64) -> Result<()> {
        let (from, to) = (&self.memories[&from.0], &self.memories[&to.0]);
        assert!(bytes <= from.bytes.min(to.bytes), "the memory is too small");
        let _inside = self.inside()?;
        // It can return before the end when both are on the card.
        check(unsafe { (self.cu.copy)(to.address, from.address, bytes as usize) })?;
        check(unsafe { (self.cu.wait_for_all)() })
    }

    fn prepare(&mut self, code: &Code) -> Result<Prepared> {
        let _inside = self.inside()?;
        let text = CString::new(if code.is_large { &self.large } else { &self.base }.join(code)).expect("the pieces hold no zero");
        let (mut module, mut entry) = (null_mut(), null_mut());
        check(unsafe { (self.cu.load)(&mut module, text.as_ptr().cast()) })?;
        self.codes.push(Some((module, null_mut())));
        check(unsafe { (self.cu.entry)(&mut entry, module, c"work".as_ptr()) })?;
        *self.codes.last_mut().expect("just added") = Some((module, entry));
        Ok(Prepared(self.codes.len() - 1))
    }

    fn prepare_kernel(&mut self, kernel: &Kernel) -> Result<Prepared> {
        if kernel.threads > self.most_threads || kernel.shared > self.most_shared as u64 {
            return Err(Failure::Lacks("groups of this many threads or with this much memory"));
        }
        if kernel.together.is_some_and(|x| x != self.warp) {
            return Err(Failure::Lacks("teams of this many threads"));
        }
        let _inside = self.inside()?;
        let name = kernel.settings.iter().fold(kernel.name.to_owned(), |all, x| format!("{all}_{x}"));
        let (text, name) = (CString::new(kernel.code).map_err(|_| Failure::Refused)?, CString::new(name).expect("a name has no zero"));
        let (mut module, mut entry) = (null_mut(), null_mut());
        check(unsafe { (self.cu.load)(&mut module, text.as_ptr().cast()) })?;
        self.codes.push(Some((module, null_mut())));
        match unsafe { (self.cu.entry)(&mut entry, module, name.as_ptr()) } {
            driver::NOT_FOUND => return Err(Failure::NoFunction(name.to_string_lossy().into_owned())),
            code => check(code)?,
        }
        *self.codes.last_mut().expect("just added") = Some((module, entry));
        self.threads.insert(self.codes.len() - 1, kernel.threads);
        Ok(Prepared(self.codes.len() - 1))
    }
    fn most_groups(&self) -> [u32; 3] {
        self.most_groups
    }
    fn free_prepared(&mut self, code: Prepared) {
        self.free_graphs(|x| !x.codes.contains(&code.0));
        if let (Some((module, _)), Ok(_inside)) = (self.codes[code.0].take(), self.inside()) {
            unsafe { (self.cu.unload)(module) };
        }
    }

    fn run(&mut self, stages: &[Vec<Launch>]) -> Result<Done> {
        // What was sent before says what became of it only to who asks.
        debug_assert!(self.sent.is_empty());
        self.send(stages, true)?;
        Ok(self.finish()?.expect("one was just sent"))
    }

    /// The next run is mostly the same as this one.
    fn run_ended(&mut self) {
        self.ranks.clear();
        self.free_graphs(|x| x.was_used);
        self.graphs.values_mut().for_each(|x| x.was_used = false);
    }

    fn extra(&self) -> (u64, Duration) {
        self.graphs.values().fold((0, Duration::ZERO), |all, x| (all.0 + x.given.bytes, all.1 + x.time))
    }
    fn more_extra(&self, stages: &[Vec<Launch>], needs_times: bool) -> u64 {
        if is_a_graph(stages, needs_times) { given_bytes(stages) } else { 0 }
    }
    fn limit_extra(&mut self, most: u64) {
        self.most_extra = most;
    }
    fn free_extra(&mut self) {
        if let Ok(_inside) = self.inside() {
            unsafe { (self.cu.wait_for_all)() };
        }
        self.free_graphs(|_| false);
    }

    fn send(&mut self, stages: &[Vec<Launch>], needs_times: bool) -> Result<Option<Done>> {
        let _inside = self.inside()?;
        let batch = (0..self.batches.len()).find(|k| self.sent.iter().all(|x| x.0 != *k)).expect("at most two are not finished");
        // The mistake, then the tables and the sizes of each launch. All begin at a multiple of 8.
        let mut given: Vec<u64> = vec![0; size_of::<Mistake>() / 8];
        let mut places = vec![];
        for launch in stages.iter().flatten() {
            let tables = given.len() as u64 * 8;
            given.extend(launch.tables.iter().map(|(memory, before)| self.memories[&memory.0].address + before));
            let sizes = given.len() as u64 * 8;
            given.extend(&launch.sizes);
            places.push((tables, sizes));
        }
        let bytes = size_of_val(&given[..]);
        debug_assert_eq!(bytes as u64, given_bytes(stages));
        self.room_for_given(batch, bytes as u64)?;
        let graphs = driver::graphs().filter(|_| is_a_graph(stages, needs_times));
        let graph = match graphs.map(|on| Ok((on, self.graph(on, stages, &places, bytes as u64)?))).transpose() {
            // The batch is sent without it.
            Err(Failure::NoRoom) => None,
            found => found?,
        };
        let start = graph.map_or(self.batches[batch].given.address, |x| x.1.1);
        // A graph is one piece of work.
        let counts = if graph.is_some() { vec![1] } else { stages.iter().map(Vec::len).collect::<Vec<usize>>() };
        let calls = if graph.is_some() { vec![] } else { self.calls(stages, &places, start) };
        let (cu, here) = (self.cu, self.batches[batch].here.beside);
        // Nothing that was sent and not finished uses it.
        unsafe { std::ptr::copy_nonoverlapping(given.as_ptr().cast::<u8>(), here.cast::<u8>(), bytes) };
        // One event between two stages, one once the mistake is here, one once what the launches read
        // first is on the card, then one for the end of each launch.
        let widest = counts.iter().copied().max().unwrap_or(0).max(1);
        self.enough(batch, widest, counts.len() + 3 + counts.iter().sum::<usize>())?;
        let events = &self.batches[batch].events;
        let (main, ends) = (self.streams[0], &events[counts.len() + 3..]);
        let (mut beside, mut next_end) = (vec![], ends.iter());
        let (comes, goes, is_here, is_alone) = (self.comes, self.goes, events[counts.len() + 2], self.sent.is_empty());
        let send = || -> Result<()> {
            if is_alone {
                // Nothing runs, so it waits for nothing, and the launches begin after it.
                check(unsafe { (cu.write)(start, here, bytes) })?;
            } else {
                // The card copies while it calculates what was sent before.
                check(unsafe { (cu.write_in_order)(start, here, bytes, comes) })?;
                check(unsafe { (cu.mark)(is_here, comes) })?;
                check(unsafe { (cu.wait_for)(main, is_here, 0) })?;
            }
            check(unsafe { (cu.mark)(events[0], main) })?;
            if let Some((on, (ready, _))) = graph {
                check(unsafe { (on.launch)(ready, main) })?;
                check(unsafe { (cu.mark)(events[1], main) })?;
            }
            for (k, launches) in calls.into_iter().enumerate() {
                let count = launches.len();
                for (rank, call) in launches.into_iter().enumerate() {
                    let done = *next_end.next().expect("one for each launch");
                    let Some(mut call) = call else {
                        check(unsafe { (cu.mark)(done, main) })?;
                        continue;
                    };
                    let (mut all, groups) = (call.arguments(), call.groups);
                    let stream = self.streams[rank];
                    if rank > 0 {
                        check(unsafe { (cu.wait_for)(stream, events[k], 0) })?;
                    }
                    check(unsafe { (cu.launch)(call.entry, groups[0], groups[1], groups[2], call.threads, 1, 1, 0, stream, all.as_mut_ptr(), null_mut()) })?;
                    if count > 1 {
                        check(unsafe { (cu.mark)(done, stream) })?;
                    }
                    if rank > 0 {
                        beside.push(done);
                    }
                }
                // The next stage begins when every launch of this one is done.
                for done in beside.drain(..) {
                    check(unsafe { (cu.wait_for)(main, done, 0) })?;
                }
                check(unsafe { (cu.mark)(events[k + 1], main) })?;
            }
            // The next batch does not wait for this copy.
            check(unsafe { (cu.wait_for)(goes, events[counts.len()], 0) })?;
            check(unsafe { (cu.read_in_order)(here, start, size_of::<Mistake>(), goes) })?;
            check(unsafe { (cu.mark)(events[counts.len() + 1], goes) })?;
            Ok(())
        };
        if let Err(failure) = send() {
            // What was sent before the failure still runs and still writes, and nobody will ask for it.
            for &stream in self.streams.iter().chain([&self.comes, &self.goes]) {
                check(unsafe { (cu.wait)(stream) })?;
            }
            self.sent.clear();
            return Err(failure);
        }
        self.sent.push_back((batch, counts));
        Ok(None)
    }

    fn finish(&mut self) -> Result<Option<Done>> {
        let Some((batch, stages)) = self.sent.pop_front() else { return Ok(None) };
        let _inside = self.inside()?;
        let (cu, Batch { events, here, .. }) = (self.cu, &self.batches[batch]);
        check(unsafe { (cu.wait_until)(events[stages.len() + 1]) })?;
        let ends = &events[stages.len() + 3..];
        let mistake = unsafe { here.beside.cast::<Mistake>().read() };
        let between = |from, to| {
            let mut milliseconds = 0f32;
            check(unsafe { (cu.between)(&mut milliseconds, from, to) })?;
            Ok(Duration::from_secs_f64(milliseconds.max(0.0) as f64 / 1000.0))
        };
        let (mut times, mut all, mut rest) = (vec![], vec![], ends);
        for (k, &launches) in stages.iter().enumerate() {
            let time = between(events[k], events[k + 1])?;
            times.push(time);
            let (ends, others) = rest.split_at(launches);
            rest = others;
            all.push(if launches > 1 { ends.iter().map(|x| between(events[k], *x)).collect::<Result<_>>()? } else { vec![time; launches] });
        }
        let outside = (mistake.is_there != 0).then_some(Outside { step: mistake.step, place: mistake.place, size: mistake.size as u64 });
        Ok(Some(Done { times, ends: all, outside, is_finished: mistake.unfinished == 0 }))
    }
}

impl Drop for Device {
    fn drop(&mut self) {
        let cu = self.cu;
        if let Ok(_inside) = self.inside() {
            unsafe {
                for stream in self.streams.drain(..).chain([self.comes, self.goes]).filter(|x| !x.is_null()) {
                    (cu.wait)(stream);
                    (cu.free_stream)(stream);
                }
                for batch in &mut self.batches {
                    for event in batch.events.drain(..) {
                        (cu.free_event)(event);
                    }
                    if batch.given.address != 0 {
                        (cu.free)(batch.given.address);
                        (cu.free_beside)(batch.here.beside);
                    }
                }
                for (_, graph) in std::mem::take(&mut self.graphs) {
                    self.free_graph(graph);
                }
                for (module, _) in self.codes.drain(..).flatten() {
                    (cu.unload)(module);
                }
                for (_, room) in std::mem::take(&mut self.memories) {
                    self.give_back(room);
                }
            }
        }
        unsafe { (cu.leave_context)(self.number) };
    }
}
