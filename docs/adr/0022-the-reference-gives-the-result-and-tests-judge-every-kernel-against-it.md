# 0022. The reference gives the result, and tests judge every kernel against it

Status: not yet followed, 2026-12-22. Its rule on results that have the same bits is replaced by [ADR 0033](0033-the-accepted-error-judges-every-result.md). It does not hold for the kernels written outside Trognon ([ADR 0041](0041-software-can-add-its-own-operations-and-kernels.md)).

## Decision

### The formula and the reference say what the result is, never how to get it

Each operation has a formula. The reference is the simplest calculation of this formula.

They must not contain anything that is there only to make a kernel faster. This is also true for the inputs and the results of the operation. They must not change to suit a kernel.

### Each operation says which error is accepted

Computers round numbers, so a kernel and the reference can give slightly different results. Each operation must say how large this difference can be.

### Tests compare each kernel with the reference

A kernel must take the same inputs as the reference and give the same kind of result. Many tests must run both and compare the results. When the calculation rounds nothing, the bits must be the same. In all other cases, the difference must stay within the accepted error.

A kernel that passes the tests is accepted as correct, whatever it does inside. It needs no proof. The changes that Trognon makes to a calculation by itself still need a proof ([ADR 0024](0024-trognon-changes-a-calculation-only-when-verus-has-checked-the-proof.md)).

### The reference also runs when there is no kernel

The reference runs on every machine that has a processor. So it does the calculation when no kernel exists yet. This is enough for the processor ([ADR 0003](0003-trognon-runs-on-every-machine.md)). Graphics cards still need a kernel that runs on all of them.

The reference is not a kernel. So it can use the mathematical functions of its language, which kernels must not do ([ADR 0002](0002-no-library-or-compiler-from-someone-else-decides-what-a-kernel-does.md)).

## Consequences

People who write a kernel can try anything, because the tests decide.

The tests cannot see a mistake in a case that they do not try. So they must include very large, very small and negative numbers.

If the accepted error is too large, the tests miss mistakes. So the accepted error needs its own tests, with wrong calculations that must be refused.
