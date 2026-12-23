# 0009. Trognon joins operations by itself

Status: not yet followed, 2026-12-22.

## Decision

Trognon must look at all the operations of a program and join them. Nobody has to ask for it.

A calculation on each number must join the kernel that gives its input, when nothing else uses this input. Several calculations on each number that follow one another must become one kernel.

## Consequences

People who write models get fast kernels without choosing them.

Trognon has to receive all the operations together. If it receives them one at a time, it cannot join them. The rule for heavy calculations is in [ADR 0031](0031-trognon-joins-kernels-with-a-language-of-its-own.md).
