//! Runs Trognon on the graphics cards that speak Vulkan.
//!
//! `base` holds the code written by hand, `join` puts it together in SPIR-V, and `device` runs it.

mod device;
mod errors;
mod join;
mod link;
mod vk;

pub use device::Device;
pub use errors::{Error, Operation, error};
pub use join::code_in;
pub use crate::hardware::groups::check_needs;

/// Each kernel of the project for this hardware: its name, its description, its compiled code, and the one to which something can be joined.
#[allow(clippy::type_complexity)]
pub const KERNELS: &[(&str, &str, &[u8], Option<&[u8]>)] = include!(concat!(env!("OUT_DIR"), "/vulkan/kernels.rs"));
