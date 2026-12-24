---
name: faster-kernels
description: Use when a model, a program or an operation has to run faster with Trognon, when a kernel or one of its settings has to be written, changed or removed, and when the way Trognon joins, chooses or compiles kernels has to change.
---

# faster-kernels

Trognon has to become as fast as possible while it stays a small set of kernels that can calculate any model. You choose how to get there. Your work is ready for the owner when three things are true: you can say what limits the speed of each part, the script `scripts/judge` accepts the change, and another agent, who did not take part, finds nothing left to correct.

## No part is too small

The goal is the best speed that the hardware can give, and being close to it is not enough. So no part is too small to be made faster. Here, a part is anything that takes time while a program runs, for example a kernel, a copy, or the wait between two kernels. Small parts add up, because the same part can come back in each layer and for each token. A kernel that takes little time in one model can also take the most time in another.

Begin with the parts where you can save the most time, then continue with those where you can save less. Never leave a part out because its share of the time is small. When the gain of a change is too small to see in the whole program, measure the part alone, with the same sizes and the same kind of inputs as in the program, and repeat the measurement enough times to tell this gain from what changes between two measurements of the same code. If you still cannot tell them apart, nothing shows that the change makes the part faster, so take it out, unless it leaves Trognon with fewer kernels.

To know whether you can stop, list all the parts with their times. For each one, say what keeps the hardware from doing it faster, for example the speed of its memory, and give the measurement that shows it. If you cannot do both for a part, this part still has to be worked on.

## Work on what serves other models too

When Trognon is slower than it could be on a model, the correction has to serve every program that meets the same weakness. A kernel made for one model has to be written again for the next one, while a better kernel, a new setting or a better way to join kernels stays useful.

To test a change, imagine that the model that you were asked to speed up no longer exists. If nobody would keep the change, look for the general cause and correct it there.

## Look for the cause before you write

Find why a part takes its time before you correct it. Measure on the hardware how much time each part of the program takes, because these times say where to look. For the part that you work on, look for the reason in this order: the way the program is written, the joining of the kernels, the settings that a kernel tries, and the code of the kernel. When another way to write the program would be faster, tell the owner, because the programs are theirs. The code of the kernel comes last, because a kernel should grow only when what exists cannot give the speed.

To test the cause that you found, say, before you write the correction, how much time it should save. If the measurement is far from this number, the cause does not explain the time, so look again.

## Leave to the owner what only the owner can change

Work on a branch of your own, because the owner decides what joins the library. Never commit to `main` and never push to it.

`scripts/judge` refuses a change to any file that only the owner can change, for example the tests, the programs of the repository and the C interface. It refuses a change to the tests even when you only add a case. If a piece of the work cannot be done without such a change, stop this piece, tell the owner which change is needed and why, and continue with the rest.

## Measure before and after

Measure the program and each of its parts before your first change and after your last one, on the same machine, with nothing else running on it. In the same way, measure other programs that use the same kernels, because a kernel that gets faster for one size can get slower for another.

## Ask for the verdict

Run `scripts/judge`. It judges the files as they are, so do not commit to try something. When it refuses, it gives its reasons. The checks stand for what the owner wants, so correct your change and never look for a way around them. When it answers `NOT JUDGED`, it could not judge your change, so your change is not accepted. Its answer names what stopped it, so correct that and run it again. If you cannot correct it, tell the owner.

## Have a new agent read the change

The checks do not see everything that the records ask, so when `scripts/judge` accepts, give the change to a new agent. Ask it to read all the records whole, then everything that differs from `origin/main`, new files included. Give it the list of the parts too, with their times, their limits and the measurements. Do not tell it what you think of your work, because it would look for what you told it. Ask it these questions, with a reason for each answer:

- Does the change respect every record?
- Was a part left out, or is its limit given without a measurement that shows it?
- Do two methods in one kernel have nothing in common, so that they are two kernels under one name?
- Does a setting cost time while the calculation runs?
- Is something made for one model only?
- Does something make a test pass without making Trognon better?
- Does the change add something when what Trognon already had could do the work as fast?

Correct what it finds, then run `scripts/judge` again and ask a new agent, because nobody has judged the correction yet. If you think that the agent is wrong, do not decide alone. Give both reasons to the owner.

## Report

Tell the owner where the change is, and give them the times of the program and of each part before and after, the times of the other programs that you measured, what limits each part now, the verdict of `scripts/judge`, everything it wrote as `NOT TESTED`, and the answers of the agent. Say what you tried that was not faster, so that nobody tries it again without a new reason.
