# 0030. More ceremony is accepted for fewer kernels and more speed

Status: not yet followed, 2026-12-22.

## Context

Trognon wants few kernels to maintain, and it wants the fastest calculation on each machine. A kernel that can be combined with others has to say more about itself than a kernel that runs alone, for example what it reads and where its results are. This is ceremony, meaning work that the writer of a kernel does and that calculates nothing.

A simpler form would be easier to write, but it would hide from Trognon what it needs to combine kernels well. Someone would then have to write a kernel for each combination that must be fast.

## Decision

When a choice opposes ease of writing to having fewer kernels or more speed, ease of writing gives way.

The aim is the best speed possible without writing a kernel by hand for the combination. A combination that only comes close to that speed does not reach the aim.

## Consequences

Writing a kernel for Trognon takes more effort than writing the same calculation alone. In return, each kernel can serve in many combinations.

This record does not accept ceremony that brings neither fewer kernels nor more speed.
