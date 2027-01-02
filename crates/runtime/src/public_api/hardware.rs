//! The kinds of hardware that this library was built for.

use std::{io, path::Path};
use crate::hardware::backend::Backend;
use crate::kernel_selection::kernel_descriptions::Description;
use crate::kernel_selection::requests::Failure;
use crate::kernel_selection::trees::Refused;
use trognon_user_program::Format;
use trognon_reference::limit::{Error, Hardware, What};

/// A kernel of the project: its name, its description, its compiled code, and the one to which something can be joined.
pub type Own = (&'static str, &'static str, &'static [u8], Option<&'static [u8]>);

pub struct Kind {
    pub name: &'static str,
    pub open: fn(usize) -> Result<Box<dyn Backend>, Failure>,
    /// The errors that the vendor announces.
    pub errors: &'static (dyn Hardware + Sync),
    pub kernels: &'static [Own],
    /// Refuses a description that asks this hardware for something that it does not know.
    pub check_needs: fn(&Description) -> Result<(), Refused>,
    /// This compiled code in the folder of a kernel, `code` or `joined`. None when it is not there for this hardware.
    pub code_in: fn(&Path, &str) -> io::Result<Option<Vec<u8>>>,
}

macro_rules! kinds {
    ($($feature:literal, $name:ident, $kind:ident;)*) => {
        $(
            #[cfg(feature = $feature)]
            struct $name;
            #[cfg(feature = $feature)]
            impl Hardware for $name {
                fn error(&self, what: What, format: Format, x: f64) -> Error {
                    use crate::hardware::$kind::Operation;
                    let what = match what {
                        What::Round => Operation::Round,
                        What::One(what) => Operation::One(what),
                        What::Two(what) => Operation::Two(what),
                    };
                    let crate::hardware::$kind::Error { relative, absolute } = crate::hardware::$kind::error(what, format, x);
                    Error { relative, absolute }
                }
            }
        )*
        /// The one to take first comes first.
        pub const KINDS: &[Kind] = &[$(
            #[cfg(feature = $feature)]
            Kind {
                name: $feature,
                open: |number| Ok(Box::new(crate::hardware::$kind::Device::open(number)?)),
                errors: &$name,
                kernels: crate::hardware::$kind::KERNELS,
                check_needs: crate::hardware::$kind::check_needs,
                code_in: crate::hardware::$kind::code_in,
            },
        )*];
    };
}
kinds! {
    "cuda", Cuda, cuda;
    "vulkan", Vulkan, vulkan;
}

/// Opens the first kind of hardware that this machine has.
pub fn open() -> Result<(&'static Kind, Box<dyn Backend>), Failure> {
    for kind in KINDS {
        match (kind.open)(0) {
            Err(Failure::NoDevice) => {}
            found => return Ok((kind, found?)),
        }
    }
    Err(Failure::NoDevice)
}
