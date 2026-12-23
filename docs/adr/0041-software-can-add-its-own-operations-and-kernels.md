# 0041. Software can add its own operations and kernels

Status: followed, 2026-12-22.

## Decision

The interface has a fourth function. It adds one operation or one kernel from its text. The text has the same form as those of Trognon. All programs that are prepared after this can use it. The programs that are already prepared do not change. Nobody can replace or remove what was added, unless the compiler refuses it.

A kernel can do an operation of Trognon, or one that was added before. Trognon must join it and measure it like its own kernels.

Trognon does not ask for a reference and does not check the results. The people who write the kernel are responsible for them.

A kernel from outside can have the same name as a kernel of Trognon, because nobody outside can see those names.

If the text of an operation or of a kernel is wrong, or if the code of a kernel does not compile, Trognon must say so and give the lines of this text. It must then continue without this kernel, and use its own if they do the operation.

## Consequences

People can try a new operation without changing Trognon.

A wrong kernel can give wrong results, and nothing says so. If it does an operation of Trognon, it can be chosen instead of a correct one, for all the software that runs in the same process.

A wrong kernel can also write in the memory of other software that uses the graphics card, or never end.

Software cannot yet add its own schedules, or kernels that are already compiled or that do several operations.
