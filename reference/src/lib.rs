//! Says what the right result of a program is (ADR 0065). It is slow, and runs on the processor.
//!
//! [`run::Reference`] calculates the runs of a program. The proof covers everything from the meaning of a
//! program, in [`program`], down to the digits of its numbers. What it assumes about exp, log, sin and cos is
//! in [`maths`]. `run`, `guess` and `limit`, which says how far from the result
//! the hardware can be, are outside of the proof.

// Some names serve only the proofs, which an ordinary build leaves out.
#![cfg_attr(not(verus_only), allow(unused_variables, non_shorthand_field_patterns))]

pub mod bounds;
pub mod exact;
mod guess;
pub mod limit;
pub mod maths;
pub mod natural;
pub mod program;
pub mod run;
pub mod value;
