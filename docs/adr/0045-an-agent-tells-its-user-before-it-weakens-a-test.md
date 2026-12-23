# 0045. An agent tells its user before it weakens a test

Status: followed, 2026-12-22.

## Decision

An agent must not weaken a test without telling its user. Before the commit, it says explicitly what the test no longer catches, and why.

A test is weakened when it catches fewer mistakes than before, or different ones. Removing a case, accepting a larger error and changing a reference are examples.

An agent can add cases to a test without telling its user.

## Consequences

The user knows when a test is weakened, and can refuse it.

No program checks this rule.
