# 0048. An operation has one kernel, and its settings do the rest

Status: enforced, 2026-12-24. A check fails when two kernels of Trognon do the same operation and need the same things from the hardware. It does not see whether a setting costs time.

## Decision

In the code for one kind of hardware interface, an operation must have only one kernel. When another way to calculate is faster in some cases, it must become a setting of this kernel.

There is one exception. A second kernel can exist when it uses something that some of the hardware does not have. Being faster on one generation of hardware is not enough.

A setting must cost nothing while the calculation runs. Only the first preparation can take longer.

This replaces the rules of [ADR 0004](0004-the-fastest-correct-kernel-wins.md) and [ADR 0038](0038-parts-are-measured-and-the-best-whole-is-calculated.md) that allow another kernel because it is faster. Their other rules stay. It does not hold for the kernels written outside Trognon ([ADR 0041](0041-software-can-add-its-own-operations-and-kernels.md)).

## Consequences

Each machine measures the settings and keeps the best one, so hardware of different generations can use the same kernel in different ways.

A kernel can hold several methods, and is then longer to read. Each setting makes the first preparation longer.

No check can see that two methods in one kernel have nothing in common.
