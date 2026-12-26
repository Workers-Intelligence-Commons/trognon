# 0068. How do people add a kernel without building Trognon again?

Status: answered by [ADR 0069](0069-software-can-give-its-own-kernels-to-trognon.md), 2026-12-26.

## Consequences

A kernel is code that does a calculation on the hardware. Until this question has an answer, people who want to add their own kernel have to add its folder and build the library again, and software cannot add a kernel while it runs.
