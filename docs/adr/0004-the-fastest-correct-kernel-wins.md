# 0004. The fastest correct kernel wins, however it is written

Status: not yet followed, 2026-12-22. Its rule that several kernels can do the same operation on the same hardware is replaced by [ADR 0048](0048-an-operation-has-one-kernel-and-its-settings-do-the-rest.md).

## Decision

People write the heavy calculation of each kernel by hand ([ADR 0008](0008-people-write-the-heavy-calculations-and-trognon-joins-them.md)). They choose how to write it. Their goal is the best speed that the hardware can give.

A kernel must be correct and fast to stay in Trognon.

### Correct

A kernel must do what the formula of its operation says. It must give the same result as the reference, within the accepted error ([ADR 0012](0012-every-kernel-is-compared-with-the-reference.md), [ADR 0022](0022-the-reference-gives-the-result-and-tests-judge-every-kernel-against-it.md)).

### Fast

A measurement must show that the kernel is faster than the other kernels for the same operation, on at least one kind of hardware and for some sizes. If it is no longer the fastest in any case, it must be removed.

There is one exception. A slower kernel can stay when it is the one that runs on all graphics cards ([ADR 0003](0003-trognon-runs-on-every-machine.md)), or when it is needed to always get the same bits ([ADR 0013](0013-one-mode-always-gives-the-same-bits-so-a-calculation-can-be-checked.md)).

## Consequences

A new compiler or a new graphics card can change which kernel is the fastest. So the measurements have to be kept, and made again.
