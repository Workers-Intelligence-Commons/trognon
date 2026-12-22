# 0005. Every operation has a specification on the real numbers and a reference that runs

Status: superseded by [ADR 0023](0023-specifications-references-and-proofs-are-in-rust-and-checked-by-verus.md), 2026-12-22.

## Context

An operation has many fast versions, and each one is hard to read. Without a separate statement of what the operation computes, nobody can say which version is wrong when two of them disagree.

Two kinds of mistakes have to be caught. One is a wrong formula, which can be excluded by a proof on the real numbers. The other comes from rounding, because computers store numbers with limited precision. Proving that a kernel's rounded result stays close to the real one is possible in theory, but far too expensive in practice.

## Decision

Each operation has a specification in Lean, a language in which proofs are checked by the computer. The specification says what the operation computes on the real numbers.

Each operation also has a reference that runs. It is slow and kept simple on purpose, so that a person can read it and see that it follows the specification. It uses more precision than the kernels it judges.

The specification and the reference are the only places that define what an operation does. Proofs cover the formulas, and tests cover the rounding.

## Consequences

When two kernels disagree, the reference shows which one is wrong.

Whoever adds an operation starts with its specification and its reference, before any fast kernel. A person has to check by reading that the reference follows the specification, because no proof covers it.
