//! The functions that run a program.

use crate::public_api::{
    cache::cache,
    compare::no_function,
    device::share,
    error::{Code, Error, Held},
    hardware::open,
    kernels::kernels,
    log,
    write::{Let, Program, SetOfC, id_of, set},
};
use std::{
    collections::HashMap,
    ffi::c_void,
    panic::{AssertUnwindSafe, catch_unwind},
    sync::{
        Arc, Mutex, MutexGuard,
        mpsc::{Sender, channel},
    },
    thread,
};
use crate::kernel_selection::assembler::parts::{Store, store};
use crate::kernel_selection::plan::{
    backend::Failure,
    room::Counted,
    sequential::{Given, Sequential, Stop},
};
use trognon_user_program::{Format, Id, Kind, Place, Program as Done, Set, Step};

type Callback = extern "C" fn(Error, *mut c_void);

/// An address that the software lends to the thread of the program.
#[derive(Clone, Copy)]
struct Lent(*mut c_void);
// The header asks that what is lent stays there until the run is done.
unsafe impl Send for Lent {}

/// A program that ended well. It goes away with the last of its runs.
pub struct Ready {
    number: u32,
    program: Done,
    /// Or why nothing can run. The runs give this error.
    machine: Mutex<Result<Sequential, Stop>>,
    line: Mutex<Line>,
}

/// The runs that wait, in the order of their starts.
#[derive(Default)]
struct Line {
    to: Option<Sender<Job>>,
    started: u64,
    /// The runs up to this one need what a failed run did not write.
    broken: Option<(u64, Code, String)>,
}

struct Job {
    /// The program lives at least as long as the runs that wait.
    ready: Arc<Ready>,
    number: u64,
    given: Given,
    writes: Vec<(Id, Set, Lent)>,
    outcome: Arc<Outcome>,
}

#[derive(Default)]
struct Outcome(Mutex<Ending>);
#[derive(Default)]
struct Ending {
    done: Option<Arc<Held>>,
    waiting: Vec<(Callback, Lent)>,
}

pub struct Run {
    ready: Option<Arc<Ready>>,
    reads: HashMap<Id, *const c_void>,
    writes: Vec<(Id, Set, Lent)>,
    /// The first mistake, that `trognon_start` gives.
    mistake: Option<Held>,
    outcome: Arc<Outcome>,
}

fn locked<T>(x: &Mutex<T>) -> MutexGuard<'_, T> {
    // Only the work of a program can panic while it holds one of these, and [`Ready::guarded`] replaces what it leaves.
    x.lock().unwrap_or_else(|x| x.into_inner())
}

fn bytes_of(set: Set, count: u64) -> usize {
    let bits = match set {
        Set::Real(format) => format.bits() as u64,
        Set::Natural => 32,
    };
    (count * bits).div_ceil(8) as usize
}

impl Ready {
    /// Sends the constants to the hardware straight from the memory of the software, so that Trognon keeps them only once.
    ///
    /// # Safety
    /// Each constant has as many numbers as its sizes say.
    pub unsafe fn new(number: u32, program: Done, constants: &HashMap<Id, *const c_void>) -> Ready {
        let mut all = HashMap::new();
        for id in program.ids() {
            let Step::Constant { set, sizes, .. } = program.step(id) else { continue };
            let count = sizes.iter().map(|&x| program.known(x).range.high as u64).product();
            let from = constants.get(&id).copied().unwrap_or(std::ptr::null());
            if from.is_null() {
                continue; // The first run says that it is missing.
            }
            all.insert(id, unsafe { std::slice::from_raw_parts(from.cast::<u8>(), bytes_of(*set, count)) });
        }
        let machine = open().map_err(Stop::from).and_then(|(kind, on)| {
            log::say(log::INFORMATION, || {
                let facts: Vec<String> = on.facts().into_iter().map(|(name, x)| format!("{name} = {x}")).collect();
                format!("runs on {}", facts.join(", "))
            });
            let longest = on.longest();
            let mut machine = Sequential::new(program.clone(), Box::new(Counted::new(on, share(0))), longest, &all)?;
            machine.use_kernels(&kernels(kind));
            machine.remember_in(cache());
            Ok(machine)
        });
        Ready { number, program, machine: Mutex::new(machine), line: Mutex::default() }
    }

