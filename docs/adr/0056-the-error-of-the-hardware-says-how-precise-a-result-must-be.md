# 0056. The error of the hardware says how precise a result must be

Status: not yet followed, 2026-12-25.

## Decision

Each basic operation, such as an addition or an exponential, has a natural error on the hardware. For an addition, it is the rounding of the format, which is the way a number is written in bits. For an exponential, it is the error that the vendor announces.

The largest error allowed for a result must be calculated from these errors, step by step, along the maths of the program, which is the calculation that software describes to Trognon. The numbers that go in count as exact. In a sum, the order of the additions must not change what is allowed.

A kernel is the code that does a calculation on the hardware. For every number that a kernel gives, the distance to the exact result must stay within the limit calculated for this number. Nobody chooses a margin.

## Consequences

People who write a kernel can add numbers in any order, and can use more precise formats inside it.

Hardware with a less precise exponential has a larger limit for the calculations that use it.

The limit covers the worst case, so a small mistake can hide in a long sum of random numbers. [ADR 0073](0073-a-solver-looks-for-the-cases-that-a-kernel-has-to-pass.md) asks for a second test that sees it.
