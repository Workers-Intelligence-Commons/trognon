# 0076. Trognon changes the code of a kernel only where its author leaves a place

Status: not yet followed, 2027-01-01.

## Decision

A kernel is code that a person writes to do a calculation on the hardware. Trognon must send this code to the hardware as its author wrote it, unless the author leaves a place to fill. It must not read the code to learn what the kernel calculates, because everything that it knows about the calculation must come from the description of the kernel ([ADR 0075](0075-the-description-of-a-kernel-says-what-it-needs-and-what-it-gives.md)).

The author can leave a place in the code for the calculation that comes after the kernel. This place receives each number of the result, so the next calculation can use the number without reading it from memory. Trognon can read the code to find this place and fill it, but it must not change the calculation that the author wrote around it. When the author leaves no place, the kernel must still work, and its result goes through memory.

Every calculation that Trognon puts in this place must be made of pieces of code that a person wrote. Trognon itself only says which pieces run, in which order, with which numbers, how many times and under which condition. The same rule holds for a calculation that no kernel does.

This record replaces [ADR 0061](0061-only-the-code-of-a-kernel-knows-the-code-of-a-kernel.md), which let nothing in Trognon complete the code of a kernel.

## Consequences

People can change everything inside a kernel, as long as its description stays true.

A kernel and the calculation after it can take less time together when the author leaves this place, because the result does not have to be written to memory and read again.

Trognon does not have to learn how to write fast code for each new kind of hardware, because people write the pieces.
