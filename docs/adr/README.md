# Decision records

Each record in this folder holds one decision about Trognon, or one question that still waits for a decision.

A decision changes through a new record that replaces the old one. The old record stays, and only its status changes, to name the record that replaces it. An open question is answered the same way, by a new record that holds the decision.

## The status of a record

The status line holds one of these values:

- **Open**: the record asks a question, and nothing is decided yet.
- **Answered**: a later record decides the question, and the status names it.
- **Not yet followed**: the decision is taken, but the code does not follow it yet.
- **Followed**: the code does what the decision says.
- **Enforced**: a check fails when the code stops following the decision. The status says in words what the check holds.
- **Superseded**: a later record replaces the decision, and the status names it. When only a part is replaced, the status keeps its value and names that part with the record that replaces it.

## What a record says

A record says what must be true, and leaves the means to whoever writes the code. It uses only words that need no definition. Its Decision names no file, tool, version or vendor, unless the name is the decision itself. Write a rule so that someone can tell when the code breaks it. Where the code applies a rule, it cites the record's number, so searching for `ADR NNNN` finds it.

A new record starts from [template.md](template.md).

## Decisions

| Record | Decision |
| --- | --- |
| [0001](0001-the-library-is-named-trognon.md) | The library is named Trognon |
| [0002](0002-no-library-or-compiler-from-someone-else-decides-what-a-kernel-does.md) | No library or compiler from someone else decides what a kernel does |
| [0003](0003-trognon-runs-on-every-machine.md) | Trognon runs on every machine |
| [0004](0004-the-fastest-correct-kernel-wins.md) | The fastest correct kernel wins, however it is written |
| [0005](0005-every-operation-has-a-formula-and-a-reference-that-runs.md) | Every operation has a formula and a reference that runs. Superseded by 0023 |
| [0006](0006-trognon-changes-a-calculation-only-when-a-proof-allows-it.md) | Trognon changes a calculation only when a proof allows it. Superseded by 0024 |
| [0007](0007-a-few-basic-operations-are-enough-for-every-model.md) | A few basic operations are enough for every model |
| [0008](0008-people-write-the-heavy-calculations-and-trognon-joins-them.md) | People write the heavy calculations, and Trognon joins them |
| [0009](0009-trognon-joins-operations-by-itself.md) | Trognon joins operations by itself |
| [0010](0010-each-machine-measures-the-kernels-it-can-run-and-keeps-the-fastest.md) | Each machine measures the kernels it can run and keeps the fastest |
| [0011](0011-the-c-interface-stays-the-same-when-the-code-for-the-hardware-changes.md) | The C interface stays the same when the code for the hardware changes |
| [0012](0012-every-kernel-is-compared-with-the-reference.md) | Every kernel is compared with the reference |
| [0013](0013-one-mode-always-gives-the-same-bits-so-a-calculation-can-be-checked.md) | One mode always gives the same bits, so a calculation can be checked |
| [0014](0014-every-compiled-file-that-the-project-gives-out-is-signed.md) | Every compiled file that the project gives out is signed |
| [0019](0019-the-name-of-a-compiled-file-is-calculated-from-its-content.md) | The name of a compiled file is calculated from its content |
| [0020](0020-anyone-can-make-a-compiled-file-again-and-get-the-same-one.md) | Anyone can make a compiled file again and get the same one |
| [0022](0022-the-reference-gives-the-result-and-tests-judge-every-kernel-against-it.md) | The reference gives the result, and tests judge every kernel against it |
| [0023](0023-formulas-references-and-proofs-are-in-rust-and-checked-by-verus.md) | Formulas, references and proofs are in Rust and checked by Verus |
| [0024](0024-trognon-changes-a-calculation-only-when-verus-has-checked-the-proof.md) | Trognon changes a calculation only when Verus has checked the proof |
| [0025](0025-the-code-that-writes-the-kernels-is-in-rust.md) | The code that writes the kernels is in Rust |
| [0026](0026-kernels-are-compiled-before-the-model-runs.md) | Kernels are compiled before the model runs |
| [0027](0027-a-kernel-is-compiled-once-kept-and-can-be-passed-on.md) | A kernel is compiled once, kept, and can be passed on |
| [0028](0028-the-kernels-for-all-graphics-cards-come-first-with-vulkan-and-those-for-amd-second.md) | The kernels for all graphics cards come first, with Vulkan, and those for AMD second |
| [0029](0029-the-interface-names-operations-and-never-kernels.md) | The interface names operations and never kernels |
| [0030](0030-a-kernel-can-take-longer-to-write-for-fewer-kernels-or-more-speed.md) | A kernel can take longer to write for fewer kernels or more speed |
| [0031](0031-trognon-joins-kernels-with-a-language-of-its-own.md) | Trognon joins kernels with a language of its own |
| [0032](0032-a-kernel-says-which-operations-it-does.md) | A kernel says which operations it does |
| [0033](0033-the-accepted-error-judges-every-result.md) | The accepted error judges every result |
| [0034](0034-every-kernel-is-measured-before-a-model-first-runs.md) | Every kernel is measured before a model first runs. Superseded by 0038 |
| [0035](0035-one-language-describes-the-kernels-and-the-schedules.md) | One language describes the kernels and the schedules |
| [0036](0036-a-program-says-what-it-wants-and-a-schedule-says-how.md) | A program says what it wants and a schedule says how |
| [0037](0037-every-text-says-which-version-of-its-language-it-uses.md) | Every text says which version of its language it uses |
| [0038](0038-parts-are-measured-and-the-best-whole-is-calculated.md) | Parts are measured and the best whole is calculated |
| [0039](0039-the-interface-prepares-runs-and-frees-a-program.md) | The interface prepares, runs and frees a program |
| [0040](0040-a-program-writes-calculations-on-each-number-as-formulas.md) | A program writes calculations on each number as formulas |
| [0041](0041-software-can-add-its-own-operations-and-kernels.md) | Software can add its own operations and kernels |
| [0042](0042-a-program-can-choose-what-it-reads.md) | A program can choose what it reads |
| [0043](0043-the-memory-of-what-a-model-has-read-has-a-fixed-size.md) | The memory of what a model has read has a fixed size |
| [0044](0044-a-value-says-how-its-numbers-are-stored.md) | A value says how its numbers are stored |
| [0045](0045-an-agent-tells-its-user-before-it-weakens-a-test.md) | An agent tells its user before it weakens a test |
| [0046](0046-nothing-is-added-when-what-exists-can-do-the-work.md) | Nothing is added when what exists can do the work |
| [0047](0047-a-result-can-be-stored-in-8-or-4-bits.md) | A result can be stored in 8 or 4 bits |
| [0048](0048-an-operation-has-one-kernel-and-its-settings-do-the-rest.md) | An operation has one kernel, and its settings do the rest |
| [0049](0049-software-builds-a-program-with-functions.md) | Software builds a program with functions |

## Open questions

| Record | Question |
| --- | --- |
| [0015](0015-which-language-is-used-for-the-code-that-writes-the-kernels.md) | Which language is used for the code that writes the kernels? Answered by 0025 |
| [0016](0016-which-light-calculations-can-trognon-add-to-a-kernel.md) | Which light calculations can Trognon add to a kernel? |
| [0017](0017-which-hardware-comes-first.md) | Which hardware comes first? Answered by 0028 |
| [0018](0018-which-sums-can-trognon-join-to-another-kernel-by-itself.md) | Which sums can Trognon join to another kernel by itself? Answered by 0031 |
| [0021](0021-who-holds-the-signing-keys.md) | Who holds the signing keys, and how? |
