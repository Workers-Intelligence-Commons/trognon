# 0075. The description of a kernel says what it needs and what it gives

Status: not yet followed, 2027-01-01.

## Decision

A kernel is code that does a calculation on the hardware. It must be one folder, with the code, which a person writes by hand, and a description. The description says what the kernel needs, for example its tables, the sizes that it accepts and a number of threads. It says what the kernel gives, and the calculation, written with the three ideas of [ADR 0050](0050-three-ideas-are-enough-to-write-a-calculation.md). It does not say how the code does this calculation.

The part of Trognon that chooses the kernels puts the maths of a program in an abstract form, and takes the fastest kernels that give right results. It must not depend on a kind of hardware.

Adding this folder must be enough to add the kernel. Nothing else in Trognon can name a kernel. Two kernels can do the same calculation on the same hardware.

This record replaces [ADR 0072](0072-only-the-hardware-part-of-trognon-knows-how-a-kernel-runs.md), which kept what is needed to start the code out of the description.

## Consequences

People who write a kernel have one description to write. They also do not have to describe how the threads of the kernel work.

A new kind of hardware can add words to the descriptions, to say what its kernels need.

The description must be true, because Trognon trusts it. The tests of [ADR 0073](0073-a-solver-looks-for-the-cases-that-a-kernel-has-to-pass.md) check it.
