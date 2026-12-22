# 0011. A stable C interface hides every backend

Status: not yet followed, 2026-12-22. Its rule that the interface shows kernels as opaque handles is replaced by [ADR 0029](0029-the-interface-names-operations-and-never-kernels.md), under which the kernels of Trognon do not appear in it at all. Its handles for devices and buffers are replaced by [ADR 0039](0039-the-interface-prepares-runs-and-frees-a-program.md).

## Context

The programs that use Trognon can be written in any language, and nearly every language can call C. A backend is the part of Trognon that serves one kind of hardware or, for the portable path, many. Backends will be rewritten often, because speed is their purpose, and the programs that use them should not have to follow.

## Decision

The public interface of Trognon is in C, and it stays binary compatible, so a program that was compiled against it keeps working when Trognon changes.

The interface shows what Trognon manages, such as devices, kernels and buffers, only as opaque handles. A program cannot see what is behind them.

Each backend is a module that Trognon loads while the program runs. A backend can be replaced entirely without compiling the program again.

## Consequences

Any language that can call C can use Trognon, and a backend can change as much as speed requires.

What enters the interface is hard to take out, so each addition has to be weighed.
