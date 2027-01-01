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

use super::{Asked, Given, OnHardware, Planned, Planner, Stop, Tried, Ways, requests::{Decision, Next, Request}};
use crate::kernel_selection::plan::{backend::Backend, cache::Cache, kernels::Compiled};
use std::{
    collections::HashMap,
    mem::replace,
    panic::{AssertUnwindSafe, catch_unwind},
    sync::Arc,
    time::Duration,
};
use trognon_user_program::{Id, Program};

/// The kernels that fit in the program are looked for. It stays here until the first run says which results are wanted.
struct Search {
    planner: Planner,
    on: OnHardware,
}
/// The codes of a plan are chosen and joined.
struct Fusion<'a> {
    decision: Decision<'a, (Planner, Result<Found<'a>, Stop>)>,
    on: OnHardware,
}
/// The choice waits for what only the hardware can say.
struct Measure<'a> {
    request: Request,
    decision: Decision<'a, (Planner, Result<Found<'a>, Stop>)>,
    on: OnHardware,
}
/// The program waits for a run.
struct Ready {
    planner: Planner,
    on: OnHardware,
}
/// A plan that the check accepted is on the hardware.
struct Running<'a> {
    decision: Decision<'a, (Planner, Ended<'a>)>,
    on: OnHardware,
}
/// Nothing leaves this one, and each run gives this error.
struct Unusable(Stop);

/// What a choice finds. Only the check makes a [`Planned`] (ADR 0063).
type Found<'a> = (Asked<'a>, Tried, Planned);

