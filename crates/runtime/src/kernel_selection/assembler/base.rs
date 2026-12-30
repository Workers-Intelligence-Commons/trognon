//! The pieces that each kind of hardware must have, so that every program runs there (ADR 0058).

use crate::kernel_selection::assembler::Type::{self, *};

#[derive(Debug, Clone, Copy)]
pub struct Piece {
    pub name: &'static str,
    pub takes: &'static [Type],
    pub gives: Option<Type>,
}

const fn gives(name: &'static str, takes: &'static [Type], what: Type) -> Piece {
    Piece { name, takes, gives: Some(what) }
}
const fn does(name: &'static str, takes: &'static [Type]) -> Piece {
    Piece { name, takes, gives: None }
}

pub const PIECES: &[Piece] = &[
    // On real numbers.
    gives("add", &[Real, Real], Real),
    gives("subtract", &[Real, Real], Real),
    gives("multiply", &[Real, Real], Real),
    gives("divide", &[Real, Real], Real),
    gives("less", &[Real, Real], Natural),
    gives("equal", &[Real, Real], Natural),
    gives("exponential", &[Real], Real),
    gives("logarithm", &[Real], Real),
    gives("sine", &[Real], Real),
    gives("cosine", &[Real], Real),
    gives("is_not_zero", &[Real], Natural),
    // On naturals. The assembler calls them only when the result is a natural too.
    gives("add_natural", &[Natural, Natural], Natural),
    gives("subtract_natural", &[Natural, Natural], Natural),
    gives("multiply_natural", &[Natural, Natural], Natural),
    // The whole part of a quotient. The second number is not 0.
    gives("quotient_natural", &[Natural, Natural], Natural),
    gives("remainder_natural", &[Natural, Natural], Natural),
    gives("less_natural", &[Natural, Natural], Natural),
    gives("equal_natural", &[Natural, Natural], Natural),
    // On whole numbers that a natural cannot hold.
    gives("add_wide", &[Wide, Wide], Wide),
    gives("subtract_wide", &[Wide, Wide], Wide),
    gives("multiply_wide", &[Wide, Wide], Wide),
    gives("quotient_wide", &[Wide, Wide], Wide),
    gives("less_wide", &[Wide, Wide], Natural),
    gives("equal_wide", &[Wide, Wide], Natural),
    gives("is_not_zero_wide", &[Wide], Natural),
    // From one type to another.
    gives("real_of_natural", &[Natural], Real),
    gives("real_of_wide", &[Wide], Real),
    gives("wide_of_natural", &[Natural], Wide),
    gives("floor_of_real", &[Real], Wide),
    // The number is a natural.
    gives("natural_of_wide", &[Wide], Natural),
    // The table k of this part, and the size k that the run gives.
    gives("table", &[Natural], Address),
    gives("size", &[Natural], Natural),
    // Which one of the numbers this thread calculates. It can be too large: `count` says how many there are.
    gives("thread", &[], Natural),
    gives("count", &[], Natural),
    // The number of a table at a place.
    gives("read_real_4", &[Address, Natural], Real),
    gives("read_real_8", &[Address, Natural], Real),
    gives("read_real_16", &[Address, Natural], Real),
    gives("read_bfloat_16", &[Address, Natural], Real),
    gives("read_real_32", &[Address, Natural], Real),
    gives("read_natural", &[Address, Natural], Natural),
    gives("read_wide", &[Address, Natural], Wide),
    does("write_real_16", &[Address, Natural, Real]),
    does("write_bfloat_16", &[Address, Natural, Real]),
    does("write_real_32", &[Address, Natural, Real]),
    does("write_natural", &[Address, Natural, Natural]),
    does("write_wide", &[Address, Natural, Wide]),
    // The same for a natural with all the bits that a thread holds, while tables of naturals have 32 bits.
    gives("read_held", &[Address, Natural], Natural),
    does("write_held", &[Address, Natural, Natural]),
    // Says that the step k reads at this place, outside of a table of this size.
    does("outside", &[Natural, Wide, Natural]),
    // Says that this thread has steps left for a later launch.
    does("unfinished", &[]),
];

pub fn piece(name: &str) -> Option<&'static Piece> {
    PIECES.iter().find(|x| x.name == name)
}
