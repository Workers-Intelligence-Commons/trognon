# 0034. Every kernel is measured before a model first runs

Status: superseded by [ADR 0038](0038-parts-are-measured-and-the-best-whole-is-calculated.md), 2026-12-22.

## Decision

The first time Trognon prepares a model on a machine, it must measure all the kernels that it knows and that the machine can run, for each calculation of the model. If it remembers the choice for a calculation, it does not measure again. The model then starts with the fastest kernels.

When a kernel is clearly slower than another one, Trognon can stop measuring it.

## Consequences

The first start of a model takes longer. Each new kernel makes it longer still.

Trognon can say that its choice is the fastest of the kernels that it knows, on this machine, as far as it can measure.
