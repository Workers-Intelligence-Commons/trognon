# Trognon

Trognon is the compute library of [Workers' Intelligence Commons](https://workers-intelligence-commons.org). It holds the kernels, the functions a graphics card or a processor runs to do the calculations of an AI model. It is made to run them as fast as the hardware allows, on every kind of machine, without depending on anyone else's kernels or kernel compiler.

Trognon has no code yet. Its design is a set of decision records, listed in [docs/adr](docs/adr/README.md) with the questions that are still open.

## Folders

- `spec`: what each operation computes, with its proofs and its reference.
- `gen`: the generator, which joins the cores to their prologues and epilogues.
- `backends`: the code for each kind of hardware.
- `registry`: the variants, their conditions and the measurements that choose between them.
- `tests`: the comparison of every variant with the reference.
- `bench`: the measurements of speed.
- `include`: the public C interface.

## License

Trognon is under the GNU General Public License, version 3 only. The text is in [LICENSE](LICENSE).
