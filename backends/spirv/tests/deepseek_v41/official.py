"""Calculates a small model of DeepSeek V4.1 Flash with the official code, on random numbers. It
writes programs of Trognon that take 1 or 16 tokens at each run, the numbers that each program is
given, and the results of the official code.

It needs torch, and the file `inference/model.py` of commit 314113f8a7dadb388215396ba5fbee2c610a04d6
of https://huggingface.co/deepseek-ai/DeepSeek-V4.1-Flash. It writes the files in its own folder:

    python official.py MODEL.PY

`model_1` takes 1 token at each run, and `model_16` takes 16. The files have the same form as those
of the folder `qwen4`.

The calculation is different from the official one in these points:

- The kernels of the official code are made for graphics cards. Its attention, the calculation that
  mixes the streams, the rounding of numbers to 8 and 4 bits, and the products of rounded numbers
  are written again here, from its file `kernel.py`.
- The official code can store weights in 8 or 4 bits. Here 16 bits hold every weight exactly.
- The official code calculates in 16 and 32 bits. Here it calculates in 64 bits.
- The official code finds, from the last tokens, which rows of its tables to read. Here these rows
  are random numbers, so the test does not check how they are found and read.
- The small model reads only text. It has neither the part that reads images nor the layers that
  guess the next tokens in advance.
"""

import sys
import types
from pathlib import Path

import torch

sys.path.append(str(Path(__file__).parents[1] / "common"))
from program import Text, half

WIDTH, STREAMS, VOCABULARY, LENGTH = 32, 4, 64, 64
HEADS, HEAD, TURNING, LOW, PARTS, PART_LOW, WINDOW = 4, 32, 8, 32, 2, 32, 8
SEARCH_HEADS, SEARCH_HEAD, FOUND, BLOCK, BLOCKS = 4, 32, 4, 4, 3
EXPERTS, CHOSEN, HIDDEN, LIMIT, SCALE = 8, 2, 32, 0.5, 1.5
ROUNDS, SMALL, FLOOR = 3, "0.000001", "0.00000000000000000001"
# For each layer, how many tokens become one row of the memory that it reads. 0 is for a layer that
# reads only the last tokens.
RATIOS = (0, 2, 2, 1, 1)
MEMORY_LAYERS, SEARCH_LAYERS, BLOCK_LAYER, TABLE_LAYER = (1, 3), (1, 3, 4), 3, 0
# The official code gives each head one more score, the sink, for a row whose value is 0. Here this
# row is the first one of `near`. So a key has four more numbers than a head: the first of them is 1
# in this row and 0 in the others, and the last three are always 0.
WIDE = HEAD + 4


def attention(q, kv, sinks, places, scale):
    scores = torch.einsum("bshd,bnd->bshn", q, kv) * scale
    read = torch.zeros(*places.shape[:2], kv.shape[1] + 1, dtype=torch.bool)
    read.scatter_(2, torch.where(places < 0, kv.shape[1], places).long(), True)
    scores = scores.masked_fill(~read[:, :, None, :-1], -torch.inf)
    sinks = sinks[None, None, :, None].expand(*scores.shape[:3], 1)
    return torch.cat([scores, sinks], -1).softmax(-1)[..., :-1] @ kv[:, None]


def mixes(x, scale, base, streams, rounds, floor):
    before = torch.sigmoid(x[..., :streams] * scale[0] + base[:streams]) + floor
    after = 2 * torch.sigmoid(x[..., streams : 2 * streams] * scale[1] + base[streams : 2 * streams])
    between = (x[..., 2 * streams :] * scale[2] + base[2 * streams :]).unflatten(-1, (streams, streams))
    between = between.softmax(-1) + floor
    for i in range(rounds):
        if i > 0:
            between = between / (between.sum(-1, keepdim=True) + floor)
        between = between / (between.sum(-2, keepdim=True) + floor)
    return before, after, between


def nearest(x, largest, smallest_exponent, fraction):
    """The number of a format that is the nearest to `x`. `largest` is the largest number of the
    format, `smallest_exponent` the exponent of its smallest numbers, and `fraction` how many bits
    follow the first one."""
    x = x.clamp(-largest, largest)
    exponent = torch.frexp(x)[1] - 1
    step = 2.0 ** (exponent.clamp(min=smallest_exponent) - fraction)
    return torch.round(x / step) * step


QUARTER, EIGHTH = (448, -6, 3), (6, 0, 1)


def divided(x, group, format, least, scale_of):
    """Divides the numbers of each group by a number that the group shares, and rounds them to the
    format. Returns the rounded numbers and the shared ones. The largest number of a group, without
    its sign, counts as at least `least`. `scale_of` makes the shared number from this one divided by
    the largest number of the format."""
    groups = x.unflatten(-1, (-1, group))
    scale = scale_of(groups.abs().amax(-1, keepdim=True).clamp(min=least) / format[0])
    return nearest(groups / scale, *format), scale


