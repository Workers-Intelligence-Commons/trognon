# 0055. Trognon is one header and one library

Status: not yet followed, 2026-12-25.

## Decision

What the project gives to people must be a C header and a library, static or dynamic. The shortcuts of [ADR 0052](0052-shortcuts-are-a-separate-library-written-with-the-interface.md) come beside them, and nobody has to take them. The kernels, which are the code that does the calculations on the hardware, must be inside the library.

The library must need nothing that people have to install, except what comes with their system and with the driver of their hardware. It must not start a program or a service. It must write a file only where the software asks for it, and print nothing by itself.

Trognon does only the calculation that it is asked for, so the software that uses it has to share the work between graphics cards and between machines.

## Consequences

Any language that can call C can use Trognon. An engine that serves models to many people can be built on top of it.

The project has to write by itself what others take from existing libraries.
