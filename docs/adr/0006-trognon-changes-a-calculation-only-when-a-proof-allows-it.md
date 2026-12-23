# 0006. Trognon changes a calculation only when a proof allows it

Status: superseded by [ADR 0024](0024-trognon-changes-a-calculation-only-when-verus-has-checked-the-proof.md), 2026-12-22.

## Decision

To make a kernel faster, Trognon can replace a calculation by another one. It must do this only when a proof in Lean shows that the result is the same for exact numbers.

## Consequences

A proved change cannot make a formula wrong. The tests still have to check the rounding, and the code that makes the change.

A new kind of change needs its proof before Trognon can use it.
