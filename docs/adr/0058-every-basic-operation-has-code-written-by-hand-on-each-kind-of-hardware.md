# 0058. Every basic operation has code written by hand on each kind of hardware

Status: not yet followed, 2026-12-25.

## Decision

The basic operations are those that the three ideas of [ADR 0050](0050-three-ideas-are-enough-to-write-a-calculation.md) allow, for example an addition or reading a number at a place. For each kind of hardware that Trognon supports, a person must have written code for every one of them. This is the only code that a kind of hardware must have.

A kernel is code that does a larger calculation fast, for example a matrix product. When no kernel fits a calculation, Trognon must use the code of the basic operations. It must never refuse a program because a kernel is missing.

## Consequences

Every model runs on every supported hardware, and a kernel only makes it faster.

A calculation without a kernel can be much slower.

To support a new kind of hardware, people first write the code of a short list of operations, which is known in advance.
