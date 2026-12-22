//! The rewrites the generator may apply. Each one changes how an operation is
//! computed, and its proof says that the result stays the one of the
//! specification (ADR 0024).

pub mod pieces;
pub mod softmax_blocks;
pub mod sum_blocks;
