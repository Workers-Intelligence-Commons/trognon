# 0050. Three ideas are enough to write a calculation

Status: not yet followed, 2026-12-25.

## Decision

Software must describe a calculation to Trognon as maths, with only three ideas:

- calculate on numbers, for example add, compare or take the exponential;
- read a number at a place in a table, and this place can itself be calculated;
- primitive recursion, which gives a value from the value before it, for a number of steps known before the recursion starts.

It must be possible to write the calculation of every model with them. The software must not say anything about kernels, which are the code that does the calculations on the hardware, about the order of the work or about where the numbers sit in the memory of the hardware. When a machine has several graphics cards, the software only says which one has which part.

Something can be added to these ideas only when all of this is true: it is maths, it cannot be written with what is already there, it has been published and known for long, it has exactly one answer for every input, and a real model needs it. A calculation that is only slow to do with the three ideas is made faster behind the interface, which is the functions that software calls.

## Consequences

A new model can be written without waiting for a new version of Trognon.

Every calculation ends, because the number of steps of a recursion is always known before it starts.

A large calculation, for example attention, takes several lines to write. The shortcuts of [ADR 0052](0052-shortcuts-are-a-separate-library-written-with-the-interface.md) make it shorter to write.
