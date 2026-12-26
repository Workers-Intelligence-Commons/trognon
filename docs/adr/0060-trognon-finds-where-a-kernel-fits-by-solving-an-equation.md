# 0060. Trognon finds where a kernel fits by solving an equation

Status: not yet followed, 2026-12-25.

## Decision

A program is a calculation that software describes to Trognon, and a kernel is code that does a calculation on the hardware from the tables that it reads. A kernel fits a part of a program when, for some choice of these tables, its maths are equal to those of this part, for every index and with exact numbers. This is an equation whose unknowns are the tables, and Trognon must look for them by itself.

To find them, Trognon can write the maths in other equal ways. These other ways must serve only to recognize the part. What runs must be what the person wrote, or a kernel that fits it. There is one exception: a constant that multiplies or divides a sum can move inside it, onto each term, or back out.

Trognon must keep every way that it finds to calculate a part, because only measured times can say which one is the fastest ([ADR 0062](0062-trognon-takes-the-fastest-plan-that-fits-in-memory.md)).

## Consequences

People can write the same maths in different ways and still get the same kernel.

A kernel can miss a part that it could do, when Trognon does not find that the two are equal. The part is then slower, and its result stays right.

This search has to have a limit, because a program with too many equal ways could keep the preparation from ending.
