//! What can be seen without running a calculation.

pub mod built;
pub mod files;
pub mod mistakes;
pub mod names;
pub mod passages;
pub mod proofs;
pub mod reminders;
pub mod versions;

/// What a message says to an agent before it goes on.
pub const STOP: &str = "If you are an agent, stop here and ask the user before you continue.";
