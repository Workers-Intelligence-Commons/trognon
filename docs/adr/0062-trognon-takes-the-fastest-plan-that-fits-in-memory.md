# 0062. Trognon takes the fastest plan that fits in memory

Status: not yet followed, 2026-12-25.

## Decision

A program is a calculation that software describes to Trognon, and a kernel is code that does a calculation on the hardware. A plan says which kernels do which parts of a program, which kernels are joined so that a result goes from one to the next without going through memory, and where each number sits. Trognon must take the plan with the smallest time among those that need no more memory than the limit. The software can give this limit. When it gives none, the limit is the memory that is free.

Trognon must look at the time and at the memory together from the start. It must not choose a plan and then discover that it does not fit.

The times must be measured on the machine that runs the program, the first time that it runs there. Trognon measures each part, and calculates the time of a plan from its parts. It must remember what it found, in memory or in a file, as the software asks.

## Consequences

The same library can make different choices on two machines.

The first run takes longer because of these measures, and the next ones start without them.

A part does not take exactly the same time alone and among others. So the plan that Trognon takes can be a little slower than the fastest one.
