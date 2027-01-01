//! Everything that the part that decides can ask, in one list. It never acts by itself: it asks, and goes on with the answer
//! (ADR 0074).

use super::{Stop, on_hardware::{Aim, OnHardware, Pace, Source}};
use crate::kernel_selection::plan::{
    backend::{Launch, Memory, Prepared},
    chosen::Chosen,
    facts::Facts,
};
use crate::kernel_selection::assembler::Code;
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

macro_rules! requests {
    ($($name:ident($($given:ident: $of:ty),*) -> $gives:ty;)*) => {
        #[allow(non_camel_case_types)]
        pub enum Request { $($name { $($given: $of),* },)* }
        #[allow(non_camel_case_types)]
        enum Answer { $($name($gives),)* }
        impl Asks {
            $(pub async fn $name(&self, $($given: $of),*) -> $gives {
                match self.ask(Request::$name { $($given),* }).await {
                    Answer::$name(x) => x,
                    _ => unreachable!("an answer is for the request before it"),
                }
            })*
        }
        fn answered(on: &mut OnHardware, request: Request) -> Answer {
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
    in_pieces(launch: Launch, count: (u64, Option<[u32; 3]>), pace: Pace, aim: Aim) -> Result<(Duration, Pace), Stop>;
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
    pub fn answered(self, on: &mut OnHardware, request: Request) -> Decision<'a, T> {
        let answer = answered(on, request);
        *self.asks.said() = Said::Answered(answer);
        self
    }
    /// Answers every request until the end.
    pub fn whole(mut self, on: &mut OnHardware) -> T {
        loop {
            match self.next() {
                Next::Asks(request, rest) => self = rest.answered(on, request),
                Next::Ends(x) => return x,
            }
        }
    }
}
