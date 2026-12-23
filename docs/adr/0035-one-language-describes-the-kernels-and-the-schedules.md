# 0035. One language describes the kernels and the schedules

Status: followed, 2026-12-22.

## Decision

The language of schedules must be the only one that says how kernels run and how they are joined. People describe a kernel in this language. When Trognon joins two schedules, the result is a schedule too. Everything that Trognon has to know to join a kernel must be in this language. The code inside a kernel has its own language.

The description of a kernel must be written once, for all the sizes that the kernel can do. It uses names for the sizes that can change. The numbers are given each time the kernel is used.

A program is separate from this. It names operations, and no kernel ([ADR 0029](0029-the-interface-names-operations-and-never-kernels.md)).

## Consequences

People can add a kernel for an operation that exists without changing the rest of Trognon.

A person can read a schedule that Trognon wrote, change it and give it back.

When a new kernel has to say something that the language cannot say, the language has to grow.

When the sizes of an operation do not suit a kernel, Trognon has to see it and not use this kernel.
