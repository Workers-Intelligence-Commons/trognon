# 0005. Every operation has a formula and a reference that runs

Status: superseded by [ADR 0023](0023-formulas-references-and-proofs-are-in-rust-and-checked-by-verus.md), 2026-12-22.

## Decision

Each operation has a formula for exact numbers, written in Lean, a language in which the computer checks proofs.

Each operation also has a reference. It is a slow and simple program that does the calculation. A person can read it and see that it follows the formula. It is more precise than the kernels.

Only the formula and the reference say what an operation does. Proofs check the formulas, and tests check the rounding.

## Consequences

When two kernels do not agree, the reference shows which one is wrong.

People must write the formula and the reference before the fast kernels. A person has to check that the reference follows the formula, because no proof does it.
