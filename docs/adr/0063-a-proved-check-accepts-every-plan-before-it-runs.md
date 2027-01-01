# 0063. A proved check accepts every plan before it runs

Status: not yet followed, 2026-12-25.

## Decision

A plan says which parts of a calculation run, in which order, and where each number sits. Before a plan runs, a check must accept it. The check makes sure that every number is written before it is read, that no part writes where another one still reads or writes, and that no parts wait for each other forever. A proof must show that this check never accepts a wrong plan.

When the check refuses a plan, Trognon must run the parts one after the other.

Parts that do not need each other must be able to run at the same time, also when they are on different hardware.

## Consequences

The code that makes the plans can change freely, because it does not have to be proved.

The check takes some time at the first preparation.

The check says nothing about what the threads do inside a kernel, which is the code that calculates a part. The tests of kernels look at that ([ADR 0073](0073-a-solver-looks-for-the-cases-that-a-kernel-has-to-pass.md)).
