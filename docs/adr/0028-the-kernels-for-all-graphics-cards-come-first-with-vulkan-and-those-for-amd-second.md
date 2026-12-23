# 0028. The kernels for all graphics cards come first, with Vulkan, and those for AMD second

Status: not yet followed, 2026-12-22.

## Decision

The first kernels must run on the graphics cards of all vendors. They must use Vulkan.

The second ones must be made for AMD graphics cards only, without Vulkan. Both must be measured on the same hardware, to compare them.

## Consequences

The first kernels can also run on the graphics cards of NVIDIA and Intel.

The comparison shows if a kernel is faster on the same graphics card when it does not use Vulkan.

The interface is first made for Vulkan. So it may have the limits of Vulkan until the kernels for AMD exist.

A measurement on one graphics card does not say which kernel is the fastest on another one. Other software that uses the card disturbs the measurements. They then have to be made again.

If a kernel never ends, the screen can freeze.
