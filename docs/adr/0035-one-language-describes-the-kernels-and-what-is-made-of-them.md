# 0035. One language describes the kernels and what is made of them

Status: followed, 2026-12-22.

## Context

Trognon joins kernels from what each of them declares, and writes the result in its assembly language ([ADR 0031](0031-kernels-are-composed-in-an-assembly-language-of-our-own.md)). The first code that did this used two more forms. Kernels were declared in the programming language of the generator, and the generator joined them in a form of its own, which repeated almost all of the assembly language. What it added is what joining needs to know, for example the piece a kernel needs and the piece it gives.

Whoever brings a kernel has to declare it too ([ADR 0032](0032-a-kernel-declares-the-operations-it-covers.md)). With these forms, they would have had to write code inside Trognon.

A kernel serves many sizes, for example rows of different widths or different numbers of attention heads. A declaration that held the numbers of one case would have to be written again for each.

## Decision

The assembly language is the only form that describes how kernels run and how they are joined. The code inside a kernel keeps its own language. A kernel is declared in the assembly language, and two compositions joined give another composition in it. What Trognon has to know to join a kernel is part of the language.

A declaration is written once for all the sizes that its kernel suits. It names the sizes that change from one use to another, and their numbers are kept apart from it, for each use of the kernel.

What a program wants calculated is described separately, by its operations, and names no kernel ([ADR 0029](0029-the-interface-names-operations-and-never-kernels.md)).

## Consequences

A kernel for an operation that Trognon already knows can be declared without changing the generator.

A person can read any composition that Trognon writes, change it and give it back to Trognon.

When a new kernel needs to say something that the language cannot, the language has to grow.

Trognon has to calculate with sizes when it reads a declaration, and to leave out a kernel whose sizes do not suit an operation.