    pub fn program(&self) -> &Done {
        &self.program
    }
    fn at(&self, id: Id) -> String {
        let Place { file, line, .. } = self.program.place(id);
        format!("{file}:{line}")
    }
    fn held(&self, stop: &Stop) -> (Code, String) {
        match stop {
            Stop::NotGiven(id) => (Code::NotGiven, format!("{}: the run does not give these numbers", self.at(*id))),
            Stop::TooLarge(id) => (Code::Outside, format!("{}: the size that the run gives is larger than its maximum", self.at(*id))),
            Stop::Outside(x) => (Code::Outside, format!("{}: the place {} is outside of the table, whose size is {}", self.at(Id(x.step)), x.place, x.size)),
            Stop::NoRoom => (Code::NoRoom, "the memory of the hardware is too small for this run".into()),
            Stop::WrongPlan | Stop::Unfit(_) | Stop::Faulty => (Code::WrongProgram, "Trognon has a mistake: the plan that it made for this program is wrong, so nothing ran".into()),
            Stop::Broken => (Code::WrongProgram, "Trognon has a mistake and stopped in the middle of its work, so this program cannot run any more".into()),
            Stop::NotYet(x) => (Code::WrongProgram, format!("{}: Trognon cannot calculate this yet: {}", self.at(x.0), x.1)),
            Stop::Hardware(Failure::NoDevice) => (Code::WrongProgram, "there is no hardware that Trognon can use".into()),
            Stop::Hardware(Failure::NoFunction(name)) => (Code::WrongProgram, format!("a kernel cannot run: {}", no_function(name))),
            Stop::Hardware(failure) => (Code::WrongProgram, format!("the hardware failed: {failure:?}")),
        }
    }
    /// Does this work of the machine. When Trognon itself fails in the middle of it, the runs still have to end with an error,
    /// because the software waits for them (ADR 0053).
    fn guarded<T>(&self, work: impl FnOnce(&mut Sequential) -> Result<T, Stop>) -> Result<T, Stop> {
        let found = catch_unwind(AssertUnwindSafe(|| match &mut *locked(&self.machine) {
            Ok(machine) => work(machine),
            Err(stop) => Err(stop.clone()),
        }));
        found.unwrap_or_else(|_| {
            // Nobody knows what it holds now. Giving its memory back can fail too.
            let old = std::mem::replace(&mut *locked(&self.machine), Err(Stop::Broken));
            let _ = catch_unwind(AssertUnwindSafe(|| drop(old)));
            Err(Stop::Broken)
        })
    }
    fn run(&self, given: &Given, writes: &[(Id, Set, Lent)]) -> Result<(), (Code, String)> {
        let wanted: Vec<Id> = writes.iter().map(|x| x.0).collect();
        let found = self.guarded(|machine| machine.run(given, &wanted));
        for (&(id, set, to), bytes) in writes.iter().zip(&found.map_err(|x| self.held(&x))?) {
            let bytes = turned(bytes, store(&self.program, id), set).ok_or_else(|| (Code::Outside, format!("{}: a result does not fit in 32 bits", self.at(id))))?;
            unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), to.0.cast(), bytes.len()) };
        }
        Ok(())
    }
    fn keeps(&self) -> bool {
        self.program.ids().any(|id| matches!(self.program.step(id), Step::Before { .. }) && self.program.is_along_runs(id))
    }
}

