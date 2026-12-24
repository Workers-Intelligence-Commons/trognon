# 0038. Parts are measured and the best whole is calculated

Status: not yet followed, 2026-12-22. Its rule that a kernel can be made for some generations of hardware because it is faster is replaced by [ADR 0048](0048-an-operation-has-one-kernel-and-its-settings-do-the-rest.md).

## Decision

Before a program first runs on a machine, Trognon must choose how to calculate it, and remember the choice.

Trognon must use only the kernels that the machine can run. Each kernel must say what it needs from the hardware. It can also say that it is made for some generations of graphics cards or processors. On this hardware, Trognon must not use the general kernels for the same operation, for the sizes that this kernel can do. A kernel can say this only after a measurement on this hardware showed that it is faster than the general ones, for these sizes.

A kernel from outside Trognon must never remove another kernel from the choice, because nobody checked what it says. Trognon must measure it with the others.

Trognon must measure parts. A part is one kernel, or a few joined kernels. Trognon must not run whole models to compare them. It must measure a part only once, even when the part is used several times. It then calculates the fastest whole from the times of the parts.

A measurement must be like the real use of the part in a model: the same sizes, the same kind of inputs, and the same numbers already in the fast memory of the hardware. All parts must be measured in the same conditions. If something else on the machine disturbed a measurement, Trognon must make it again.

Trognon must run the chosen whole once before it is used. If its time is far from the sum of its parts, Trognon must say so.

## Consequences

The first start takes longer when there are more different parts. It does not take longer when there are more combinations. Models that repeat their layers gain the most.

The choice is the fastest by the sum of the parts. So Trognon can miss a whole that is faster.

To say that a kernel is made for one generation of hardware, people need this hardware to measure it.
