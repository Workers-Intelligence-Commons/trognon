# 0057. Some formats are for storing numbers and others for calculating

Status: not yet followed, 2026-12-25.

## Decision

A format is a way to write a real number in bits, and each format is of one of two kinds.

- Formats for storing, such as those of 8 or 4 bits. Reading one gives its exact number. The result of a calculation never has one of these formats by itself.
- Formats for calculating. These are real 32 and the two formats of 16 bits that models use, binary16 and bfloat16.

The result of a step must have the smallest format for calculating that contains every number of the formats that go in. When two formats fit and neither contains the other, the result has 32 bits.

Rounding a number to 8 or 4 bits changes the result. So it is maths, and Trognon must do it only when it is written in the program, which is the calculation that software describes to Trognon. When several numbers share a multiplier, the program also writes this multiplication as maths.

## Consequences

Nobody has to choose the format of a result, because it follows from what goes in.

A minor version can add a format ([ADR 0051](0051-only-a-major-version-can-break-something.md)), because the programs that exist do not change.

Programs can use the weights of a model in the format in which they are published, for example NVFP4, where 16 numbers of 4 bits share a multiplier. Such a program has more lines, because it writes the multiplications.
