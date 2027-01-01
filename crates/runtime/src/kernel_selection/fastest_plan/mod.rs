//! Chooses how a program runs: the fastest plan that fits in memory (ADR 0062), which a check accepts (ADR 0063).

pub mod cases;
pub mod check;
pub mod chosen;
pub mod fingerprint;
pub mod groups;
pub mod kernels;
pub mod moments;
mod places;
pub mod planner;
