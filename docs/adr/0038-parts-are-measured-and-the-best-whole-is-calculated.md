# 0038. Parts are measured and the best whole is calculated

Status: not yet followed, 2026-12-22.

## Context

[ADR 0034](0034-every-variant-is-measured-before-a-model-first-runs.md) asked to measure every variant that Trognon knows. The number of ways to calculate a program multiplies with each operation. For example, 15 operations in a row, with one kernel for each and four joined at most, have more than 10,000 combinations, but they are made of only 54 different parts. A whole model has too many ways to compare them all.

Choosing without measuring can cost a lot. In one measurement, the wrong way to do a matrix product and linear attention was about five times slower than the right one.

Kernels that run one after the other take about the sum of their times. The sum is not exact, because a kernel can find in the caches what the one before it left there.

Some of the fastest kernels are written for one architecture, meaning one generation of hardware from one vendor. For example, the attention kernel FlashAttention 3 was written for the Hopper graphics cards of NVIDIA.

## Decision

Before a program first runs on a machine, Trognon chooses how to calculate it, and it remembers the choice.

It considers only the kernels that the machine can run. Each kernel declares what it needs from the hardware, and can declare the architectures it is made for. When a kernel is made for the architecture of the machine, the general kernels for the same operation are left out, for the sizes that this kernel suits. A kernel can declare an architecture only after it was measured there as faster than the general ones, for these sizes. A kernel brought from outside Trognon never leaves out another one, because nobody checked its declaration: it is measured with the others.

Trognon measures parts, each one a kernel or a few kernels joined, and never compares whole models by running them. A part that appears several times is measured once. From the times of the parts, Trognon calculates the fastest whole.

A measurement resembles the use of the part in a model, for its sizes, its inputs and what the caches hold. Every part is measured in the same conditions, and a measurement that something else on the machine disturbed is made again.

The chosen whole runs once before it is used. When its time is far from the sum of its parts, Trognon says so.

## Consequences

The time of the first preparation grows with the number of different parts, and no longer with the number of combinations. Models that repeat their layers gain the most.

The choice is the fastest according to the sum of the parts, so a faster whole can be missed.

A kernel made for one architecture has to be measured on that architecture, so someone needs access to such a machine before the kernel can declare it.
