# 0015. Which language is the generator written in?

Status: answered by [ADR 0025](0025-the-generator-is-written-in-rust.md), 2026-12-22.

## Context

The generator joins cores to their prologues and epilogues and writes the kernels ([ADR 0008](0008-people-write-cores-and-the-generator-writes-the-mixes.md)). It applies only rewrites proved in Lean ([ADR 0006](0006-the-generator-applies-only-proved-rewrites.md)), so its language decides how closely the proofs can be tied to its code.

C macros can do the job for a few combinations, but they become unreadable when there are many.

## Consequences

The generator cannot be started before this is answered.
