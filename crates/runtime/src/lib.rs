//! The library that software uses through `include/trognon.h`.
//!
//! `public_api` holds the functions of the header, `kernel_selection` chooses how a program runs, and `hardware` talks to each
//! kind of hardware. Each part uses only some of the others, and `crates/checks` says which.

mod public_api;
// The tests look inside. Software only has the header.
#[doc(hidden)]
pub mod hardware;
#[doc(hidden)]
pub mod kernel_selection;

#[doc(hidden)]
pub use public_api::write::understood;
