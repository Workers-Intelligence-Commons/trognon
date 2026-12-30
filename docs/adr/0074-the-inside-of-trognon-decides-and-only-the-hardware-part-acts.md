# 0074. The inside of Trognon decides, and only the hardware part acts

Status: not yet followed, 2026-12-30.

## Decision

A program is a calculation that software describes to Trognon. The inside of Trognon puts it in an abstract form and chooses how it runs. The inside must have no side effect: it must not use the hardware, the files or the clock. It receives what happened, and answers what to do next.

Everything that acts is in the hardware part. It has one module for each kind of hardware, for example the GPUs of NVIDIA, and all of them answer the same requests. What is particular to a kind of hardware is only in its module, so adding a module must be enough to add a kind of hardware. What acts on the rest of the machine, for example the files and the clock, is in a module there too.

The maths of a program must have one single form. The part that looks for mistakes, the part that recognizes kernels and the reference must all use it.

The state of a run must be explicit. A run is always in one state that has a name. The states, and what makes a run go from one to another, must be written in one place, and any other change must be refused.

## Consequences

The inside can be tested without any hardware, and a failure can be played again from what happened.

A mistake in the single form itself can escape the reference, because the reference uses it too.
