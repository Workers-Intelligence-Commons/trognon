# 0059. A kernel is a folder with its code and its description

Status: superseded by [ADR 0072](0072-only-the-hardware-part-of-trognon-knows-how-a-kernel-runs.md), 2026-12-30.

## Decision

A kernel does a calculation on the hardware, and it must be one folder. It holds the code, which a person writes by hand, and a description in two parts:

- what the kernel calculates, written with the three ideas of [ADR 0050](0050-three-ideas-are-enough-to-write-a-calculation.md);
- how the kernel calculates it: how the threads share the work, what each thread reads and holds, and which sizes the kernel accepts.

Adding this folder must be enough to add the kernel. Nothing else in Trognon can name a kernel.

Two kernels can do the same calculation on the same hardware.

## Consequences

People can think only about speed when they write the code of a kernel, because they do not have to change the rest of Trognon.

The description must be true, because Trognon trusts it. The tests of [ADR 0066](0066-kernels-are-tested-before-they-are-given-out.md) check it.

Descriptions are written in a language of their own. When this language cannot say something that a kernel needs, people have to extend it.
