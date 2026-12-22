# 0043. The context is a value whose size does not change

Status: followed, 2026-12-22.

## Context

A model that writes a text can keep numbers for each token it has read, which is a piece of text, and read some of them again for each new token. These numbers are its context, and they grow with the text.

The sizes in a program are fixed ([ADR 0036](0036-a-program-says-what-it-wants-and-a-schedule-says-how.md)), and Trognon chooses the kernels for these sizes before the program first runs. If the context had another size at each token, a program would have to be prepared again for each of them.

## Decision

A program gives the context enough room for the longest text it accepts, and this size does not change.

At each run, the software says where the numbers of the new tokens go in the context, and how many of its places each token can read. In the operations that take this count, what the other places hold never changes a result.

When an operation changes a value, the name of this value stands for the changed numbers in the lines that follow.

## Consequences

A program prepared once serves for texts of any length up to the limit, as long as each run brings the same number of new tokens. Another number of new tokens needs another program, which can share the same context ([ADR 0039](0039-the-interface-prepares-runs-and-frees-a-program.md)).

The memory for the longest text is taken from the start, even when the text stays short.

To keep every token of a text longer than the limit, the software needs another program with a larger context.

The software keeps count of the tokens in the context. If it gives a wrong count, the results can be wrong without any warning. If it gives a place that is not below its limit, a kernel can write outside the context ([ADR 0042](0042-a-program-can-choose-what-it-reads.md)).
