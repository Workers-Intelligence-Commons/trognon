# Trognon

Trognon is a library that does the calculations of AI models on graphics cards. You write a calculation as maths, and Trognon looks for the fastest way to do it on your machine.

Trognon belongs to [Workers' Intelligence Commons](https://workers-intelligence-commons.org).

Trognon is a C header and one library, for Linux and Windows on x86-64. It uses graphics cards through Vulkan or CUDA. It needs the driver of the card and, for Vulkan on Linux, the Vulkan loader, which is the file `libvulkan.so.1`.

This is a test version. It can calculate whole models, for example Qwen 4 in [examples/qwen4](examples/qwen4/main.c). A kernel is code that a person writes to do a large calculation fast, for example a matrix product. This version has kernels only for CUDA, for matrix products and sums of rows, so large models are slow on Vulkan.

## Writing a calculation

A program describes a calculation with three ideas: calculate on numbers, read a number in a table, and calculate a value from the value before it. For example, this program is the product of two matrices of 256 rows and 256 columns:

```c
#include "trognon.h"

trognon_program *program = trognon_begin();
trognon_let a = trognon_given(TROGNON_REAL_32, 256, 256);
trognon_let b = trognon_given(TROGNON_REAL_32, 256, 256);
trognon_let i = trognon_in(256), j = trognon_in(256), k = trognon_in(256);

trognon_let sum = trognon_before(k, 0);
trognon_next(sum, trognon_add(sum, trognon_multiply(trognon_at(a, i, k), trognon_at(b, k, j))));
trognon_let product = trognon_for_all(trognon_last(sum), i, j);

trognon_error error = trognon_end(program);
```

The program does not say which kernel to use or where the numbers sit in memory. So at the first run of the program, Trognon measures several ways to calculate it and keeps the fastest one that fits in memory. When the software calls `trognon_write_kernels_cache` before this run, Trognon also writes this choice in a file, so the next start on the same machine does not measure again.

A run gives the numbers and says where to write the result:

```c
trognon_run *run = trognon_new_run(program);
trognon_read_from(run, a, a_numbers);
trognon_read_from(run, b, b_numbers);
trognon_write_to(run, product, product_numbers);
error = trognon_start(run);
```

`trognon_start` returns before the result is there, and `trognon_callback_when_done` calls a function of yours when the run is done.

[trognon.h](include/trognon.h) describes the whole interface, and [tests/programs](tests/programs) holds about fifty calculations written this way, for example attention and convolution.

## Building Trognon

To build Trognon, you need Rust, a C compiler, glslang and NVRTC. The last two compile the code written for Vulkan and for CUDA. [requirements.toml](requirements.toml) gives their versions, and `scripts/tools` downloads the tools of this file into a new folder and prints the variables that point to them:

```sh
eval "$(scripts/tools /path/to/a/new/folder)"
cargo build --release -p trognon --no-default-features --features vulkan,cuda
```

The library is then in `target/release`.

## Adding a kernel

To add a kernel, you write one folder with its code and a description of what it calculates and how. Trognon finds where the kernel fits in a program, and uses it when it is the fastest. [tests/kernels](tests/kernels) holds an example for each kind of hardware.

The folder of a kernel of the project goes in `kernels`, under its kind of hardware in [backends](backends). Software can also give its own kernel while it runs, with `trognon_add_kernel`. The code of this kernel must already be compiled.

## Changing Trognon

A change to Trognon must respect the decisions in [docs/adr](docs/adr/README.md) and pass these two scripts:

```sh
scripts/verify   # the checks that need no graphics card
scripts/test     # the checks that need one
```

Besides the tools above, `scripts/verify` needs `spirv-val`, which comes with SPIRV-Tools.

`scripts/test` has to pass with Vulkan and with CUDA, on one machine or on several.

## License

Trognon is under the GNU General Public License, version 3 only. The text is in [LICENSE](LICENSE).
