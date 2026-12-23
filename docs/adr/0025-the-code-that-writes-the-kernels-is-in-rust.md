# 0025. The code that writes the kernels is in Rust

Status: not yet followed, 2026-12-22.

## Decision

The code of Trognon that writes and joins kernels must be in Rust.

## Consequences

This code can use the formulas and the references directly. Verus can also check parts of it.

The kernels themselves can be in another language.
