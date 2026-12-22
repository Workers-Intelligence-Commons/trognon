# 0042. A program can choose what it reads

Status: followed, 2026-12-22.

## Context

Some recent models do not apply all their weights to each token, which is a piece of text. A layer can hold hundreds of small blocks, called experts, and calculate only a few of them for each token. Another layer can read only some of the earlier tokens instead of all of them. In both cases, the model gives a score to each candidate and keeps those with the best scores.

A program could not say this. Its values held only decimal numbers, a formula could not read at places that the program calculates ([ADR 0040](0040-a-program-writes-calculations-on-each-number-as-formulas.md)), and no operation made a choice.

One operation for a whole block of experts would be shorter to write. But experts do not calculate the same thing in every model, so a new model could need a new operation and its kernel.

## Decision

A value of a program can hold whole numbers, which say places in other values. Such a value has a limit, and all its numbers are below it. The program says the limit of a value that the software gives, and an operation says the limit of a value that it calculates.

A program can take the places of the largest numbers of each row. When equal numbers compete for the last places, the first ones in the row win.

A formula can read the numbers at chosen places of a row. It can also use the sum of a row.

An operation that chooses, or that uses what was chosen, does a single step of the calculation. The rest of a block of experts is written with formulas and other operations.

Trognon refuses a program in which a whole number below its limit could say a place outside the value that is read. The numbers that the software gives have to respect their limit, and Trognon does not check them.

## Consequences

A model whose experts calculate something else runs without a new kernel when formulas and the existing operations can write it.

A program that chooses has more lines than with one operation for the whole block. Its speed then depends on how well Trognon joins these operations.

If the software gives a whole number that is not below its limit, a kernel can read or write outside the value.

To read only some of the earlier tokens, a program also needs a context, which [ADR 0043](0043-the-context-is-a-value-whose-size-does-not-change.md) describes.
