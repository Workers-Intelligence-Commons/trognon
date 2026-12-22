# 0014. Every artifact given out is signed

Status: not yet followed, 2026-12-22.

## Context

An artifact is a compiled kernel or a compiled backend. Whoever loads one runs its code with their own rights on their own machine, and a hostile kernel may read memory that does not concern it. In Compote, the distributed inference network of Workers' Intelligence Commons, artifacts can travel from one machine to another, so the person who receives one does not know who made it.

## Decision

Every artifact that the project gives out carries the project's signature.

This is a rule about publishing. Checking the signature before loading an artifact is the work of the program that receives it.

## Consequences

A program that receives an artifact can check that it comes from the project, whoever passed it on.

No artifact can be published without the signing keys. Who holds them is still open ([ADR 0021](0021-who-holds-the-signing-keys.md)).
