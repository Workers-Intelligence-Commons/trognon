# 0043. The memory of what a model has read has a fixed size

Status: followed, 2026-12-22.

## Decision

A model can keep numbers about the text that it has read. The program must give them enough room for the longest text that it accepts. This size must not change.

At each run, the software must say where the numbers of the new text go, and how many places can be read for each part of the new text. In the operations that receive this count, the numbers in the other places must never change a result.

When an operation changes a value, the lines that follow use the changed numbers under the same name.

## Consequences

A program that is prepared once can be used for texts of any length up to the limit, if each run brings the same amount of new text. For another amount, people need another program. Both programs can use the same memory ([ADR 0039](0039-the-interface-prepares-runs-and-frees-a-program.md)).

This memory is taken from the start, even when the text stays short.

To keep all of a text that is longer than the limit, people need another program with more room.

The software counts how much text was read. If this count is wrong, the results can be wrong, and nothing says so. If the software gives a place that is not below its limit, a kernel can write outside this memory ([ADR 0042](0042-a-program-can-choose-what-it-reads.md)).
