# 0066. Kernels are tested before they are given out

Status: superseded by [ADR 0073](0073-a-solver-looks-for-the-cases-that-a-kernel-has-to-pass.md), 2026-12-30.

## Decision

A kernel is code that does a calculation on the hardware, with a description of what it calculates and how ([ADR 0059](0059-a-kernel-is-a-folder-with-its-code-and-its-description.md)). Every kernel must pass these tests before the project gives it out:

- the two parts of its description, what it calculates and how, give the same results;
- its code gives the results of the reference, within the limit of [ADR 0056](0056-the-error-of-the-hardware-says-how-precise-a-result-must-be.md), with random numbers and with each of its settings, such as the size of its blocks, on each kind of size;
- its code also gives the results of the reference, within the same limit, when one number that goes in changes and all the others stay frozen, and this for each number that goes in;
- a solver, which is a program that looks for a case where a statement is false, shows, from the description and for every size, that each number of the result is written exactly once and that nothing is read or written outside the tables.

The code of the basic operations ([ADR 0058](0058-every-basic-operation-has-code-written-by-hand-on-each-kind-of-hardware.md)) must also give the results of the reference, within the same limit.

A test must report one line for each fault, and not one line for each case that the fault breaks.

The tests must also try kernels with a deliberate mistake, and refuse them.

## Consequences

A test with random numbers sees a forgotten number, and a test with frozen numbers sees a rounding that is too large. Each one can miss what the other sees.

The machines of the people who use Trognon do not have to test the kernels.

A kernel can be tested only on its own hardware, so the project needs machines of every kind that it supports.
