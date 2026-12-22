# 0036. A program says what it wants and a schedule says how

Status: not yet followed, 2026-12-22. Its rule that a kernel is written by hand is replaced, for formulas, by [ADR 0040](0040-a-program-writes-calculations-on-each-number-as-formulas.md).

## Context

A calculation goes through several descriptions before it runs, and people have to know which one to write. Someone who uses Trognon wants a result and does not want to know the graphics card. Someone who writes a kernel knows one kind of hardware, and does not know which calculations will use it.

The inputs and the results are not enough to describe a calculation. For example, an addition and a multiplication can take the same inputs and give a result of the same size.

A result that can be seen from outside Trognon has to be written in memory. Any other result may stay inside a kernel, which can be faster.

The first code of Trognon holds a fixed list of operations. Whoever adds one has to change the generator.

## Decision

Trognon describes a calculation at three levels, and each has one name.

- A **program** says which values it gives, which operations it applies and which results it wants. It has no loop and no condition, and says nothing of kernels, of order or of memory.
- A **schedule** says which parts of the kernels run, in which order, and where each value sits. Trognon writes it, and a person can write one too. Earlier records call it a composition, and call its language the assembly language.
- A **kernel** is the calculation itself, written by hand for one kind of hardware or several.

In earlier records, a program is the software that uses Trognon. That software can still bring its own kernels and schedules ([ADR 0032](0032-a-kernel-declares-the-operations-it-covers.md)), but it gives them apart from the program.

A program reaches Trognon as text, through the C interface ([ADR 0011](0011-a-stable-c-interface-hides-every-backend.md)). Trognon reads it when it prepares the calculation, and never while the calculation runs.

Trognon gives back only the results that the program wants. A state kept from one run to the next counts as one of them.

Each operation is described once, with its inputs, its results and their sizes, for all the kernels that do it. The generator holds no list of operations.

## Consequences

Someone who uses Trognon does not have to know schedules or kernels.

Trognon does not have to write a value that the program did not ask for. To look at a value in the middle of a calculation, a program has to want it, and this can make the calculation slower.

When the next step depends on a result, for example to stop at the end of a sentence, the software that uses Trognon takes that decision between two runs.
