//! The generator of Trognon: the assembly language that joins kernels, and the
//! rewrites it may apply so far.

// Outside Verus the proofs are erased, and what they import looks unused.
#![cfg_attr(not(verus_only), allow(unused_imports))]

pub mod assembly;
pub mod declare;
pub mod graph;
pub mod join;
pub mod rewrites;
