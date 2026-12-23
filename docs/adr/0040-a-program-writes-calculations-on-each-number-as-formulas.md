# 0040. A program writes calculations on each number as formulas

Status: followed, 2026-12-22. [ADR 0042](0042-a-program-can-choose-what-it-reads.md) lets a formula also read chosen places and use the sum of a row.

## Decision

A program must write a calculation on each number as a formula, for example `y = x / (1 + exp(-x))`. When an operation only reads a value, a formula can take the place of this value.

A formula can read only a part of each row of a value. If a value has a single row, this row is used for every row of the result. If it has a single number in each row, this number is used for the whole row.

Formulas can add, subtract, multiply and divide. The language must have another function only when these signs and the other functions cannot give its result precisely enough.

Nobody has to write a kernel for a formula. Trognon must make this kernel, join it to others by the same rules, and measure it like any other part.

All formulas have the same reference. One rule gives the accepted error of each formula, from its numbers, its signs and its functions.

## Consequences

When a formula can write a new calculation of a model, Trognon does not have to change.

Programs are longer, because they write these calculations themselves.

Each function of the language has to be kept forever ([ADR 0037](0037-every-text-says-which-version-of-its-language-it-uses.md)).
