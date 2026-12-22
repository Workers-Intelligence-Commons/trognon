# 0004. The fastest correct kernel wins, however it is written

Status: not yet followed, 2026-12-22.

## Context

FFmpeg, the video library, shows how far hand-written code can go. Its developers write assembly where it makes a function faster, and a plain C version of the same function is there to check that the fast one gives the right result.

The best way to write a kernel depends on the hardware, and it changes when compilers and hardware change. A rule that named a language or a level of code would therefore become wrong.

Code close to the hardware is expensive to maintain, so it has to earn its place.

## Decision

People write the core of each kernel, its heavy calculation ([ADR 0008](0008-people-write-cores-and-the-generator-writes-the-mixes.md)), by hand and aim for the most the hardware can give. They choose freely how to write it. A kernel stays in Trognon when it meets two conditions.

### It is correct

It does the same thing as the specification of its operation, and gives the same result as the reference within the tolerance ([ADR 0005](0005-every-operation-has-a-specification-and-a-reference.md), [ADR 0012](0012-every-variant-is-tested-against-the-reference.md)).

### It is faster

A measurement shows that it beats the other kernels for the same operation in at least one case, meaning one kind of hardware and one class of sizes. A kernel that no longer wins any case is removed, unless the portable path ([ADR 0003](0003-trognon-runs-on-every-machine.md)) or the deterministic mode ([ADR 0013](0013-a-deterministic-mode-makes-a-calculation-checkable.md)) needs it.

## Consequences

Outside the portable path and the deterministic mode, people maintain a kernel only when a measurement justifies it.

Measurements have to be kept and repeated, because a new compiler or a new card can change which kernel wins.
