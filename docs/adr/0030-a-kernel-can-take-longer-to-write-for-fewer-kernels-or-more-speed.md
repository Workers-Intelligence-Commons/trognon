# 0030. A kernel can take longer to write for fewer kernels or more speed

Status: not yet followed, 2026-12-22.

## Decision

Fewer kernels and more speed are more important than a kernel that is easy to write. If a kernel that is harder to write gives fewer kernels or more speed, people must write that one.

The goal is the best possible speed, without a kernel written by hand for each combination. Being close to this speed is not enough.

## Consequences

It takes more work to write a kernel for Trognon than to write the same calculation alone. But the same kernel can be used in many combinations.

Trognon must not ask for work that gives neither fewer kernels nor more speed.
