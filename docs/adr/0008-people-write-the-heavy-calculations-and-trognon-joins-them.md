# 0008. People write the heavy calculations, and Trognon joins them

Status: not yet followed, 2026-12-22. Its limit to one heavy calculation in each kernel is replaced by [ADR 0031](0031-trognon-joins-kernels-with-a-language-of-its-own.md).

## Decision

People write the heavy calculations, such as a matrix product. Trognon adds the light calculations on each number, such as an addition, before and after them. Nobody writes a combination by hand, unless it is faster ([ADR 0004](0004-the-fastest-correct-kernel-wins.md)).

The light calculations are written as data, not as code, with a small and fixed set of operations. They must be known when the kernel is compiled, so they do not add a function call when it runs.

## Consequences

There can be many combinations with few kernels to maintain.

One mistake in the code that joins kernels can make many kernels wrong. This is why proofs ([ADR 0024](0024-trognon-changes-a-calculation-only-when-verus-has-checked-the-proof.md)) and tests ([ADR 0012](0012-every-kernel-is-compared-with-the-reference.md)) check it.
