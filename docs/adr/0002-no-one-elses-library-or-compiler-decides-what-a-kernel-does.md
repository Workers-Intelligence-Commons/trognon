# 0002. No one else's library or kernel compiler decides what a kernel does

Status: not yet followed, 2026-12-22.

## Context

A kernel is a function that does a calculation of an AI model on a graphics card or a processor. A graphics card runs it in parallel over many threads. Most AI software gets its kernels from somebody else, either from a library such as NVIDIA's cuBLAS or from a kernel compiler such as Triton.

Such a dependency limits where the software runs. Triton's official backends cover NVIDIA and AMD, so whatever is built on it leaves out Apple's graphics cards and those of phones.

It also limits speed. Triton decides how the work is shared between threads and how memory is read, and it compiles when the program runs. An optimization it does not make is then out of reach for the person who writes the kernel.

How close to the hardware anyone can write depends on the vendor. NVIDIA lets others write PTX, an intermediate code that its own tools turn into machine code. AMD documents its machine code, so people can write it directly.

## Decision

Everything above the lowest level that a vendor lets others write belongs to Trognon. No library of kernels and no kernel compiler written by someone else decides what a kernel does, how it shares its work or how it reads memory. The mathematical functions a kernel calls, such as the exponential, belong to Trognon too.

A general compiler can still translate the kernels, because it is a tool of the build. The tool to use is the one that gives the fastest result.

## Consequences

Trognon can reach hardware that cuBLAS and Triton leave out, and every line of a kernel can be changed here to gain speed.

The work those libraries do has to be done here, for each kind of hardware.
