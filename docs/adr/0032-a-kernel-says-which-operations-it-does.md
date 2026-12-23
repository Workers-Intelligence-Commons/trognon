# 0032. A kernel says which operations it does

Status: not yet followed, 2026-12-22.

## Decision

A kernel must say which operations it does. It can do one or several. Trognon can then use it in every program that has these operations. If other kernels joined together can do the same work, Trognon must keep the faster of the two.

People can bring their own kernel or their own schedule ([ADR 0031](0031-trognon-joins-kernels-with-a-language-of-its-own.md)). If their kernel is a text like the kernels of Trognon, Trognon can join it to others in the same way. A kernel that is already compiled cannot be joined, and runs alone.

## Consequences

A new kernel can make existing programs faster, and the programs do not have to change.

A new calculation can start with kernels that exist, and get its own kernel later if this is faster. This kernel is then tested like any other ([ADR 0022](0022-the-reference-gives-the-result-and-tests-judge-every-kernel-against-it.md)).

A kernel that people bring runs only on the hardware it is written for. Trognon has not tested it. So the people who bring it are responsible for its results and for what it says about itself.
