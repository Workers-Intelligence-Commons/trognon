//! What the tests share.

pub mod author;
pub mod header;
pub mod invented;
pub mod kernels;
mod lent;
pub mod machine;
pub mod processor;
pub mod products;
pub mod solver;
pub mod timed;

use std::{
    io::Write,
    ops::Range,
    sync::atomic::{AtomicU64, Ordering::Relaxed},
    time::Duration,
};
use trognon::hardware::backend::Backend;
use trognon::kernel_selection::requests::Failure;
use lent::Lent;
use timed::alone;
pub use trognon::kernel_selection::fastest_plan::cases::Random;
use trognon_user_program::Format;
use trognon_reference::limit::{Error, Hardware, What};

/// A picture of a screen at 60 Hz lasts this long, and no piece of work can be longer (ADR 0064).
pub const LONGEST: Duration = Duration::from_micros(16_667);

/// Writes on the terminal also when the test passes, while Rust hides what `println!` says then.
pub fn say(line: &str) {
    let _ = std::io::stderr().write_all(format!("\n{line}\n").as_bytes());
}

macro_rules! hardware {
    ($($feature:literal, $name:ident, $kind:ident;)*) => {
        $(
            /// The errors that the vendor of the hardware announces.
            #[cfg(feature = $feature)]
            struct $name;
            #[cfg(feature = $feature)]
            impl Hardware for $name {
                fn error(&self, what: What, format: Format, x: f64) -> Error {
                    use trognon::hardware::$kind::Operation;
                    let what = match what {
                        What::Round => Operation::Round,
                        What::One(what) => Operation::One(what),
                        What::Two(what) => Operation::Two(what),
                    };
                    let trognon::hardware::$kind::Error { relative, absolute } = trognon::hardware::$kind::error(what, format, x);
                    Error { relative, absolute }
                }
            }
        )*
        /// Each kind of hardware that was asked for and that this machine has, with its errors. The others are skipped,
        /// and the output says so.
        pub fn machines() -> Vec<(Box<dyn Backend>, &'static (dyn Hardware + Sync))> {
            let mut all: Vec<(Box<dyn Backend>, &'static (dyn Hardware + Sync))> = vec![];
            $(
                #[cfg(feature = $feature)]
                match Lent::new($feature, || Ok(Box::new(trognon::hardware::$kind::Device::open(0)?))) {
                    Ok(device) => all.push((alone(Box::new(device)), &$name)),
                    Err(Failure::NoDevice) => say(concat!("NOT TESTED: ", $feature, ", because this machine has no such hardware or no driver for it")),
                    // The hardware is here, so what fails is a fault to look at.
                    Err(failure) => panic!("{} is here and does not open: {failure:?}", $feature),
                }
            )*
            if all.is_empty() {
                say("NOT TESTED: nothing ran on any hardware");
            }
            all
        }
    };
}
/// The kernels of the project for this kind of hardware: name, description, compiled code, and the one to which something can be joined.
#[allow(clippy::type_complexity)]
pub fn kernels_of(kind: &str) -> &'static [(&'static str, &'static str, &'static [u8], Option<&'static [u8]>)] {
    match kind {
        #[cfg(feature = "cuda")]
        "cuda" => trognon::hardware::cuda::KERNELS,
        #[cfg(feature = "vulkan")]
        "vulkan" => trognon::hardware::vulkan::KERNELS,
        _ => &[],
    }
}
/// How the name of a compiled code ends, for this kind of hardware.
pub fn compiled(kind: &str) -> &'static str {
    if kind == "cuda" { "ptx" } else { "spv" }
}
/// This compiled code in the folder of a kernel, `code` or `joined`, for this kind of hardware.
pub fn code_in(kind: &str, folder: &std::path::Path, name: &str) -> std::io::Result<Option<Vec<u8>>> {
    match kind {
        #[cfg(feature = "cuda")]
        "cuda" => trognon::hardware::cuda::code_in(folder, name),
        #[cfg(feature = "vulkan")]
        "vulkan" => trognon::hardware::vulkan::code_in(folder, name),
        _ => Ok(None),
    }
}
hardware! {
    "cuda", Cuda, cuda;
    "vulkan", Vulkan, vulkan;
}

/// Does this for each number, on half of the processor, so that the machine stays usable. The results have the order of the
/// numbers.
pub fn shared_out<T: Send>(all: Range<u64>, each: impl Fn(u64) -> T + Sync) -> Vec<T> {
    let threads = std::thread::available_parallelism().map_or(1, |x| x.get().div_ceil(2)) as u64;
    let next = AtomicU64::new(all.start);
    let work = || {
        let taken = std::iter::from_fn(|| Some(next.fetch_add(1, Relaxed)).filter(|x| *x < all.end));
        taken.map(|k| (k, each(k))).collect::<Vec<_>>()
    };
    let mut found: Vec<(u64, T)> = std::thread::scope(|scope| {
        let started: Vec<_> = (0..threads).map(|_| scope.spawn(work)).collect();
        started.into_iter().flat_map(|x| x.join().unwrap_or_else(|x| std::panic::resume_unwind(x))).collect()
    });
    found.sort_by_key(|x| x.0);
    found.into_iter().map(|x| x.1).collect()
}

pub fn bytes<T: Copy>(numbers: &[T]) -> &[u8] {
    // Only plain numbers are given.
    unsafe { std::slice::from_raw_parts(numbers.as_ptr().cast(), size_of_val(numbers)) }
}
