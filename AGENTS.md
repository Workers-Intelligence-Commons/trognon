# Working in Trognon

## Decisions are records in `docs/adr`

Every design decision of Trognon is a record in `docs/adr/`, and `docs/adr/README.md` lists them all. Read the records that touch a change before you design it, because they hold the reasons the code does not show.

A change that goes against a record needs a new record that replaces it. The owner of the repository takes that decision, so bring the change to whoever gave you the task instead of making it. The same goes for a question whose record is open: you can study it and recommend an answer, but the owner chooses.

## A record gives the goal and leaves the means open

A record says what must be true of Trognon and why. Whoever writes a kernel chooses how to get there, because the best way differs from one piece of hardware to the next and changes with time. So do not write into a record the language, the tool or the technique you have in mind, unless it is the decision itself. To test a sentence of a Decision, imagine a better technique appearing tomorrow. If the sentence would forbid it, rewrite the sentence as the goal the technique serves.

## Speed is measured and correctness is checked

Never call a kernel faster without a measurement on the hardware it is written for, and never call it correct without comparing it to the reference ([ADR 0004](docs/adr/0004-the-fastest-correct-kernel-wins.md)). A kernel that looks faster in its source often is not, because the compiler, the driver and the memory decide a large part of its speed.
