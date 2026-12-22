# Trognon

Trognon is the compute library of [Workers' Intelligence Commons](https://workers-intelligence-commons.org). It holds the kernels, the functions a graphics card or a processor runs to do the calculations of an AI model. It is made to run them as fast as the hardware allows, on every kind of machine, without depending on anyone else's kernels or kernel compiler.

Trognon cannot run a model yet. It holds the first specifications, the first rewrites of its generator and the first kernels for graphics cards, and nothing offers them through the C interface. Its design is a set of decision records, listed in [docs/adr](docs/adr/README.md) with the questions that are still open.

## How it works

The specification of an operation gives its formula, a plain calculation that is proved to follow it, and the error accepted from a kernel. People write fast kernels for each kind of hardware, however they like. Tests call the kernel and the plain calculation with the same inputs, and the kernel is correct when the results agree within that error.

The generator receives the graph of a model, joins operations into one kernel where that saves time, and compiles the kernels before the model runs. A program then uses them through the C interface.

## Folders

- `spec`: what each operation computes, with its proofs and the error accepted.
- `gen`: the generator, with the assembly language that joins kernels, and the rewrites it may apply with their proofs.
- `backends`: the kernels written by hand, for each kind of hardware.
- `registry`: how the fastest variant is found, and what a machine remembers, which is its measurements and its compiled kernels.
- `runtime`: the code behind the C interface, which loads the backends.
- `include`: the public C interface.
- `tests`: the comparison of every kernel with its specification.
- `bench`: the measurements of speed.

## Checking the code

The proofs need [Verus](https://github.com/verus-lang/verus), a tool that proves properties of Rust programs, in the version written in `verus-version`.

```sh
scripts/verify   # the proofs
cargo test       # the tests
```

The tests of the kernels need a graphics card that Vulkan can use, with matrix instructions, and the program `glslang`.

## License

Trognon is under the GNU General Public License, version 3 only. The text is in [LICENSE](LICENSE).
