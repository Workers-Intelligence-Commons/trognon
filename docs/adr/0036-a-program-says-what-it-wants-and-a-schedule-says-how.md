# 0036. A program says what it wants and a schedule says how

Status: not yet followed, 2026-12-22. Its rule that a kernel is written by hand is replaced, for formulas, by [ADR 0040](0040-a-program-writes-calculations-on-each-number-as-formulas.md). Its rules that software gives a program as a text and that Trognon reads this text are replaced by [ADR 0049](0049-software-builds-a-program-with-functions.md).

## Decision

Trognon must describe a calculation in three ways, and each one has one name.

- A **program** says which values it gives, which operations it uses and which results it wants. It must not have a loop or a condition. It must not say anything about kernels, order or memory.
- A **schedule** says which parts of the kernels run, in which order, and where each value is. Trognon writes it, and a person can write one too.
- A **kernel** does the calculation. A person writes it by hand, for one kind of hardware or several.

The software that uses Trognon gives a program as a text, through the C interface ([ADR 0011](0011-the-c-interface-stays-the-same-when-the-code-for-the-hardware-changes.md)). Trognon must read it when it prepares the calculation, and never while the calculation runs. The software can also bring its own kernels and schedules ([ADR 0032](0032-a-kernel-says-which-operations-it-does.md)), but it must give them separately.

Trognon gives back only the results that the program wants. If a value is kept for the next run, it is one of these results.

Each operation must be described once, with its inputs, its results and their sizes, for all the kernels that do it. The code that writes and joins kernels must not have a list of operations.

## Consequences

People who use Trognon do not have to know schedules or kernels.

Trognon does not have to write a value that the program did not ask for. If people want to see a value in the middle of a calculation, the program has to ask for it. The calculation can then be slower.

Sometimes the next step depends on a result, for example to stop at the end of a sentence. The software then decides between two runs.
