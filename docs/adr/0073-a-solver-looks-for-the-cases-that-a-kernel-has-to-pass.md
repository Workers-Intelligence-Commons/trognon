# 0073. A solver looks for the cases that a kernel has to pass

Status: not yet followed, 2026-12-30.

## Decision

A kernel is code that does a calculation on the hardware, with a description of what it calculates ([ADR 0075](0075-the-description-of-a-kernel-says-what-it-needs-and-what-it-gives.md)). Before the project gives out a kernel, a solver, which is a program that looks for a case where a statement is false, must show from the description, for every size that the kernel accepts, that the calculation reads nothing outside the tables and gives each number of the result exactly once.

The solver must also look for the cases where a mistake is likely, for example the smallest sizes, the last place of a table, and each side of a condition. The code of the kernel must run on its hardware with these cases, with random numbers, and with one number that changes while the others stay frozen, for each number that goes in. It must do so in every way that it can be started, and with sizes around the numbers that it is started with. Each time, it must give the results of the reference, within the limit of [ADR 0056](0056-the-error-of-the-hardware-says-how-precise-a-result-must-be.md).

The tests must see a number that is never written, and a write next to a table. They must refuse kernels with a deliberate mistake, and report one line for each fault. The code of the basic operations ([ADR 0058](0058-every-basic-operation-has-code-written-by-hand-on-each-kind-of-hardware.md)) must also give the results of the reference.

This record replaces [ADR 0066](0066-kernels-are-tested-before-they-are-given-out.md).

## Consequences

The proof is about the description, and not about the code. A mistake in the code that no case shows can be missed.

The machines of the people who use Trognon do not have to test the kernels.

A kernel can be tested only on its own hardware, so the project needs machines of every kind that it supports.
