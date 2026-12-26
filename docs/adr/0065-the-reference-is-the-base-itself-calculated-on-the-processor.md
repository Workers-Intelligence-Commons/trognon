# 0065. The reference is the base itself, calculated on the processor

Status: not yet followed, 2026-12-25.

## Decision

The reference says what the right result is. The base is the three ideas of [ADR 0050](0050-three-ideas-are-enough-to-write-a-calculation.md), with which every calculation is written. The reference must calculate them in a simple way, and nothing in it can be there to go faster. It must run on the processor. A proof must show that it follows the maths, and Verus, a tool that checks proofs about Rust code, must check this proof.

The reference must keep two bounds around each number, so that the exact result is between them. When the bounds are too far apart to decide, for example which of two numbers is larger, it must calculate again with more digits. When it still cannot decide, it must say so.

## Consequences

The same reference serves for every calculation, so a new kernel, which is code that does a calculation on the hardware, does not need its own.

People can check a result by calculating it again with the reference.

The reference is slow, so it is used on small sizes.
