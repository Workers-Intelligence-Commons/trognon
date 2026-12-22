# 0033. The accepted error judges every result

Status: followed, 2026-12-22.

## Context

[ADR 0022](0022-the-specification-gives-the-result-and-tests-judge-every-kernel-against-it.md) asked for the same bits as the reference where the calculation rounds nothing, for example with small whole numbers. This holds for a kernel that multiplies and adds number by number.

Some graphics cards have instructions that multiply whole blocks of matrices. On some of them, these instructions can round where a plain sum does not. For example, they sometimes give 0.9999982 instead of 1. Compared with the total size of the numbers added, the error is at most about 2.4 roundings of a 32-bit number, which is the same order as the error of a plain sum.

Asking for the same bits would forbid these instructions on such a card. Where it was measured, the fastest matrix product written without them was about three times slower. Both kernels stay within the accepted error.

## Decision

A result is correct when its difference from the reference stays within the accepted error of its operation. This holds for every calculation, including those that a plain sum would not round.

This replaces the rule of ADR 0022 on results that are the same bit for bit. The rest of ADR 0022 stays.

## Consequences

A kernel can use the matrix instructions of a graphics card even when they round whole numbers.

Tests lose their strictest comparison, because a small mistake on whole numbers can no longer be told from a rounding. So the accepted error has to stay narrow, and the tests that check what it refuses matter more.

A program that needs exact whole numbers cannot rely on a matrix product of Trognon to give them.
