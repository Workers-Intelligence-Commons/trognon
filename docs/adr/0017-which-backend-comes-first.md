# 0017. Which backend comes first?

Status: answered by [ADR 0028](0028-the-portable-path-comes-first-through-vulkan.md), 2026-12-22.

## Context

Trognon needs a portable path, a path for the processor and fast paths for each vendor ([ADR 0003](0003-trognon-runs-on-every-machine.md)). They cannot all be written at once. The first one will shape the interface and the generator, because they will be tried on it before any other.

If the portable path goes through Vulkan, its kernels cannot be compiled from OpenCL C with clang's `spirv64` target. OpenCL C is a language for writing kernels, and clang is a compiler that turns it into SPIR-V, the intermediate code Vulkan reads. For that target, the SPIR-V asks for the `Kernel` capability. Vulkan refuses it, because [its specification does not list that capability](https://docs.vulkan.org/spec/latest/appendices/spirvenv.html).

## Consequences

The first fast kernel waits for this answer. The specifications and the references do not.
