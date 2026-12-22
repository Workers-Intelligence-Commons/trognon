# 0031. Kernels are composed in an assembly language of our own

Status: not yet followed, 2026-12-22. When its compositions are measured, and how many of them, is decided by [ADR 0034](0034-every-variant-is-measured-before-a-model-first-runs.md).

## Context

Two kernels that are ready, such as a matrix product and linear attention, can be faster as one, because the result of the first no longer goes through memory. Writing that third kernel by hand for each pair would bring back the many kernels that Trognon avoids.

How fast a combination runs depends on where each value is kept and on when each part is calculated. An assembly language gives this control over a processor, because the program says which instruction runs, and in which register each value sits.

## Decision

Trognon has its own assembly language, and its instructions are the kernels. A composition written in it says which calculations run and in which order, where each value is placed, and which results must be present in which place at the end.

Each kernel declares which piece of its inputs it needs for each piece of its results, so that kernels can be joined whenever their pieces match. This holds for every kernel, heavy ones and reductions included.

Trognon writes these compositions by itself from the operations that a program describes. A person can also write one, in the same language.

Nobody has to write a kernel in order to join others. A composition aims to be as fast as a kernel written by hand for the same work. When a kernel written by hand is measurably faster, the language or the way Trognon uses it has something to improve.

## Consequences

Joining kernels is not always faster, so the compositions of the same calculation are measured on each machine like other variants ([ADR 0010](0010-each-machine-measures-and-keeps-the-fastest-variant.md)). They are known only once a model is given, so it is still open when they are measured, and how many of them.

The best speed, which [ADR 0030](0030-more-ceremony-is-accepted-for-fewer-kernels-and-more-speed.md) aims for, can only mean the fastest of what Trognon can build and measure. No measurement shows that nothing faster exists.

This language and the rules that join kernels become the hardest part of the generator. These rules are proved ([ADR 0024](0024-the-generator-applies-only-rewrites-proved-with-verus.md)). A false declaration would still give wrong results, so kernels are tested joined as well as alone.

A composition names kernels, and the stable interface makes no promise about them ([ADR 0029](0029-the-interface-names-operations-and-never-kernels.md)). So a composition written outside Trognon may have to be revised when those kernels change.
