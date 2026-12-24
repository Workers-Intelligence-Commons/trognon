# Trognon

Trognon is the compute library of [Workers' Intelligence Commons](https://workers-intelligence-commons.org). It holds the kernels, the functions a graphics card or a processor runs to do the calculations of an AI model. It is made to run them as fast as the hardware allows, on every kind of machine, without depending on anyone else's kernels or kernel compiler.

Trognon can calculate a small language model on a graphics card, as [examples/smollm2](examples/smollm2/main.c) shows. It holds the first operations, a generator for small programs, the first kernels for graphics cards and the C interface. Its design is a set of decision records, listed in [docs/adr](docs/adr/README.md) with the questions that are still open.

## How it works

Each operation has a formula, a plain calculation that is proved to follow it, and an error accepted from a kernel. People write fast kernels for each kind of hardware, however they like. Tests call the kernel and the plain calculation with the same inputs, and the kernel is correct when the results agree within that error.

A program says which values it gives, which operations it applies and which results it wants. Software builds it by calling functions. For example, this one adds three weighted streams together, then normalizes each row of the result:

```c
trognon_program *program = trognon_begin_program();
trognon_numbers streams = trognon_give(TROGNON_HALF, 3072, 768);
trognon_numbers weights = trognon_give(TROGNON_SINGLE, 3, 256);
trognon_numbers scale = trognon_give(TROGNON_HALF, 3072, 1);
trognon_numbers result = trognon_rms_norm(trognon_mix(streams, weights), scale, 0.000001, 1);
trognon_want(result.value);
const trognon_error *error = trognon_end_program(program);
```

Here, `TROGNON_HALF` and `TROGNON_SINGLE` stand for numbers of 16 and 32 bits. Numbers can also have 8 or 4 bits, because many models are published with such weights. Some models, for example DeepSeek V4.1 Flash, also round some of their results to 8 or 4 bits. A size gives how many numbers a row holds, then how many rows there are.

A program can also apply a calculation to each number of a value, such as an activation function. It writes this calculation as a formula, for example `trognon_over(x, trognon_plus(trognon_number(1), trognon_exp(trognon_opposite(x))))` for x / (1 + exp(-x)), and Trognon makes the kernel by itself.

Some models hold many blocks and choose a few of them for each token, which is a piece of text. A program writes this choice with whole numbers that say places. For example, `trognon_choose(scores, among, 10)` gives the places of the 10 largest scores of each row, where `among` says how many of the first scores of each row it can choose from. `trognon_columns` then reads these scores, and `trognon_rows` reads the chosen rows of a value.

The generator writes the parts that a program can be made of, each one a kernel alone or several kernels joined. Before the program first runs, Trognon compiles the parts that the machine can run and measures them there. It remembers their times, so that the same part is not measured again. Then it chooses the parts that calculate the whole program with the smallest sum of times.

## Using it from C

The functions are described in [include/trognon.h](include/trognon.h), with comments that Doxygen can turn into pages. Once the program above has ended, the software gives numbers to its values, runs it and reads its result with the same variables:

```c
trognon_set(streams.value, streams_numbers);
trognon_set(weights.value, weights_numbers);
trognon_set(scale.value, scale_numbers);
trognon_run(program);
trognon_get(result.value, result_numbers);
trognon_free(program);
```

Each function that can fail says why. For example, this is the message when `scale` has 1024 numbers instead of 3072:

```
trognon_rms_norm: `input` has 3072 numbers in a row, so `scale` needs 3072 numbers in a row, but it has 1024
```

`cargo build --release` makes the library in `target/release`. To end and run a program, the library needs the compiler `glslang` and a graphics card that Vulkan can use.

An operation or a kernel written outside Trognon can be added with `trognon_add_operation` and `trognon_add_kernel`. The folder [runtime/tests](runtime/tests) holds an example of each, `reverse.operation` and `reverse.kernel`.

## Folders

- `spec`: what each operation takes, gives and computes, with its proofs and the error accepted.
- `gen`: the generator, which builds programs and writes the ways to calculate them, and the rewrites it may apply with their proofs.
- `backends`: the kernels written by hand, for each kind of hardware, with their tests and measurements.
- `registry`: how the fastest kernels are found, and what a machine remembers, which is its measurements and its compiled kernels.
- `runtime`: the code behind the C interface.
- `include`: the public C interface.
- `examples`: software that uses Trognon from outside, through the C interface.
- `tests`: the tests that every backend has to pass, and what the tests of the backends share.
- `bench`: the measurements that concern several backends, none yet.

## Checking the code

The proofs need [Verus](https://github.com/verus-lang/verus), a tool that proves properties of Rust programs, in the version written in `verus-version`.

```sh
scripts/verify   # the proofs
cargo test       # the tests
```

The tests of the kernels and of the C interface need the same compiler and the same kind of card as the library. A kernel that needs instructions that the card does not have is not tested. The tests write `NOT TESTED` for everything that they skip on a machine. With the variable `TROGNON_TEST_ON_PROCESSOR`, which can be empty, the tests of the kernels run on a processor instead, when its driver for Vulkan is installed. The test of the C interface also needs a C compiler named `cc`.

## License

Trognon is under the GNU General Public License, version 3 only. The text is in [LICENSE](LICENSE).
