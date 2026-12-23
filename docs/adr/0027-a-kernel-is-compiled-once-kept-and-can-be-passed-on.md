# 0027. A kernel is compiled once, kept, and can be passed on

Status: not yet followed, 2026-12-22.

## Decision

### A machine never compiles the same kernel twice

Trognon must keep each compiled kernel on the machine and use it again at the next start. It must compile it again only when something that changes the result has changed, such as the source code, the tools or the hardware.

### A compiled kernel can be passed on

It must be possible to copy a compiled kernel to another machine that can run it, and to use it there without compiling. Its name is calculated from its content ([ADR 0019](0019-the-name-of-a-compiled-file-is-calculated-from-its-content.md)). It must not contain anything about the person or the machine that made it.

## Consequences

Only the first start of a model waits for its kernels to be compiled. When people pass the kernels on, not even this start has to wait.

A kernel made by someone else does not have the signature of the project, unless the project gives it out ([ADR 0014](0014-every-compiled-file-that-the-project-gives-out-is-signed.md)). The software that receives it decides whether to trust it. It can also make the same kernel itself and compare the two names.

The driver also makes and keeps files. They often work on one machine only, so it may not be possible to pass them on.
