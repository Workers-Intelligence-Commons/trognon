# 0034. Every variant is measured before a model first runs

Status: superseded by [ADR 0038](0038-parts-are-measured-and-the-best-whole-is-calculated.md), 2026-12-22.

## Context

[ADR 0031](0031-kernels-are-composed-in-an-assembly-language-of-our-own.md) left open when the compositions of a calculation are measured, and how many of them. The fastest one is hard to guess. In one measurement, joining two small operations made them faster, while joining a matrix product with linear attention made them about five times slower.

Measuring takes time once. In one measurement, the variants known for the matrix product and the linear attention of a large layer took a few seconds to compile and measure. Finding the remembered choice again took almost no time. Models often repeat the same layers, so one measurement can serve several of them.

Trognon could also stop measuring after a given time, or start the model with a simple choice and measure the rest later. The first could miss the fastest variant. The second would make the first runs slower and the code more complicated.

## Decision

The first time Trognon prepares a model on a machine, it measures the variants of each calculation of the model, unless it remembers the choice for that calculation. It measures every variant that it knows and that the machine can run. The model starts after that, with the fastest variant of each.

A variant that is clearly slower than another can be put aside before its measurement is complete.

## Consequences

The first preparation of a model takes longer, and each new variant makes it longer still.

Trognon can say that, on this machine, its choice is the fastest of the variants it knows and can run, within the precision of its measurements.
