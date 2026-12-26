# 0053. A mistake is an error, given as early as possible

Status: not yet followed, 2026-12-25.

## Decision

A program is a calculation that software describes to Trognon. Trognon must refuse a program before it runs when the mistake can already be seen. The error must say where the mistake is in the code that describes the program.

Reading outside a table is a mistake. When the place is known only while the calculation runs, the run must fail, and the error must give the place and the size of the table. When a condition chooses between two values, the value that is not chosen is not calculated, so it cannot make the run fail.

After an error, the program and its memory can be used again at once. Only the numbers that the failed run was writing are unknown, until they are written again. The runs that had already started and that need these numbers must fail with the same error.

Dividing by zero is not a mistake. Its result is the one that the standard IEEE 754 gives, for example infinity for 1 / 0.

## Consequences

People find a mistake where it happens, and not later in a result that makes no sense.

Trognon has to check a place on the hardware when it cannot prove in advance that the place is inside the table. This check can cost time.
