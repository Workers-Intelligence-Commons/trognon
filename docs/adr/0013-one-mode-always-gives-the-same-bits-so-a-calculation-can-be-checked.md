# 0013. One mode always gives the same bits, so a calculation can be checked

Status: not yet followed, 2026-12-22.

## Decision

Trognon must have a mode that always adds the numbers in the same order, even when more requests are calculated together. In this mode, the same calculation must give exactly the same bits each time, with the same kernel, the same kind of hardware and the same driver.

## Consequences

People can check a calculation by doing it again with the same kernel, the same kind of hardware and the same driver. Two different kinds of hardware can still give different bits.

This mode is slower. It is used to check, and the fast kernels are used for everything else.
