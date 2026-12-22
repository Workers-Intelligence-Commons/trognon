# 0013. A deterministic mode makes a calculation checkable

Status: not yet followed, 2026-12-22.

## Context

In Compote, the distributed inference network of Workers' Intelligence Commons, a model runs on machines that belong to other people, and someone may want to check that a machine did its calculation honestly. The simplest check is to do the calculation again and compare the numbers.

The fast kernels do not allow it. The order of their additions can change with the number of requests treated together, and so can the last digits of the result. Machines with different hardware can also round differently.

These differences do not lower the quality of a model. Between graphics cards, the differences observed are around 10⁻⁶ of the value. The weights of a model stored in bf16, a common 16-bit format, are only precise to about 2⁻⁸ of their value, or 0.004, which is thousands of times coarser. Storing the numbers with fewer bits does lower the quality when it is pushed hard, for example with the fp8 and int4 formats.

The text a model writes can still change, because two machines may pick a different word when two words are almost tied. Even differences this small also prevent an exact comparison.

## Decision

Trognon has a deterministic mode. In this mode, the order of the additions is fixed whatever the number of requests treated together. The same calculation run twice with the same variant, on the same kind of hardware and with the same driver, gives the same result, bit for bit.

## Consequences

A calculation can be checked by running it again with the same variant on the same kind of hardware and with the same driver. Results from two different kinds of hardware still cannot be compared bit for bit.

The deterministic mode is slower, so it serves to check and the fast kernels serve the rest.
