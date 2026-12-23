# 0023. Formulas, references and proofs are in Rust and checked by Verus

Status: followed, 2026-12-22.

## Decision

The formula of each operation, its reference, and the proof that the reference follows the formula must be written in Rust. The tool Verus must check the proof for inputs of every size.

The reference must be more precise than the kernels.

Everything that is accepted without a proof must be written in one place, where everyone can see it.

The repository must say which version of Verus it uses. The check must refuse any other version.

## Consequences

When the reference no longer follows the formula, the check fails.

The tests check what Verus cannot see, such as rounding ([ADR 0022](0022-the-reference-gives-the-result-and-tests-judge-every-kernel-against-it.md)).

A new version of Verus can break proofs. So moving to it has to be a separate change.
