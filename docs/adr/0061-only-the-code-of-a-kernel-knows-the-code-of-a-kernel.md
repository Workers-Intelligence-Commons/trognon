# 0061. Only the code of a kernel knows the code of a kernel

Status: superseded by [ADR 0076](0076-trognon-changes-the-code-of-a-kernel-only-where-its-author-leaves-a-place.md), 2027-01-01.

## Decision

A kernel is code that a person writes to do a calculation on the hardware. Nothing in Trognon can read, change or complete this code. Everything that the rest of Trognon knows about a kernel comes from its description ([ADR 0059](0059-a-kernel-is-a-folder-with-its-code-and-its-description.md)).

The part of Trognon that chooses the kernels asks questions, for example whether a size is accepted. The part that builds the code sent to the hardware answers them from the description.

To build this code, Trognon must only put together pieces that a person wrote. A result can go from one piece to the next without going through memory. Trognon must never write code for the hardware by itself.

## Consequences

People can change everything inside a kernel, as long as its description stays true.

Trognon does not have to learn how to write fast code for each new kind of hardware.
