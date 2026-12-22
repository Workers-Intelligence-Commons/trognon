# 0018. Which reductions are fused automatically, and how?

Status: answered by [ADR 0031](0031-kernels-are-composed-in-an-assembly-language-of-our-own.md), 2026-12-22.

## Context

Trognon fuses operations on each element by itself ([ADR 0009](0009-fusion-is-automatic.md)). A reduction, such as the sum of a row or a softmax, is harder to fuse, because each of its results depends on many elements that different threads may hold. So the rule for operations on each element does not extend to reductions, which may have to be treated case by case.

## Consequences

Until this is answered, Trognon never fuses a reduction into another kernel by itself. It can still be a core, and the operations on each element that follow it join its kernel under the rule of [ADR 0009](0009-fusion-is-automatic.md).
