//! What each operation of Trognon computes: its formula on the real numbers, a
//! plain reference that runs and is proved to follow it (ADR 0023), and the
//! error accepted from a kernel (ADR 0022).
//!
//! Nothing here says how to compute an operation fast. A kernel may work in a
//! completely different way, as long as its result is the one given here.

pub mod attention;
pub mod choice;
pub mod dot;
#[cfg(not(verus_only))]
pub mod formats;
pub mod formula;
pub mod linear_attention;
pub mod mlp;
pub mod numbers;
pub mod rms_norm;
// Tolerances are about rounding, which Verus does not see.
#[cfg(not(verus_only))]
pub mod tolerance;

/// What each operation takes and gives, in the language that `trognon-gen` reads.
pub const OPERATIONS: [&str; 12] = [
    include_str!("../operations/choose.operation"),
    include_str!("../operations/choose_among.operation"),
    include_str!("../operations/chosen_attention.operation"),
    include_str!("../operations/chosen_product.operation"),
    include_str!("../operations/chosen_rows.operation"),
    include_str!("../operations/linear_attention.operation"),
    include_str!("../operations/matrix_product.operation"),
    include_str!("../operations/mix.operation"),
    include_str!("../operations/rms_norm.operation"),
    include_str!("../operations/short_convolution.operation"),
    include_str!("../operations/store.operation"),
    include_str!("../operations/store_packed.operation"),
];
