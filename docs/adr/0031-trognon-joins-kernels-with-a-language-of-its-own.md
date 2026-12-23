# 0031. Trognon joins kernels with a language of its own

Status: not yet followed, 2026-12-22. When schedules are measured, and how many of them, is decided by [ADR 0038](0038-parts-are-measured-and-the-best-whole-is-calculated.md).

## Decision

Trognon must have its own language to join kernels. A text in this language is a schedule. It says which kernels run, in which order, where each value is, and which results must be where at the end.

A kernel must say everything that it reads and everything that it writes. For each piece of its results, it must say which piece of its inputs it needs. Trognon can then join two kernels when their pieces match. This rule is for all kernels, also for heavy calculations. Trognon must refuse a kernel that does not say all of this, whoever wrote it.

Trognon must write the schedules by itself, from the operations of a program. A person can also write one, in the same language.

Nobody has to write a kernel to join others. A schedule should be as fast as a kernel written by hand for the same work. If a measurement shows that the kernel written by hand is faster, the language or the way Trognon uses it must be improved.

## Consequences

Joined kernels are not always faster. So each machine measures them, joined and not joined.

The best speed of [ADR 0030](0030-a-kernel-can-take-longer-to-write-for-fewer-kernels-or-more-speed.md) is the fastest that Trognon can build and measure. No measurement can show that nothing faster exists.

The rules that join kernels are hard to write. Proofs check them ([ADR 0024](0024-trognon-changes-a-calculation-only-when-verus-has-checked-the-proof.md)). If a kernel says something false about itself, the results can still be wrong. So kernels are tested joined and alone.

A schedule names kernels, and these can change at any time ([ADR 0029](0029-the-interface-names-operations-and-never-kernels.md)). So people who write a schedule may have to change it when the kernels change.
