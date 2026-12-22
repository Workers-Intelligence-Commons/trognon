# 0040. A program writes calculations on each number as formulas

Status: followed, 2026-12-22. [ADR 0042](0042-a-program-can-choose-what-it-reads.md) lets a formula also read chosen places and use the sum of a row.

## Context

Between its heavy operations, a model applies light calculations to each number, for example an activation function, a gate, or a sum of two values. They differ from one model to the next, and new ones appear often.

With an operation of Trognon for each of them, the interface would have many operations, while it has to offer few ([ADR 0029](0029-the-interface-names-operations-and-never-kernels.md)). Each one would also need its kernel, and a new model could not run until someone had written it.

Each number of the result depends only on the numbers at the same place, so such a calculation can run inside the kernel that comes before or after it. The values that pass between them then do not go through memory.

## Decision

A program writes a calculation on each number as a formula, for example `y = x / (1 + exp(-x))`. A formula can also stand in place of a value that an operation only reads. It can read a part of each row of a value instead of the whole row. When a value has a single row, this row serves for every row of the result, and when it has a single number in each row, this number serves for the whole row.

The language of formulas has the four signs of arithmetic, and only the functions that these signs and the other functions cannot give precisely enough.

Nobody has to write a kernel for a formula. Trognon makes this kernel, joins it to others by the same rules, and measures the result like any other part.

All formulas share one reference, and one rule gives the accepted error of each. This error follows from the numbers and from the signs and functions of the formula.

## Consequences

A model with a new activation function runs without any change in Trognon when a formula can write this function.

A program is longer, because it writes the usual activation functions itself.

Each function added to the language has to be kept forever ([ADR 0037](0037-every-text-carries-the-version-of-its-language.md)).
