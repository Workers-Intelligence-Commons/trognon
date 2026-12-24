# Working in Trognon

Trognon is a library of kernels, the functions that do the calculations of an AI model on a graphics card or a processor. The [README](README.md) says what each folder holds and how to run the checks.

## Read every record before you change the code

You must read all the records in `docs/adr`, whole and one by one, before you change any code, any test or any kernel. Do not change anything before you have read the last one. Reading their titles, a summary or only the records that seem to concern your change is not enough. If your context was summarized since you read them, read them again.

## The words we share

Use these three words in the code and in the texts ([ADR 0036](docs/adr/0036-a-program-says-what-it-wants-and-a-schedule-says-how.md)):

- A **program** says which values it gives, which operations it applies and which results it wants. It says nothing of kernels, of order or of memory.
- A **schedule** says which parts of the kernels run, in which order, and where each value sits. Trognon writes it, and a person can write one too.
- A **kernel** does the calculation. A person writes it by hand for one kind of hardware or several, except the kernel of a formula, which Trognon writes ([ADR 0040](docs/adr/0040-a-program-writes-calculations-on-each-number-as-formulas.md)).

## How the parts work together

An operation is described in `spec` by its formula, a plain calculation that is proved to follow the formula, and the error accepted from a kernel. The plain calculation is called the reference. A kernel is correct when its results stay within the accepted error of the reference.

For each operation, a text in `spec/operations` says what it takes and what it gives, with the sizes. `gen/src/operation.rs` describes the form of this text.

Software builds a program with the functions of `include/trognon.h` ([ADR 0049](docs/adr/0049-software-builds-a-program-with-functions.md)). `gen/src/calls.rs` holds what these functions do, and `gen/src/build.rs` refuses what makes no sense. The tests write programs as texts, and `gen/src/program.rs` describes their form.

A kernel lives in the folder of its backend, in one file. The file starts with what the kernel declares, for example the operation it does, and ends with its code. `gen/src/kernel.rs` describes this form. A kernel does not know where its values come from or where they go, so the same kernel can run alone or joined to others.

A schedule can also be written as a text, and `gen/src/schedule.rs` describes its form. The backend turns each schedule into one source text for the hardware and compiles it.

Each kernel declares which piece of its inputs it needs and which piece of its result it gives. From these declarations, Trognon writes the schedules of a program by itself. Two kernels can join only when their pieces match, when one of them can work on any piece it is asked for, and when nothing else needs the value between them.

Joining kernels is not always faster, for example when together they need more memory than a group of threads can keep. So Trognon measures them on the machine, joined and apart, and calculates the fastest whole from these times ([ADR 0038](docs/adr/0038-parts-are-measured-and-the-best-whole-is-calculated.md)).

Nobody should have to write a new kernel only to join two that exist. When a schedule is slower than the same calculation written by hand, look for the cause first in the kernels and in the code that writes and compiles schedules, because a correction there can serve other schedules too.

## Adding an operation or a kernel

Start with `spec`. Without a reference and an accepted error, nothing can tell whether a kernel is correct.

Test the accepted error itself. It has to accept a correct calculation that adds in another order, and refuse calculations with a deliberate mistake.

A new operation also needs its text in `spec/operations` and a line in `OPERATIONS`, in `spec/src/lib.rs`. It also needs its bricks, the same calculation written with the other operations and with formulas, in `tests/tests/bricks.rs`. It needs its function in the interface too, in `include/trognon.h` and `runtime/src/write.rs`.

Before writing a kernel, check that neither a formula ([ADR 0040](docs/adr/0040-a-program-writes-calculations-on-each-number-as-formulas.md)) nor a schedule of the existing kernels can give the operation. Trognon keeps as few kernels as it can ([ADR 0030](docs/adr/0030-a-kernel-can-take-longer-to-write-for-fewer-kernels-or-more-speed.md)). When a kernel already does the operation, a faster way becomes a setting of this kernel ([ADR 0048](docs/adr/0048-an-operation-has-one-kernel-and-its-settings-do-the-rest.md)).

Then write the kernel and declare its pieces, so that Trognon can join it to others. A false declaration can give wrong results without any warning.

Add the kernel to the list of its backend, for example `KERNELS` in `backends/spirv/src/known.rs`. A test refuses an operation or a kernel whose file is missing from its list.

Compare the kernel with the reference on the hardware it is written for. Include very large, very small and negative numbers.

Test the kernel joined to others as well as alone, because it can be correct alone and wrong once joined ([ADR 0031](docs/adr/0031-trognon-joins-kernels-with-a-language-of-its-own.md)).

## Tell the user before you weaken a test

Do not weaken a test without telling the user. A test is weakened when it catches fewer mistakes than before, or different ones, for example when you remove a case, accept a larger error or change a reference. Before the commit, say explicitly what the test no longer catches, and why ([ADR 0045](docs/adr/0045-an-agent-tells-its-user-before-it-weakens-a-test.md)). You can add cases without telling the user.

## The interface only grows

Software compiled with one version of Trognon has to work with every later one ([ADR 0011](docs/adr/0011-the-c-interface-stays-the-same-when-the-code-for-the-hardware-changes.md), [ADR 0049](docs/adr/0049-software-builds-a-program-with-functions.md)). So once a version is published, never remove a function of the interface, and never change what a function, an operation or a code of an error means. Trognon promises nothing about the texts of programs, which only its tests use.

## Decisions are records in `docs/adr`

Every design decision of Trognon is a record in `docs/adr/`, and `docs/adr/README.md` lists them all. Code that does not respect the records goes in the trash. Discard it with git.

Test each of your own ideas against the records before you act on it or propose it. If an idea does not respect them, drop it and find another one. Do not ask the user to accept it: they wrote the records so that they would not have to check this.

Only the user can decide to change a record, and only when they say so themselves. Then write a new record that replaces the old one. When the record of a question is open, you can study it and recommend an answer, but the owner of the repository chooses.

## A record gives the goal and leaves the means open

A record says what must be true of Trognon and why. Whoever writes a kernel chooses how to get there, because the best way differs from one piece of hardware to the next and changes with time. So do not write into a record the language, the tool or the technique you have in mind, unless it is the decision itself. To test a sentence of a Decision, imagine a better technique appearing tomorrow. If the sentence would forbid it, rewrite the sentence as the goal the technique serves.

## `spec` never describes an optimization

`spec` says which result an operation gives and which error is accepted, never how a kernel gets there ([ADR 0022](docs/adr/0022-the-reference-gives-the-result-and-tests-judge-every-kernel-against-it.md)). Tiles, blocks and any other way to go faster belong to the kernels and to the generator. To test a change to `spec`, ask whether it would still be there if no fast kernel existed. If it would not, it belongs elsewhere.

## Speed is measured and correctness is checked

Never call a kernel faster without a measurement on the hardware it is written for, and never call it correct without comparing it to the reference ([ADR 0004](docs/adr/0004-the-fastest-correct-kernel-wins.md)). A kernel that looks faster in its source often is not, because the compiler, the driver and the memory decide a large part of its speed.

Run `scripts/verify` and `cargo test` after a change to Rust code. The proofs do not see rounding or numbers too large for their format, so a passing proof does not replace the tests.
