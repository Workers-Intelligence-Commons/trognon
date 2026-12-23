"""Calculates two small layers and a small whole model of Qwen4 MoE with the official code, on random
numbers. For each of them, it writes programs of Trognon that take 1 or 16 tokens at each run, the
numbers that each program is given, and the results of the official code.

It needs torch and commit 6368664fd8ed7853c222ca878bb3210842a905a2 of
https://github.com/huggingface/transformers. It writes the files in its own folder:

    python official.py

`NAME.program` is the program. Its second line names the values that are given at each run. The
others are given only at the first run. `NAME.given` holds the bytes of all the values given at the
first run, then the bytes of the values given at each later run. `NAME.wanted` holds the results of
all the runs, as numbers of 32 bits.
"""

import re
from pathlib import Path

import torch
from transformers.models.qwen4_moe.configuration_qwen4_moe import Qwen4MoeTextConfig
from transformers.models.qwen4_moe.modeling_qwen4_moe import (
    Qwen4MoeForCausalLM,
    Qwen4MoeTextDecoderLayer,
    Qwen4MoeTextRotaryEmbedding,
    create_compression_mask,
)

WIDTH, STREAMS, SMALL, FLOOR = 32, 4, 16, "0.000001"
# Linear attention. Each head of keys serves for two heads of values.
KEY_HEADS, VALUE_HEADS, KEY, VALUE = 2, 4, 16, 32
# Attention on chosen tokens. Each head of keys serves for two heads of queries.
HEADS, KEPT_HEADS, HEAD = 4, 2, 32
SEARCH_HEADS, BLOCK, BLOCKS = 4, 4, 4
EXPERTS, CHOSEN, HIDDEN = 8, 2, 32
VOCABULARY = 64
# In the layer with tables, the last `APART` tokens say which rows of the tables are read. Its
# convolution reads `TAPS` tokens, one of every `APART`.
TAPS, APART = 4, 3
LENGTH = 64

SIZES = dict(
    hidden_size=WIDTH, vocab_size=VOCABULARY, rms_norm_eps=1e-6,
    hc_count=STREAMS, hc_lowrank=SMALL, output_gate_type="sigmoid",
    linear_num_key_heads=KEY_HEADS, linear_num_value_heads=VALUE_HEADS,
    linear_key_head_dim=KEY, linear_value_head_dim=VALUE, linear_conv_kernel_dim=4,
    num_attention_heads=HEADS, num_key_value_heads=KEPT_HEADS, head_dim=HEAD,
    indexer_n_heads=SEARCH_HEADS, indexer_kv_heads=1, indexer_head_dim=HEAD,
    indexer_budget=BLOCK * BLOCKS, indexer_compress_ratio=BLOCK,
    partial_rotary_factor=0.25,
    rope_parameters={"rope_type": "default", "rope_theta": 10000000, "partial_rotary_factor": 0.25,
                     "mrope_section": [11, 11, 10], "mrope_interleaved": True},
    num_experts=EXPERTS, num_experts_per_tok=CHOSEN,
    moe_intermediate_size=HIDDEN, shared_expert_intermediate_size=HIDDEN,
)
CONFIG = Qwen4MoeTextConfig(
    num_hidden_layers=4, layer_types=["linear_attention"] * 3 + ["full_attention"], ple_layer_ids=[], **SIZES
)
MODEL = Qwen4MoeTextConfig(
    num_hidden_layers=2, layer_types=["linear_attention", "full_attention"], ple_layer_ids=[1],
    ple_embed_dim=WIDTH, ple_conv_kernel_size=TAPS, ngram_size=APART, heads_per_ngram=2,
    ngram_vocab_size_base=50, eos_token_id=0, **SIZES
)
CONFIG._attn_implementation = MODEL._attn_implementation = "eager"
MODEL._experts_implementation = "eager"


def half(x):
    return x.half().double()


