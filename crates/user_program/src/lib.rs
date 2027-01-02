//! The calculation that a person wrote, as a tree of steps (ADR 0050).
//!
//! [`Writing`] adds the steps one by one. [`Writing::end`] refuses what is wrong and gives a
//! [`Program`], where the kind, the sizes and the free indices of each step are known.

mod circles;
mod end;
mod inside;
mod kind;
mod mistake;
mod write;

pub use kind::{Format, Kind, Range, Set};
pub use mistake::{Mistake, Place, Wrong};
pub use write::Writing;

/// A step, by its rank in the program. The steps that it uses come before it, except the next value
/// of a recursion.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Id(pub u32);

impl Id {
    pub fn at(self) -> usize {
        self.0 as usize
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum One {
    Exp,
    Log,
    Sin,
    Cos,
    Floor,
}
impl One {
    /// Its value, rounded to 64 bits.
    pub fn of(self, x: f64) -> f64 {
        match self {
            One::Exp => x.exp(),
            One::Log => x.ln(),
            One::Sin => x.sin(),
            One::Cos => x.cos(),
            One::Floor => x.floor(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Two {
    Add,
    Subtract,
    Multiply,
    Divide,
    Less,
    Equal,
}
impl Two {
    /// Its value, rounded to 64 bits. A comparison gives 1 when it is true, and 0 when it is not.
    pub fn of(self, x: f64, y: f64) -> f64 {
        match self {
            Two::Add => x + y,
            Two::Subtract => x - y,
            Two::Multiply => x * y,
            Two::Divide => x / y,
            Two::Less => f64::from(x < y),
            Two::Equal => f64::from(x == y),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Step {
    Number(f64),
    /// A size given at each run, and its maximum.
    AtMost(u32),
    /// How many runs there will be. Nobody knows it.
    Runs,
    Index {
        limit: Id,
    },
    SizeOf {
        index: Id,
    },
    One(One, Id),
    Two(Two, Id, Id),
    If {
        condition: Id,
        yes: Id,
        no: Id,
    },
    /// The value of a recursion before the step `index`. Along the runs, it can be a table.
    Before {
        index: Id,
        start: Id,
        next: Option<Id>,
    },
    Last {
        before: Id,
    },
    At {
        table: Id,
        places: Vec<Id>,
    },
    ForAll {
        value: Id,
        indices: Vec<Id>,
    },
    /// Numbers given at each run.
    Given {
        set: Set,
        sizes: Vec<Id>,
    },
    /// Numbers that never change.
    Constant {
        set: Set,
        sizes: Vec<Id>,
        /// Every number of it is in this range, when someone looked.
        range: Option<Range>,
    },
    /// `table`, with the rows of `by` written at `places`. The last one written wins.
    Replace {
        table: Id,
        by: Id,
        places: Vec<Id>,
    },
    /// The same numbers, on another device. With its dependencies, what they need is there too.
    Copy {
        of: Id,
        device: u32,
        with_dependencies: bool,
    },
}

impl Step {
    /// The steps that this one uses, the next value of a recursion included.
    pub fn uses(&self) -> Vec<Id> {
        match self {
            Step::Number(_) | Step::AtMost(_) | Step::Runs => vec![],
            Step::Index { limit: a } | Step::SizeOf { index: a } | Step::One(_, a) => vec![*a],
            Step::Last { before: a } | Step::Copy { of: a, .. } => vec![*a],
            Step::Two(_, a, b) => vec![*a, *b],
            Step::If { condition, yes, no } => vec![*condition, *yes, *no],
            Step::Before { index, start, next } => {
                [*index, *start].into_iter().chain(*next).collect()
            }
            Step::At {
                table: a,
                places: all,
            }
            | Step::ForAll {
                value: a,
                indices: all,
            } => [*a].into_iter().chain(all.iter().copied()).collect(),
            Step::Given { sizes, .. } | Step::Constant { sizes, .. } => sizes.clone(),
            Step::Replace { table, by, places } => [*table, *by]
                .into_iter()
                .chain(places.iter().copied())
                .collect(),
        }
    }
}

/// The size of a table along one of its indices.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Size {
    /// The value of this step.
    Of(Id),
    /// As large as what is written in it.
    Endless,
}

/// What is known of a step before any run.
#[derive(Debug, Clone, PartialEq)]
pub struct Known {
    pub kind: Kind,
    /// The format in which the step is calculated. When both numbers are written in the program, it is
    /// real 32.
    pub format: Format,
    /// Every value of the step is in it.
    pub range: Range,
    /// The sizes of a table. Empty for a number.
    pub sizes: Vec<Size>,
    /// The indices that the value depends on, in order. The runs are never one of them.
    pub free: Vec<Id>,
    pub written: Written,
}

/// How a step is written. Two steps that have the same one always have the same value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Written(Id);

/// What the program says of a place where a step reads.
#[derive(Debug, Clone, PartialEq)]
pub enum Inside {
    /// It is in the table when these conditions of the program are as said. Whoever calculates the step where one of them is not
    /// has to look at the place.
    When(Vec<(Id, bool)>),
    Unsure,
}

/// A program without mistake.
#[derive(Debug, Clone)]
pub struct Program {
    steps: Vec<Step>,
    known: Vec<Known>,
    places: Vec<Place>,
    /// Worked out the first time that somebody asks.
    inside: std::sync::OnceLock<Vec<Vec<Inside>>>,
}

impl Program {
    pub fn steps(&self) -> &[Step] {
        &self.steps
    }
    pub fn step(&self, id: Id) -> &Step {
        &self.steps[id.at()]
    }
    pub fn known(&self, id: Id) -> &Known {
        &self.known[id.at()]
    }
    /// Where the person wrote this step.
    pub fn place(&self, id: Id) -> &Place {
        &self.places[id.at()]
    }
    pub fn ids(&self) -> impl Iterator<Item = Id> + use<> {
        (0..self.steps.len() as u32).map(Id)
    }
    pub fn is_along_runs(&self, id: Id) -> bool {
        end::is_along_runs(&self.steps, id)
    }
}
