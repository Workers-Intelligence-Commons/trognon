# 0023. Specifications, references and proofs are in Rust and checked by Verus

Status: followed, 2026-12-22.

## Context

[ADR 0005](0005-every-operation-has-a-specification-and-a-reference.md) put the specification and its proofs in Lean, a language made for proofs, and a reference that runs beside them. Nothing but reading would then show that the reference follows the specification.

Verus is a tool that proves properties of Rust programs. The formula, the reference and the proof that links them can then be in the same file. In a trial, it proved the references of softmax attention and of a small neural network for inputs of every size, in less than a second. Kani, another tool for Rust, only finished on tiny sizes.

Verus reasons about exact numbers, so it says nothing about rounding or about numbers too large for their format. It changes often, and it comes with fewer proved mathematical results than Lean.

## Decision

The formula of each operation, its reference and the proof that the reference follows the formula are written in Rust, and Verus checks the proof for inputs of every size.

The reference calculates with more precision than the kernels it judges.

A fact that is assumed without proof is written in one place, where everyone can see what the proofs rest on.

The repository fixes the version of Verus, and the check refuses any other.

## Consequences

When the formula and the code of the reference drift apart, the check fails.

What Verus does not see is left to the tests ([ADR 0022](0022-the-specification-gives-the-result-and-tests-judge-every-kernel-against-it.md)).

Results that Lean already has, for example about the exponential, have to be proved or assumed here. Whoever moves the repository to a new version of Verus makes it a change of its own, because proofs may need repair.
