# 0044. A value says how its numbers are stored

Status: followed, 2026-12-22.

## Context

Many models are published with weights of 8 or 4 bits. Such a small number can only take a few values. So in some formats, a group of numbers shares a power of two, stored beside them, and each number is multiplied by it. For example, Mistral 5 Nano has its experts in 4 bits, with one power of two for 32 numbers.

A program could only give numbers of 16 and 32 bits. The software that uses Trognon would have to turn the weights into 16 bits first, and weights of 4 bits would then take about four times as much memory. Reading them also takes more time, and the memory often limits the speed of a model that writes one token at a time.

An operation for each format would multiply the operations and their kernels, which Trognon keeps as few as it can ([ADR 0030](0030-more-ceremony-is-accepted-for-fewer-kernels-and-more-speed.md)).

## Decision

The format of the numbers belongs to the value that a program gives. The operations stay the same, whatever the format of the numbers they read.

An operation that takes numbers of 16 bits can read smaller ones. Each small number stands for its product with its power of two, as a number of 16 bits. This product stays exact, unless it is too large or too small for 16 bits. So the result and the accepted error are those of the same operation on these numbers.

The formats are those of a published standard, so that Trognon can read the weights of published models without changing their numbers.

A result of an operation never has one of these small formats.

## Consequences

Nobody has to write a new kernel to read a new format, as long as a kernel that suits it exists.

Some kernels cannot read small numbers, for example those made of instructions that take whole blocks of 16-bit numbers from the memory. With small numbers, Trognon chooses among the others, which can be slower at the calculation itself.

A model whose weights are scaled in another way can need its weights arranged again, or a new word in the language.

This record leaves out results in small formats, which could serve for training and for the numbers kept in the context.
