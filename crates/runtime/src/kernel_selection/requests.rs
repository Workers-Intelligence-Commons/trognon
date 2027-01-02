//! Everything that the part that decides can ask, in one list, and the words of these requests. It never acts by itself: it asks,
//! and goes on with the answer (ADR 0074).

use crate::kernel_selection::basic_operations::Code;
use crate::kernel_selection::fastest_plan::chosen::{Chosen, Facts};
use crate::kernel_selection::fastest_plan::kernels::Compiled;
use crate::kernel_selection::fastest_plan::planner::Stop;
use crate::kernel_selection::kernel_descriptions::Values;
use crate::kernel_selection::trees::Tree;
use std::{
    collections::HashMap,
    future::{Future, poll_fn},
    mem::replace,
    pin::Pin,
    sync::{Arc, Mutex, MutexGuard},
    task::{Context, Poll, Waker},
    time::Duration,
};
use trognon_user_program::Id;

/// Some memory of the hardware.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Memory(pub u64);

/// A code that is ready to run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Prepared(pub usize);

/// The work of a kernel for some sizes, in pieces that do not need each other. Only the hardware part knows what its needs mean, and
/// so how many pieces there are.
#[derive(Debug, Clone, PartialEq)]
pub struct KernelWork {
    pub needs: Arc<Vec<Tree>>,
    /// The sizes, and the settings that were chosen.
    pub values: Arc<Values>,
}

/// Which threads work.
#[derive(Debug, Clone, PartialEq)]
pub enum Threads {
    /// One thread for each number from `first` to `end` − 1 of a table. At most 2³² − 1 threads.
    Each { first: u64, end: u64 },
    /// The pieces of a kernel from `first` to `end` − 1.
    Kernel { of: KernelWork, first: u64, end: u64 },
}

#[derive(Debug, Clone)]
pub struct Launch {
    pub code: Prepared,
    /// Where each table is: a memory, and how many bytes come before the table.
    pub tables: Vec<(Memory, u64)>,
    pub sizes: Vec<u64>,
    pub threads: Threads,
    /// What the code that comes after a kernel reads and writes.
    pub next: Option<After>,
}

#[derive(Debug, Clone)]
pub struct After {
    /// The rank, among the tables of the kernel, of the result that it does not write. The kernel receives there the address of
    /// what this code needs, and `tables` of the launch does not have it.
    pub place: usize,
    pub tables: Vec<(Memory, u64)>,
    pub sizes: Vec<u64>,
}

