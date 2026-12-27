//! What talks to each kind of hardware. The code that runs on it is in `backends`.

#[cfg(feature = "cuda")]
pub mod cuda;
#[cfg(feature = "vulkan")]
pub mod vulkan;
