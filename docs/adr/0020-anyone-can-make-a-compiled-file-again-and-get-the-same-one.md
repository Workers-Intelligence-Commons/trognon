# 0020. Anyone can make a compiled file again and get the same one

Status: not yet followed, 2026-12-22.

## Decision

People who compile the same source code with the same tools must get exactly the same file, with the same name ([ADR 0071](0071-the-name-of-what-people-download-says-its-version-and-its-system.md)).

Trognon must publish everything of its own that people need to compile it. When a vendor does not let us give out a tool, Trognon must say which tool it is.

## Consequences

Anyone can check that a compiled file matches its source code. People who do not want to use the files of the project can make their own.

Everything that changes the compiled file, such as the version of a tool, has to be fixed and published with the source code.
