# 0012. Every variant is tested against the reference, with a tolerance that follows the size of the calculation

Status: not yet followed, 2026-12-22.

## Context

Two correct kernels do not give exactly the same numbers, because the order of the additions and the rounding differ. A test therefore needs a tolerance. On a sum of K terms, the rounding error usually grows roughly like the square root of K. So with a fixed tolerance, the tests would let mistakes through on small sizes or refuse correct kernels on large ones.

## Decision

Every variant, generated or written by hand, is compared to the reference of its operation ([ADR 0005](0005-every-operation-has-a-specification-and-a-reference.md)).

The shapes are drawn at random. The tests also always cover the cases that break kernels, such as a size of 1, sizes that are prime numbers, dimensions that are not aligned, and very large or very small values.

The tolerance grows with the number of terms the calculation adds up, at the rate the rounding error is expected to grow.

## Consequences

A mistake that a large size would hide can show on a small one, where the tolerance is tight.

A backend can only be tested on its own hardware, so testing all of Trognon takes machines of every kind.
