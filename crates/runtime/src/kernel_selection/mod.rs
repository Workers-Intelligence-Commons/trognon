//! Chooses the kernels that do a program. It decides, and never acts: it asks the hardware part, and goes on with the answer
//! (ADR 0074).

pub mod basic_operations;
pub mod fastest_plan;
pub mod kernel_descriptions;
pub mod life;
pub mod matching;
pub mod requests;
pub mod trees;
