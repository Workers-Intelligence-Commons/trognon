# 0039. The interface prepares, runs and frees a program

Status: followed, 2026-12-22. A fourth function, for operations and kernels written outside Trognon, is added by [ADR 0041](0041-software-can-add-its-own-operations-and-kernels.md).

## Context

A program is a text that says which values a calculation takes, which operations it applies and which results are wanted ([ADR 0036](0036-a-program-says-what-it-wants-and-a-schedule-says-how.md)). The software that uses Trognon therefore has little left to say through the C interface.

[ADR 0011](0011-a-stable-c-interface-hides-every-backend.md) planned to show devices and buffers as opaque handles. Each kind of handle needs its own functions, and a function that has entered the interface is hard to take out.

The weights of a model are large and do not change between two runs, so copying them each time would be slow.

A model can also need several programs that use the same weights and the same state, for example one that reads the prompt and one that writes each token.

People and other software write programs, and can make mistakes in them. A message such as "wrong sizes" does not say where the mistake is.

## Decision

The interface has three functions for programs. One prepares a program from its text, one runs it, and one frees it. The function that runs a program returns once the results are ready. The prepared program is the only opaque handle.

The software gives the values and receives the results in the order in which the text names them. A given value that it leaves out keeps the numbers it had, and a result that it leaves out is not copied back. A run is refused when it leaves out a given value that has never received any numbers.

A program can be prepared beside another one. The values that they give or want under the same name then share the same memory, which lasts as long as one of the programs uses it. When such a value does not have the same type and size in both, Trognon refuses the second program.

Every function that can fail says whether it did. The error belongs to Trognon, so the software does not have to free it.

A text is refused at its first mistake. A mistake in a text comes with a code that software can compare, the line, the place on the line, and a message for a person. The message uses the names and numbers of the text to say what is wrong and what was expected.

## Consequences

Software written in any language that can call C can use Trognon with little code.

The software cannot choose the device yet, bring its own kernels and schedules ([ADR 0032](0032-a-kernel-declares-the-operations-it-covers.md)) or read the measurements ([ADR 0010](0010-each-machine-measures-and-keeps-the-fastest-variant.md)). Another function can be added without breaking the software that exists.

The codes of the mistakes belong to the interface, so their meaning never changes. The messages can improve at any time, so software must not depend on their words.
