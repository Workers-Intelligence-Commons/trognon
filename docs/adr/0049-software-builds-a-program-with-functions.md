# 0049. Software builds a program with functions

Status: followed, 2026-12-24.

## Decision

Software must build a program by calling functions of the C interface. It must not have to write or read a text, or to know how Trognon keeps a program inside.

The software begins a program and ends it with the same identifier. So Trognon still has all the operations of the program before it prepares it ([ADR 0009](0009-trognon-joins-operations-by-itself.md)).

Each value of a program is a variable of the software, and has no other name. Each operation of Trognon has its own function, which takes values and gives its results as values. Each sign and each function of the formulas has one too, and so does each way to read only a part of a value or to put rows in it. Programs can still use the operations that were added from outside ([ADR 0041](0041-software-can-add-its-own-operations-and-kernels.md)).

The software uses the same variable to give numbers to a value, or to read them when the value is a result that the program wants. When two programs share memory, the second one uses the variables of the values that the first one gives or wants.

Everything that the functions take and give must have a type, so that mistakes are clear. Values that hold numbers and values that say places must have two different types. A C compiler can then refuse one in place of the other. When a call has a mistake that Trognon can already see, for example a wrong size, this call must fail. The software then knows which line made the mistake.

Formulas are calculated with numbers of 32 bits. When something other than a formula reads the result of a formula, this result is stored in 16 bits, unless the program asks for another format. Everything that reads this result must then read the stored numbers, whatever the order of the calls.

The functions can be long to use in C, but they must be easy to call from any language that can call C. A library in one of these languages can then offer signs between values, when the language allows it.

The meaning of a function of the interface must never change. For programs, this replaces the rules of [ADR 0037](0037-every-text-says-which-version-of-its-language-it-uses.md) on the versions of a text. If Trognon uses texts of programs inside, it does not promise anything about them.

This record also replaces the rules of [ADR 0036](0036-a-program-says-what-it-wants-and-a-schedule-says-how.md) that software gives a program as a text and that Trognon reads this text. In [ADR 0039](0039-the-interface-prepares-runs-and-frees-a-program.md), it replaces these rules:

- The interface has three functions for programs, and a prepared program is the only thing that the software holds without seeing inside.
- The values and the results follow the order of the text.
- Two programs share the values that have the same name.
- A mistake in a program has a line and a place in a text, and its message uses the names of this text.

The function that prepares a program from its text goes away. No version of the interface was published with it, so no software stops working ([ADR 0011](0011-the-c-interface-stays-the-same-when-the-code-for-the-hardware-changes.md)).

The other rules of these three records stay. When another record speaks of the lines or the names of a program, as [ADR 0043](0043-the-memory-of-what-a-model-has-read-has-a-fixed-size.md) does, its rule now holds for the calls and the variables. Operations and kernels from outside are still given as texts.

## Consequences

People can use the loops, the functions and the tools of their own language to write a model. The program that they build still has no loop and no condition.

The interface has more functions, and each one has to be kept forever. So Trognon has one more reason to keep few operations.

Long formulas are hard to read in C, because a C library cannot define signs between its values.

Software can no longer keep a program in a file that Trognon reads, or send this file to another machine. A function can be added for this later.