/// The nearest number with this many bits for the exponent and for the digits after the first one.
fn rounded(x: f64, exponent: u32, digits: u32) -> u16 {
    let sign = (x.is_sign_negative() as u16) << 15;
    let largest = ((1u16 << exponent) - 1) << digits;
    if x.is_nan() {
        return sign | largest | 1 << (digits - 1);
    }
    let bias = (1i32 << (exponent - 1)) - 1;
    let power = ((x.abs().to_bits() >> 52) as i32 - 1023).max(1 - bias);
    if power > bias {
        return sign | largest;
    }
    // The first digit adds 1 to the exponent by itself, also when the rounding makes it.
    let whole = (x.abs() * 2f64.powi(digits as i32 - power)).round_ties_even() as u32;
    sign | ((((power + bias - 1) as u32) << digits) + whole).min(largest as u32) as u16
}
fn unrounded(x: u16, exponent: u32, digits: u32) -> f64 {
    let sign = if x >> 15 == 1 { -1.0 } else { 1.0 };
    let (power, rest) = ((x >> digits) as i32 & ((1 << exponent) - 1), (x & ((1 << digits) - 1)) as f64);
    let bias = (1i32 << (exponent - 1)) - 1;
    let unit = 2f64.powi(-(digits as i32));
    sign * match power {
        0 => rest * unit * 2f64.powi(1 - bias),
        x if x == (1 << exponent) - 1 => if rest == 0.0 { f64::INFINITY } else { f64::NAN },
        _ => (1.0 + rest * unit) * 2f64.powi(power - bias),
    }
}

/// The numbers of a result as the software wants them.
fn turned(bytes: &[u8], from: Store, to: Set) -> Option<Vec<u8>> {
    if matches!((from, to), (Store::Real(a), Set::Real(b)) if a == b) || (from, to) == (Store::Natural, Set::Natural) {
        return Some(bytes.to_vec());
    }
    let half = |x: &[u8]| u16::from_le_bytes([x[0], x[1]]);
    let numbers: Vec<f64> = match from {
        Store::Natural => bytes.chunks_exact(4).map(|x| u32::from_le_bytes([x[0], x[1], x[2], x[3]]) as f64).collect(),
        Store::Wide => bytes.chunks_exact(8).map(|x| f64::from_le_bytes(std::array::from_fn(|i| x[i]))).collect(),
        Store::Real(Format::Real16) => bytes.chunks_exact(2).map(|x| unrounded(half(x), 5, 10)).collect(),
        Store::Real(Format::Bfloat16) => bytes.chunks_exact(2).map(|x| unrounded(half(x), 8, 7)).collect(),
        Store::Real(_) => bytes.chunks_exact(4).map(|x| f32::from_le_bytes([x[0], x[1], x[2], x[3]]) as f64).collect(),
    };
    Some(match to {
        Set::Natural if numbers.iter().any(|x| !(0.0..=u32::MAX as f64).contains(x)) => return None,
        Set::Natural => numbers.iter().flat_map(|&x| (x as u32).to_le_bytes()).collect(),
        Set::Real(Format::Real16) => numbers.iter().flat_map(|&x| rounded(x, 5, 10).to_le_bytes()).collect(),
        Set::Real(Format::Bfloat16) => numbers.iter().flat_map(|&x| rounded(x, 8, 7).to_le_bytes()).collect(),
        Set::Real(_) => numbers.iter().flat_map(|&x| (x as f32).to_le_bytes()).collect(),
    })
}

impl Outcome {
    fn end(&self, held: Held) {
        let held = Arc::new(held);
        let waiting = {
            let mut ending = locked(&self.0);
            ending.done = Some(held.clone());
            std::mem::take(&mut ending.waiting)
        };
        for (callback, data) in waiting {
            callback(held.error(), data.0);
        }
    }
}

/// Puts a run after those that started before.
fn send(ready: &Arc<Ready>, given: Given, writes: Vec<(Id, Set, Lent)>, outcome: Arc<Outcome>) {
    let mut line = locked(&ready.line);
    line.started += 1;
    let job = Job { ready: ready.clone(), number: line.started, given, writes, outcome };
    if line.to.is_none() {
        let (to, from) = channel::<Job>();
        line.to = Some(to);
        // The thread ends when the program goes away, because the other end goes with it.
        thread::spawn(move || {
            for Job { ready, number, given, writes, outcome } in from {
                let broken = locked(&ready.line).broken.clone().filter(|x| number <= x.0);
                let found = match broken {
                    Some((_, code, message)) => Err((code, message)),
                    None => ready.run(&given, &writes),
                };
                if let Err((code, message)) = &found
                    && ready.keeps()
                {
                    let mut line = locked(&ready.line);
                    line.broken = Some((line.started, *code, message.clone()));
                }
                drop(ready);
                outcome.end(match found {
                    Ok(()) => Held::nothing(),
                    Err((code, message)) => Held::new(code, message),
                });
            }
        });
    }
    let _ = line.to.as_ref().expect("it was just made").send(job);
}

