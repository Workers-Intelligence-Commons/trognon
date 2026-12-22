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

A record says what must be true and why, and leaves the means to whoever writes the code. Its Context holds the facts the decision rests on. Its Decision names no file, tool, version or vendor, unless the name is the decision itself. Write a rule so that someone can tell when the code breaks it. Where the code applies a rule, it cites the record's number, so searching for `ADR NNNN` finds it.

A new record starts from [template.md](template.md).

## Decisions

| Record | Decision |
| --- | --- |
| [0001](0001-the-library-is-named-trognon.md) | The library is named Trognon |
| [0002](0002-no-one-elses-library-or-compiler-decides-what-a-kernel-does.md) | No one else's library or kernel compiler decides what a kernel does |
| [0003](0003-trognon-runs-on-every-machine.md) | Trognon runs on every machine |
| [0004](0004-the-fastest-correct-kernel-wins.md) | The fastest correct kernel wins, however it is written |
| [0005](0005-every-operation-has-a-specification-and-a-reference.md) | Every operation has a specification on the real numbers and a reference that runs; replaced by 0023 |
| [0006](0006-the-generator-applies-only-proved-rewrites.md) | The generator applies only proved rewrites; replaced by 0024 |
| [0007](0007-a-few-primitives-express-every-architecture.md) | A few primitives express every model architecture; its rule on proofs is replaced by 0022 |
| [0008](0008-people-write-cores-and-the-generator-writes-the-mixes.md) | People write the cores, and the generator writes the mixes around them |
| [0009](0009-fusion-is-automatic.md) | Trognon fuses operations by itself |
| [0010](0010-each-machine-measures-and-keeps-the-fastest-variant.md) | Each machine measures the variants it can run and keeps the fastest; when it measures is replaced by 0038 |
| [0011](0011-a-stable-c-interface-hides-every-backend.md) | A stable C interface hides every backend |
| [0012](0012-every-variant-is-tested-against-the-reference.md) | Every variant is tested against the reference, with a tolerance that follows the size of the calculation |
| [0013](0013-a-deterministic-mode-makes-a-calculation-checkable.md) | A deterministic mode makes a calculation checkable |
| [0014](0014-every-artifact-given-out-is-signed.md) | Every artifact given out is signed |
| [0019](0019-every-artifact-is-named-by-its-hash.md) | Every artifact is named by its hash |
| [0020](0020-anyone-can-rebuild-an-artifact.md) | Anyone can rebuild an artifact and get the same one |
| [0022](0022-the-specification-gives-the-result-and-tests-judge-every-kernel-against-it.md) | The specification gives the result, and tests judge every kernel against it; its rule on identical bits is replaced by 0033 |
| [0023](0023-specifications-references-and-proofs-are-in-rust-and-checked-by-verus.md) | Specifications, references and proofs are in Rust and checked by Verus |
| [0024](0024-the-generator-applies-only-rewrites-proved-with-verus.md) | The generator applies only rewrites proved with Verus |
| [0025](0025-the-generator-is-written-in-rust.md) | The generator is written in Rust |
| [0026](0026-kernels-are-compiled-before-the-model-runs.md) | Kernels are compiled before the model runs |
| [0027](0027-a-kernel-is-compiled-once-kept-and-can-be-passed-on.md) | A kernel is compiled once, kept, and can be passed on |
| [0028](0028-the-portable-path-comes-first-through-vulkan.md) | The portable path comes first, through Vulkan, and AMD's own path second |
| [0029](0029-the-interface-names-operations-and-never-kernels.md) | The interface names operations and never kernels |
| [0030](0030-more-ceremony-is-accepted-for-fewer-kernels-and-more-speed.md) | More ceremony is accepted for fewer kernels and more speed |
| [0031](0031-kernels-are-composed-in-an-assembly-language-of-our-own.md) | Kernels are composed in an assembly language of our own |
| [0032](0032-a-kernel-declares-the-operations-it-covers.md) | A kernel declares the operations it covers |
| [0033](0033-the-accepted-error-judges-every-result.md) | The accepted error judges every result |
| [0034](0034-every-variant-is-measured-before-a-model-first-runs.md) | Every variant is measured before a model first runs. Superseded by 0038 |
| [0035](0035-one-language-describes-the-kernels-and-what-is-made-of-them.md) | One language describes the kernels and what is made of them |
| [0036](0036-a-program-says-what-it-wants-and-a-schedule-says-how.md) | A program says what it wants and a schedule says how |
| [0037](0037-every-text-carries-the-version-of-its-language.md) | Every text carries the version of its language |
| [0038](0038-parts-are-measured-and-the-best-whole-is-calculated.md) | Parts are measured and the best whole is calculated |
| [0039](0039-the-interface-prepares-runs-and-frees-a-program.md) | The interface prepares, runs and frees a program |
| [0040](0040-a-program-writes-calculations-on-each-number-as-formulas.md) | A program writes calculations on each number as formulas |
| [0041](0041-software-can-add-its-own-operations-and-kernels.md) | Software can add its own operations and kernels |
| [0042](0042-a-program-can-choose-what-it-reads.md) | A program can choose what it reads |
| [0043](0043-the-context-is-a-value-whose-size-does-not-change.md) | The context is a value whose size does not change |
| [0044](0044-a-value-says-how-its-numbers-are-stored.md) | A value says how its numbers are stored |
| [0045](0045-an-agent-tells-its-user-before-it-weakens-a-test.md) | An agent tells its user before it weakens a test |

## Open questions

| Record | Question |
| --- | --- |
| [0015](0015-which-language-is-the-generator-written-in.md) | Which language is the generator written in? Answered by 0025 |
| [0016](0016-what-can-a-prologue-or-an-epilogue-hold.md) | What can a prologue or an epilogue hold? |
| [0017](0017-which-backend-comes-first.md) | Which backend comes first? Answered by 0028 |
| [0018](0018-which-reductions-are-fused-and-how.md) | Which reductions are fused automatically, and how? Answered by 0031 |
| [0021](0021-who-holds-the-signing-keys.md) | Who holds the signing keys, and how? |
