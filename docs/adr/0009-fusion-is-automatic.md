# 0009. Trognon fuses operations by itself

Status: not yet followed, 2026-12-22.

## Context

For many operations, a graphics card calculates much faster than it reads its memory. Without fusion, `relu(x @ w + b)` runs as three kernels, and each one writes its result to memory for the next one to read back. Fused into one kernel, the addition and the activation work on values that are still in the registers, and the result is written once.

The vendor's compiler optimizes the inside of one kernel and does not see the sequence of kernels. So fusion has to be decided above it, by something that sees the whole graph of operations.

## Decision

Trognon looks at the graph of operations and fuses them without being asked.

An operation on each element joins the kernel that produces its input when nothing else uses that input. Operations on each element that follow one another become one kernel.

## Consequences

The people who write models get the speed of fused kernels without choosing kernels themselves.

Trognon has to receive a graph of operations, because operations given one at a time leave nothing to fuse. Reductions and heavy calculations join under the rule of [ADR 0031](0031-kernels-are-composed-in-an-assembly-language-of-our-own.md).
