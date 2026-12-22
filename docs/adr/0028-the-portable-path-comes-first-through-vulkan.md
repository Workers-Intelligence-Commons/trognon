# 0028. The portable path comes first, through Vulkan, and AMD's own path second

Status: not yet followed, 2026-12-22.

## Context

[ADR 0017](0017-which-backend-comes-first.md) asked which backend to write first. A kernel can reach a graphics card in two ways. One is Vulkan, an interface that the graphics cards of nearly all vendors support. The other is the vendor's own path, for example the one of AMD, which goes down to the machine code.

[ADR 0003](0003-trognon-runs-on-every-machine.md) requires a portable path whichever backend comes first, while a vendor's own path only comes in addition to it.

## Decision

The first backend is the portable path for graphics cards, and it goes through Vulkan.

The second backend is AMD's own path. Both are measured on the same hardware, so that they can be compared.

## Consequences

The first kernels can run on graphics cards of other vendors than AMD, for example NVIDIA and Intel.

Comparing the two backends shows whether going closer to the hardware gains speed on the same graphics card.

The interface and the generator take shape on Vulkan, so its limits may also become theirs until the second backend exists.

A measurement on one graphics card does not tell which kernel is the fastest on another one. When other programs use the card at the same time, they disturb the measurements, which have to be repeated.

A kernel that hangs can freeze the screen when the same card draws it.
