"""Writes a small layer or a small model as a program of Trognon, with its numbers. Each file
`official.py` of the tests uses it."""

import re

import torch


def half(x):
    return x.half().double()


class Text:
    def __init__(self, tokens, length):
        self.tokens, self.runs = tokens, length // tokens
        self.gives, self.lines, self.numbers = [], [], []

    def give(self, name, kind, value, below=None):
        """`value` is a tensor given once, or a function that takes a run and returns its tensor."""
        each = callable(value)
        runs = [value(r) for r in range(self.runs)] if each else [value]
        runs = [x if x.ndim == 2 else x.reshape(1, -1) for x in runs]
        rows, row = runs[0].shape
        self.gives.append(f"give {name} {kind} {row} x {rows}" + (f" below {below}" if below else ""))
        dtype = {"half": torch.float16, "single": torch.float32, "whole": torch.int32}.get(kind)
        if dtype:
            numbers = [x.to(dtype).contiguous().numpy().tobytes() for x in runs]
        else:
            # A value of 8 or 4 bits is only given zeros. The program writes its other numbers.
            assert not any(x.any() for x in runs)
            numbers = [bytes((x.numel() * {"quarter": 8, "eighth": 4}[kind] + 7) // 8) for x in runs]
        self.numbers.append((name, each, numbers))

    def add(self, layer, i):
        """Adds the lines of layer `i`. Its names change, so that two layers never use the same one.
        For example, in layer 0, `keep` becomes `l0_keep`, `stream_2` becomes `l0_2` and `out_2`
        becomes `l1_2`, which is the stream that layer 1 reads."""
        names = {name for name, _, _ in layer.numbers}
        for line in layer.lines:
            names.update(re.findall(r"\w+", line.removeprefix("want ").split(" = ")[0].split("[")[0]))

        def named(found):
            name = found[0]
            if stream := re.fullmatch(r"(stream|out)_(\d)", name):
                return f"l{i + (stream[1] == 'out')}_{stream[2]}"
            return f"l{i}_{name}" if name in names else name

        rename = lambda line: re.sub(r"\w+", named, line)
        self.gives += ["give " + rename(line.removeprefix("give ")) for line in layer.gives]
        self.lines += [rename(line.removeprefix("want ")) for line in layer.lines]
        self.numbers += [(rename(name), each, runs) for name, each, runs in layer.numbers]

    def write(self, path, wanted):
        """Writes the program, the numbers that it is given and the wanted results, in three files."""
        each = " ".join(name for name, each, _ in self.numbers if each)
        text = "\n".join(["trognon program 1", f"# {each}", *self.gives, *self.lines])
        path.with_name(path.name + ".program").write_text(text + "\n")
        given = [runs[0] for _, _, runs in self.numbers]
        given += [runs[r] for r in range(1, self.runs) for _, each, runs in self.numbers if each]
        path.with_name(path.name + ".given").write_bytes(b"".join(given))
        path.with_name(path.name + ".wanted").write_bytes(wanted.float().contiguous().numpy().tobytes())
