# 0002. No library or compiler from someone else decides what a kernel does

Status: not yet followed, 2026-12-22.

## Decision

Trognon must not use a library of kernels written by someone else. It must not use a tool that decides for us what a kernel does, how its work is shared or how it reads memory. The mathematical functions that a kernel calls, such as the exponential, must be written in Trognon too.

Some vendors do not let others write the lowest level of code for their hardware. Only this level can come from them.

A compiler can still translate the kernels. We use the one that gives the fastest kernels.

## Consequences

Trognon can run on hardware that other libraries do not support. We can change every line of a kernel to make it faster.

We have to do the work of those libraries ourselves, for each kind of hardware.
