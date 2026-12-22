# 0032. A kernel declares the operations it covers

Status: not yet followed, 2026-12-22.

## Context

The same calculation can be done by a composition of several kernels or by one kernel written for all of it. A program should not have to know which one runs, because the faster one depends on the machine and changes with time.

People who experiment, such as researchers in a laboratory, also need calculations for which Trognon has no kernel.

## Decision

A kernel declares the operations it covers, which can be one operation or several. Trognon can then use it wherever a program describes these operations, in place of a composition, and keeps the faster of the two.

A program can bring its own kernel, or its own composition ([ADR 0031](0031-kernels-are-composed-in-an-assembly-language-of-our-own.md)). A kernel that takes the same form as the kernels of Trognon is combined with others in the same way. A kernel that is already compiled cannot be joined to others, and runs alone.

## Consequences

A new kernel can speed up existing programs without any change in them.

A new calculation can start as a composition, and receive its own kernel later if it is worth it. That kernel is judged like any other, against the plainest version of the calculation ([ADR 0022](0022-the-specification-gives-the-result-and-tests-judge-every-kernel-against-it.md)).

A kernel that a program brings serves only the hardware it is written for.

Trognon has not tested a kernel that a program brings, so whoever brings it answers for its results and its declarations.
