# 0054. Between two runs, only what the program asks for is kept

Status: not yet followed, 2026-12-25.

## Decision

A program is a calculation that software describes to Trognon. Trognon must keep a number from one run to the next only when the program says so.

Trognon must take the memory for these numbers when they are written. The software must not have to say in advance how many there will be. When there is not enough memory for a run, Trognon must say it before the run starts and before anything has changed.

The software can limit the memory that Trognon takes on each piece of hardware.

## Consequences

A service can keep what each person has said, and it uses memory only for what each one has said so far.

The software decides what to do when there is no memory left, for example wait, because Trognon does not know which person matters more.
