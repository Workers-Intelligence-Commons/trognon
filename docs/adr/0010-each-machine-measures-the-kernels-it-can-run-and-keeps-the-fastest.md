# 0010. Each machine measures the kernels it can run and keeps the fastest

Status: not yet followed, 2026-12-22. When the kernels are measured, which ones, and on which sizes, is replaced by [ADR 0038](0038-parts-are-measured-and-the-best-whole-is-calculated.md).

## Decision

Each kernel must say what it needs, for example the hardware, the types of numbers and the sizes.

The first time Trognon runs on a machine, it must measure the kernels that this machine can run, on sizes that models use. It must keep the fastest one for each case and remember the choice.

The software that uses Trognon can read these measurements.

## Consequences

A machine that nobody has tested still gets the fastest of the kernels measured on it.

The first run takes longer. The choice can become wrong when the driver or Trognon changes. The measurements then have to be made again.
