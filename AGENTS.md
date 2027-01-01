# Working in Trognon

Trognon is a library that runs the calculations of AI models on graphics cards, as fast as the hardware allows. People write a calculation as maths, and Trognon finds the fastest way to do it.

What matters comes in this order: it is easy for people, then it is fast, then every model runs without new kernels. When two of them pull apart, the first one wins.

## Read every record before you change the code

You must read all the records in `docs/adr`, whole and one by one, before you change any code, any test or any kernel. Do not change anything before you have read the last one. Reading their titles, a summary or only the records that seem to concern your change is not enough. If your context was summarized since you read them, read them again.

## The words we share

Use these words in the code and in the texts:

- A **program** is the calculation that a person wrote, as maths. It says nothing of kernels, of order or of memory.
- The **base** is the set of operations that every program is written with ([ADR 0050](docs/adr/0050-three-ideas-are-enough-to-write-a-calculation.md)).
- A **kernel** is code that a person writes to do a larger calculation fast on one kind of hardware. Its **description** says what it needs, what it gives and the calculation ([ADR 0075](docs/adr/0075-the-description-of-a-kernel-says-what-it-needs-and-what-it-gives.md)).
- A **plan** says which kernels do which parts of a program, in which order, and where each number sits.
- The **reference** calculates a program slowly on the processor and says what the right result is.

## Where things are

The code in Rust is in `crates`, and the kernels are in `kernels`, with one folder for each kind of hardware. A program goes through these places in this order:

1. `include` holds the C header, and `crates/runtime/src/public_api` the functions behind it.
2. `crates/user_program` holds what the person wrote, as a tree.
3. `crates/runtime/src/kernel_selection` chooses the kernels. It decides and never acts, so it asks the hardware part for everything that it needs ([ADR 0074](docs/adr/0074-the-inside-of-trognon-decides-and-only-the-hardware-part-acts.md)). `life.rs` holds the states of a program and every passage from one to another, and `requests.rs` everything that can be asked.
   - `kernel_descriptions` reads what each kernel says that it calculates.
   - `matching` finds the parts of a program that a kernel can do. It never knows a kernel by name.
   - `basic_operations` writes with the base what no kernel does.
   - `fastest_plan` compares the plans, takes the fastest one and checks it.
4. `crates/runtime/src/hardware` acts and decides nothing of what is calculated. It answers the requests, talks to the driver of each kind of hardware and holds the code of the base for it.

`crates/reference` and `tests` judge the others. `crates/reference` can use `crates/user_program` and no other part of what it judges. The library calls it only to judge a kernel that software gives. `crates/checks` is what `scripts/verify` and `scripts/test` run, and `crates/packaging` makes and signs the archives that people download. The shortcuts are in a repository of their own, `trognon-helpers`, which uses only the C header.

## Never change a kernel to suit the rest

When a kernel does not fit its description, the rest of Trognon or a check, correct the description, the rest of Trognon or the check. The code of a kernel changes only to make this kernel faster or right. The rest of Trognon knows a kernel by its description alone ([ADR 0076](docs/adr/0076-trognon-changes-the-code-of-a-kernel-only-where-its-author-leaves-a-place.md)).

To test a change outside `kernels`, look for the name of a kernel in it. If there is one, the change is wrong.

## Adding a kernel

Add a folder with the code and the description. If something else has to change so that the kernel works, find what is missing in the rest of Trognon and correct it there, because the next kernel will need it too.

A false description gives wrong results. So describe what the code does, and not what it should do, then run the tests on the hardware the kernel is written for.

## No number without a source

When the code needs a limit, find where it comes from, for example the format of the numbers, the hardware or the system. Do not choose one because it seems to work, because it will be wrong on another machine. To test a number, ask what would change it. If the answer is only an opinion, look for its source again.

## Speed is measured and correctness is checked

Never call a kernel faster without a measurement on the hardware it is written for, and never call it correct without comparing it to the reference. A kernel that looks faster in its source often is not, because the compiler, the driver and the memory decide a large part of its speed.

Run `scripts/verify` and `scripts/test` after a change. A proof says nothing of what it assumes, so a passing proof does not replace the tests.

A graphics card is shared with the screen and with other programs. Send short pieces of work to it, run one thing at a time, and never stop a program that you did not start.

## Tell the user before you weaken a test

Do not weaken a test without telling the user. A test is weakened when it catches fewer mistakes than before, or different ones, for example when you remove a case, accept a larger error or change the reference. Before the commit, say explicitly what the test no longer catches, and why ([ADR 0045](docs/adr/0045-an-agent-tells-its-user-before-it-weakens-a-test.md)). You can add cases without telling the user.

## Decisions are records in `docs/adr`

Every design decision of Trognon is a record in `docs/adr/`, and `docs/adr/README.md` lists them all. Code that does not respect the records goes in the trash. Discard it with git.

Test each of your own ideas against the records before you act on it or propose it. If an idea does not respect them, drop it and find another one. Do not ask the user to accept it: they wrote the records so that they would not have to check this.

Only the user can decide to change a record, and only when they say so themselves. Then write a new record that replaces the old one. When the record of a question is open, you can study it and recommend an answer, but the owner of the repository chooses.

## A record gives the goal and leaves the means open

A record says what must be true of Trognon and why. Whoever writes the code chooses how to get there, because the best way changes with the hardware and with time. So do not write into a record the language, the tool or the technique you have in mind, unless it is the decision itself. To test a sentence of a Decision, imagine a better technique appearing tomorrow. If the sentence would forbid it, rewrite the sentence as the goal the technique serves.