/// Where a choice begins.
enum From<'a> {
    Run(&'a Given, &'a [Id]),
    /// Somebody wants exactly these ways.
    Exactly(&'a Given, &'a [Id], &'a Ways),
    /// These ways could not run, for this reason.
    Failed(Asked<'a>, Tried, Stop),
}
/// Where a choice goes.
enum Chosen<'a> {
    Measure(Measure<'a>),
    Ready(Ready, Found<'a>),
    Failed(Ready, Stop),
}
/// How a run ends.
enum Ended<'a> {
    Done(Result<Vec<Vec<u8>>, Stop>),
    /// Other ways can still serve.
    Again(Asked<'a>, Tried, Stop),
}

/// Does this work. When Trognon itself fails in the middle of it, nobody knows what the program holds, and the runs still have to
/// end with an error, because the software waits for them (ADR 0053).
fn or_unusable<T>(mut on: OnHardware, work: impl FnOnce(&mut OnHardware) -> T) -> Result<(T, OnHardware), Unusable> {
    match catch_unwind(AssertUnwindSafe(|| work(&mut on))) {
        Ok(x) => Ok((x, on)),
        Err(_) => {
            // Giving its memory back can fail too.
            let _ = catch_unwind(AssertUnwindSafe(|| drop(on)));
            Err(Unusable(Stop::Broken))
        }
    }
}

impl Search {
    /// The same program, with every place where one of these kernels fits.
    fn with(self, kernels: &[Arc<Compiled>]) -> Result<Search, Unusable> {
        let Search { mut planner, on } = self;
        let decision = Decision::new(planner.asks.clone(), async move {
            planner.use_kernels(kernels).await;
            planner
        });
        let (planner, on) = or_unusable(on, |on| decision.whole(on))?;
        Ok(Search { planner, on })
    }
    /// The first run says which results are wanted.
    fn fuse(self, from: From<'_>) -> Fusion<'_> {
        Ready { planner: self.planner, on: self.on }.fuse(from)
    }
}
impl<'a> Fusion<'a> {
    fn next(self) -> Result<Chosen<'a>, Unusable> {
        let (next, on) = or_unusable(self.on, |_| self.decision.next())?;
        Ok(match next {
            Next::Asks(request, decision) => Chosen::Measure(Measure { request, decision, on }),
            Next::Ends((planner, Ok(found))) => Chosen::Ready(Ready { planner, on }, found),
            Next::Ends((planner, Err(stop))) => Chosen::Failed(Ready { planner, on }, stop),
        })
    }
}
impl<'a> Measure<'a> {
    fn measure(self) -> Result<Fusion<'a>, Unusable> {
        let (decision, on) = or_unusable(self.on, |on| self.decision.answered(on, self.request))?;
        Ok(Fusion { decision, on })
    }
}
impl Ready {
    fn fuse(self, from: From<'_>) -> Fusion<'_> {
        let Ready { mut planner, on } = self;
        let decision = Decision::new(planner.asks.clone(), async move {
            let found = planner.chosen(from).await;
            if found.is_err() {
                planner.forget().await;
            }
            (planner, found)
        });
        Fusion { decision, on }
    }
    fn run(self, (asked, tried, planned): Found<'_>) -> Running<'_> {
        let Ready { mut planner, on } = self;
        let decision = Decision::new(planner.asks.clone(), async move {
            let found = planner.calculated(planned, asked.given, &asked.kept, true).await;
            let ended = match found {
                Err(stop) if planner.can_try_again(&tried, &stop) => Ended::Again(asked, tried, stop),
                found => {
                    planner.end(tried, found.is_ok()).await;
                    Ended::Done(found.map(|mut x| x.split_off(asked.kept.len())))
                }
            };
            (planner, ended)
        });
        Running { decision, on }
    }
}
impl<'a> Running<'a> {
    fn end(self) -> Result<(Ready, Ended<'a>), Unusable> {
        let ((planner, ended), on) = or_unusable(self.on, |on| self.decision.whole(on))?;
        Ok((Ready { planner, on }, ended))
    }
}

/// Where a program can be between two calls. It is in the others only during one.
enum State {
    Search(Search),
    Ready(Ready),
    Unusable(Unusable),
}

/// Goes from one state to the next until the run is done.
fn run(mut fusion: Fusion) -> Result<(Ready, Result<Vec<Vec<u8>>, Stop>), Unusable> {
    loop {
        fusion = match fusion.next()? {
            Chosen::Measure(x) => x.measure()?,
            Chosen::Failed(ready, stop) => return Ok((ready, Err(stop))),
            Chosen::Ready(ready, found) => match ready.run(found).end()? {
                (ready, Ended::Done(found)) => return Ok((ready, found)),
                (ready, Ended::Again(asked, tried, stop)) => ready.fuse(From::Failed(asked, tried, stop)),
            },
        };
    }
}

/// A program that ended well, with its hardware.
pub struct Sequential {
    state: State,
}

impl Sequential {
    pub fn new(program: Program, backend: Box<dyn Backend>, longest: Duration, constants: &HashMap<Id, &[u8]>) -> Result<Sequential, Stop> {
        let mut on = OnHardware::new(backend, longest);
        Ok(Sequential { state: State::Search(Search { planner: Planner::new(program, &mut on, constants)?, on }) })
    }
    /// A program that cannot run, for this reason.
    pub fn unusable(why: Stop) -> Sequential {
        Sequential { state: State::Unusable(Unusable(why)) }
    }

    /// The state, to replace it with the next one.
    fn take(&mut self) -> State {
        replace(&mut self.state, State::Unusable(Unusable(Stop::Broken)))
    }

    /// Finds every place of the program where one of these kernels fits (ADR 0060). It is called before the first run.
    pub fn use_kernels(&mut self, kernels: &[Arc<Compiled>]) {
        self.state = match self.take() {
            State::Search(x) => x.with(kernels).map_or_else(State::Unusable, State::Search),
            State::Ready(_) => unreachable!("the kernels are looked for before the first run"),
            unusable => unusable,
        };
    }
    /// Uses this kernel for the whole program. False when no plan can.
    pub fn use_alone(&mut self, kernel: &Arc<Compiled>) -> bool {
        self.planner_to_change().is_ok_and(|x| x.use_alone(kernel))
    }
    /// Remembers there what the trials find, and looks there before them.
    pub fn remember_in(&mut self, cache: Arc<Cache>) {
        if let State::Search(Search { on, .. }) | State::Ready(Ready { on, .. }) = &mut self.state {
            on.cache = Some(cache);
        }
    }

    /// Calculates one run, and gives the bytes of what is wanted. A run that fails leaves what is kept as it was.
    pub fn run(&mut self, given: &Given, wanted: &[Id]) -> Result<Vec<Vec<u8>>, Stop> {
        self.run_from(From::Run(given, wanted))
    }
    /// The same with exactly these ways, whatever others would do.
    pub fn run_with(&mut self, given: &Given, wanted: &[Id], ways: &Ways) -> Result<Vec<Vec<u8>>, Stop> {
        self.run_from(From::Exactly(given, wanted, ways))
    }
    fn run_from(&mut self, from: From) -> Result<Vec<Vec<u8>>, Stop> {
        let ended = match self.take() {
            State::Search(x) => run(x.fuse(from)),
            State::Ready(x) => run(x.fuse(from)),
            State::Unusable(x) => Err(x),
        };
        let (state, found) = match ended {
            Ok((ready, found)) => (State::Ready(ready), found),
            Err(Unusable(stop)) => (State::Unusable(Unusable(stop.clone())), Err(stop)),
        };
        self.state = state;
        found
    }

    /// Who decides for it, or why it cannot run.
    pub(super) fn planner(&self) -> Result<&Planner, Stop> {
        match &self.state {
            State::Search(Search { planner, .. }) | State::Ready(Ready { planner, .. }) => Ok(planner),
            State::Unusable(Unusable(stop)) => Err(stop.clone()),
        }
    }
    pub(super) fn planner_to_change(&mut self) -> Result<&mut Planner, Stop> {
        match &mut self.state {
            State::Search(Search { planner, .. }) | State::Ready(Ready { planner, .. }) => Ok(planner),
            State::Unusable(Unusable(stop)) => Err(stop.clone()),
        }
    }
    /// The name of its state.
    pub fn state(&self) -> &'static str {
        match self.state {
            State::Search(_) => "search",
            State::Ready(_) => "ready",
            State::Unusable(_) => "unusable",
        }
    }
}

impl Planner {
    /// Ways that can run now, with their plan.
    async fn chosen<'a>(&mut self, from: From<'a>) -> Result<Found<'a>, Stop> {
        let (asked, mut tried) = match from {
            From::Run(given, wanted) => {
                let asked = self.asked_by(given, wanted)?;
                let tried = self.first_ways(&asked).await?;
                (asked, tried)
            }
            From::Exactly(given, wanted, ways) => (self.asked_by(given, wanted)?, Tried::exactly(ways.clone())),
            From::Failed(asked, tried, stop) => {
                let tried = self.other_ways(&asked, tried, stop).await?;
                (asked, tried)
            }
        };
        loop {
            match self.planned(asked.given, &asked.all, &tried.ways, true).await {
                Ok(planned) => return Ok((asked, tried, planned)),
                Err(stop) if self.can_try_again(&tried, &stop) => tried = self.other_ways(&asked, tried, stop).await?,
                Err(stop) => return Err(stop),
            }
        }
    }
}
