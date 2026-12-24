# 0039. The interface prepares, runs and frees a program

Status: followed, 2026-12-22. A fourth function, for operations and kernels written outside Trognon, is added by [ADR 0041](0041-software-can-add-its-own-operations-and-kernels.md). Its rules on the text of a program, on the order and the names of its values, and on the number of functions are replaced by [ADR 0049](0049-software-builds-a-program-with-functions.md).

## Decision

The interface has three functions for programs. One prepares a program from its text, one runs it, and one frees it. The function that runs a program returns when the results are ready. The software holds a prepared program, but it must not see what is inside. This is the only such thing in the interface.

The software gives the values and receives the results in the order of the text. If it does not give a value again, the value keeps its numbers. If it does not ask for a result, Trognon does not copy it. Trognon must refuse to run when a value has never received any numbers.

A program can be prepared to share memory with another one that is already prepared. The values that both programs give or want under the same name then use the same memory. This memory must stay as long as one of the programs uses it. If such a value does not have the same type and size in both, Trognon must refuse the second program.

Every function that can fail must say if it failed. The error belongs to Trognon, so the software does not have to free it.

Trognon must refuse a text at its first mistake. It must give a number that says which mistake it is, the line, the place on the line, and a message for a person. The message must use the names and numbers of the text to say what is wrong and what was expected.

## Consequences

Software in any language that can call C can use Trognon with little code.

The software cannot yet choose the device, bring its own schedules ([ADR 0032](0032-a-kernel-says-which-operations-it-does.md)) or read the measurements ([ADR 0010](0010-each-machine-measures-the-kernels-it-can-run-and-keeps-the-fastest.md)). A new function can be added without breaking the software that exists.

The meaning of the number of a mistake never changes. The messages can change at any time, so software must not depend on their words.