def numbers(name, shape):
    """Random weights, about as large as those of a trained model. The format that the program gives
    them holds them exactly, except `dt_bias`, which is rounded to 32 bits when it is written."""
    x = torch.randn(shape)
    if "embed_tokens" in name:
        return half(x)
    if name.endswith(("norm_key.weight", "norm_query.weight", "norm_conv.weight")):
        return half(1 + 0.2 * x) - 1
    if name.endswith(("hc_norm.weight", "q_norm.weight", "k_norm.weight", "layernorm.weight")):
        return half(1 + 0.2 * x) - 1
    if name.endswith("norm.weight"):
        return half(1 + 0.2 * x)
    if name.endswith("A_log"):
        return torch.empty(shape).uniform_(0.01, 16).log().double()
    if name.endswith("dt_bias"):
        return x.double() - 3
    if "conv1d" in name:
        return half(x / 2)
    return half(x / shape[-1] ** 0.5)


class Text:
    def __init__(self, tokens):
        self.tokens, self.runs = tokens, LENGTH // tokens
        self.gives, self.lines, self.numbers = [], [], []

    def give(self, name, kind, value, below=None):
        """`value` is a tensor given once, or a function that takes a run and returns its tensor."""
        each = callable(value)
        runs = [value(r) for r in range(self.runs)] if each else [value]
        runs = [x if x.ndim == 2 else x.reshape(1, -1) for x in runs]
        rows, row = runs[0].shape
        self.gives.append(f"give {name} {kind} {row} x {rows}" + (f" below {below}" if below else ""))
        dtype = {"half": torch.float16, "single": torch.float32, "whole": torch.int32}[kind]
        self.numbers.append((name, each, [x.to(dtype).contiguous().numpy().tobytes() for x in runs]))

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

    def write(self, name, wanted):
        folder = Path(__file__).parent
        each = " ".join(name for name, each, _ in self.numbers if each)
        text = "\n".join(["trognon program 1", f"# {each}", *self.gives, *self.lines])
        (folder / f"{name}.program").write_text(text + "\n")
        given = [runs[0] for _, _, runs in self.numbers]
        given += [runs[r] for r in range(1, self.runs) for _, each, runs in self.numbers if each]
        (folder / f"{name}.given").write_bytes(b"".join(given))
        (folder / f"{name}.wanted").write_bytes(wanted.float().contiguous().numpy().tobytes())


def total(line):
    return " + ".join(line(s) for s in range(STREAMS))


def sigmoid(x):
    return f"1 / (1 + exp(-{x}))"


def read_streams(text, weights, made, streams, takes=True):
    """Adds the lines that calculate what a block reads from the streams, then the number that
    multiplies the result of the block before it is added to each stream.

    The official code puts the streams side by side in one row and multiplies this row by one
    matrix. The sum of one product for each stream gives the same result."""
    for s in range(STREAMS):
        cut = slice(s * WIDTH, (s + 1) * WIDTH)
        text.give(f"{made}_scale_{s}", "half", 1 + weights["hc_norm.weight"][cut])
        text.give(f"{made}_down_{s}", "half", weights["input_mix_weight_down.weight"][:, cut])
        text.give(f"{made}_up_{s}", "half", weights["input_mix_weight_up.weight"][cut])
        if takes:
            text.give(f"{made}_inject_{s}", "half", weights["block_inject_weight.weight"][:, cut])
        text.lines.append(f"{made}_normed_{s} = rms_norm({streams}_{s}, {made}_scale_{s}, floor = {FLOOR})")
    small = total(lambda s: f"matrix_product({made}_normed_{s}, {made}_down_{s})")
    opened = total(lambda s: f"{made}_normed_{s} / (1 + exp(-matrix_product({made}_bent, {made}_up_{s})))")
    taken = total(lambda s: f"matrix_product({made}_normed_{s}, {made}_inject_{s})")
    text.lines += [
        f"{made}_small = ({small}) / {STREAMS}",
        f"{made}_bent = {made}_small / (1 + exp(-{made}_small))",
        f"{made} = ({opened}) / {STREAMS}",
    ]
    if takes:
        text.lines.append(f"{made}_taken = 2 / (1 + exp(-({taken}) / {STREAMS}))")


