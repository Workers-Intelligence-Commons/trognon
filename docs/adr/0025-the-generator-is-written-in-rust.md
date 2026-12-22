# 0025. The generator is written in Rust

Status: not yet followed, 2026-12-22.

## Context

[ADR 0015](0015-which-language-is-the-generator-written-in.md) asked for the language of the generator, whose rewrites are proved on the specifications. These are in Rust and checked by Verus ([ADR 0023](0023-specifications-references-and-proofs-are-in-rust-and-checked-by-verus.md)).

## Decision

The generator is written in Rust.

## Consequences

The generator uses the specifications directly. Verus can also check parts of its code, and not only the rewrites it applies.

The language of the kernels it writes stays free.
