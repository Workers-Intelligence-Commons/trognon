# 0052. Shortcuts are a separate library written with the interface

Status: not yet followed, 2026-12-25.

## Decision

A calculation that people write often, for example a sum or a matrix product, can have a shortcut, which is a function that writes this calculation for them. Shortcuts must be in a library of their own. They must be written only with the interface that everyone has, and Trognon must not know that a shortcut was used.

## Consequences

Anyone can write their own shortcuts, and they are as fast as those of the project.

Trognon has to recognize a matrix product from its maths, because nothing else tells it that there is one. [ADR 0060](0060-trognon-finds-where-a-kernel-fits-by-solving-an-equation.md) says how.
