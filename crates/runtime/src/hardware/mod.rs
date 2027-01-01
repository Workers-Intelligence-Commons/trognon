//! Everything that acts: on each kind of hardware, and on the rest of the machine (ADR 0074). It decides nothing of what has to be
//! calculated. The code of the basic operations is in the folder `base` of each kind.

pub mod backend;
#[cfg(feature = "cuda")]
pub mod cuda;
pub mod groups;
pub mod memory;
pub mod remembered_choices;
pub mod run;
pub mod screen;
mod system;
#[cfg(feature = "vulkan")]
pub mod vulkan;
