# 0022. The specification gives the result, and tests judge every kernel against it

Status: not yet followed, 2026-12-22. Its rule on results that are the same bit for bit is replaced by [ADR 0033](0033-the-accepted-error-judges-every-result.md). It does not hold for the kernels written outside Trognon ([ADR 0041](0041-software-can-add-its-own-operations-and-kernels.md)).

## Context

A fast kernel can work in a completely different way from the plain calculation. For example, a matrix multiplication that cuts its matrices into tiles reads memory in another order, and only its final result has to be the same.

If the specification described tiles, it would describe one kernel and could not judge the others.

If every optimization written by hand needed a proof, people would write fewer of them.

Two correct calculations can still differ in their last digits, because adding numbers in another order changes the rounding. Small whole numbers are an exception. As long as their sums and products fit in the number format, they are not rounded, so every correct order gives the same bits.

## Decision

### The specification says what the result is, never how to get it

The specification of an operation is its formula and its most basic calculation, which is the reference. It holds no optimization, and it does not change to suit a kernel.

### The specification says which error is accepted

Each operation states how far a result may be from the reference, for the loss of precision of its sums and for functions such as the exponential, whose results are almost always rounded.

### Tests call the kernel and the reference and compare the results

A kernel takes the same inputs as the reference of its operation and returns the same kind of result. A large set of tests calls both. Where the calculation rounds nothing, the results are the same bit for bit. Everywhere else, the difference stays within the accepted error.

A kernel that passes is accepted as correct, whatever it does inside. It needs no proof, and this replaces the proof that [ADR 0007](0007-a-few-primitives-express-every-architecture.md) asked of kernels for larger operations. The rewrites the generator applies by itself keep theirs ([ADR 0024](0024-the-generator-applies-only-rewrites-proved-with-verus.md)).

### The reference is also the portable code

The reference runs on any machine with a processor, so it does the calculation where no kernel exists yet. This is enough for the path that [ADR 0003](0003-trognon-runs-on-every-machine.md) asks for the processor. Graphics cards still need their portable path.

The reference is not a kernel, so it can use the mathematical functions that come with its language, which [ADR 0002](0002-no-one-elses-library-or-compiler-decides-what-a-kernel-does.md) refuses in kernels.

## Consequences

Whoever writes a kernel is free to try anything, because the tests decide.

Only the tests show that a kernel written by hand is correct, so a case they do not cover is a mistake they cannot see. They have to include very large, very small and negative numbers. During a trial, a softmax proved correct on exact numbers returned an invalid number when all its scores were very negative.

An accepted error that is too wide hides mistakes, so each one has to be tested too, with calculations that must be refused.
