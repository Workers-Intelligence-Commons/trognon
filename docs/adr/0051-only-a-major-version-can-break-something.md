# 0051. Only a major version can break something

Status: not yet followed, 2026-12-25.

## Decision

A major version can change or remove anything in the C interface, which is the functions that software calls to use Trognon. A minor version can add to the interface and correct mistakes. A patch only corrects mistakes. Neither of them can break software that works with an earlier version of the same major number. While the major version is 0, a minor version can also change or remove anything.

A program is a calculation that software describes to Trognon. A program that one version accepts must be accepted by every later version with the same major number, and must keep the same meaning. A check of Trognon can become more tolerant in these versions, and never stricter.

When Trognon gives a result that does not follow the maths of the program, correcting it breaks nothing, because the meaning of the program stays the same.

## Consequences

People can take a minor version or a patch without changing or compiling their software again. Everything behind the interface can change in any version, for example to go faster.

What a minor version adds has to stay until the next major version. So people have to think well before they add something to the interface.
