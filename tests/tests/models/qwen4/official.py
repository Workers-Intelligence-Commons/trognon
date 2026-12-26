"""Calculates a small whole model of Qwen4 MoE with the official code, on random numbers. It writes
the numbers that a program of Trognon is given when it takes 16 tokens at each run, and the results
of the official code.

It needs torch and commit 6368664fd8ed7853c222ca878bb3210842a905a2 of
https://github.com/huggingface/transformers. It writes the files in its own folder:

    python official.py

`NAME.names` has a line for each value: its name, its format and its sizes. A value whose line ends
with `each run` is given at each run, and the others only at the first one. `NAME.given` holds the
bytes of all the values given at the first run, then the bytes of the values given at each later run.
`NAME.wanted` holds the results of all the runs, as numbers of 32 bits.
"""

import sys
from pathlib import Path

import torch
from transformers.models.qwen4_moe.configuration_qwen4_moe import Qwen4MoeTextConfig
from transformers.models.qwen4_moe.modeling_qwen4_moe import (
    Qwen4MoeForCausalLM,
)

sys.path.append(str(Path(__file__).parents[1]))
from program import Text, half

WIDTH, STREAMS, SMALL = 32, 4, 16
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
MODEL = Qwen4MoeTextConfig(
    num_hidden_layers=2, layer_types=["linear_attention", "full_attention"], ple_layer_ids=[1],
    ple_embed_dim=WIDTH, ple_conv_kernel_size=TAPS, ngram_size=APART, heads_per_ngram=2,
    ngram_vocab_size_base=50, eos_token_id=0, **SIZES
)
MODEL._attn_implementation = "eager"
MODEL._experts_implementation = "eager"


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


def read_streams(text, weights, made, takes=True):
    """Gives the weights with which a block reads the streams. The official code puts the streams side by
    side in one row and multiplies this row by one matrix. Here each stream has its part of the matrix."""
    for s in range(STREAMS):
        cut = slice(s * WIDTH, (s + 1) * WIDTH)
        text.give(f"{made}_scale_{s}", "half", 1 + weights["hc_norm.weight"][cut])
        text.give(f"{made}_down_{s}", "half", weights["input_mix_weight_down.weight"][:, cut])
        text.give(f"{made}_up_{s}", "half", weights["input_mix_weight_up.weight"][cut])
        if takes:
            text.give(f"{made}_inject_{s}", "half", weights["block_inject_weight.weight"][:, cut])


def tables(text, weights, features):
    """The program does not read the tables. The software reads their rows and gives them as `features`,
    because the tables can be too large for the memory of a graphics card."""
    tokens = text.tokens
    text.give("features", "half", lambda r: features[r * tokens : (r + 1) * tokens])
    text.give("to_value", "half", weights["value_proj.weight"])
    for s in range(STREAMS):
        cut = slice(s * WIDTH, (s + 1) * WIDTH)
        # The program reads all the tokens that follow one another, so the tokens that the
        # official code leaves out get a weight of 0.
        taps = torch.zeros((TAPS - 1) * APART + 1, WIDTH)
        taps[::APART] = weights["conv1d.weight"][cut, 0].T.float()
        text.give(f"to_key_{s}", "half", weights["key_proj.weight"][cut])
        text.give(f"key_scale_{s}", "half", 1 + weights["norm_key.weight"][cut])
        text.give(f"query_scale_{s}", "half", 1 + weights["norm_query.weight"][cut])
        text.give(f"far_scale_{s}", "half", 1 + weights["norm_conv.weight"][cut])
        text.give(f"far_taps_{s}", "half", taps)
        text.give(f"far_before_{s}", "half", torch.zeros((TAPS - 1) * APART, WIDTH))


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
    side = HEADS // KEPT_HEADS * HEAD
    for k in range(KEPT_HEADS):
        text.give(f"keys_{k}", "half", torch.zeros(places, HEAD))
        text.give(f"values_{k}", "half", torch.zeros(places, HEAD))
        text.give(f"to_width_{k}", "half", weights["o_proj.weight"][:, k * side : (k + 1) * side])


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


def part(weights, start):
    """The weights whose names begin with `start`, under their names without `start`."""
    return {n.removeprefix(start): w for n, w in weights.items() if n.startswith(start)}


def layer(text, weights, kind, turns, features=None):
    """It has tables only when `features` is given."""
    if features is not None:
        tables(text, part(weights, "ple."), features)
    read_streams(text, part(weights, "attn_hyper_connection."), "read")
    if kind == "linear":
        linear_attention(text, part(weights, "linear_attn."))
    else:
        attention(text, part(weights, "self_attn."), turns[0][0], turns[1][0])
    read_streams(text, part(weights, "mlp_hyper_connection."), "seen")
    experts(text, part(weights, "mlp."))


def fill(module):
    """Puts random weights in a layer or a model of the official code, and returns them by name."""
    for name, weight in module.named_parameters():
        weight.copy_(numbers(name, weight.shape))
    return {name: weight.detach() for name, weight in module.named_parameters()}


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
def main(tokens):
    """A table gives the numbers of each token. Then come a layer with
    linear attention and tables, and a layer with attention on chosen tokens. At the end, each token
    that the model knows gets a score."""
    torch.manual_seed(7)
    official = Qwen4MoeForCausalLM(MODEL).double()
    weights = fill(official)
    ids = clear_choices(official)
    wanted = official(input_ids=ids, use_cache=False).logits[0]
    features = official.model.layers[0].ple.ple_embedding(ids, None)[0]
    turns = official.model.rotary_emb(wanted, torch.arange(LENGTH).expand(3, 1, -1))

    text = Text(tokens, LENGTH)
    text.give("table", "half", weights["model.embed_tokens.weight"])
    text.give("tokens", "whole", lambda r: ids[0, r * tokens : (r + 1) * tokens, None], VOCABULARY)
    for i, kind in enumerate(["linear", "chosen"]):
        one = Text(tokens, LENGTH)
        layer(one, part(weights, f"model.layers.{i}."), kind, turns, features if i == 0 else None)
        text.add(one, f"l{i}")
    read_streams(text, part(weights, "model.hyper_connection_mixer."), "last", takes=False)
    text.give("to_scores", "half", weights["lm_head.weight"])
    text.write(Path(__file__).parent / f"model_{tokens}", wanted)


main(16)
