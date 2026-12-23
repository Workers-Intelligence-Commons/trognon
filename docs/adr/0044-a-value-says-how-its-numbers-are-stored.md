# 0044. A value says how its numbers are stored

Status: followed, 2026-12-22. Its rule that a result is never in 8 or 4 bits is replaced by [ADR 0047](0047-a-result-can-be-stored-in-8-or-4-bits.md).

## Decision

The value that a program gives must say how its numbers are stored. The operations must stay the same, however the numbers are stored.

An operation that takes numbers of 16 bits can also read numbers of 8 or 4 bits. Some numbers next to each other can share one multiplier, which must be a power of two. Trognon multiplies each of them by it and gives the kernel a number of 16 bits. This number is exact, unless it is too large or too small for 16 bits. The result and the accepted error are those of the same operation on these numbers.

Trognon must use the formats of a published standard. It can then read the weights of published models without changing their numbers.

An operation must never give a result in 8 or 4 bits.

## Consequences

Nobody has to write a new kernel to read a new format, if one of the kernels can read it.

Some kernels can only read numbers of 16 bits. For smaller numbers, Trognon chooses one of the others, which can be slower.

If the weights of a model are stored in another way, people may have to arrange them again, or the language may need a new word.

Results in 8 or 4 bits could be useful for training, and for what a model remembers of a text. This record does not allow them yet.