/// # Safety
/// `program` comes from `trognon_begin`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn trognon_new_run(program: *mut Program) -> *mut Run {
    let ready = unsafe { program.as_ref() }.and_then(Program::ready);
    let mistake = ready.is_none().then(|| Held::new(Code::WrongProgram, "trognon_end did not accept this program".into()));
    Box::into_raw(Box::new(Run { ready, reads: HashMap::new(), writes: vec![], mistake, outcome: Arc::default() }))
}

impl Run {
    fn step(&mut self, x: Let) -> Option<(Arc<Ready>, Id)> {
        let ready = self.ready.clone()?;
        let id = id_of(ready.number, x);
        if id.at() < ready.program.steps().len() {
            return Some((ready, id));
        }
        self.refuse("a step that is not of this program".into());
        None
    }
    fn refuse(&mut self, message: String) {
        self.mistake.get_or_insert_with(|| Held::new(Code::WrongProgram, message));
    }
}

/// # Safety
/// `run` comes from `trognon_new_run`, and `numbers` holds as many numbers as the sizes of `x` say.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn trognon_read_from(run: *mut Run, x: Let, numbers: *const c_void) {
    let Some(run) = (unsafe { run.as_mut() }) else { return };
    let Some((ready, id)) = run.step(x) else { return };
    if matches!(ready.program.step(id), Step::AtMost(_) | Step::Given { .. }) {
        run.reads.insert(id, numbers);
    } else {
        run.refuse(format!("{}: a run gives numbers only to trognon_given and to trognon_at_most", ready.at(id)));
    }
}

/// # Safety
/// `run` comes from `trognon_new_run`, and there is room at `to` until the run is done.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn trognon_write_to_(run: *mut Run, x: Let, of: SetOfC, to: *mut c_void) {
    let Some(run) = (unsafe { run.as_mut() }) else { return };
    let Some((ready, id)) = run.step(x) else { return };
    let is_whole = ready.program.known(id).kind == Kind::Whole;
    match set(of) {
        // Rounding to a format for storing is maths, so only the program can do it (ADR 0057).
        Some(Set::Real(format)) if format.is_for_calculating() => run.writes.push((id, Set::Real(format), Lent(to))),
        Some(Set::Natural) if is_whole => run.writes.push((id, Set::Natural, Lent(to))),
        _ => run.refuse(format!("{}: this result cannot be written in this set", ready.at(id))),
    }
}

impl Run {
    /// Copies what the software gives.
    unsafe fn given(&self, ready: &Ready) -> Result<Given, Stop> {
        let mut given = Given::default();
        let p = &ready.program;
        let read = |id: Id| self.reads.get(&id).copied().filter(|x| !x.is_null()).ok_or(Stop::NotGiven(id));
        for id in p.ids() {
            if let Step::AtMost(most) = p.step(id) {
                let size = unsafe { read(id)?.cast::<u32>().read_unaligned() };
                if size > *most {
                    return Err(Stop::TooLarge(id));
                }
                given.sizes.insert(id, size);
            }
        }
        for id in p.ids() {
            if let Step::Given { set, sizes } = p.step(id) {
                let count = sizes.iter().map(|&x| given.sizes.get(&x).map_or(p.known(x).range.high as u64, |&x| x as u64)).product();
                let bytes = unsafe { std::slice::from_raw_parts(read(id)?.cast::<u8>(), bytes_of(*set, count)) };
                given.tables.insert(id, bytes.to_vec());
            }
        }
        Ok(given)
    }
}

