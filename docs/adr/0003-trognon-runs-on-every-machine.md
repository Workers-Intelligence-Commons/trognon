# 0003. Trognon runs on every machine

Status: not yet followed, 2026-12-22.

## Context

Compote is the distributed inference network of Workers' Intelligence Commons. It runs models on machines that people lend. Those machines are of every kind, so a library limited to a few vendors would keep out everyone whose machine comes from another vendor.

No single way of programming hardware is both everywhere and the fastest. Vulkan, an interface through which a program runs code on a graphics card, reaches the graphics cards of NVIDIA, AMD and Intel, those of phones, the Raspberry Pi, and Macs through a translation to Apple's Metal. An interface made for one vendor can offer instructions that Vulkan does not.

A machine without a graphics card is useful too. With enough memory, it can store the state of conversations or run a small model whole.

A path is a way to run kernels on one or several kinds of hardware. The part of Trognon that serves a path is a backend ([ADR 0011](0011-a-stable-c-interface-hides-every-backend.md)).

## Decision

### Every machine can run every operation

A portable path covers the graphics cards of all vendors, and a path for the processor covers the machines that have none. An operation is part of Trognon only once it runs on both.

### A vendor's hardware also gets its own fast path

Where a path made for one vendor is faster than the portable one, Trognon has it. It comes in addition to the portable path and never replaces it.

## Consequences

A person can lend whatever machine they have. New hardware that the portable path covers works before anyone writes a fast path for it.

Each operation exists in several versions, which all have to stay correct ([ADR 0012](0012-every-variant-is-tested-against-the-reference.md)).