/// A place that is outside of a table (ADR 0053).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Outside {
    pub step: u32,
    pub place: f64,
    pub size: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Failure {
    NoDevice,
    /// The hardware, or its driver, lacks this.
    Lacks(&'static str),
    NoRoom,
    /// The driver refused a code.
    Refused,
    /// The code of a kernel has no function with this name, and its description needs it.
    NoFunction(String),
    /// The driver gave up. Nothing on this device can be used any more.
    Lost,
    /// Another failure of the driver, with its number.
    Driver(i32),
}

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
pub const FIRST: Pace = Pace { threads: 1, steps: 1 };
/// What the driver is given.
#[derive(Clone)]
pub enum Source {
    Code(Arc<Code>),
    /// The kernel, and what comes after it.
    Kernel { kernel: Arc<Compiled>, setting: u32, next: Option<Arc<Code>> },
}

/// What never changes of the hardware.
pub struct Limits {
    /// How long it can be kept busy at once (ADR 0064).
    pub longest: Duration,
    /// The most bytes that one memory can have.
    pub largest_memory: u64,
    /// Everything that the machine says of itself.
    pub facts: Vec<(&'static str, String)>,
}

macro_rules! requests {
    ($($name:ident($($given:ident: $of:ty),*) -> $gives:ty;)*) => {
        #[allow(non_camel_case_types)]
        pub enum Request { $($name { $($given: $of),* },)* }
        #[allow(non_camel_case_types)]
        pub enum Answer { $($name($gives),)* }
        /// What acts on the hardware answers all of them.
        pub trait Answers { $(fn $name(&mut self, $($given: $of),*) -> $gives;)* }
        impl Asks {
            $(pub async fn $name(&self, $($given: $of),*) -> $gives {
                match self.ask(Request::$name { $($given),* }).await {
                    Answer::$name(x) => x,
                    _ => unreachable!("an answer is for the request before it"),
                }
            })*
        }
        fn answered(on: &mut dyn Answers, request: Request) -> Answer {
            match request { $(Request::$name { $($given),* } => Answer::$name(on.$name($($given),*)),)* }
        }
    };
}
requests! {
    available() -> u64;
    new_memory(bytes: u64) -> Result<Memory, Stop>;
    new_memory_with(numbers: Vec<u8>, bytes: u64) -> Result<Memory, Stop>;
    fill(memory: Memory, bytes: u64, with: [u8; 8]) -> Result<(), Stop>;
    read(from: Memory, bytes: usize) -> Result<Vec<u8>, Stop>;
    free(all: Vec<Memory>) -> ();
    make_room(needed: u64, launches: Vec<Vec<Id>>) -> Result<(), Stop>;
    bring(constants: Vec<Id>) -> Result<HashMap<Id, Memory>, Stop>;
    is_constant(id: Id, bytes: Vec<u8>) -> bool;
    prepare(source: Source, is_large: bool) -> Result<Prepared, Stop>;
    free_prepared(all: Vec<Prepared>) -> ();
    time_to_prepare(code: fn(usize, f32) -> Code, count: usize) -> Result<Duration, Stop>;
    send(launches: Vec<Launch>, aim: Aim) -> Result<(Duration, bool), Stop>;
    pieces(of: KernelWork) -> Option<(u64, bool)>;
    in_pieces(launch: Launch, pace: Pace, aim: Aim) -> Result<(Duration, Pace), Stop>;
    in_steps(launch: Launch, count: u64, pace: Pace, aim: Aim) -> Result<(Duration, Pace), Stop>;
    is_remembering() -> bool;
    remembered(facts: Facts) -> Option<Chosen>;
    remember(facts: Facts, chosen: Chosen) -> ();
}

#[derive(Default)]
enum Said {
    #[default]
    Nothing,
    Asked(Request),
    Answered(Answer),
}

/// Where a request waits for its answer.
#[derive(Clone, Default)]
pub struct Asks(Arc<Mutex<Said>>);

impl Asks {
    fn said(&self) -> MutexGuard<'_, Said> {
        self.0.lock().unwrap_or_else(|x| x.into_inner())
    }
    async fn ask(&self, request: Request) -> Answer {
        *self.said() = Said::Asked(request);
        poll_fn(|_| {
            let mut said = self.said();
            match replace(&mut *said, Said::Nothing) {
                Said::Answered(x) => Poll::Ready(x),
                other => {
                    *said = other;
                    Poll::Pending
                }
            }
        })
        .await
    }
}

/// Decisions that stop at each request.
pub struct Decision<'a, T> {
    rest: Pin<Box<dyn Future<Output = T> + 'a>>,
    asks: Asks,
}
/// What decisions come to.
pub enum Next<'a, T> {
    Asks(Request, Decision<'a, T>),
    Ends(T),
}
impl<'a, T> Decision<'a, T> {
    pub fn new(asks: Asks, rest: impl Future<Output = T> + 'a) -> Decision<'a, T> {
        Decision { rest: Box::pin(rest), asks }
    }
    pub fn next(mut self) -> Next<'a, T> {
        if let Poll::Ready(x) = self.rest.as_mut().poll(&mut Context::from_waker(Waker::noop())) {
            return Next::Ends(x);
        }
        let Said::Asked(request) = replace(&mut *self.asks.said(), Said::Nothing) else { unreachable!("decisions wait for nothing else") };
        Next::Asks(request, self)
    }
    /// Goes on with what the hardware answers.
    pub fn answered(self, on: &mut dyn Answers, request: Request) -> Decision<'a, T> {
        let answer = answered(on, request);
        *self.asks.said() = Said::Answered(answer);
        self
    }
    /// Answers every request until the end.
    pub fn whole(mut self, on: &mut dyn Answers) -> T {
        loop {
            match self.next() {
                Next::Asks(request, rest) => self = rest.answered(on, request),
                Next::Ends(x) => return x,
            }
        }
    }
}
