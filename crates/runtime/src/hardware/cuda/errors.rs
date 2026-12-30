//! How far from the exact result each basic operation can be (ADR 0056).
//!
//! The numbers come from the section "Floating-Point Computation" of the CUDA Programming Guide, version 13.5.
//! They say how far the result is from the exact one already rounded, so this rounding is added. A unit of the
//! last place is at most 2 × `rounding` × |result|.

use trognon_user_program::{Format, One, Two};

/// The error is at most `relative` × |result| + `absolute`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Error {
    pub relative: f64,
    pub absolute: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Operation {
    /// Write a number in a format.
    Round,
    One(One),
    Two(Two),
}

/// The error of an operation on any number, calculated in this format.
pub fn error(what: Operation, format: Format, _: f64) -> Error {
    let rounding = 2f64.powi(-(format.digits() as i32));
    // Between 0 and the normal numbers, two numbers that follow each other are at this distance.
    let smallest = if format == Format::Real16 { -24 } else { -126 - (format.digits() as i32 - 1) };
    let units = match what {
        Operation::Round | Operation::Two(Two::Add | Two::Subtract | Two::Multiply | Two::Divide) => 0.0,
        Operation::One(One::Log) => 1.0,
        Operation::One(One::Exp | One::Sin | One::Cos) => 2.0,
        Operation::One(One::Floor) | Operation::Two(Two::Less | Two::Equal) => return Error { relative: 0.0, absolute: 0.0 },
    };
    Error { relative: (units + 0.5) * 2.0 * rounding, absolute: (units + 0.5) * 2f64.powi(smallest) }
}
