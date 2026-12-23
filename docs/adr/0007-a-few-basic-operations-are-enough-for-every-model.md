# 0007. A few basic operations are enough for every model

Status: not yet followed, 2026-12-22. Its rule that larger kernels need a proof is replaced by [ADR 0022](0022-the-reference-gives-the-result-and-tests-judge-every-kernel-against-it.md), where tests judge them.

## Decision

Trognon has a few basic operations. It must be possible to write the calculations of every model with them.

A kernel can do a larger operation, such as attention. It must say which basic operations give the same result. A proof shows this for exact numbers, and tests show it for rounded numbers.

## Consequences

A new model can run on every machine from the first day. People can write kernels for its larger operations later, when measurements show that they are useful.

If the basic operations are not enough for a calculation, they have to change. The code for every kind of hardware then has to change too.
