# 0001. The library is named Trognon, and so is what it gives

Status: followed, 2026-12-26.

## Decision

The library is named Trognon, so its C header is named `trognon.h`.

Every function of the header must have a name that begins with `trognon_`. The types, the constants and the macros of the header must follow the same rule, but a constant or a macro can also begin with `TROGNON_`, in capitals.

## Consequences

Software can use the names of Trognon beside those of other libraries, for example `trognon_log` beside the `log` that comes with C. C has no way to say which library a name comes from, so the name itself has to say it.

The names are longer to write.
