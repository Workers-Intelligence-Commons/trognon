# Trognon

Trognon is the compute library of [Workers' Intelligence Commons](https://workers-intelligence-commons.org). It holds the kernels, the functions a graphics card or a processor runs to do the calculations of an AI model. It is made to run them as fast as the hardware allows, on every kind of machine, without depending on anyone else's kernels or kernel compiler.

Trognon cannot run a model yet. It holds the first specifications, a generator for small programs and the first kernels for graphics cards, and nothing offers them through the C interface. Its design is a set of decision records, listed in [docs/adr](docs/adr/README.md) with the questions that are still open.

## How it works

The specification of an operation gives its formula, a plain calculation that is proved to follow it, and the error accepted from a kernel. People write fast kernels for each kind of hardware, however they like. Tests call the kernel and the plain calculation with the same inputs, and the kernel is correct when the results agree within that error.

A program is a text that says which values it gives, which operations it applies and which results it wants. For example, this one adds three weighted streams together, then normalizes each row of the result:

```
trognon program 1
give streams half 3072 x 768
give weights single 3 x 256
give scale half 3072 x 1
want result = rms_norm(mix(streams, weights), scale, floor = 0.000001)
```

Here, `half` and `single` stand for numbers of 16 and 32 bits. A size such as `3072 x 768` gives how many numbers a row holds, then how many rows there are.

The generator writes the parts that a program can be made of, each one a kernel alone or several kernels joined. Before the program first runs, Trognon compiles the parts that the machine can run and measures them there. It remembers their times, so that the same part is not measured again. Then it chooses the parts that calculate the whole program with the smallest sum of times.

## Folders

- `spec`: what each operation takes, gives and computes, with its proofs and the error accepted.
- `gen`: the generator, which reads programs and writes the ways to calculate them, and the rewrites it may apply with their proofs.
- `backends`: the kernels written by hand, for each kind of hardware, with their tests and measurements.
- `registry`: how the fastest variant is found, and what a machine remembers, which is its measurements and its compiled kernels.
- `runtime`: the code behind the C interface, which loads the backends.
- `include`: the public C interface.
- `tests`: the tests that concern several backends, none yet.
- `bench`: the measurements that concern several backends, none yet.

## Checking the code

The proofs need [Verus](https://github.com/verus-lang/verus), a tool that proves properties of Rust programs, in the version written in `verus-version`.

```sh
scripts/verify   # the proofs
cargo test       # the tests
```

The tests of the kernels need a graphics card that Vulkan can use, with matrix instructions, and the program `glslang`.

## License

Trognon is under the GNU General Public License, version 3 only. The text is in [LICENSE](LICENSE).
