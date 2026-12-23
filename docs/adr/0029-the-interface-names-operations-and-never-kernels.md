# 0029. The interface names operations and never kernels

Status: not yet followed, 2026-12-22.

## Decision

A program names operations. Trognon chooses the kernels. The interface must not name or show a kernel of Trognon. People can bring their own kernels and schedules ([ADR 0032](0032-a-kernel-says-which-operations-it-does.md)).

The interface must have few operations. A new one is added only when the others cannot do the calculation, or when a measurement shows that using them together is too slow.

An operation says what is calculated. It must not say where its values are read or written. The program says this. For the inputs of every operation, a program can ask for only a part of a value, or for its numbers in another order.

## Consequences

Kernels can be joined, cut, written again or removed, and no program has to change.

A new operation does not break the software that exists. Removing one would break it. So there must be few operations.

Some useful operations are hard to write with the basic operations of [ADR 0007](0007-a-few-basic-operations-are-enough-for-every-model.md), for example one that reads a text in order and remembers what came before. That record needs to be more precise.

Images, sound and training may need other operations.
