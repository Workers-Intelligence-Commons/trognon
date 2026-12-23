# 0033. The accepted error judges every result

Status: followed, 2026-12-22.

## Decision

A result is correct when its difference from the reference stays within the accepted error of its operation. This rule is for every calculation, also when a simple sum would round nothing.

This replaces the rule of [ADR 0022](0022-the-reference-gives-the-result-and-tests-judge-every-kernel-against-it.md) on results that have the same bits. The other rules of that record stay.

## Consequences

A kernel can use the matrix instructions of a graphics card, even when they round whole numbers.

The tests can no longer see the difference between a small mistake on whole numbers and a rounding. So the accepted error must stay small, and the tests of the accepted error are more important.

A matrix product of Trognon does not always give exact whole numbers. People who need them must not rely on it.
