# Trognon

Trognon is the compute library of [Workers' Intelligence Commons](https://workers-intelligence-commons.org). It holds the kernels, the functions a graphics card or a processor runs to do the calculations of an AI model. It is made to run them as fast as the hardware allows, on every kind of machine, without depending on anyone else's kernels or kernel compiler.

Trognon can calculate a small language model on a graphics card, as [examples/smollm2](examples/smollm2/main.c) shows. It holds the first operations, a generator for small programs, the first kernels for graphics cards and the C interface. Its design is a set of decision records, listed in [docs/adr](docs/adr/README.md) with the questions that are still open.

## How it works

Each operation has a formula, a plain calculation that is proved to follow it, and an error accepted from a kernel. People write fast kernels for each kind of hardware, however they like. Tests call the kernel and the plain calculation with the same inputs, and the kernel is correct when the results agree within that error.

A program is a text that says which values it gives, which operations it applies and which results it wants. For example, this one adds three weighted streams together, then normalizes each row of the result:

```
trognon program 1
give streams half 3072 x 768
give weights single 3 x 256
give scale half 3072 x 1
want result = rms_norm(mix(streams, weights), scale, floor = 0.000001)
```

Here, `half` and `single` stand for numbers of 16 and 32 bits. Numbers can also have 8 or 4 bits, because many models are published with such weights. Some models, for example DeepSeek V4.1 Flash, also round some of their results to 8 or 4 bits. A size such as `3072 x 768` gives how many numbers a row holds, then how many rows there are.

A program can also apply a calculation to each number of a value, such as an activation function. It writes this calculation as a formula, for example `y = x / (1 + exp(-x))`, and Trognon makes the kernel by itself.

Some models hold many blocks and choose a few of them for each token, which is a piece of text. A program writes this choice with whole numbers that say places. For example, `chosen = choose(scores, among, count = 10)` gives the places of the 10 largest scores of each row, where `among` says how many of the first scores of each row it can choose from. A formula then reads these scores with `scores[chosen]`, and an operation reads the chosen rows of a value with `x[rows chosen]`.

The generator writes the parts that a program can be made of, each one a kernel alone or several kernels joined. Before the program first runs, Trognon compiles the parts that the machine can run and measures them there. It remembers their times, so that the same part is not measured again. Then it chooses the parts that calculate the whole program with the smallest sum of times.

## Using it from C

The interface has four functions, described in [include/trognon.h](include/trognon.h). In this example, `text` holds the program above, while `given` and `wanted` hold a pointer to the numbers of each value, in the order of the text:

```c
trognon_program *program;
const trognon_error *error = trognon_prepare(text, NULL, &program);
if (!error) {
    const void *given[] = {streams, weights, scale};
    void *wanted[] = {result};
    error = trognon_run(program, given, wanted);
}
if (error) puts(error->message);
trognon_free(program);
```

When the text holds a mistake, the message shows its place. For example, this is the message when the last line says `stream` instead of `streams`:

```
line 5, column 28: no value is named `stream`. Did you mean `streams`?
  want result = rms_norm(mix(stream, weights), scale, floor = 0.000001)
                             ^^^^^^
```

`cargo build --release` makes the library in `target/release`. To prepare and run a program, the library needs the compiler `glslang` and a graphics card that Vulkan can use.

The fourth function, `trognon_add`, adds an operation or a kernel written outside Trognon. The folder [runtime/tests](runtime/tests) holds an example of each, `reverse.operation` and `reverse.kernel`.

## Folders

- `spec`: what each operation takes, gives and computes, with its proofs and the error accepted.
- `gen`: the generator, which reads programs and writes the ways to calculate them, and the rewrites it may apply with their proofs.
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
