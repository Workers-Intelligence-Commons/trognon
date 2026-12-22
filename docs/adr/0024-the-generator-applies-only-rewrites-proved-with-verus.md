# 0024. The generator applies only rewrites proved with Verus

Status: not yet followed, 2026-12-22.

## Context

[ADR 0006](0006-the-generator-applies-only-proved-rewrites.md) asks for a proof of each rewrite in Lean. The specifications are now in Rust and checked by Verus ([ADR 0023](0023-specifications-references-and-proofs-are-in-rust-and-checked-by-verus.md)), so a proof in Lean would be about another copy of them.

The generator applies its rewrites by itself, to combinations of operations that nobody has looked at. A wrong rewrite would reach many kernels at once.

## Decision

The generator applies a rewrite only when a proof checked by Verus shows that the result stays the one of the specification, on exact numbers and for every size.

## Consequences

The proofs are about the same formulas as the references.

A kernel that comes out of the generator is still tested like any other ([ADR 0022](0022-the-specification-gives-the-result-and-tests-judge-every-kernel-against-it.md)), because the proofs do not cover rounding or the code that applies the rewrite.
