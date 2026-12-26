//! The functions behind `include/trognon.h`.

mod cache;
mod compare;
mod device;
mod error;
mod file;
mod hardware;
mod kernels;
mod log;
mod run;
mod write;

#[doc(hidden)]
pub use write::understood;