def tables(text, weights, features):
    """Adds the lines that change each stream with what the tables hold for the last tokens. The
    program does not read the tables. The software reads their rows and gives them as `features`,
    because the tables can be too large for the memory of a graphics card."""
    tokens = text.tokens
    text.give("features", "half", lambda r: features[r * tokens : (r + 1) * tokens])
    text.give("to_value", "half", weights["value_proj.weight"])
    text.lines.append("value = matrix_product(features, to_value)")
    for s in range(STREAMS):
        cut = slice(s * WIDTH, (s + 1) * WIDTH)
        # `short_convolution` reads all the tokens that follow one another, so the tokens that the
        # official code leaves out get a weight of 0.
        taps = torch.zeros((TAPS - 1) * APART + 1, WIDTH)
        taps[::APART] = weights["conv1d.weight"][cut, 0].T.float()
        text.give(f"to_key_{s}", "half", weights["key_proj.weight"][cut])
        text.give(f"key_scale_{s}", "half", 1 + weights["norm_key.weight"][cut])
        text.give(f"query_scale_{s}", "half", 1 + weights["norm_query.weight"][cut])
        text.give(f"far_scale_{s}", "half", 1 + weights["norm_conv.weight"][cut])
        text.give(f"far_taps_{s}", "half", taps)
        text.give(f"far_before_{s}", "half", torch.zeros((TAPS - 1) * APART, WIDTH))
        size = f"max(match_{s}, -match_{s})"
        text.lines += [
            f"match_{s} = single(sum(rms_norm(matrix_product(features, to_key_{s}), key_scale_{s}, floor = {FLOOR}) * rms_norm(stream_{s}, query_scale_{s}, floor = {FLOOR})) / {WIDTH ** 0.5})",
            f"root_{s} = single(match_{s} / max({size}, 0.000000000000000000000000000001) * sqrt(max({size}, {FLOOR})))",
            f"gated_{s} = value / (1 + exp(-root_{s}))",
            f"far_{s}, far_before_{s} = short_convolution(rms_norm(gated_{s}, far_scale_{s}, floor = {FLOOR}), far_taps_{s}, far_before_{s})",
            f"fed_{s} = stream_{s} + gated_{s} + far_{s} / (1 + exp(-far_{s}))",
        ]


