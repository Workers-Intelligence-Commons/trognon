# 0037. Every text carries the version of its language

Status: not yet followed, 2026-12-22.

## Context

Programs, schedules and kernels are texts that can be written outside Trognon ([ADR 0036](0036-a-program-says-what-it-wants-and-a-schedule-says-how.md)). They live apart from the library, so one of them can be older or newer than the library that reads it. The version of the library cannot tell which version of its language a text is written in.

A program describes a calculation, which does not change with the hardware. A schedule and the declaration of a kernel depend on how Trognon joins kernels, and this has to keep improving.

## Decision

Each program, each schedule and each declaration of a kernel says which version of its language it is written in. A kernel that is already compiled has a declaration too.

Trognon reads every version of the language of programs that it has ever published, and keeps its meaning. It makes no such promise for schedules and kernels.

Trognon refuses a text whose version it does not read, and says which version it found and which ones it reads. When a kernel written outside Trognon is refused, Trognon says so, and uses its own kernels if they do the operation.

The meaning of a published operation never changes. Another meaning takes another name.

An operation defined outside Trognon has a name that Trognon will never give to one of its own.

## Consequences

Any later version of Trognon can still read a program written for an earlier one. A program written for a later version is refused by an older one, instead of giving wrong results.

Each word added to the language of programs has to be kept forever, so the language has to stay small.

Whoever brings a kernel may have to revise it for a new version of Trognon. Until then, the calculation can be slower, or impossible when no other kernel does the operation.
