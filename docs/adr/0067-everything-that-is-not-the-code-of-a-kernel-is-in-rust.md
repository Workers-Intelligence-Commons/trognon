# 0067. Everything that is not the code of a kernel is in Rust

Status: not yet followed, 2026-12-25.

## Decision

The code of Trognon must be in Rust, with two exceptions: the code of the kernels and of the basic operations, which does the calculations on the hardware and uses the language that suits it, and the C header. The descriptions of the kernels are texts and not code, so this decision does not concern them.

## Consequences

Verus, a tool that checks proofs about Rust code, can check parts of Trognon.

People who write a kernel do not have to know Rust.
