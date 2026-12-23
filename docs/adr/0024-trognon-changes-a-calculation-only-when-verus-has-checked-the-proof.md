# 0024. Trognon changes a calculation only when Verus has checked the proof

Status: not yet followed, 2026-12-22.

## Decision

To make a kernel faster, Trognon can replace a calculation by another one. It must do this only when a proof checked by Verus shows that the result is the same, for exact numbers and for every size.

## Consequences

The proofs are about the same formulas as the references.

The kernels that Trognon writes still need tests ([ADR 0022](0022-the-reference-gives-the-result-and-tests-judge-every-kernel-against-it.md)). The proofs do not check the rounding, or the code that makes the change.
