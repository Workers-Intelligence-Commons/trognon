# 0064. A long calculation is cut and never refused

Status: not yet followed, 2026-12-25.

## Decision

Trognon must never refuse a calculation because it is long. It must cut it into pieces and send them to the hardware one after the other. Cutting a calculation must not change its result.

Each piece must stay under the limit of the machine, because a system can stop a calculation that keeps the hardware busy for too long. When the hardware also shows a screen, the pieces must be short enough for the screen to stay usable. When the machine has no limit, Trognon has nothing to cut for this reason.

## Consequences

A kernel is code written to do a calculation fast. A large calculation without a kernel takes more time, but it does not block the machine.

Trognon has to know how long a piece takes before it sends a large one.
