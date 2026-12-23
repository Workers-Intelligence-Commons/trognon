# 0018. Which sums can Trognon join to another kernel by itself?

Status: answered by [ADR 0031](0031-trognon-joins-kernels-with-a-language-of-its-own.md), 2026-12-22.

## Consequences

Before there is an answer, when a calculation makes one number from many, such as a sum, Trognon must not join it to another kernel by itself. It can still be the heavy calculation of a kernel. The calculations on each number that follow it must then join it ([ADR 0009](0009-trognon-joins-operations-by-itself.md)).
