# Decision records

Each record in this folder holds one decision about Trognon, or one question that still waits for a decision.

A decision changes through a new record that replaces the old one. The old record stays, and only its status changes, to name the record that replaces it. An open question is answered the same way, by a new record that holds the decision.

The numbers that are missing below belonged to the first design of Trognon, which was replaced as a whole. Git keeps these records.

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
| [0001](0001-the-library-is-named-trognon-and-so-is-what-it-gives.md) | The library is named Trognon, and so is what it gives |
| [0014](0014-every-compiled-file-that-the-project-gives-out-is-signed.md) | Every compiled file that the project gives out is signed |
| [0019](0019-the-name-of-a-compiled-file-is-calculated-from-its-content.md) | The name of a compiled file is calculated from its content. Superseded by 0071 |
| [0020](0020-anyone-can-make-a-compiled-file-again-and-get-the-same-one.md) | Anyone can make a compiled file again and get the same one |
| [0045](0045-an-agent-tells-its-user-before-it-weakens-a-test.md) | An agent tells its user before it weakens a test |
| [0050](0050-three-ideas-are-enough-to-write-a-calculation.md) | Three ideas are enough to write a calculation |
| [0051](0051-only-a-major-version-can-break-something.md) | Only a major version can break something |
| [0052](0052-shortcuts-are-a-separate-library-written-with-the-interface.md) | Shortcuts are a separate library written with the interface |
| [0053](0053-a-mistake-is-an-error-given-as-early-as-possible.md) | A mistake is an error, given as early as possible |
| [0054](0054-between-two-runs-only-what-the-program-asks-for-is-kept.md) | Between two runs, only what the program asks for is kept |
| [0055](0055-trognon-is-one-header-and-one-library.md) | Trognon is one header and one library |
| [0056](0056-the-error-of-the-hardware-says-how-precise-a-result-must-be.md) | The error of the hardware says how precise a result must be |
| [0057](0057-some-formats-are-for-storing-numbers-and-others-for-calculating.md) | Some formats are for storing numbers and others for calculating |
| [0058](0058-every-basic-operation-has-code-written-by-hand-on-each-kind-of-hardware.md) | Every basic operation has code written by hand on each kind of hardware |
| [0059](0059-a-kernel-is-a-folder-with-its-code-and-its-description.md) | A kernel is a folder with its code and its description. Superseded by 0072 |
| [0060](0060-trognon-finds-where-a-kernel-fits-by-solving-an-equation.md) | Trognon finds where a kernel fits by solving an equation |
| [0061](0061-only-the-code-of-a-kernel-knows-the-code-of-a-kernel.md) | Only the code of a kernel knows the code of a kernel. Superseded by 0076 |
| [0062](0062-trognon-takes-the-fastest-plan-that-fits-in-memory.md) | Trognon takes the fastest plan that fits in memory |
| [0063](0063-a-proved-check-accepts-every-plan-before-it-runs.md) | A proved check accepts every plan before it runs |
| [0064](0064-a-long-calculation-is-cut-and-never-refused.md) | A long calculation is cut and never refused |
| [0065](0065-the-reference-is-the-base-itself-calculated-on-the-processor.md) | The reference is the base itself, calculated on the processor |
| [0066](0066-kernels-are-tested-before-they-are-given-out.md) | Kernels are tested before they are given out. Superseded by 0073 |
| [0067](0067-everything-that-is-not-the-code-of-a-kernel-is-in-rust.md) | Everything that is not the code of a kernel is in Rust |
| [0069](0069-software-can-give-its-own-kernels-to-trognon.md) | Software can give its own kernels to Trognon |
| [0070](0070-a-change-is-accepted-only-when-both-scripts-pass.md) | A change is accepted only when both scripts pass |
| [0071](0071-the-name-of-what-people-download-says-its-version-and-its-system.md) | The name of what people download says its version and its system |
| [0072](0072-only-the-hardware-part-of-trognon-knows-how-a-kernel-runs.md) | Only the hardware part of Trognon knows how a kernel runs. Superseded by 0075 |
| [0073](0073-a-solver-looks-for-the-cases-that-a-kernel-has-to-pass.md) | A solver looks for the cases that a kernel has to pass |
| [0074](0074-the-inside-of-trognon-decides-and-only-the-hardware-part-acts.md) | The inside of Trognon decides, and only the hardware part acts |
| [0075](0075-the-description-of-a-kernel-says-what-it-needs-and-what-it-gives.md) | The description of a kernel says what it needs and what it gives |
| [0076](0076-trognon-changes-the-code-of-a-kernel-only-where-its-author-leaves-a-place.md) | Trognon changes the code of a kernel only where its author leaves a place |

## Open questions

| Record | Question |
| --- | --- |
| [0021](0021-who-holds-the-signing-keys.md) | Who holds the signing keys, and how? |
| [0068](0068-how-do-people-add-a-kernel-without-building-trognon-again.md) | How do people add a kernel without building Trognon again? Answered by 0069 |
