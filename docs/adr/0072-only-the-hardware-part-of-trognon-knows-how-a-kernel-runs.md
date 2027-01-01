# 0072. Only the hardware part of Trognon knows how a kernel runs

Status: superseded by [ADR 0075](0075-the-description-of-a-kernel-says-what-it-needs-and-what-it-gives.md), 2027-01-01.

## Decision

A kernel is code that does a calculation on the hardware. It must be one folder, with the code, which a person writes by hand, and a description of what it calculates. The description says which tables the kernel takes and gives, their sizes, the format of their numbers, which sizes it accepts, and the calculation, written with the three ideas of [ADR 0050](0050-three-ideas-are-enough-to-write-a-calculation.md).

The description must say nothing about the hardware or about how the work is done. What is needed to start the code, for example a number of threads, is also in the folder. Only the part of Trognon that runs this kind of hardware can read it.

The rest of Trognon puts the maths of a program in an abstract form, and chooses the fastest kernels that give right results. It must not depend on a kind of hardware.

Adding this folder must be enough to add the kernel. Nothing else in Trognon can name a kernel. Two kernels can do the same calculation on the same hardware.

This record replaces [ADR 0059](0059-a-kernel-is-a-folder-with-its-code-and-its-description.md).

## Consequences

People who write a kernel do not have to describe how its threads work, and a new kind of hardware does not change the language of the descriptions.

The description must be true, because Trognon trusts it. The tests of [ADR 0073](0073-a-solver-looks-for-the-cases-that-a-kernel-has-to-pass.md) check it.
