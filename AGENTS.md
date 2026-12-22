# Working in Trognon

Trognon is a library of kernels, the functions that do the calculations of an AI model on a graphics card or a processor. The [README](README.md) says what each folder holds and how to run the checks.

## The words we share

Use these three words in the code and in the texts ([ADR 0036](docs/adr/0036-a-program-says-what-it-wants-and-a-schedule-says-how.md)):

- A **program** says which values it gives, which operations it applies and which results it wants. It says nothing of kernels, of order or of memory.
- A **schedule** says which parts of the kernels run, in which order, and where each value sits. Trognon writes it, and a person can write one too.
- A **kernel** does the calculation. A person writes it by hand for one kind of hardware or several, except the kernel of a formula, which Trognon writes ([ADR 0040](docs/adr/0040-a-program-writes-calculations-on-each-number-as-formulas.md)).

The records written before ADR 0036 use older words. There, a graph of operations is a program, a composition is a schedule, the assembly language is the language of schedules, and a program can also be the software that uses Trognon.

## How the parts work together

An operation is described in `spec` by its formula, a plain calculation that is proved to follow the formula, and the error accepted from a kernel. The plain calculation is called the reference. A kernel is correct when its results stay within the accepted error of the reference.

For each operation, a text in `spec/operations` says what it takes and what it gives, with the sizes. `gen/src/operation.rs` describes the form of this text.

A program is a text too, and `gen/src/program.rs` describes its form.

A kernel lives in the folder of its backend, in one file. The file starts with what the kernel declares, for example the operation it does, and ends with its code. `gen/src/kernel.rs` describes this form. A kernel does not know where its values come from or where they go, so the same kernel can run alone or joined to others.

A schedule can also be written as a text, and `gen/src/schedule.rs` describes its form. The backend turns each schedule into one source text for the hardware and compiles it.

Each kernel declares which piece of its inputs it needs and which piece of its result it gives. From these declarations, Trognon writes the schedules of a program by itself. Two kernels can join only when their pieces match, when one of them can work on any piece it is asked for, and when nothing else needs the value between them.

Joining kernels is not always faster, for example when together they need more memory than a group of threads can keep. So Trognon measures them on the machine, joined and apart, and calculates the fastest whole from these times ([ADR 0038](docs/adr/0038-parts-are-measured-and-the-best-whole-is-calculated.md)).

Nobody should have to write a new kernel only to join two that exist. When a schedule is slower than the same calculation written by hand, look for the cause first in the kernels and in the code that writes and compiles schedules, because a correction there can serve other schedules too.

## Adding an operation or a kernel

Start with the specification. Without a reference and an accepted error, nothing can tell whether a kernel is correct.

Test the accepted error itself. It has to accept a correct calculation that adds in another order, and refuse calculations with a deliberate mistake.

A new operation also needs its text in `spec/operations` and a line in `OPERATIONS`, in `spec/src/lib.rs`.

Before writing a kernel, check that neither a formula ([ADR 0040](docs/adr/0040-a-program-writes-calculations-on-each-number-as-formulas.md)) nor a schedule of the existing kernels can give the operation. Trognon keeps as few kernels as it can ([ADR 0030](docs/adr/0030-more-ceremony-is-accepted-for-fewer-kernels-and-more-speed.md)).

Then write the kernel and declare its pieces, so that Trognon can join it to others. A false declaration can give wrong results without any warning.

Add the kernel to the list of its backend, for example `KERNELS` in `backends/spirv/src/known.rs`. A test refuses an operation or a kernel whose file is missing from its list.

Compare the kernel with the reference on the hardware it is written for. Include very large, very small and negative numbers.

Test the kernel joined to others as well as alone, because it can be correct alone and wrong once joined ([ADR 0031](docs/adr/0031-kernels-are-composed-in-an-assembly-language-of-our-own.md)).

## Tell the user before you weaken a test

Do not weaken a test without telling the user. A test is weakened when it catches fewer mistakes than before, or different ones, for example when you remove a case, accept a larger error or change a reference. Before the commit, say explicitly what the test no longer catches, and why ([ADR 0045](docs/adr/0045-an-agent-tells-its-user-before-it-weakens-a-test.md)). You can add cases without telling the user.

## The language of programs only grows

Trognon has to read every version of the language of programs that it has ever published, and keep its meaning ([ADR 0037](docs/adr/0037-every-text-carries-the-version-of-its-language.md)). So never remove a word from a published version, and never change what a published word or operation means. A new word needs a new version of the language.

## Decisions are records in `docs/adr`

Every design decision of Trognon is a record in `docs/adr/`, and `docs/adr/README.md` lists them all. Read the records that touch a change before you design it, because they hold the reasons the code does not show.

A change that goes against a record needs a new record that replaces it. The owner of the repository takes that decision, so bring the change to whoever gave you the task instead of making it. The same goes for a question whose record is open: you can study it and recommend an answer, but the owner chooses.

## A record gives the goal and leaves the means open

A record says what must be true of Trognon and why. Whoever writes a kernel chooses how to get there, because the best way differs from one piece of hardware to the next and changes with time. So do not write into a record the language, the tool or the technique you have in mind, unless it is the decision itself. To test a sentence of a Decision, imagine a better technique appearing tomorrow. If the sentence would forbid it, rewrite the sentence as the goal the technique serves.

## The specification never describes an optimization

`spec` says which result an operation gives and which error is accepted, never how a kernel gets there ([ADR 0022](docs/adr/0022-the-specification-gives-the-result-and-tests-judge-every-kernel-against-it.md)). Tiles, blocks and any other way to go faster belong to the kernels and to the generator. To test a change to `spec`, ask whether it would still be there if no fast kernel existed. If it would not, it belongs elsewhere.

## Speed is measured and correctness is checked

Never call a kernel faster without a measurement on the hardware it is written for, and never call it correct without comparing it to the reference ([ADR 0004](docs/adr/0004-the-fastest-correct-kernel-wins.md)). A kernel that looks faster in its source often is not, because the compiler, the driver and the memory decide a large part of its speed.

Run `scripts/verify` and `cargo test` after a change to Rust code. The proofs do not see rounding or numbers too large for their format, so a passing proof does not replace the tests.
