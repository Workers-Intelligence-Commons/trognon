# 0026. Kernels are compiled before the model runs

Status: not yet followed, 2026-12-22.

## Context

Triton compiles its kernels while the program runs. So the first calculation waits for the compiler, and what the compiler chose is hard to see or to change.

A generator that works before the run has the whole graph of the model in front of it, and time to look for the fastest kernels.

## Decision

The generator receives the graph of a model and makes all its kernels before the model runs. Trognon never writes or compiles a kernel in the middle of a calculation.

The driver of a graphics card may still finish the translation to machine code when a kernel is loaded, because some vendors allow nothing else.

## Consequences

A running model never stops to compile, and its kernels can be tested, measured and signed beforehand.

A new model has to go through the generator once before it runs.
