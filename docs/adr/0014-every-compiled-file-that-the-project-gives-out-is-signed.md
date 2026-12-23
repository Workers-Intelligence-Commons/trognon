# 0014. Every compiled file that the project gives out is signed

Status: not yet followed, 2026-12-22.

## Decision

Every compiled file that the project gives out must have the signature of the project.

This rule is only about what the project publishes. The software that receives a file has to check the signature before it loads the file.

## Consequences

Software can check that a file comes from the project, whoever sent it.

The project cannot publish a compiled file without the signing keys. Nobody has decided yet who holds them ([ADR 0021](0021-who-holds-the-signing-keys.md)).
