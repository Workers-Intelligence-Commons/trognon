# 0007. A few primitives express every model architecture

Status: not yet followed, 2026-12-22. Its rule that the equivalence of a larger kernel is proved is replaced by [ADR 0022](0022-the-specification-gives-the-result-and-tests-judge-every-kernel-against-it.md), under which tests judge it.

## Context

Model architectures change often, and some that Trognon will have to run do not exist yet. A library that offers one kernel for each known block, such as attention, cannot run a new block until someone writes its kernel.

The machine learning library tinygrad shows another way. It builds its models from a small set of operations: operations on each element, reductions along an axis such as a sum or a maximum, and changes of view, which only change how memory is read.

## Decision

Trognon has a small set of primitives, and the calculations of every model architecture can be written with them. Transformers, state space models and convolutions are all compositions of these primitives.

A kernel for a larger operation, such as attention, declares the composition of primitives it is equivalent to. The equivalence is proved on the real numbers and tested on the rounded ones.

## Consequences

A new architecture runs from its first day, on every machine. Kernels for its larger operations can come later, where measurements show they are worth it.

When the primitives cannot express an operation, the set has to change, which touches every backend.
