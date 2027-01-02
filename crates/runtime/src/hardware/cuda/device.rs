//! A graphics card, its memory and what runs on it.

use crate::hardware::cuda::{
    driver::{self, Address, Functions, Pointer},
    join::Pieces,
};
use std::{
    collections::HashMap,
    ffi::{CStr, CString, c_char, c_void},
    ptr::null_mut,
    time::{Duration, Instant},
};
use crate::kernel_selection::basic_operations::Code;
use crate::hardware::backend::{Backend, Done, Kernel};
use crate::kernel_selection::requests::{Failure, KernelWork, Launch, Memory, Outside, Prepared, Threads};
use crate::kernel_selection::fastest_plan::fingerprint::fingerprint;
use crate::hardware::groups;
use crate::hardware::screen::longest;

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

/// Some memory of the card.
struct Room {
    address: Address,
    bytes: u64,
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
    events: Vec<Pointer>,
    /// The mistake of a run, then what each launch reads first: where its tables are, and its sizes.
    given: Room,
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
            events: vec![],
            given: Room { address: 0, bytes: 0 },
        };
        let _inside = opened.inside()?;
        opened.enough(1, 0)?;
        Ok(opened)
    }

    fn inside(&self) -> Result<Inside> {
        check(unsafe { (self.cu.enter)(self.context) })?;
        Ok(Inside(self.cu))
    }

    fn room(&self, bytes: u64) -> Result<Room> {
        let mut room = Room { address: 0, bytes: bytes.max(1) };
        check(unsafe { (self.cu.allocate)(&mut room.address, room.bytes as usize) })?;
        Ok(room)
    }

    /// Makes sure that there are this many streams and events.
    fn enough(&mut self, streams: usize, events: usize) -> Result<()> {
        while self.streams.len() < streams {
            let mut stream = null_mut();
            check(unsafe { (self.cu.new_stream)(&mut stream, 0) })?;
            self.streams.push(stream);
        }
        while self.events.len() < events {
            let mut event = null_mut();
            check(unsafe { (self.cu.new_event)(&mut event, 0) })?;
            self.events.push(event);
        }
        Ok(())
    }

    /// Makes sure that this many bytes can be given to the launches.
    fn room_for_given(&mut self, bytes: u64) -> Result<()> {
        if self.given.bytes < bytes {
            let room = self.room(bytes.next_power_of_two())?;
            let old = std::mem::replace(&mut self.given, room);
            if old.address != 0 {
                unsafe { (self.cu.free)(old.address) };
            }
        }
        Ok(())
    }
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

    fn free_memory(&mut self, memory: Memory) {
        if let (Some(room), Ok(_inside)) = (self.memories.remove(&memory.0), self.inside()) {
            unsafe { (self.cu.free)(room.address) };
        }
    }

    fn write(&mut self, to: Memory, start: u64, bytes: &[u8]) -> Result<()> {
        let room = &self.memories[&to.0];
        assert!(start + bytes.len() as u64 <= room.bytes, "the memory is too small");
        let _inside = self.inside()?;
        check(unsafe { (self.cu.write)(room.address + start, bytes.as_ptr().cast(), bytes.len()) })
    }

    fn read(&mut self, from: Memory, start: u64, bytes: &mut [u8]) -> Result<()> {
        let room = &self.memories[&from.0];
        assert!(start + bytes.len() as u64 <= room.bytes, "the memory is too small");
        let _inside = self.inside()?;
        check(unsafe { (self.cu.read)(bytes.as_mut_ptr().cast(), room.address + start, bytes.len()) })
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
        let group = groups::group(kernel.needs, kernel.settings).ok_or(Failure::Refused)?;
        if group.threads > self.most_threads || group.shared_bytes > self.most_shared as u64 {
            return Err(Failure::Lacks("groups of this many threads or with this much memory"));
        }
        if group.as_one.is_some_and(|x| x != self.warp) {
            return Err(Failure::Lacks("teams of this many threads"));
        }
        let _inside = self.inside()?;
        let name = kernel.settings.values().fold(kernel.name.to_owned(), |all, x| format!("{all}_{x}"));
        let text = match kernel.next {
            None => kernel.code.to_vec(),
            Some(next) => {
                let pieces = if next.is_large { &self.large } else { &self.base };
                let kernel = std::str::from_utf8(kernel.code).map_err(|_| Failure::Refused)?;
                pieces.after(kernel, &name, next).ok_or_else(|| Failure::NoFunction("give".into()))?.into_bytes()
            }
        };
        let (text, name) = (CString::new(text).map_err(|_| Failure::Refused)?, CString::new(name).expect("a name has no zero"));
        let (mut module, mut entry) = (null_mut(), null_mut());
        check(unsafe { (self.cu.load)(&mut module, text.as_ptr().cast()) })?;
        self.codes.push(Some((module, null_mut())));
        match unsafe { (self.cu.entry)(&mut entry, module, name.as_ptr()) } {
            driver::NOT_FOUND => return Err(Failure::NoFunction(name.to_string_lossy().into_owned())),
            code => check(code)?,
        }
        *self.codes.last_mut().expect("just added") = Some((module, entry));
        self.threads.insert(self.codes.len() - 1, group.threads);
        Ok(Prepared(self.codes.len() - 1))
    }
    fn pieces(&self, of: &KernelWork) -> Option<u64> {
        groups::count(of)
    }
    fn at_once(&self, of: &KernelWork, first: u64, most: u64) -> u64 {
        groups::at_once(of, first, most, self.most_groups)
    }
    fn free_prepared(&mut self, code: Prepared) {
        if let (Some((module, _)), Ok(_inside)) = (self.codes[code.0].take(), self.inside()) {
            unsafe { (self.cu.unload)(module) };
        }
    }

    fn run(&mut self, stages: &[Vec<Launch>]) -> Result<Done> {
        let _inside = self.inside()?;
        // The mistake, then the tables and the sizes of each launch. All begin at a multiple of 8.
        let mut given: Vec<u64> = vec![0; size_of::<Mistake>() / 8];
        let (mut places, mut records) = (vec![], vec![]);
        for launch in stages.iter().flatten() {
            // The pieces of the base look for those of what comes after a kernel, when there is one.
            let (own, numbers) = launch.next.as_ref().map_or((&launch.tables, &launch.sizes), |x| (&x.tables, &x.sizes));
            let tables = given.len() as u64 * 8;
            given.extend(own.iter().map(|(memory, before)| self.memories[&memory.0].address + before));
            let sizes = given.len() as u64 * 8;
            given.extend(numbers);
            places.push((tables, sizes));
            records.push(given.len());
            given.extend(launch.next.iter().flat_map(|_| [0; 3]));
        }
        let bytes = size_of_val(&given[..]);
        self.room_for_given(bytes as u64)?;
        let (cu, start) = (self.cu, self.given.address);
        // Where the tables are, where the sizes are, and where a mistake is said.
        for ((launch, (tables, sizes)), at) in stages.iter().flatten().zip(&places).zip(&records) {
            if launch.next.is_some() {
                given[*at..at + 3].copy_from_slice(&[start + tables, start + sizes, start]);
            }
        }
        check(unsafe { (cu.write)(start, given.as_ptr().cast(), bytes) })?;
        // One event between two stages, then one for the end of each launch beside the first one.
        let widest = stages.iter().map(Vec::len).max().unwrap_or(0).max(1);
        self.enough(widest, stages.len() + widest)?;
        let (main, ends) = (self.streams[0], &self.events[stages.len()..]);
        let (mut places, mut beside) = (places.into_iter().zip(records), vec![]);
        let mut sent_at = vec![];
        let mut send = || -> Result<()> {
            check(unsafe { (cu.mark)(self.events[0], main) })?;
            for (k, launches) in stages.iter().enumerate() {
                sent_at.push(Instant::now());
                for (rank, launch) in launches.iter().enumerate() {
                    let ((tables, sizes), record) = places.next().expect("one for each launch");
                    let (range, from, groups, threads) = match &launch.threads {
                        Threads::Each { first, end } => ([*first, *end], [0; 3], [u32::try_from(end - first).expect("a launch has fewer threads").div_ceil(self.warp), 1, 1], self.warp),
                        Threads::Kernel { of, first, end } => {
                            let (from, count) = groups::between(of, *first, *end, self.most_groups);
                            ([0; 2], from, count, self.threads[&launch.code.0])
                        }
                    };
                    if groups.contains(&0) {
                        continue;
                    }
                    let entry = self.codes[launch.code.0].expect("the code was freed").1;
                    let (mut addresses, mut numbers) = ([start + tables, start + sizes, start], range);
                    let [tables, sizes, mistake] = addresses.each_mut().map(|x| x as *mut u64 as *mut c_void);
                    let [first, end] = numbers.each_mut().map(|x| x as *mut u64 as *mut c_void);
                    let mut all = [tables, sizes, mistake, first, end];
                    // A kernel receives one structure.
                    let mut one = vec![];
                    if let Threads::Kernel { .. } = launch.threads {
                        one.extend(launch.tables.iter().map(|(memory, before)| self.memories[&memory.0].address + before));
                        if let Some(next) = &launch.next {
                            one.insert(next.place, start + record as u64 * 8);
                        }
                        let numbers: Vec<u32> = launch.sizes.iter().map(|x| u32::try_from(*x).expect("a kernel takes sizes of 32 bits")).chain(from).collect();
                        one.extend(numbers.chunks(2).map(|x| x[0] as u64 | (*x.get(1).unwrap_or(&0) as u64) << 32));
                        all[0] = one.as_mut_ptr().cast();
                    }
                    let stream = self.streams[rank];
                    if rank > 0 {
                        check(unsafe { (cu.wait_for)(stream, self.events[k], 0) })?;
                    }
                    check(unsafe { (cu.launch)(entry, groups[0], groups[1], groups[2], threads, 1, 1, 0, stream, all.as_mut_ptr(), null_mut()) })?;
                    if rank > 0 {
                        check(unsafe { (cu.mark)(ends[rank], stream) })?;
                        beside.push(ends[rank]);
                    }
                }
                // The next stage begins when every launch of this one is done.
                for end in beside.drain(..) {
                    check(unsafe { (cu.wait_for)(main, end, 0) })?;
                }
                check(unsafe { (cu.mark)(self.events[k + 1], main) })?;
            }
            Ok(())
        };
        let sent = send();
        // Also after a failure, because what was sent before it still runs and still writes.
        for &stream in &self.streams[..widest] {
            check(unsafe { (cu.wait)(stream) })?;
        }
        sent?;
        let end = Instant::now();
        let mut mistake = Mistake::default();
        check(unsafe { (cu.read)((&raw mut mistake).cast(), start, size_of::<Mistake>()) })?;
        let mut times = vec![];
        for (k, sent_at) in sent_at.into_iter().enumerate() {
            let mut milliseconds = 0f32;
            check(unsafe { (cu.between)(&mut milliseconds, self.events[k], self.events[k + 1]) })?;
            // The system can stop this thread after the first mark and before the launch, and the hardware then does nothing.
            times.push(Duration::from_secs_f64(milliseconds.max(0.0) as f64 / 1000.0).min(end - sent_at));
        }
        let outside = (mistake.is_there != 0).then_some(Outside { step: mistake.step, place: mistake.place, size: mistake.size as u64 });
        Ok(Done { times, outside, is_finished: mistake.unfinished == 0 })
    }
}

impl Drop for Device {
    fn drop(&mut self) {
        let cu = self.cu;
        if let Ok(_inside) = self.inside() {
            unsafe {
                for stream in self.streams.drain(..) {
                    (cu.wait)(stream);
                    (cu.free_stream)(stream);
                }
                for event in self.events.drain(..) {
                    (cu.free_event)(event);
                }
                for (module, _) in self.codes.drain(..).flatten() {
                    (cu.unload)(module);
                }
                for (_, room) in self.memories.drain() {
                    (cu.free)(room.address);
                }
                if self.given.address != 0 {
                    (cu.free)(self.given.address);
                }
            }
        }
        unsafe { (cu.leave_context)(self.number) };
    }
}
