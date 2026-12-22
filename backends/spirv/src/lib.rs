//! The portable backend of Trognon for graphics cards, through Vulkan.

pub mod compose;
mod device;
pub mod half;
mod vk;

pub use device::{Buffer, Device, Failure, Kernel, Launch, Plain, Plan};
