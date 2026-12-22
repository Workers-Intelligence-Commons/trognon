# 0027. A kernel is compiled once, kept, and can be passed on

Status: not yet followed, 2026-12-22.

## Context

Making the kernels of a model takes time ([ADR 0026](0026-kernels-are-compiled-before-the-model-runs.md)), and the result is the same each time the same kernels are made for the same kind of hardware ([ADR 0020](0020-anyone-can-rebuild-an-artifact.md)). Making them again at each start would waste that time, on one machine and across all the machines that need the same ones.

## Decision

### A machine never compiles the same kernel twice

Trognon keeps each compiled kernel on the machine and uses it again at the next start. It compiles again only when something that changes the result has changed, such as the source code, the tools or the hardware.

### A compiled kernel can be passed on

What Trognon keeps is an artifact like any other, named by its hash ([ADR 0019](0019-every-artifact-is-named-by-its-hash.md)). It can be copied to another machine that can run it, and used there without compiling. It holds nothing about the person or the machine that made it.

## Consequences

Only the first start of a model waits for its kernels to be compiled, and not even that one when somebody passes them on.

A kernel made by someone else does not carry the project's signature, unless the project gives it out ([ADR 0014](0014-every-artifact-given-out-is-signed.md)). The program that receives it decides whether to trust it, and can make the same kernel itself to compare the hashes.

The machine code that a driver makes and keeps is often tied to one machine, so it may not be possible to pass it on.
