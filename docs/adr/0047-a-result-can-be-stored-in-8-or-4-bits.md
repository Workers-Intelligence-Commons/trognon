# 0047. A result can be stored in 8 or 4 bits

Status: followed, 2026-12-23.

## Decision

A program can ask for a result in 8 or 4 bits. This replaces the last rule of [ADR 0044](0044-a-value-says-how-its-numbers-are-stored.md), which did not allow it. The other rules of that record stay.

Trognon must then store the nearest number that the format has. A number that is too large becomes the largest one of the format.

The lines that follow must use the stored number, and not the one from before. Trognon must never store a result in 8 or 4 bits when the program does not ask for it.

When numbers must be divided before they are stored, and multiplied after, the program says it with formulas.

## Consequences

A model that was trained with such numbers can be calculated in the same way.

What a model remembers of a text can take less memory.

When a result is almost in the middle between two numbers of the format, a very small error can change which one is stored. The accepted error has to allow both. So the tests see small mistakes less well there.
