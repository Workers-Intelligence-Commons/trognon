This is a test version. A kernel is code that a person writes to do a large calculation fast, for example a matrix product. This version has kernels only for CUDA, for matrix products and sums of rows, so large models are slow on Vulkan.

| System | File |
| --- | --- |
| Linux, x86-64 | `libtrognon-VERSION-x86_64-unknown-linux-gnu.tar.gz` |
| Windows, x86-64 | `libtrognon-VERSION-x86_64-pc-windows-msvc.zip` |

Each archive holds `trognon.h`, the license and the library, both dynamic and static. On Linux, the library needs glibc 2.34 or later. It uses graphics cards through Vulkan or CUDA. It needs the driver of the card and, for Vulkan on Linux, the Vulkan loader, which is the file `libvulkan.so.1`.

To check that an archive comes from the project, download the archive, its `.sig` file and [signers.txt](https://github.com/Workers-Intelligence-Commons/trognon/blob/vVERSION/crates/packaging/signers.txt). Then run this, with the name of the archive in place of `FILE`:

```sh
ssh-keygen -Y verify -f signers.txt -I trognon -n trognon -s FILE.sig < FILE
```

`SHA256SUMS` holds the SHA-256 of each archive, and you can check its signature with the same command.
