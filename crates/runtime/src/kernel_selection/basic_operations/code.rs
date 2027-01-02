//! What the threads of the hardware do, one line after the other.

use std::hash::{Hash, Hasher};

/// What a thread can hold.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Type {
    /// A real number, in 32 bits.
    Real,
    /// A whole number from 0, in 32 bits, or in 64 when the code is large.
    Natural,
    /// A whole number that a natural cannot hold, in a floating format of 64 bits. It is exact up to 2⁵³.
    Wide,
    /// Where a table is in the memory of the hardware.
    Address,
}

/// Something that a thread holds, by its rank in the code.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Var(pub u32);

/// What is given to a piece.
#[derive(Debug, Clone, Copy)]
pub enum Given {
    Var(Var),
    Real(f32),
    Natural(u64),
    Wide(f64),
}

impl Given {
    /// Two numbers are the same when their bits are: 0 and −0 make different codes.
    fn bits(&self) -> (u8, u64) {
        match self {
            Given::Var(x) => (0, x.0 as u64),
            Given::Real(x) => (1, x.to_bits() as u64),
            Given::Natural(x) => (2, *x),
            Given::Wide(x) => (3, x.to_bits()),
        }
    }
}
impl PartialEq for Given {
    fn eq(&self, other: &Given) -> bool {
        self.bits() == other.bits()
    }
}
impl Eq for Given {}
impl Hash for Given {
    fn hash<H: Hasher>(&self, to: &mut H) {
        self.bits().hash(to);
    }
}

impl From<Var> for Given {
    fn from(x: Var) -> Given {
        Given::Var(x)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Line {
    /// Calls a piece, and keeps what it gives.
    Call { piece: String, given: Vec<Given>, to: Option<Var> },
    Set { to: Var, from: Given },
    /// Does `body` for each value of `index` from 0 to `count` − 1.
    Repeat { index: Var, count: Given, body: Vec<Line> },
    /// Does `yes` when `condition` is not 0, and `no` otherwise.
    If { condition: Given, yes: Vec<Line>, no: Vec<Line> },
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Default)]
pub struct Code {
    /// The type of each `Var`.
    pub types: Vec<Type>,
    pub lines: Vec<Line>,
    /// Whether naturals have 64 bits. This is slower, so it serves only when 32 bits are not enough.
    pub is_large: bool,
    /// For what comes after a kernel: the place that the kernel gives and the number that it has there. Nobody calls `thread` then.
    pub given: Option<[Var; 2]>,
}

impl Code {
    pub fn var(&mut self, of: Type) -> Var {
        self.types.push(of);
        Var(self.types.len() as u32 - 1)
    }
    /// Whether a natural that is written in the lines needs 64 bits.
    pub fn has_large_naturals(&self) -> bool {
        fn is_large(x: &Given) -> bool {
            matches!(x, Given::Natural(x) if *x > u32::MAX as u64)
        }
        fn any(lines: &[Line]) -> bool {
            lines.iter().any(|line| match line {
                Line::Call { given, .. } => given.iter().any(is_large),
                Line::Set { from, .. } => is_large(from),
                Line::Repeat { count, body, .. } => is_large(count) || any(body),
                Line::If { condition, yes, no } => is_large(condition) || any(yes) || any(no),
            })
        }
        any(&self.lines)
    }
    pub fn type_of(&self, x: Given) -> Type {
        match x {
            Given::Var(x) => self.types[x.0 as usize],
            Given::Real(_) => Type::Real,
            Given::Natural(_) => Type::Natural,
            Given::Wide(_) => Type::Wide,
        }
    }
}
