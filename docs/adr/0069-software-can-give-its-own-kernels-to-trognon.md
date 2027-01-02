# 0069. Software can give its own kernels to Trognon

Status: not yet followed, 2026-12-26.

## Decision

A kernel is code that does a calculation on the hardware, with a description of what it needs, what it gives and the calculation ([ADR 0075](0075-the-description-of-a-kernel-says-what-it-needs-and-what-it-gives.md)). When software starts, it must be able to give Trognon a kernel that the project did not write, without building Trognon again.

This kernel must have the same form as the kernels of the project, which is a folder with the code and the description. Its author must compile the code before, because Trognon has no compiler and asks nobody to install one ([ADR 0055](0055-trognon-is-one-header-and-one-library.md)).

Trognon must treat this kernel like those of the project, so it must find by itself where the kernel fits, measure it, and take it only when it is the fastest ([ADR 0062](0062-trognon-takes-the-fastest-plan-that-fits-in-memory.md)). The software must not have to change its program, which is the calculation that it describes to Trognon.

Before Trognon uses this kernel, it must compare the results of the kernel with those of the basic operations ([ADR 0058](0058-every-basic-operation-has-code-written-by-hand-on-each-kind-of-hardware.md)) when it can. Both can be a little wrong, so they can differ by the largest error allowed for the one plus the largest error allowed for the other ([ADR 0056](0056-the-error-of-the-hardware-says-how-precise-a-result-must-be.md)). When they differ by more, Trognon must refuse the kernel, say where it is wrong, and run the program without it. If the kernel still gives wrong results after this comparison, its author is responsible for them.

## Consequences

People can make their own model faster without waiting for the project.

This record answers [ADR 0068](0068-how-do-people-add-a-kernel-without-building-trognon-again.md).
