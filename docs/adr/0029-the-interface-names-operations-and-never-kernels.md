# 0029. The interface names operations and never kernels

Status: not yet followed, 2026-12-22.

## Context

A program that names a kernel can break when that kernel changes. Speed often requires fusing two kernels, splitting one or rewriting one, while the public interface of Trognon has to stay binary compatible ([ADR 0011](0011-a-stable-c-interface-hides-every-backend.md)).

The calculations of recent language models are close to one another. Inkling 2 Mini, Mistral 5 Nano and Flash, DeepSeek V4.1 Flash and Kimi K3.1 Pro were compared from their published configurations and from code that runs them. For Kimi K3.1 Pro, that code was written for Kimi K3. The comparison shows that a few operations are enough to write how each of these models turns text into scores for the next token.

## Decision

A program describes its calculation with operations, and Trognon chooses the kernels that compute it. No kernel of Trognon can be named or seen through the interface. A program can bring a kernel or a composition of its own ([ADR 0032](0032-a-kernel-declares-the-operations-it-covers.md)).

The interface offers few operations. Another one enters only when the ones already there cannot express it, or when a measurement shows that composing them is too slow.

Reading a value in another order, or only a part of it, is a change of view as in [ADR 0007](0007-a-few-primitives-express-every-architecture.md). A program can ask for it on the inputs of every operation.

## Consequences

Kernels can be fused, split, rewritten or removed without any program having to change.

Adding an operation keeps compiled programs working, but removing one would break them. So the operations have to stay few.

Some useful operations do not fit the primitives of [ADR 0007](0007-a-few-primitives-express-every-architecture.md) well, for example one that goes through the tokens one after the other and keeps a state. That record has to be made precise.

The comparison left out images, sound, the small models that guess several tokens ahead, and training. They may need other operations.
