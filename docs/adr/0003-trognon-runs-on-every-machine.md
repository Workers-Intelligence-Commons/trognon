# 0003. Trognon runs on every machine

Status: not yet followed, 2026-12-22.

## Decision

### Every machine can run every operation

Trognon must have kernels that run on the graphics cards of all vendors. It must also have code that runs on a processor, for machines without a graphics card. An operation is part of Trognon only when it runs on both.

### Some kernels are only for the hardware of one vendor

When a kernel made for one vendor is faster, Trognon has it too. It must not replace the kernel that runs on all graphics cards.

## Consequences

People can lend any machine they have. New graphics cards work before someone writes a kernel for them.

An operation can have several kernels. All of them have to stay correct ([ADR 0012](0012-every-kernel-is-compared-with-the-reference.md)).
