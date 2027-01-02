//! The life of a program once it is written: every state where it can be, and every passage from one to another (ADR 0074).
//!
//! Each state is a type that owns the program, and a passage takes the state and gives the next one. So a passage that is not
//! here does not compile, and nothing can use a state that the program has left.
//!
//! ```text
//! Writing → Search → Fusion ⇄ Measure
//!                      ↓ ↑
//!                     Ready ⇄ Running
//! ```
//!
//! Writing is `trognon_user_program::Writing`, which ends with a program without mistake or with the mistake. From everywhere, a
//! program goes to Unusable when Trognon itself fails, and it never leaves it.

use crate::kernel_selection::fastest_plan::kernels::Compiled;
use crate::kernel_selection::fastest_plan::planner::{Found, Planner, Start, Stop};
use crate::kernel_selection::requests::{Answers, Decision, Next, Request};
use std::sync::Arc;

/// The kernels that fit in the program are looked for. It stays here until the first run says which results are wanted.
pub struct Search {
    planner: Planner,
}
/// The codes of a plan are chosen and joined.
pub struct Fusion<'a> {
    decision: Decision<'a, (Planner, Result<Found<'a>, Stop>)>,
}
/// The choice waits for what only the hardware can say.
pub struct Measure<'a> {
    request: Request,
    decision: Decision<'a, (Planner, Result<Found<'a>, Stop>)>,
}
/// The program waits for a run.
pub struct Ready {
    planner: Planner,
}
/// A plan that the check accepted is on the hardware.
pub struct Running<'a> {
    decision: Decision<'a, (Planner, Ended<'a>)>,
}
/// Nothing leaves this one, and each run gives this error.
pub struct Unusable(Stop);

/// Where a choice goes.
pub enum After<'a> {
    Measure(Measure<'a>),
    Ready(Ready, Found<'a>),
    Failed(Ready, Stop),
}
/// What a run gives, or where the next choice begins when other ways can still serve.
pub type Ended<'a> = Result<Result<Vec<Vec<u8>>, Stop>, Start<'a>>;

impl Search {
    pub fn new(planner: Planner) -> Search {
        Search { planner }
    }
    /// The same program, with every place where one of these kernels fits.
    pub fn with(self, kernels: &[Arc<Compiled>], on: &mut dyn Answers) -> Search {
        let Search { mut planner } = self;
        let decision = Decision::new(planner.asks(), async move {
            planner.use_kernels(kernels).await;
            planner
        });
        Search { planner: decision.whole(on) }
    }
    /// The first run says which results are wanted.
    pub fn fuse(self, from: Start<'_>) -> Fusion<'_> {
        Ready { planner: self.planner }.fuse(from)
    }
    pub fn planner(&self) -> &Planner {
        &self.planner
    }
    pub fn planner_to_change(&mut self) -> &mut Planner {
        &mut self.planner
    }
}
impl<'a> Fusion<'a> {
    pub fn next(self) -> After<'a> {
        match self.decision.next() {
            Next::Asks(request, decision) => After::Measure(Measure { request, decision }),
            Next::Ends((planner, Ok(found))) => After::Ready(Ready { planner }, found),
            Next::Ends((planner, Err(stop))) => After::Failed(Ready { planner }, stop),
        }
    }
}
impl<'a> Measure<'a> {
    pub fn measure(self, on: &mut dyn Answers) -> Fusion<'a> {
        Fusion { decision: self.decision.answered(on, self.request) }
    }
}
impl Ready {
    pub fn fuse(self, from: Start<'_>) -> Fusion<'_> {
        let Ready { mut planner } = self;
        let decision = Decision::new(planner.asks(), async move {
            let found = planner.chosen(from).await;
            (planner, found)
        });
        Fusion { decision }
    }
    pub fn run(self, found: Found<'_>) -> Running<'_> {
        let Ready { mut planner } = self;
        let decision = Decision::new(planner.asks(), async move {
            let ended = planner.run(found).await;
            (planner, ended)
        });
        Running { decision }
    }
    pub fn planner(&self) -> &Planner {
        &self.planner
    }
    pub fn planner_to_change(&mut self) -> &mut Planner {
        &mut self.planner
    }
}
impl<'a> Running<'a> {
    pub fn end(self, on: &mut dyn Answers) -> (Ready, Ended<'a>) {
        let (planner, ended) = self.decision.whole(on);
        (Ready { planner }, ended)
    }
}
impl Unusable {
    pub fn new(why: Stop) -> Unusable {
        Unusable(why)
    }
    pub fn why(&self) -> Stop {
        self.0.clone()
    }
}
