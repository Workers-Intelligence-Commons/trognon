"""Writes the numbers of a small model for a program of Trognon. Each file `official.py` of the tests
uses it."""

import torch


def half(x):
    return x.half().double()


class Text:
    def __init__(self, tokens, length):
        self.tokens, self.runs = tokens, length // tokens
        self.named, self.numbers = [], []

    def give(self, name, kind, value, below=None):
        """`value` is a tensor given once, or a function that takes a run and returns its tensor. Its
        numbers have to be smaller than `below`."""
        each = callable(value)
        runs = [value(r) for r in range(self.runs)] if each else [value]
        runs = [x if x.ndim == 2 else x.reshape(1, -1) for x in runs]
        assert below is None or all((0 <= x).all() and (x < below).all() for x in runs), name
        rows, row = runs[0].shape
        self.named.append((name, f"{kind} {row} x {rows}" + (" each run" if each else "")))
        dtype = {"half": torch.float16, "single": torch.float32, "whole": torch.int32}.get(kind)
        if dtype:
            numbers = [x.to(dtype).contiguous().numpy().tobytes() for x in runs]
        else:
            # A value of 8 or 4 bits is only given zeros. The program writes its other numbers.
            assert not any(x.any() for x in runs)
            numbers = [bytes((x.numel() * {"quarter": 8, "eighth": 4}[kind] + 7) // 8) for x in runs]
        self.numbers.append((each, numbers))

    def add(self, layer, start):
        """Adds the values of a layer. `start` begins their names, so that two layers never use the same."""
        self.named += [(f"{start}_{name}", form) for name, form in layer.named]
        self.numbers += layer.numbers

    def write(self, path, wanted):
        """Writes the names of the numbers, the numbers and the wanted results, in three files."""
        path.with_name(path.name + ".names").write_text("".join(f"{name} {form}\n" for name, form in self.named))
        given = [runs[0] for _, runs in self.numbers]
        given += [runs[r] for r in range(1, self.runs) for each, runs in self.numbers if each]
        path.with_name(path.name + ".given").write_bytes(b"".join(given))
        path.with_name(path.name + ".wanted").write_bytes(wanted.float().contiguous().numpy().tobytes())
