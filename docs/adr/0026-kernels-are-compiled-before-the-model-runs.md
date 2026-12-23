# 0026. Kernels are compiled before the model runs

Status: not yet followed, 2026-12-22.

## Decision

Trognon must receive all the operations of a model and make all its kernels before the model runs. It must not write or compile a kernel in the middle of a calculation.

The driver of a graphics card can still finish the translation when it loads a kernel, because some vendors allow nothing else.

## Consequences

A model that runs never stops to compile. Its kernels can be tested, measured and signed before.

Trognon has to prepare a new model once before it runs.
