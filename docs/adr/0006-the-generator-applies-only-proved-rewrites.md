# 0006. The generator applies only proved rewrites

Status: superseded by [ADR 0024](0024-the-generator-applies-only-rewrites-proved-with-verus.md), 2026-12-22.

## Context

The generator is the part of Trognon that writes kernels from a description ([ADR 0008](0008-people-write-cores-and-the-generator-writes-the-mixes.md)). To make them fast, it changes the calculation into another one that gives the same result. For example, it cuts a sum into blocks and adds the partial sums, or it computes a softmax block by block and rescales the partial sums as it goes, as the FlashAttention algorithm does.

A wrong rewrite would spread to every kernel it touches. These rewrites are equalities on the real numbers, so Lean can prove them.

## Decision

The generator applies a rewrite only when a proof in Lean shows that it leaves the result unchanged on the real numbers.

## Consequences

A proved rewrite cannot make a formula wrong. The tests still have to check the rounding and the code that applies the rewrite.

A new rewrite needs its proof before the generator can use it.
