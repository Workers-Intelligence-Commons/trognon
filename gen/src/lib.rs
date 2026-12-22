//! The generator of Trognon. It holds the rewrites it may apply so far.

// Outside Verus the proofs are erased, and what they import looks unused.
#![cfg_attr(not(verus_only), allow(unused_imports))]

pub mod rewrites;
