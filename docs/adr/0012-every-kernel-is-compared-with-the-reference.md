# 0012. Every kernel is compared with the reference

Status: not yet followed, 2026-12-22.

## Decision

Every kernel must be compared with the reference of its operation ([ADR 0022](0022-the-reference-gives-the-result-and-tests-judge-every-kernel-against-it.md)). This is also true for the kernels that Trognon writes.

The tests must choose the sizes at random. They must also always try the cases where kernels often fail: a size of 1, sizes that are prime numbers, sizes that cannot be cut into equal blocks, and very large or very small numbers.

The accepted error must grow with how many numbers are added, as fast as the rounding error is expected to grow.

## Consequences

A test on a small size can show a mistake that a large size hides, because the accepted error is smaller.

A kernel can only be tested on its own hardware. So testing all of Trognon takes machines of every kind.
