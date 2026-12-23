# 0011. The C interface stays the same when the code for the hardware changes

Status: not yet followed, 2026-12-22. Its rule that the interface shows kernels is replaced by [ADR 0029](0029-the-interface-names-operations-and-never-kernels.md). Its rule on devices and memory is replaced by [ADR 0039](0039-the-interface-prepares-runs-and-frees-a-program.md).

## Decision

The public interface of Trognon is in C. Software that was compiled with one version must work with later versions, without being compiled again.

The software can hold the devices, the kernels and the memory that Trognon manages, but it must not see what is inside.

Trognon loads the code for each kind of hardware while the software runs. It must be possible to replace this code without compiling the software again.

## Consequences

Any language that can call C can use Trognon. The code for the hardware can change as much as speed needs.

It is hard to remove something from the interface. So people have to think well before they add something to it.
