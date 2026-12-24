# 0037. Every text says which version of its language it uses

Status: not yet followed, 2026-12-22. Its rules on the versions of a text are replaced, for programs, by [ADR 0049](0049-software-builds-a-program-with-functions.md).

## Decision

Each program, each schedule and each kernel must say which version of its language it uses. This is also true for a kernel that is already compiled.

Trognon must read every version of the language of programs that it has ever published, and keep its meaning. It does not promise this for schedules and kernels.

Trognon must refuse a text when it does not know its version. It must say which version it found and which ones it can read. When it refuses a kernel written outside Trognon, it must say so, and use its own kernels if they do the operation.

The meaning of a published operation must never change. A new meaning needs a new name.

An operation made outside Trognon must have a name that Trognon will never give to one of its own.

## Consequences

Every later version of Trognon can read a program written for an earlier one. An earlier version refuses a program written for a later one, and does not give wrong results.

Each word of the language of programs has to be kept forever. So the language has to stay small.

People who bring a kernel may have to change it for a new version of Trognon. Until then, the calculation can be slower. It is impossible if no other kernel does the operation.
