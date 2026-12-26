# 0019. The name of a compiled file is calculated from its content

Status: superseded by [ADR 0071](0071-the-name-of-what-people-download-says-its-version-and-its-system.md), 2026-12-26.

## Decision

The name of a compiled file must be calculated from its content, without the signature. Two files with different contents must have different names. Two files with the same content must have the same name everywhere.

## Consequences

A machine can take a file from any other machine and check that it is the right one.

The name does not say who made the file. The signature says it ([ADR 0014](0014-every-compiled-file-that-the-project-gives-out-is-signed.md)).