def linear_attention(text, weights):
    keys, values = KEY_HEADS * KEY, VALUE_HEADS * VALUE
    text.give("to_all", "half", weights["in_proj_qkv.weight"])
    text.give("taps", "half", weights["conv1d.weight"][:, 0].T)
    text.give("before", "half", torch.zeros(3, 2 * keys + values))
    text.give("to_gate", "half", weights["in_proj_z.weight"])
    text.give("to_strength", "half", weights["in_proj_b.weight"])
    text.give("to_fading", "half", weights["in_proj_a.weight"])
    text.give("rate", "single", weights["A_log"])
    text.give("bias", "single", weights["dt_bias"])
    twice = torch.arange(keys).reshape(KEY_HEADS, KEY).repeat_interleave(VALUE_HEADS // KEY_HEADS, 0)
    text.give("for_queries", "whole", twice.reshape(1, -1), keys)
    text.give("for_keys", "whole", twice.reshape(1, -1) + keys, 2 * keys)
    text.give("ones", "half", torch.ones(VALUE_HEADS * KEY))
    text.give("scale_heads", "half", weights["norm.weight"].repeat(VALUE_HEADS))
    text.give("state", "single", torch.zeros(values, KEY))
    text.give("to_width", "half", weights["out_proj.weight"])
    # The official code adds the floor to the sum of the squares, and `rms_norm` adds it to their
    # mean. So the floor is divided by how many squares there are.
    unit = f"ones, groups = {VALUE_HEADS}, floor = {1e-6 / KEY:.12f}"
    text.lines += [
        "near, before = short_convolution(matrix_product(read, to_all), taps, before)",
        "bent = near / (1 + exp(-near))",
        f"queries = rms_norm(bent[for_queries], {unit}) / {KEY}",
        f"keys = rms_norm(bent[for_keys], {unit}) / {KEY ** 0.5}",
        "fading = matrix_product(read, to_fading) + bias",
        "keep = single(exp(-exp(rate) * (max(fading, 0) + log(1 + exp(-max(fading, -fading))))))",
        f"strength = single({sigmoid('matrix_product(read, to_strength)')})",
        f"attended, state = linear_attention(queries, keys, bent[{2 * keys} to {2 * keys + values}], keep, strength, state)",
        f"opened = rms_norm(attended, scale_heads, groups = {VALUE_HEADS}, floor = {FLOOR}) / (1 + exp(-matrix_product(read, to_gate)))",
        "update = matrix_product(opened, to_width)",
    ]


def attention(text, weights, cosines, sines):
    """The tokens are cut into blocks of `BLOCK` tokens. Each token reads at most `BLOCKS` complete
    blocks, those with the largest scores, and the tokens of the block that is not complete."""
    tokens = text.tokens
    turning = cosines.shape[-1]
    all_blocks = LENGTH // BLOCK + 1
    places = all_blocks * BLOCK
    touched = tokens // BLOCK + 1

    def turned(at):
        """The cosines and the sines for the tokens at these positions. Only the first `turning`
        numbers of a head change with the position. The others get 1 and 0, so they stay the same."""
        c, s = torch.ones(len(at), HEAD), torch.zeros(len(at), HEAD)
        c[:, :turning], s[:, :turning] = cosines[at], sines[at]
        s[:, : turning // 2] *= -1
        return c, s

    def turn(value, other, c, s):
        return f"{value} * {c} + {value}[{other}] * {s}"

    now = lambda r: torch.arange(r * tokens, (r + 1) * tokens)
    blocks = lambda r: r * tokens // BLOCK + torch.arange(touched)
    first = lambda r: (blocks(r) * BLOCK).clamp_max(LENGTH - 1)
    count = lambda r: now(r) + 1
    other = torch.arange(HEAD)
    other[: turning // 2] += turning // 2
    other[turning // 2 : turning] -= turning // 2

    text.give("cosines", "single", lambda r: turned(now(r))[0])
    text.give("sines", "single", lambda r: turned(now(r))[1])
    text.give("block_cosines", "single", lambda r: turned(first(r))[0])
    text.give("block_sines", "single", lambda r: turned(first(r))[1])
    text.give("other", "whole", other, HEAD)
    for name, heads in [("queries", HEADS), ("keys", KEPT_HEADS)]:
        all_other = (torch.arange(heads)[:, None] * HEAD + other).reshape(-1)
        text.give(f"other_{name}", "whole", all_other, heads * HEAD)
        text.give(f"in_head_{name}", "whole", torch.arange(HEAD).repeat(heads), HEAD)
    both = torch.arange(2 * HEADS * HEAD).reshape(HEADS, 2, HEAD)
    text.give("for_queries", "whole", both[:, 0].reshape(-1), 2 * HEADS * HEAD)
    text.give("for_gate", "whole", both[:, 1].reshape(-1), 2 * HEADS * HEAD)
    text.give("to_all", "half", weights["q_proj.weight"])
    text.give("to_keys", "half", weights["k_proj.weight"])
    text.give("to_values", "half", weights["v_proj.weight"])
    text.give("scale_queries", "half", (1 + weights["q_norm.weight"]).repeat(HEADS))
    text.give("scale_keys", "half", (1 + weights["k_norm.weight"]).repeat(KEPT_HEADS))
    search = weights["indexer.index_qk_proj.weight"]
    text.give("to_search", "half", search[: SEARCH_HEADS * HEAD])
    text.give("to_found", "half", search[SEARCH_HEADS * HEAD :])
    text.give("scale_search", "half", 1 + weights["indexer.q_layernorm.weight"])
    text.give("scale_found", "half", 1 + weights["indexer.k_layernorm.weight"])
    text.give("search_heads", "whole", torch.arange(SEARCH_HEADS).repeat(tokens, 1), SEARCH_HEADS)
    text.give("places", "whole", lambda r: now(r)[:, None], places)
    text.give("blocks", "whole", lambda r: blocks(r)[:, None], all_blocks)
    text.give("members", "whole", lambda r: blocks(r)[:, None] * BLOCK + torch.arange(BLOCK), places)
    text.give("mean", "single", torch.full((touched, BLOCK), 1 / BLOCK))
    text.give("once", "single", torch.ones(tokens, SEARCH_HEADS))
    # The block that is not complete gets a very large score, so it is always chosen. `choose` gives
    # the places from the smallest to the largest, so this block comes last. `filled` says how many
    # tokens can be read: those of the other chosen blocks, then those that this block already has.
    is_last = lambda r: torch.nn.functional.one_hot(count(r) // BLOCK, all_blocks)
    text.give("last_block", "single", lambda r: is_last(r) * 1e30)
    text.give("candidates", "whole", lambda r: (count(r) // BLOCK + 1)[:, None], all_blocks + 1)
    filled = lambda r: (count(r) // BLOCK).clamp_max(BLOCKS) * BLOCK + count(r) % BLOCK
    text.give("filled", "whole", lambda r: filled(r)[:, None], (BLOCKS + 1) * BLOCK + 1)
    text.give("raw_keys", "half", torch.zeros(places, HEAD))
    text.give("block_keys", "half", torch.zeros(all_blocks, HEAD))
    text.lines += [
        "all_queries = matrix_product(read, to_all)",
        f"normed_queries = rms_norm(all_queries[for_queries], scale_queries, groups = {HEADS}, floor = {FLOOR})",
        f"queries = ({turn('normed_queries', 'other_queries', 'cosines[in_head_queries]', 'sines[in_head_queries]')}) / {HEAD ** 0.5}",
        f"normed_keys = rms_norm(matrix_product(read, to_keys), scale_keys, groups = {KEPT_HEADS}, floor = {FLOOR})",
        f"new_keys = {turn('normed_keys', 'other_keys', 'cosines[in_head_keys]', 'sines[in_head_keys]')}",
        "new_values = matrix_product(read, to_values)",
        f"search = rms_norm(matrix_product(read[rows repeated {SEARCH_HEADS}], to_search[rows search_heads by {HEAD}], matrices = {SEARCH_HEADS * tokens}), scale_search, floor = {FLOOR})",
        f"turned_search = {turn('search', 'other', f'cosines[rows repeated {SEARCH_HEADS}]', f'sines[rows repeated {SEARCH_HEADS}]')}",
        "raw_keys[rows places] = matrix_product(read, to_found)",
        f"found = rms_norm(mix(raw_keys[rows members], mean), scale_found, floor = {FLOOR})",
        f"block_keys[rows blocks] = {turn('found', 'other', 'block_cosines', 'block_sines')}",
        "scores = mix(max(0, matrix_product(turned_search, block_keys)), once)",
        f"chosen = choose(single(scores + last_block), candidates, count = {BLOCKS + 1})",
        "gate = all_queries[for_gate]",
    ]
    side = HEADS // KEPT_HEADS * HEAD
    for k in range(KEPT_HEADS):
        text.give(f"keys_{k}", "half", torch.zeros(places, HEAD))
        text.give(f"values_{k}", "half", torch.zeros(places, HEAD))
        text.give(f"to_width_{k}", "half", weights["o_proj.weight"][:, k * side : (k + 1) * side])
        mine, head = f"[{k * side} to {(k + 1) * side}]", f"[{k * HEAD} to {(k + 1) * HEAD}]"
        text.lines += [
            f"keys_{k}[rows places] = new_keys{head}",
            f"values_{k}[rows places] = new_values{head}",
            f"attended_{k} = attention(queries{mine}, keys_{k}[rows chosen by {BLOCK}], values_{k}[rows chosen by {BLOCK}], filled, sets = {tokens})",
            f"given_{k} = matrix_product(attended_{k} / (1 + exp(-gate{mine})), to_width_{k})",
        ]
    text.lines.append("update = " + " + ".join(f"given_{k}" for k in range(KEPT_HEADS)))


def experts(text, weights):
    tokens = text.tokens
    text.give("to_notes", "half", weights["gate.weight"])
    text.give("all", "whole", torch.full((tokens, 1), EXPERTS), EXPERTS + 1)
    text.give("first", "half", weights["experts.gate_up_proj"].reshape(-1, WIDTH))
    text.give("second", "half", weights["experts.down_proj"].reshape(-1, HIDDEN))
    text.give("shared_gate", "half", weights["shared_expert.gate_proj.weight"])
    text.give("shared_up", "half", weights["shared_expert.up_proj.weight"])
    text.give("shared_down", "half", weights["shared_expert.down_proj.weight"])
    text.give("to_open", "half", weights["shared_expert_gate.weight"])
    bent = f"inside[0 to {HIDDEN}] / (1 + exp(-inside[0 to {HIDDEN}])) * inside[{HIDDEN} to {2 * HIDDEN}]"
    text.lines += [
        "notes = matrix_product(seen, to_notes)",
        f"best = choose(single(notes), all, count = {CHOSEN})",
        "share = single(exp(notes[best]) / sum(exp(notes[best])))",
        f"inside = matrix_product(seen[rows repeated {CHOSEN}], first[rows best by {2 * HIDDEN}], matrices = {tokens * CHOSEN})",
        f"from_experts = mix(matrix_product({bent}, second[rows best by {WIDTH}], matrices = {tokens * CHOSEN}), share)",
        "shared = matrix_product(seen, shared_gate)",
        "from_shared = matrix_product(shared / (1 + exp(-shared)) * matrix_product(seen, shared_up), shared_down)",
        "answer = from_experts + from_shared / (1 + exp(-matrix_product(seen, to_open)))",
    ]


def part(weights, start):
    """The weights whose names begin with `start`, under their names without `start`."""
    return {n.removeprefix(start): w for n, w in weights.items() if n.startswith(start)}


def layer(text, weights, kind, turns, features=None):
    """Adds the lines of one layer. The layer reads one value `stream_0`, `stream_1`, etc. for each
    stream, and gives `out_0`, `out_1`, etc. It has tables only when `features` is given."""
    streams = "stream"
    if features is not None:
        tables(text, part(weights, "ple."), features)
        streams = "fed"
    read_streams(text, part(weights, "attn_hyper_connection."), "read", streams)
    if kind == "linear":
        linear_attention(text, part(weights, "linear_attn."))
    else:
        attention(text, part(weights, "self_attn."), turns[0][0], turns[1][0])
    text.lines += [f"middle_{s} = {streams}_{s} + read_taken[{s} to {s + 1}] * update" for s in range(STREAMS)]
    read_streams(text, part(weights, "mlp_hyper_connection."), "seen", "middle")
    experts(text, part(weights, "mlp."))
    text.lines += [f"want out_{s} = middle_{s} + seen_taken[{s} to {s + 1}] * answer" for s in range(STREAMS)]


def fill(module):
    """Puts random weights in a layer or a model of the official code, and returns them by name."""
    for name, weight in module.named_parameters():
        weight.copy_(numbers(name, weight.shape))
    return {name: weight.detach() for name, weight in module.named_parameters()}


@torch.no_grad()
def write_layer(kind, tokens):
    torch.manual_seed(7)
    official = Qwen4MoeTextDecoderLayer(CONFIG, 0 if kind == "linear" else 3).double()
    weights = fill(official)
    given = half(torch.randn(1, LENGTH, STREAMS * WIDTH))
    positions = torch.arange(LENGTH).expand(3, 1, -1)
    turns = Qwen4MoeTextRotaryEmbedding(CONFIG)(given, positions)
    mask = create_compression_mask(
        config=CONFIG, inputs_embeds=given[..., :WIDTH], attention_mask=None, cache=None
    )
    wanted = official(given, turns, attention_mask=mask if kind == "chosen" else None)

    # The numbers of one run, one stream after the other.
    cut = lambda x, r: x[0, r * tokens : (r + 1) * tokens].reshape(tokens, STREAMS, WIDTH).transpose(0, 1)
    text = Text(tokens)
    for s in range(STREAMS):
        text.give(f"stream_{s}", "half", lambda r, s=s: cut(given, r)[s])
    layer(text, weights, kind, turns)
    text.write(f"{kind}_{tokens}", torch.stack([cut(wanted, r) for r in range(text.runs)]))


def clear_choices(official):
    """Draws random tokens until the official model makes no choice between two scores that are almost
    equal, and returns them. With such scores, a rounding error can change which expert or which block
    is chosen. The result is then very different, although no kernel is wrong."""
    gaps = []

    def look(scores, count):
        """Adds one number to `gaps`. In each row, it takes the difference between the smallest score
        that is chosen and the largest one that is not, as a share of the largest score without its
        sign. It keeps the smallest of these numbers."""
        best = scores.sort(dim=-1, descending=True).values
        gap = (best[..., count - 1] - best[..., count]) / scores.abs().amax(-1)
        gaps.append(gap.min().item())

    def look_at_blocks(module, given, _):
        queries, keys = given[:2]
        scores = torch.einsum("qhd,kd->qhk", queries[0], keys[0]).relu().sum(1)
        for token in range(LENGTH):
            if (complete := (token + 1) // BLOCK) > BLOCKS:
                look(scores[token, :complete], BLOCKS)

    hooks = []
    for layer in official.model.layers:
        hooks.append(layer.mlp.gate.register_forward_hook(lambda m, x, out: look(out[0], CHOSEN)))
        if hasattr(layer, "self_attn"):
            hooks.append(layer.self_attn.indexer.selector.register_forward_hook(look_at_blocks))
    while not gaps or min(gaps) < 0.003:
        gaps.clear()
        ids = torch.randint(VOCABULARY, (1, LENGTH))
        official(input_ids=ids, use_cache=False)
    for hook in hooks:
        hook.remove()
    return ids


@torch.no_grad()
def write_model(tokens):
    """Writes a small whole model. A table gives the numbers of each token. Then come a layer with
    linear attention and tables, and a layer with attention on chosen tokens. At the end, each token
    that the model knows gets a score."""
    torch.manual_seed(7)
    official = Qwen4MoeForCausalLM(MODEL).double()
    weights = fill(official)
    ids = clear_choices(official)
    wanted = official(input_ids=ids, use_cache=False).logits[0]
    features = official.model.layers[0].ple.ple_embedding(ids, None)[0]
    turns = official.model.rotary_emb(wanted, torch.arange(LENGTH).expand(3, 1, -1))

    text = Text(tokens)
    text.give("table", "half", weights["model.embed_tokens.weight"])
    text.give("tokens", "whole", lambda r: ids[0, r * tokens : (r + 1) * tokens, None], VOCABULARY)
    text.lines += [f"l0_{s} = table[rows tokens]" for s in range(STREAMS)]
    for i, kind in enumerate(["linear", "chosen"]):
        one = Text(tokens)
        layer(one, part(weights, f"model.layers.{i}."), kind, turns, features if i == 0 else None)
        text.add(one, i)
    read_streams(text, part(weights, "model.hyper_connection_mixer."), "last", "l2", takes=False)
    text.give("to_scores", "half", weights["lm_head.weight"])
    text.lines.append("want out_scores = matrix_product(last, to_scores)")
    text.write(f"model_{tokens}", wanted)


for tokens in [1, 16]:
    for kind in ["linear", "chosen"]:
        write_layer(kind, tokens)
    write_model(tokens)
