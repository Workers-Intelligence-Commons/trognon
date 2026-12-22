# 0041. Software can add its own operations and kernels

Status: followed, 2026-12-22.

## Context

People who experiment can need calculations that Trognon does not have. [ADR 0032](0032-a-kernel-declares-the-operations-it-covers.md) lets the software that uses Trognon bring its own kernel, but the interface of [ADR 0039](0039-the-interface-prepares-runs-and-frees-a-program.md) has no function that takes one.

Trognon judges its own kernels against a reference ([ADR 0022](0022-the-specification-gives-the-result-and-tests-judge-every-kernel-against-it.md)). It has none for an operation defined outside it. If it asked for a reference and an accepted error, each new idea would need more work before it could be tried.

## Decision

The interface has a fourth function, which adds one operation or one kernel from its text. The text has the same form as those of Trognon. Every program that the process prepares afterwards can use it, and a program that is already prepared does not change. What was added cannot be replaced or taken out, unless the compiler refuses it.

A kernel can do an operation of Trognon or one that was added before. Trognon joins and measures it like its own kernels.

Trognon does not ask for a reference and does not check the results. Whoever writes the kernel answers for them.

A kernel from outside can have the same name as a kernel of Trognon, because nobody outside can see those names.

When the text of an operation or of a kernel is wrong, or when the code of a kernel does not compile, Trognon says so and gives the lines of this text. It then goes on without this kernel, and uses its own when they do the operation.

## Consequences

A laboratory can try a new operation without changing Trognon.

A wrong kernel can give wrong results without any warning. When it does an operation of Trognon, it can be chosen in place of a correct one, for all the software in the process.

A wrong kernel can also write in the memory of the other programs that share the card with it, or never end.

Software cannot add its own schedules yet, nor kernels that are already compiled or that do several operations.
