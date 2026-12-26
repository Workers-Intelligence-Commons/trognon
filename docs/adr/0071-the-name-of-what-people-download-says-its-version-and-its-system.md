# 0071. The name of what people download says its version and its system

Status: not yet followed, 2026-12-26.

## Decision

The project must publish one archive for each system, and the name of the archive must say that it is Trognon, which version it is, and which system and processor it is for. An archive is one file that holds several others, and here it holds the C header and the library ([ADR 0055](0055-trognon-is-one-header-and-one-library.md)). The files inside must keep their usual names, because on some systems other software asks for a library by its exact name.

The project must also publish, beside the archives, a list with the checksum of each one. A checksum is a number calculated from the content of a file, and it changes when the content changes. The archives and the list must have the signature of the project ([ADR 0014](0014-every-compiled-file-that-the-project-gives-out-is-signed.md)).

This record replaces [ADR 0019](0019-the-name-of-a-compiled-file-is-calculated-from-its-content.md), which asked for a name calculated from the content.

## Consequences

People see which file they need before they download it.

A machine can still take an archive from any other machine, and the list of checksums lets it check that the archive is the right one.

The name alone does not show that the content is right, because anyone can give this name to another file.