/// # Safety
/// `run` comes from `trognon_new_run`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn trognon_start(run: *mut Run) -> Error {
    let Some(run) = (unsafe { run.as_mut() }) else { return Error::NONE };
    if let (None, Some(ready)) = (&run.mistake, run.ready.clone()) {
        match unsafe { run.given(&ready) } {
            Ok(given) => send(&ready, given, run.writes.clone(), run.outcome.clone()),
            Err(stop) => {
                let (code, message) = ready.held(&stop);
                run.mistake = Some(Held::new(code, message));
            }
        }
    }
    run.mistake.as_ref().map_or(Error::NONE, Held::error)
}

/// # Safety
/// `run` comes from `trognon_new_run`, and `data` is what `callback` expects.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn trognon_callback_when_done(run: *mut Run, callback: Callback, data: *mut c_void) {
    let Some(run) = (unsafe { run.as_ref() }) else { return };
    let done = {
        let mut ending = locked(&run.outcome.0);
        if ending.done.is_none() {
            ending.waiting.push((callback, Lent(data)));
        }
        ending.done.clone()
    };
    if let Some(held) = done {
        callback(held.error(), data);
    }
}

/// # Safety
/// `run` comes from `trognon_new_run` and is not used again.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn trognon_free_run(run: *mut Run) {
    if !run.is_null() {
        drop(unsafe { Box::from_raw(run) });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kernel_selection::assembler::Code;
    use crate::kernel_selection::plan::backend::{Backend, Done, Failure, Kernel, Launch, Memory, Prepared};
    use std::{ffi::CStr, sync::mpsc, time::Duration};
    use trognon_user_program::Writing;

    /// Hardware on which a mistake of Trognon shows when a code is prepared.
    struct Broken;
    impl Backend for Broken {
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
            Ok(Memory(0))
        }
        fn free_memory(&mut self, _: Memory) {}
        fn write(&mut self, _: Memory, _: u64, _: &[u8]) -> Result<(), Failure> {
            Ok(())
        }
        fn read(&mut self, _: Memory, _: u64, _: &mut [u8]) -> Result<(), Failure> {
            Ok(())
        }
        fn prepare(&mut self, _: &Code) -> Result<Prepared, Failure> {
            panic!("a mistake made on purpose")
        }
        fn prepare_kernel(&mut self, _: &Kernel) -> Result<Prepared, Failure> {
            Err(Failure::Refused)
        }
        fn free_prepared(&mut self, _: Prepared) {}
        fn most_groups(&self) -> [u32; 3] {
            [1; 3]
        }
        fn run(&mut self, _: &[Vec<Launch>]) -> Result<Done, Failure> {
            Err(Failure::Refused)
        }
    }

    extern "C" fn ended(error: Error, to: *mut c_void) {
        let message = if error.message.is_null() { String::new() } else { unsafe { CStr::from_ptr(error.message) }.to_string_lossy().into_owned() };
        // The test can end while this still sends, so each run has a sender of its own.
        unsafe { Box::from_raw(to.cast::<mpsc::Sender<String>>()) }.send(message).unwrap();
    }

    /// The software waits for the end of its runs, so they end even when Trognon has a mistake (ADR 0053).
    #[test]
    fn a_failure_inside_of_trognon_ends_every_run_with_an_error() {
        let mut w = Writing::new();
        let n = w.number(4.0);
        let i = w.within(n);
        let result = w.for_all(i, &[i]);
        let program = w.end().unwrap();
        let on = Counted::new(Box::new(Broken), Arc::default());
        let machine = Sequential::new(program.clone(), Box::new(on), Duration::MAX, &HashMap::new());
        let ready = Arc::new(Ready { number: 0, program, machine: Mutex::new(machine), line: Mutex::default() });
        let mut numbers = [0u32; 4];
        let (to, from) = channel::<String>();
        for _ in 0..3 {
            let outcome = Arc::<Outcome>::default();
            locked(&outcome.0).waiting.push((ended, Lent(Box::into_raw(Box::new(to.clone())).cast())));
            send(&ready, Given::default(), vec![(result, Set::Natural, Lent(numbers.as_mut_ptr().cast()))], outcome);
        }
        for _ in 0..3 {
            let message = from.recv_timeout(Duration::from_secs(20)).expect("a run never ends");
            assert!(message.contains("Trognon has a mistake"), "{message}");
        }
    }
}
