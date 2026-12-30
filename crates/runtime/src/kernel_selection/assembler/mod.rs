//! Puts together the pieces that people write for the hardware (ADR 0061).
//!
//! The result is a [`Code`]: which piece is called, with what, and in which order. A backend turns it into
//! the language of its hardware.

pub mod after;
pub mod base;
mod code;
pub mod description;
pub mod cut;
pub mod long;
pub mod parts;
mod write;

pub use code::{Code, Given, Line, Type, Var};
