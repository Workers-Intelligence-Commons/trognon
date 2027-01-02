//! Runs Trognon on the graphics cards of NVIDIA, with CUDA.
//!
//! `base` holds the code written by hand, `join` puts it together in PTX, and `device` runs it.

mod device;
mod driver;
mod errors;
mod join;

pub use device::Device;
pub use errors::{Error, Operation, error};
pub use join::code_in;
pub use crate::hardware::groups::check_needs;

/// Each kernel of the project for this hardware: its name, its description, its compiled code, and the one to which something can be joined.
#[allow(clippy::type_complexity)]
pub const KERNELS: &[(&str, &str, &[u8], Option<&[u8]>)] = include!(concat!(env!("OUT_DIR"), "/cuda/kernels.rs"));
