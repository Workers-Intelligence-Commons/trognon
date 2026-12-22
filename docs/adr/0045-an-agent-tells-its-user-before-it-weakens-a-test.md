# 0045. An agent tells its user before it weakens a test

Status: followed, 2026-12-22.

## Context

The tests decide whether a kernel is correct ([ADR 0022](0022-the-specification-gives-the-result-and-tests-judge-every-kernel-against-it.md)). If a test is weakened, a wrong kernel can pass.

Agents write a large part of Trognon. The user of an agent may not read every line that it changes, so they may not see that a test was weakened.

## Decision

An agent must not weaken a test without telling its user. Before the commit, it says explicitly what the test no longer catches, and why.

A test is weakened when it catches fewer mistakes than before, or different ones. Removing a case, accepting a larger error and changing a reference are examples.

An agent can add cases to a test without telling its user.

## Consequences

The user knows when a test is weakened, and can refuse it.

No program checks this rule.
