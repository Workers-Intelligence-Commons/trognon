//! How far from the exact result each basic operation can be (ADR 0056).
//!
//! The numbers come from the table "Precision of Individual Operations" of the Vulkan specification, where a
//! unit of the last place is at most 2 × `rounding` × |result|.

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

/// The error of an operation on `x`, calculated in this format.
pub fn error(what: Operation, format: Format, x: f64) -> Error {
    let rounding = 2f64.powi(-(format.digits() as i32));
    // A driver can replace a result smaller than the normal numbers of its format by 0.
    let smallest = 2f64.powi(if format == Format::Real16 { -14 } else { -126 });
    let units = |n: f64| n * 2.0 * rounding;
    let (relative, absolute) = match what {
        Operation::Round | Operation::Two(Two::Add | Two::Subtract | Two::Multiply) => (rounding, 0.0),
        Operation::Two(Two::Divide) => (units(2.5), 0.0),
        Operation::One(One::Exp) => (units(3.0 + 2.0 * x.abs()), 0.0),
        Operation::One(One::Log) if (0.5..=2.0).contains(&x) => (0.0, 2f64.powi(-21)),
        Operation::One(One::Log) => (units(3.0), 0.0),
        // Vulkan has no sine for every number, so these are the ones of `base.glsl`: calculated in 64 bits,
        // then rounded.
        Operation::One(One::Sin | One::Cos) => (units(1.0), 0.0),
        Operation::One(One::Floor) | Operation::Two(Two::Less | Two::Equal) => (0.0, 0.0),
    };
    Error { relative, absolute: absolute + smallest }
}
