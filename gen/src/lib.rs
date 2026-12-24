//! The generator of Trognon: reads programs, writes the schedules that calculate
//! them, and holds the rewrites it may apply so far.

// Outside Verus the proofs are erased, and what they import looks unused.
#![cfg_attr(not(verus_only), allow(unused_imports))]

pub mod build;
pub mod calls;
pub mod formula;
pub mod join;
pub mod kernel;
pub mod mistake;
pub mod operation;
pub mod parts;
pub mod program;
pub mod rewrites;
pub mod schedule;
pub mod text;
