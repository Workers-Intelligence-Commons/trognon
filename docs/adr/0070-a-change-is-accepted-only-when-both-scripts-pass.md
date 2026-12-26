# 0070. A change is accepted only when both scripts pass

Status: not yet followed, 2026-12-26.

## Decision

A change to Trognon must pass two scripts before it is accepted. `scripts/verify` runs the checks that need no graphics card, and `scripts/test` runs those that need one. No other test can replace them.

`scripts/test` must pass on every kind of hardware that Trognon supports. A check that did not run, for example because the machine does not have the hardware, has not passed.

The only exception is a check that waits for a part of Trognon that nobody has written yet. It does not stop a change, but the script must name it.

Nobody must change these two scripts, or the checks that they run, to let a mistake pass. [ADR 0045](0045-an-agent-tells-its-user-before-it-weakens-a-test.md) protects the scripts like the tests, so an agent must tell its user before it makes them catch fewer mistakes than before, or different ones.

## Consequences

When a change helps one kind of hardware and breaks another, the scripts can show it before the change is accepted.

The person who makes a change needs every kind of supported hardware, on their own machines or on those of someone else, before the change can be accepted.
