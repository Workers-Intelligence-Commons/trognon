# 0016. What can a prologue or an epilogue hold?

Status: open, 2026-12-22.

## Context

A prologue and an epilogue are described as data, in a small closed set of operations on each element ([ADR 0008](0008-people-write-cores-and-the-generator-writes-the-mixes.md)). The exact set is not chosen. It has to cover at least adding a bias, activations, scaling, type conversion and reading quantized numbers. Each operation added to the set has to work on every backend and be covered by the proofs.

A normalization often needs a mean or a sum over many elements, which is a reduction, so it is not clear how much of it a prologue can hold.

## Consequences

The generator reads these descriptions, so it cannot be started before their form is chosen.
