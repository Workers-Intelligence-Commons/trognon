# Working in Trognon

Trognon is a library of kernels, the functions that do the calculations of an AI model on a graphics card or a processor. The [README](README.md) says what each folder holds and how to run the checks.

## The words we share

Use these three words in the code and in the texts ([ADR 0036](docs/adr/0036-a-program-says-what-it-wants-and-a-schedule-says-how.md)):

- A **program** says which values it gives, which operations it applies and which results it wants. It says nothing of kernels, of order or of memory.
- A **schedule** says which parts of the kernels run, in which order, and where each value sits. Trognon writes it, and a person can write one too.
- A **kernel** does the calculation. A person writes it by hand for one kind of hardware or several.

The code and the rest of this file still use older words. There, a graph is a program, a composition is a schedule, the assembly language is the language of schedules, and a brick is a kernel. Two of the new words also have an older meaning there: a program can be the software that uses Trognon, and a kernel can be what the backend makes from a whole composition. Write new code with the new words.

## How the parts work together

An operation is described in `spec` by its formula, a plain calculation that is proved to follow the formula, and the error accepted from a kernel. The plain calculation is called the reference. A kernel is correct when its results stay within the accepted error of the reference.

A kernel written by hand is called a brick, and it lives in the folder of its backend. A brick does one operation or several ([ADR 0032](docs/adr/0032-a-kernel-declares-the-operations-it-covers.md)). It does not know where its values come from or where they go, so the same brick can run alone or inside a larger kernel.

A composition says which parts of the bricks run, in which order, and where each value sits. It is written in the assembly language of Trognon, which `gen/src/assembly.rs` describes. The backend turns a composition into one kernel and compiles it.

Each brick has a declaration next to its code, written in the same assembly language, with names for the sizes that change ([ADR 0035](docs/adr/0035-one-language-describes-the-kernels-and-what-is-made-of-them.md)). The declaration says which piece of its inputs the brick needs and which piece of its result it gives. `gen/src/declare.rs` describes what a declaration adds to the language.

A program describes a graph, which holds values and the operations between them. From the declarations, Trognon writes the compositions of a graph by itself. Two bricks can join only when their pieces match, when one of them can work on any piece it is asked for, and when nothing else needs the value between them.

Joining bricks is not always faster, for example when the parts together need more memory than a group of threads can keep. So Trognon measures both on the machine and keeps the faster.

Nobody should have to write a new kernel only to join two that exist. When a composition is slower than the same calculation written by hand, look for the cause first in the bricks and in the code that turns a composition into a kernel, because a correction there can serve other compositions too.

## Adding an operation or a brick

Start with the specification. Without a reference and an accepted error, nothing can tell whether a kernel is correct.

Test the accepted error itself. It has to accept a correct calculation that adds in another order, and refuse calculations with a deliberate mistake.

Before writing a brick, check that the existing ones cannot give the operation by composition. Trognon keeps as few bricks as it can ([ADR 0030](docs/adr/0030-more-ceremony-is-accepted-for-fewer-kernels-and-more-speed.md)).

Then write the brick and declare its pieces, so that Trognon can join it to others. A false declaration can give wrong results without any warning.

Compare the brick with the reference on the hardware it is written for. Include very large, very small and negative numbers.

Test the brick joined to others as well as alone, because it can be correct alone and wrong once joined ([ADR 0031](docs/adr/0031-kernels-are-composed-in-an-assembly-language-of-our-own.md)).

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
