# 0019. Every artifact is named by its hash

Status: not yet followed, 2026-12-22.

## Context

An artifact is a compiled kernel or a compiled backend. In Compote, the distributed inference network of Workers' Intelligence Commons, a machine can receive an artifact from any other machine. It needs a way to ask for an exact artifact and to know that it received that one, whoever sent it.

A hash is a short number calculated from the content of a file, in such a way that two different contents practically never give the same one.

## Decision

The hash of an artifact is its identifier. It is calculated without the signature, so signing an artifact does not change its identifier. In practice, two artifacts with different contents never share an identifier, and the same content has the same identifier everywhere.

## Consequences

A machine can take an artifact from any other machine and check that it is the one it asked for. The hash does not say who made the artifact, which is the role of the signature ([ADR 0014](0014-every-artifact-given-out-is-signed.md)).