def power_above(x):
    """The smallest power of two that is not below `x`, or 1 when `x` is 0."""
    fraction, exponent = torch.frexp(x)
    return 2.0 ** (exponent - (fraction == 0.5).long())


def act_quant(x, group, scale_fmt=None, scale_dtype=None, inplace=False):
    codes, scale = divided(x, group, QUARTER, 1e-4, power_above)
    return x.copy_((codes * scale).flatten(-2)) if inplace else (codes, scale)


def fp4_act_quant(x, group, inplace, scale_dtype=None):
    of_quarters = lambda x: nearest(x, *QUARTER)
    scale_of = power_above if scale_dtype is None else of_quarters
    codes, scale = divided(x, group, EIGHTH, 0 if scale_dtype is None else 6 * 2**-9, scale_of)
    return x.copy_((codes * scale).flatten(-2))


def fp8_gemm(x, scale, weight, *_, **__):
    return (x * scale).flatten(-2) @ weight.T


def official_code(path):
    """The official file, in 64 bits, with the calculations above."""
    others = {
        "kernel": dict(act_quant=act_quant, fp4_act_quant=fp4_act_quant, fp4_gemm=None, fp8_gemm=fp8_gemm,
                       hc_split_sinkhorn=mixes, sparse_attn=attention),
        "image_processor": dict(IMAGE=0, IMAGE_END=0, IMAGE_NEW_LINE=0, IMAGE_START=0),
        "vision": dict(Aligner=None, ViT=None),
        "engram": dict(NgramHashState=lambda *_: None, EngramLayout=types.SimpleNamespace(
            from_args=lambda args: types.SimpleNamespace(
                layer_ids=args.engram_layer_ids, num_embeddings=(8,), max_ngram_size=2, n_heads=1, head_dim=WIDTH))),
    }
    for name, members in others.items():
        sys.modules[name] = types.ModuleType(name)
        vars(sys.modules[name]).update(members)
    code = Path(path).read_text().replace("torch.float32", "torch.float64").replace(".float()", ".double()")
    # The official code rounds the numbers that a weight of 8 or 4 bits multiplies. Here these
    # weights are not in 8 or 4 bits, but the numbers are rounded in the same way.
    code = code.replace("weight.dtype == torch.float8_e4m3fn", "hasattr(weight, 'scale')")
    code = code.replace("weight.dtype == torch.float4_e2m1fn_x2", "False")
    module = sys.modules["official"] = types.ModuleType("official")
    exec(compile(code, path, "exec"), vars(module))
    return module


def numbers(name, shape):
    """Random weights with sizes like those of a trained model, which 16 bits hold exactly."""
    x = torch.randn(shape)
    if name.endswith(("norm.weight", "q_weight", "k_weight", "scale")):
        return half(1 + 0.2 * x)
    if name.endswith(("embed.weight", "sink", "base")):
        return half(x)
    if name.endswith("bias"):
        return half(x / 10)
    return half(x / shape[-1] ** 0.5)


def part(weights, start):
    """The weights whose names begin with `start`, under their names without `start`."""
    return {n.removeprefix(start): w for n, w in weights.items() if n.startswith(start)}


def total(line, count=STREAMS):
    return " + ".join(line(i) for i in range(count))


def least(x, most):
    return f"-max(-{x}, -{most})"


