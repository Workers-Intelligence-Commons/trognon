# 0008. People write the cores, and the generator writes the mixes around them

Status: not yet followed, 2026-12-22. Its limit to a core with a prologue and an epilogue is replaced by [ADR 0031](0031-kernels-are-composed-in-an-assembly-language-of-our-own.md), under which the generator also joins cores to one another.

## Context

A model rarely needs a matrix multiplication alone. It adds a bias, applies an activation or converts the numbers to another type. Doing each step inside the same kernel saves reading and writing the graphics card's memory, but one kernel for each combination makes far too many kernels to write by hand.

A kernel can be seen as three parts. The core is the heavy calculation, for example a matrix multiplication, attention, a reduction or an operation on each element. The prologue is what happens to the inputs as they are read, for example turning quantized numbers back into ordinary ones. The epilogue is what happens to the result just before it is written, for example an activation.

## Decision

People write the cores, and the generator makes the kernels that join a core to its prologue and its epilogue. Nobody writes a combination by hand unless it wins under [ADR 0004](0004-the-fastest-correct-kernel-wins.md).

The prologue and the epilogue are known when the kernel is compiled, so that they cost no function call while it runs. They are described as data, in a small closed set of operations on each element.

## Consequences

The number of kernels to maintain grows with the number of cores, while the number of combinations can grow freely.

The generator becomes a central part of Trognon, and a mistake in it reaches many kernels. This is why its rewrites are proved ([ADR 0006](0006-the-generator-applies-only-proved-rewrites.md)) and its kernels tested ([ADR 0012](0012-every-variant-is-tested-against-the-reference.md)).
