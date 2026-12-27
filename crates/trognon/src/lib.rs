//! The library that software uses through `include/trognon.h`.
//!
//! `api` holds the functions of the header, `runtime` prepares and runs the programs, and `drivers` talks to each kind of
//! hardware. Each part uses only some of the others, and `crates/checks` says which.

mod api;
// The tests look inside. Software only has the header.
#[doc(hidden)]
pub mod drivers;
#[doc(hidden)]
pub mod runtime;

#[doc(hidden)]
pub use api::write::understood;