class Model(Text):
    def __init__(self, tokens):
        super().__init__(tokens, LENGTH)
        self.now = lambda r: torch.arange(r * tokens, (r + 1) * tokens)
        # How many rows each layer keeps for the last tokens: the `WINDOW - 1` tokens before a run,
        # and the tokens of the run.
        self.ring = WINDOW + tokens - 1

    def constants(self, turns):
        """Gives the values that several layers use. `turns` holds two tensors of complex numbers, for
        the layers without memory, then for those with one. The two parts of each complex number are
        a cosine and a sine for one position."""
        tokens = self.tokens
        other = torch.arange(HEAD)
        other[-TURNING:] = other[-TURNING:].reshape(-1, 2).flip(1).reshape(-1)
        self.give("other", "whole", other, HEAD)
        heads = torch.arange(HEADS)[:, None] * HEAD
        self.give("other_heads", "whole", (heads + other).reshape(-1), HEADS * HEAD)
        self.give("in_head", "whole", torch.arange(HEAD).repeat(HEADS), HEAD)
        spread = torch.arange(WIDE) % HEAD
        self.give("spread", "whole", spread, HEAD)
        self.give("spread_heads", "whole", (heads + spread).reshape(-1), HEADS * HEAD)
        is_open = (torch.arange(WIDE) < HEAD).double()
        self.give("open", "half", is_open)
        self.give("open_heads", "half", is_open.repeat(HEADS))

        def turned(turn, at):
            """The cosines and the sines for these positions. Only the last `TURNING` numbers of a
            head change with the position. The others get 1 and 0, so they stay the same."""
            c, s = torch.ones(len(at), HEAD), torch.zeros(len(at), HEAD)
            c[:, -TURNING:] = turn.real[at].repeat_interleave(2, 1)
            s[:, -TURNING:] = turn.imag[at].repeat_interleave(2, 1)
            s[:, -TURNING::2] *= -1
            return c, s

        for name, turn in [("near", turns[0]), ("far", turns[1])]:
            self.give(f"cosines_{name}", "single", lambda r, t=turn: turned(t, self.now(r))[0])
            self.give(f"sines_{name}", "single", lambda r, t=turn: turned(t, self.now(r))[1])
        for ratio in sorted({r for r in RATIOS if r}):
            # The rows of the memory that the tokens of a run complete or begin.
            rows = lambda r, ratio=ratio: self.now(r)[::ratio] // ratio
            size = LENGTH // ratio
            self.give(f"new_rows_{ratio}", "whole", lambda r, f=rows: f(r)[:, None], size)
            self.give(f"row_cosines_{ratio}", "single", lambda r, f=rows, n=ratio: turned(turns[1], f(r) * n)[0])
            self.give(f"row_sines_{ratio}", "single", lambda r, f=rows, n=ratio: turned(turns[1], f(r) * n)[1])
            full = lambda r, n=ratio: (self.now(r) + 1) // n
            self.give(f"complete_{ratio}", "whole", lambda r, f=full: f(r)[:, None], size + 1)
            for k in range(ratio if ratio > 1 else 0):
                member = lambda r, f=rows, n=ratio, k=k: f(r)[:, None] * n + k
                self.give(f"member_{ratio}_{k}", "whole", member, LENGTH)
        # To find the largest number of each group that shares a number. `eight` gives the places of
        # the numbers in each group of 8. `then` gives the places of these groups of 8 in each larger
        # group. `shared` gives, for each number, the place of its larger group.
        for width in [HEAD, HEADS * HEAD]:
            for k in range(8):
                self.give(f"eight_{width}_{k}", "whole", torch.arange(width // 8) * 8 + k, width)
            for group in {HEAD: [16, 32], HEADS * HEAD: [32]}[width]:
                for k in range(group // 8):
                    self.give(f"then_{width}_{group}_{k}", "whole", torch.arange(width // group) * (group // 8) + k, width // 8)
                self.give(f"shared_{width}_{group}", "whole", torch.arange(width) // group, width // group)
        self.give("spread_shared", "whole", spread // 16, HEAD // 16)
        self.give("chosen_expert", "whole", torch.arange(CHOSEN).repeat(tokens)[:, None], CHOSEN)
        self.give("ones", "single", torch.ones(tokens, CHOSEN))
        self.give("token_rows", "whole", lambda r: self.now(r)[:, None], LENGTH)
        self.give("search_heads", "whole", torch.arange(SEARCH_HEADS).repeat(tokens, 1), SEARCH_HEADS)
        # For each number of the table that mixes the streams, the places of the numbers of the same
        # row (`first` in the value that ends with `_all`, `across` in the table), then of those of
        # the same column (`down`).
        at = torch.arange(STREAMS**2)
        for k in range(STREAMS):
            self.give(f"first_{k}", "whole", 2 * STREAMS + at // STREAMS * STREAMS + k, (2 + STREAMS) * STREAMS)
            self.give(f"across_{k}", "whole", at // STREAMS * STREAMS + k, STREAMS**2)
            self.give(f"down_{k}", "whole", k * STREAMS + at % STREAMS, STREAMS**2)
        # To choose the best blocks of the memory. The last block that has a complete row gets a very
        # large score, so it is always chosen.
        rows = LENGTH // RATIOS[BLOCK_LAYER]
        blocks = rows // BLOCK
        for k in range(BLOCK):
            self.give(f"in_block_{k}", "whole", torch.arange(blocks) * BLOCK + k, rows)
        self.give("block_of", "whole", torch.arange(rows) // BLOCK, blocks)
        last = lambda r: ((self.now(r) + 1) // RATIOS[BLOCK_LAYER] - 1) // BLOCK
        is_last = lambda r: torch.nn.functional.one_hot(last(r), blocks) * 1e30
        self.give("last_block", "single", is_last)
        self.give("started_blocks", "whole", lambda r: last(r)[:, None] + 1, blocks + 1)
        self.give("all_blocks", "whole", torch.full((tokens, 1), BLOCKS), BLOCKS + 1)
        self.give("all_experts", "whole", torch.full((tokens, 1), EXPERTS), EXPERTS + 1)

    def codes(self, name, value, format, width=HEAD, group=32):
        """Adds the lines that divide each group of numbers of `value` by a number that the group
        shares, and store the results in 8 or 4 bits. `NAME_codes` holds the results, and
        `NAME_shared` the shared numbers."""
        largest = lambda all: all[0] if len(all) == 1 else f"max({all[0]}, {largest(all[1:])})"
        eight = [f"{value}[eight_{width}_{k}]" for k in range(8)]
        self.lines.append(f"{name}_eight = single({largest([f'{sign}{x}' for x in eight for sign in ['', '-']])})")
        most = largest([f"{name}_eight[then_{width}_{group}_{k}]" for k in range(group // 8)])
        # The power of two nearest to `x * 1.5` is the smallest one that is not below `x`.
        shared = {
            ("quarter", 32): f"power(max({most}, 0.0001) * 1.5 / 448)",
            ("eighth", 32): f"power({most} * 1.5 / 6)",
            ("eighth", 16): f"quarter(max({most}, {6 * 2**-9}) / 6)",
        }[format, group]
        self.lines += [
            f"want {name}_shared = {shared}",
            f"want {name}_codes = {format}({value} / {name}_shared[shared_{width}_{group}])",
        ]

    def round(self, value, format, width=HEAD):
        """Adds the lines that round `value` as the official code does. `VALUE_rounded` holds the
        rounded numbers."""
        self.codes(value, value, format, width)
        self.lines.append(f"{value}_rounded = {value}_codes * {value}_shared[shared_{width}_32]")

    def turn(self, value, other, cosines, sines, sign="+"):
        return f"{value} * {cosines} {sign} {value}[{other}] * {sines}"

    def mix(self, name, streams, fn, scale, base):
        """Adds the lines that calculate how much the next block reads of each stream, how much each
        stream takes of the result of this block, and how much each new stream takes of the old ones.
        Returns the name of the table that holds these last numbers."""
        for s in range(STREAMS):
            self.give(f"{name}_fn_{s}", "half", fn[:, s * WIDTH : (s + 1) * WIDTH])
        sizes = torch.tensor([STREAMS, STREAMS, STREAMS**2])
        self.give(f"{name}_scale", "single", scale.repeat_interleave(sizes))
        self.give(f"{name}_base", "single", base)
        made = total(lambda s: f"matrix_product({streams}_{s}, {name}_fn_{s})")
        squares = total(lambda s: f"sum({streams}_{s} * {streams}_{s})")
        self.lines += [
            f"{name}_all = single(({made}) / sqrt(({squares}) / {STREAMS * WIDTH} + {FLOOR}) * {name}_scale + {name}_base)",
            f"{name}_reads = single(1 / (1 + exp(-{name}_all[0 to {STREAMS}])) + {SMALL})",
            f"{name}_takes = single(2 / (1 + exp(-{name}_all[{STREAMS} to {2 * STREAMS}])))",
        ]
        own = f"{name}_all[{2 * STREAMS} to {(2 + STREAMS) * STREAMS}]"
        self.lines.append(
            f"{name}_table_0 = single(1 / ({total(lambda k: f'exp({name}_all[first_{k}] - {own})')}) + {SMALL})"
        )
        sides = ["down"] + ["across", "down"] * (ROUNDS - 1)
        for i, side in enumerate(sides):
            old = f"{name}_table_{i}"
            self.lines.append(
                f"{name}_table_{i + 1} = single({old} / ({total(lambda k: f'{old}[{side}_{k}]')} + {SMALL}))"
            )
        return f"{name}_table_{len(sides)}"

    def block(self, name, streams, weights, kind, reads, calculate):
        """Adds the lines of one block: what it reads of the streams, its calculation, and the new
        streams. `reads` names how much it reads of each stream, which the block before calculated.
        The first block has none and reads only the first stream. Returns the name that the next
        block takes as `reads`."""
        table = self.mix(name, streams, *(weights[f"hc_{kind}_{w}"] for w in ["fn", "scale", "base"]))
        self.give(f"{name}_norm", "half", weights[f"{kind}_norm.weight"])
        inside = f"{streams}_0" if reads is None else total(lambda s: f"{reads}[{s} to {s + 1}] * {streams}_{s}")
        self.lines.append(f"{name}_mixed = {inside}")
        self.lines.append(f"{name}_in = rms_norm({name}_mixed, {name}_norm, floor = {FLOOR})")
        calculate(name)
        for k in range(STREAMS):
            old = total(lambda j: f"{table}[{j * STREAMS + k} to {j * STREAMS + k + 1}] * {streams}_{j}")
            self.lines.append(f"{name}_{k} = {name}_takes[{k} to {k + 1}] * {name}_out + {old}")
        return f"{name}_reads"

    def tables(self, name, streams, weights, features):
        """Adds the lines that change each stream with the rows of the tables. The program does not
        read the tables. It is given their rows as `features`."""
        self.give("features", "half", lambda r: features[self.now(r)])
        self.give("to_value", "half", weights["wkv.weight"][STREAMS * WIDTH :])
        self.round("features", "quarter")
        self.lines.append("value = matrix_product(features_rounded, to_value)")
        for s in range(STREAMS):
            self.give(f"to_key_{s}", "half", weights["wkv.weight"][s * WIDTH : (s + 1) * WIDTH])
            self.give(f"query_scale_{s}", "half", weights["q_weight"][s])
            self.give(f"key_scale_{s}", "half", weights["k_weight"][s])
            size = f"max(match_{s}, -match_{s})"
            self.lines += [
                f"match_{s} = single(sum(rms_norm(matrix_product(features_rounded, to_key_{s}), key_scale_{s}, floor = {FLOOR}) * rms_norm({streams}_{s}, query_scale_{s}, floor = {FLOOR})) / {WIDTH ** 0.5})",
                f"root_{s} = single(match_{s} / max({size}, 0.000000000000000000000000000001) * sqrt(max({size}, {SMALL})))",
                f"{name}_{s} = {streams}_{s} + value / (1 + exp(-root_{s}))",
            ]

    def memory(self, name, i, w):
        """Adds the lines that write the memory of layer `i`, which the layers after it can read too.
        Every `ratio` tokens become one row in `memory`, stored in 4 bits, with its shared numbers in
        `memory_shared`. They also become one row in `found`, which is used to search the memory."""
        ratio, size = RATIOS[i], LENGTH // RATIOS[i]
        self.give(f"to_row_{i}", "half", w["compressor.wkv.weight"])
        self.give(f"row_scale_{i}", "half", w["compressor.norm.weight"])
        made = f"matrix_product({name}_in, to_row_{i})"
        if ratio > 1:
            self.give(f"to_share_{i}", "half", w["compressor.wgate.weight"])
            self.give(f"raw_{i}", "half", torch.zeros(LENGTH, HEAD))
            self.give(f"shares_{i}", "half", torch.zeros(LENGTH, HEAD))
            self.lines += [
                f"raw_{i}[rows token_rows] = {made}",
                f"shares_{i}[rows token_rows] = matrix_product({name}_in, to_share_{i})",
            ]
            of = lambda value, k: f"{value}_{i}[rows member_{ratio}_{k}]"
            share = lambda k: total(lambda m: f"exp({of('shares', m)} - {of('shares', k)})", ratio)
            self.lines.append(f"together_{i} = {total(lambda k: f'{of('raw', k)} / ({share(k)})', ratio)}")
            made = f"together_{i}"
        turned = lambda x: self.turn(x, "other", f"row_cosines_{ratio}", f"row_sines_{ratio}")
        self.give(f"to_found_{i}", "half", w["indexer.wk.weight"])
        self.give(f"found_scale_{i}", "half", w["indexer.k_norm.weight"])
        self.give(f"memory_{i}", "eighth", torch.zeros(size, HEAD))
        self.give(f"memory_shared_{i}", "quarter", torch.zeros(size, HEAD // 16))
        self.give(f"found_{i}", "half", torch.zeros(size, SEARCH_HEAD))
        self.lines += [
            f"row_{i} = rms_norm({made}, row_scale_{i}, floor = {FLOOR})",
            f"new_found_{i} = rms_norm(matrix_product(row_{i}, to_found_{i}), found_scale_{i}, floor = {FLOOR})",
            f"turned_found_{i} = {turned(f'new_found_{i}')}",
            f"turned_row_{i} = {turned(f'row_{i}')}",
        ]
        self.round(f"turned_found_{i}", "eighth")
        self.codes(f"turned_row_{i}", f"turned_row_{i}", "eighth", group=16)
        self.lines += [
            f"found_{i}[rows new_rows_{ratio}] = turned_found_{i}_rounded * 1",
            f"memory_{i}[rows new_rows_{ratio}] = eighth(turned_row_{i}_codes)",
            f"memory_shared_{i}[rows new_rows_{ratio}] = quarter(turned_row_{i}_shared)",
        ]

    def search(self, name, i, w):
        """Adds the lines that choose, for each token, the `FOUND` rows of the memory with the largest
        scores, and copy them into `near`."""
        ratio, tokens = RATIOS[i], self.tokens
        source = max(m for m in MEMORY_LAYERS if m <= i)
        self.give(f"to_search_{i}", "half", w["indexer.wq_b.weight"])
        self.give(f"to_weights_{i}", "half", w["indexer.weights_proj.weight"])
        repeated = lambda x: f"{x}[rows repeated {SEARCH_HEADS}]"
        turned = self.turn(f"search_{i}", "other", repeated("cosines_far"), repeated("sines_far"))
        self.lines += [
            f"search_{i} = matrix_product({repeated(f'{name}_low_rounded')}, to_search_{i}[rows search_heads by {SEARCH_HEAD}], matrices = {SEARCH_HEADS * tokens})",
            f"turned_search_{i} = {turned}",
        ]
        self.round(f"turned_search_{i}", "eighth")
        self.lines += [
            f"weights_{i} = single(matrix_product({name}_in, to_weights_{i}) / {(SEARCH_HEADS * SEARCH_HEAD) ** 0.5})",
            f"scores_{i} = mix(max(0, matrix_product(turned_search_{i}_rounded, found_{source})), weights_{i})",
        ]
        scores = f"scores_{i}"
        if i == BLOCK_LAYER:
            best = f"{scores}[in_block_0]"
            for k in range(1, BLOCK):
                best = f"max({best}, {scores}[in_block_{k}])"
            self.lines += [
                f"block_scores = single({best} + last_block)",
                f"want best_blocks = choose(block_scores, started_blocks, count = {BLOCKS})",
                "kept_scores = single(block_scores[best_blocks])",
                "want lowest = choose(single(-kept_scores), all_blocks, count = 1)",
                "limit = single(kept_scores[lowest])",
            ]
        elif i > BLOCK_LAYER:
            # A row of a block that was not chosen gets a very low score.
            huge = "1" + "0" * 30
            scores += f" - {huge} * max(0, limit - block_scores[block_of])"
        self.lines += [
            f"want best_{i} = choose(single({scores}), complete_{ratio}, count = {FOUND})",
            f"near_{i}[rows chosen_rows_{i}] = memory_{source}[rows best_{i}][spread] * memory_shared_{source}[rows best_{i}][spread_shared] * open",
        ]

    def attention(self, i, w):
        """Gives the values of the attention of layer `i`. Returns the function that adds its lines.

        A group is a layer that searches the memory and the layers after it that use the rows it has
        chosen. A layer without memory is a group alone. All the layers of a group read the same value
        `near`. It holds the row of the sink, the last tokens of each layer of the group, and the
        chosen rows of the memory."""
        tokens, ratio = self.tokens, RATIOS[i]
        group = max([g for g in SEARCH_LAYERS if g <= i], default=i) if ratio else i
        layers = [j for j in range(group, len(RATIOS)) if RATIOS[j] == ratio and not (j > group and j in SEARCH_LAYERS)]
        chosen_at = 1 + len(layers) * self.ring
        rows = chosen_at + (tokens * FOUND if ratio else 0)
        window_at = 1 + layers.index(i) * self.ring
        kind = "far" if ratio else "near"
        if i == group:
            first = torch.zeros(rows, WIDE)
            first[0, HEAD] = 1
            self.give(f"near_{group}", "half", first)
            if ratio:
                at = chosen_at + torch.arange(tokens * FOUND).reshape(tokens, FOUND)
                self.give(f"chosen_rows_{group}", "whole", at, rows)

        def read(token):
            """The places of the rows that a token reads, then zeros up to a fixed length, and how
            many of these places count."""
            last = [window_at + t % self.ring for t in range(max(0, token - WINDOW + 1), token + 1)]
            found = min(FOUND, (token + 1) // ratio) if ratio else 0
            at = [0, *last, *(chosen_at + token % tokens * FOUND + k for k in range(found))]
            most = 1 + WINDOW + (FOUND if ratio else 0)
            return at + [0] * (most - len(at)), len(at)

        self.give(f"read_{i}", "whole", lambda r: torch.tensor([read(t)[0] for t in self.now(r).tolist()]), rows)
        most = 2 + WINDOW + (FOUND if ratio else 0)
        self.give(f"filled_{i}", "whole", lambda r: torch.tensor([[read(t)[1]] for t in self.now(r).tolist()]), most)
        self.give(f"window_{i}", "whole", lambda r: window_at + self.now(r)[:, None] % self.ring, rows)
        self.give(f"to_low_{i}", "half", w["wq_a.weight"])
        self.give(f"low_scale_{i}", "half", w["q_norm.weight"])
        self.give(f"to_queries_{i}", "half", w["wq_b.weight"])
        self.give(f"to_keys_{i}", "half", w["wkv.weight"])
        self.give(f"key_scale_of_{i}", "half", w["kv_norm.weight"])
        sinks = torch.zeros(HEADS, WIDE).double()
        sinks[:, HEAD] = w["attn_sink"]
        self.give(f"sinks_{i}", "half", sinks.reshape(-1))

        def calculate(name):
            heads = lambda x: f"{x}_{kind}[in_head]"
            self.round(f"{name}_in", "quarter")
            self.lines.append(f"{name}_low = rms_norm(matrix_product({name}_in_rounded, to_low_{i}), low_scale_{i}, floor = {FLOOR})")
            self.round(f"{name}_low", "quarter")
            if i in MEMORY_LAYERS:
                self.memory(name, i, w)
            if i in SEARCH_LAYERS:
                self.search(name, i, w)
            table = f"near_{group}[rows read_{i}]"
            self.lines += [
                f"queries_{i} = matrix_product({name}_low_rounded, to_queries_{i})",
                f"turned_{i} = ({self.turn(f'queries_{i}', 'other_heads', heads('cosines'), heads('sines'))}) / {HEAD ** 0.5}",
                f"keys_{i} = rms_norm(matrix_product({name}_in_rounded, to_keys_{i}), key_scale_of_{i}, floor = {FLOOR})",
                f"turned_keys_{i} = {self.turn(f'keys_{i}', 'other', f'cosines_{kind}', f'sines_{kind}')}",
            ]
            self.round(f"turned_keys_{i}", "quarter")
            self.lines += [
                f"near_{group}[rows window_{i}] = turned_keys_{i}_rounded[spread] * open",
                f"attended_{i} = attention(turned_{i}[spread_heads] * open_heads + sinks_{i}, {table}, {table}[0 to {HEAD}], filled_{i}, sets = {tokens})",
                f"back_{i} = {self.turn(f'attended_{i}', 'other_heads', heads('cosines'), heads('sines'), '-')}",
            ]
            self.round(f"back_{i}", "quarter", HEADS * HEAD)
            size = HEADS * HEAD // PARTS
            for g in range(PARTS):
                cut = slice(g * PART_LOW, (g + 1) * PART_LOW)
                self.give(f"part_{i}_{g}", "half", w["wo_a.weight"][cut])
                self.give(f"to_width_{i}_{g}", "half", w["wo_b.weight"][:, cut])
                self.lines.append(f"parted_{i}_{g} = matrix_product(back_{i}_rounded[{g * size} to {(g + 1) * size}], part_{i}_{g})")
                self.round(f"parted_{i}_{g}", "quarter")
            out = lambda g: f"matrix_product(parted_{i}_{g}_rounded, to_width_{i}_{g})"
            self.lines.append(f"{name}_out = {total(out, PARTS)}")

        return calculate

    def experts(self, i, w):
        tokens = self.tokens
        both = lambda e: torch.cat([w[f"{e}.w1.weight"], w[f"{e}.w3.weight"]])
        self.give(f"to_notes_{i}", "half", w["gate.weight"])
        self.give(f"notes_base_{i}", "single", w["gate.bias"])
        self.give(f"first_{i}_of_experts", "half", torch.cat([both(f"experts.{e}") for e in range(EXPERTS)]))
        self.give(f"second_{i}_of_experts", "half", torch.cat([w[f"experts.{e}.w2.weight"] for e in range(EXPERTS)]))
        self.give(f"first_{i}_of_all", "half", both("shared_experts"))
        self.give(f"second_{i}_of_all", "half", w["shared_experts.w2.weight"])

        def bent(x):
            gate = f"({least(f'{x}[0 to {HIDDEN}]', LIMIT)})"
            up = f"max(-{LIMIT}, {least(f'{x}[{HIDDEN} to {2 * HIDDEN}]', LIMIT)})"
            return f"{gate} / (1 + exp(-{gate})) * {up}"

        def calculate(name):
            note = f"raw_notes_{i}"
            each = f"matrices = {tokens * CHOSEN}"
            self.round(f"{name}_in", "quarter")
            self.lines += [
                f"{note} = matrix_product({name}_in, to_notes_{i})",
                f"notes_{i} = single(sqrt(max({note}, 0) + log(1 + exp(-max({note}, -{note})))))",
                f"want experts_{i} = choose(single(notes_{i} + notes_base_{i}), all_experts, count = {CHOSEN})",
                f"share_{i} = single(notes_{i}[experts_{i}] / sum(notes_{i}[experts_{i}]) * {SCALE})",
                f"inside_{i} = matrix_product({name}_in_rounded[rows repeated {CHOSEN}], first_{i}_of_experts[rows experts_{i} by {2 * HIDDEN}], {each})",
                f"bent_{i} = {bent(f'inside_{i}')} * share_{i}[rows repeated {CHOSEN}][chosen_expert]",
                f"shared_{i} = matrix_product({name}_in_rounded, first_{i}_of_all)",
                f"shared_bent_{i} = {bent(f'shared_{i}')}",
            ]
            self.round(f"bent_{i}", "quarter")
            self.round(f"shared_bent_{i}", "quarter")
            self.lines += [
                f"from_experts_{i} = mix(matrix_product(bent_{i}_rounded, second_{i}_of_experts[rows experts_{i} by {WIDTH}], {each}), ones)",
                f"{name}_out = from_experts_{i} + matrix_product(shared_bent_{i}_rounded, second_{i}_of_all)",
            ]

        return calculate


def clear_choices(model):
    """Draws random tokens and random rows of the tables, one token after the other. It draws a token
    again when the official model chooses between two scores that are almost equal for it. With such
    scores, a rounding error can change what is chosen. The result is then very different, although
    no kernel is wrong. Returns the tokens, the rows and the results of the official model."""
    gaps, topk = [], torch.Tensor.topk

    def look(scores, count, **how):
        if count < scores.shape[-1]:
            row = scores.reshape(-1, scores.shape[-1])[-1]
            best = row.sort(descending=True).values
            if best[count].isfinite() and best[count - 1].isfinite():
                gaps.append(((best[count - 1] - best[count]) / row[row.isfinite()].abs().max()).item())
        return topk(scores, count, **how)

    torch.Tensor.topk = look
    ids, features = torch.zeros(1, 0, dtype=torch.long), torch.zeros(0, WIDTH)
    while len(features) < LENGTH:
        gaps.clear()
        more_ids = torch.cat([ids, torch.randint(VOCABULARY, (1, 1))], 1)
        more_features = torch.cat([features, half(torch.randn(1, WIDTH))])
        logits = official_logits(model, more_ids, more_features)
        if min(gaps) > 0.003:
            ids, features = more_ids, more_features
    torch.Tensor.topk = topk
    return ids, features, logits


class Rows(torch.nn.Module):
    """Takes the place of the tables in the official model, and gives random rows."""

    def __init__(self, rows):
        super().__init__()
        self.rows = rows

    def forward(self, _):
        return self.rows[None, :, None]


def official_logits(model, ids, features):
    model.layers[TABLE_LAYER].engram._modules["embed"] = Rows(features)
    model.engram_hash = lambda ids, *_: ids[:, :, None, None]
    return model(ids)[1][0]


@torch.no_grad()
def main(path):
    official = official_code(path)
    torch.set_default_dtype(torch.float64)
    torch.manual_seed(7)
    model = official.Transformer(official.ModelArgs(
        max_batch_size=1, max_seq_len=LENGTH, temperature=0, dtype="fp8", expert_dtype=None,
        vocab_size=VOCABULARY, dim=WIDTH, moe_inter_dim=HIDDEN, n_layers=len(RATIOS), n_mtp_layers=0, n_heads=HEADS,
        n_routed_experts=EXPERTS, n_activated_experts=CHOSEN, route_scale=SCALE, swiglu_limit=LIMIT,
        q_lora_rank=LOW, head_dim=HEAD, rope_head_dim=TURNING, o_groups=PARTS, o_lora_rank=PART_LOW,
        window_size=WINDOW, compress_ratios=RATIOS, kv_source_layers=MEMORY_LAYERS,
        index_source_layers=SEARCH_LAYERS, compress_rope_theta=160000, original_seq_len=65536, rope_factor=16,
        index_n_heads=SEARCH_HEADS, index_head_dim=SEARCH_HEAD, index_topk=FOUND,
        candidate_source_layer=BLOCK_LAYER, candidate_topk_blocks=BLOCKS, candidate_block_size=BLOCK,
        hc_mult=STREAMS, hc_sinkhorn_iters=ROUNDS, engram_layer_ids=(TABLE_LAYER,), engram_num_embeddings=(8,),
        engram_max_ngram_size=2, engram_n_heads=1, engram_head_dim=WIDTH,
    )).double()
    for name, weight in model.named_parameters():
        weight.data = numbers(name, weight.shape)
    weights = {name: weight.detach() for name, weight in model.named_parameters()}
    # The official model gives the scores of the last token only, unless it is asked for all.
    scores_of = model.head.forward
    model.head.forward = lambda x: scores_of(x, full_logits=True)
    ids, features, wanted = clear_choices(model)
    turns = [model.layers[i].attn.freqs_cis for i in [0, 1]]

    for tokens in [1, 16]:
        text = Model(tokens)
        text.give("table", "half", weights["embed.weight"])
        text.give("tokens", "whole", lambda r: ids[0][text.now(r)][:, None], VOCABULARY)
        text.constants(turns)
        text.lines += [f"start_{s} = table[rows tokens]" for s in range(STREAMS)]
        streams, reads = "start", None
        for i in range(len(RATIOS)):
            w = part(weights, f"layers.{i}.")
            if i == TABLE_LAYER:
                text.tables("fed", streams, part(w, "engram."), features)
                streams = "fed"
            then = text.block(f"a{i}", streams, w, "attn", reads, text.attention(i, part(w, "attn.")))
            reads = text.block(f"e{i}", f"a{i}", w, "ffn", then, text.experts(i, part(w, "ffn.")))
            streams = f"e{i}"
        text.give("last_scale", "half", weights["norm.weight"])
        text.give("to_scores", "half", weights["head.weight"])
        text.lines += [
            f"last = {total(lambda s: f'{reads}[{s} to {s + 1}] * {streams}_{s}')}",
            f"want out_scores = matrix_product(rms_norm(last, last_scale, floor = {FLOOR}), to_scores)",
        ]
        text.write(Path(__file__).parent / f"model_{tokens}", wanted)


main(sys.argv[1])
