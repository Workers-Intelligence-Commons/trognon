# 0020. Anyone can rebuild an artifact and get the same one

Status: not yet followed, 2026-12-22.

## Context

The signature of an artifact shows that it comes from the project ([ADR 0014](0014-every-artifact-given-out-is-signed.md)). It does not show that the artifact was made from the published source code, so people still have to trust whoever signed it.

## Decision

The build of an artifact is reproducible. Anyone who compiles the same source code with the same tools gets the same artifact, with the same hash ([ADR 0019](0019-every-artifact-is-named-by-its-hash.md)).

Trognon publishes everything of its own that a person needs to compile its artifacts, and names the tools that a vendor does not let it give out.

## Consequences

Anyone can check that an artifact matches its source code. A person who does not want to load the project's artifacts can make their own.

Everything that changes the result of a build, such as the version of a tool, has to be fixed and published with the source code.
