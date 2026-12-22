# 0010. Each machine measures the variants it can run and keeps the fastest

Status: not yet followed, 2026-12-22. When the variants are measured, which ones, and on which sizes, is replaced by [ADR 0038](0038-parts-are-measured-and-the-best-whole-is-calculated.md).

## Context

An operation has several variants, meaning several kernels that compute the same thing. The fastest one depends on the hardware and on the shapes of the data, for example small matrices, very large ones, or a vector times a matrix. Nobody can test every machine in advance.

## Decision

Each variant declares the conditions it needs, such as the hardware, the types and the shapes it accepts.

The first time Trognon runs on a machine, it measures the variants that the machine can run, on representative shapes. It keeps the fastest one for each case and remembers the choice on that machine.

The program that uses Trognon can read these measurements.

## Consequences

A machine nobody has tested still gets the fastest of the variants measured on it.

The first run takes longer. A choice can also become wrong when the driver or Trognon changes, so the measurements have to be made again then.

Compote, the distributed inference network of Workers' Intelligence Commons, can publish the measured speed of a machine instead of a declared one.
