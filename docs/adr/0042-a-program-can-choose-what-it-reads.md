# 0042. A program can choose what it reads

Status: followed, 2026-12-22.

## Decision

A value of a program can contain whole numbers that say places in other values. Such a value must have a limit, and all its numbers must be below this limit. The program says the limit of a value that the software gives. An operation says the limit of a value that it calculates.

A program can ask for the places of the largest numbers of each row. If two numbers are equal, the first one in the row is chosen first.

A formula can read the numbers at chosen places of a row. It can also use the sum of a row.

An operation that chooses, or that uses what was chosen, must do only one step of the calculation. The program must write the other steps with formulas and other operations.

Trognon must refuse a program when a whole number below its limit could say a place outside the value that is read. The numbers that the software gives must be below their limit. Trognon does not check them.

## Consequences

When formulas and the existing operations can write a new model, it runs without a new kernel.

A program that chooses has more lines than one operation that does everything. Its speed depends on how well Trognon joins these operations.

If the software gives a number that is not below its limit, a kernel can read or write outside the value.
