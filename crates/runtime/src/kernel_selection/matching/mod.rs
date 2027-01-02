//! Finds which parts of a program a kernel can do, by solving an equation (ADR 0060).
//!
//! [`maths`] writes a value of a program without its intermediate tables. [`graph`] keeps all the equal writings of a
//! calculation together, and [`rules`] says which writings are equal.
//! [`question`] knows when two values ask for the same search. Nothing here knows a kernel by its name.

pub mod graph;
pub mod guide;
pub mod maths;
pub mod one_index;
pub mod place;
mod question;
pub mod rules;
pub mod special_sizes;
