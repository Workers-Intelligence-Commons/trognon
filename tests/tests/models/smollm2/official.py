"""Calculates a small SmolLM2 with the official code, on random numbers. SmolLM2 is a model of the Llama family. Three
people write at the same time, and their tokens are mixed.

It needs torch and transformers. It writes the files in its own folder:

    python official.py

`model_16.names` names the numbers of `model_16.given`, in their order: `name kind row x rows`. `each run` at the end of a
line means that the numbers come again for each 16 tokens. `model_16.wanted` holds the scores after each token, as numbers of
32 bits.
"""

from pathlib import Path

import torch
from transformers import LlamaConfig, LlamaForCausalLM

LENGTH, TOGETHER, PEOPLE = 64, 16, 3
CONFIG = LlamaConfig(
    hidden_size=48, intermediate_size=64, num_hidden_layers=2, num_attention_heads=6, num_key_value_heads=2,
    vocab_size=64, rope_theta=100000.0, rms_norm_eps=1e-5, tie_word_embeddings=True, attention_bias=False,
    attn_implementation="eager",
)
NAMES = {
    "input_layernorm": "before_attention", "post_attention_layernorm": "before_feed_forward",
    "self_attn.q_proj": "queries", "self_attn.k_proj": "keys", "self_attn.v_proj": "values", "self_attn.o_proj": "out",
    "mlp.gate_proj": "gate", "mlp.up_proj": "up", "mlp.down_proj": "down",
}


@torch.no_grad()
def main():
    torch.manual_seed(7)
    official = LlamaForCausalLM(CONFIG).double().eval()
    names, given = [], []

    def give(name, x):
        # A matrix of the official code has a row for each number that comes out, and its bytes are kept so.
        x = x[None] if x.dim() == 1 else x
        names.append(f"{name} half {x.shape[1]} x {x.shape[0]}")
        given.append(x.half().numpy().tobytes())

    for name, x in official.named_parameters():
        is_scale = "norm" in name
        x.copy_((torch.empty(x.shape).uniform_(0.5, 1.5) if is_scale else torch.randn(x.shape) / 4).half().double())
        name = name.removeprefix("model.").removesuffix(".weight")
        if name.startswith("layers."):
            _, layer, name = name.split(".", 2)
            name = f"{NAMES[name]}_{layer}"
        give({"embed_tokens": "embedding", "norm": "end"}.get(name, name), x)

    person = torch.randint(PEOPLE, (LENGTH,))
    token = torch.randint(CONFIG.vocab_size, (LENGTH,))
    position = torch.tensor([int((person[:t] == person[t]).sum()) for t in range(LENGTH)])
    wanted = torch.zeros(LENGTH, CONFIG.vocab_size).double()
    for one in range(PEOPLE):
        wanted[person == one] = official(input_ids=token[person == one][None], use_cache=False).logits[0]

    names += [f"{name} whole 1 x {TOGETHER} each run" for name in ["tokens", "person", "position"]]
    for first in range(0, LENGTH, TOGETHER):
        given += [x[first : first + TOGETHER].int().numpy().tobytes() for x in [token, person, position]]
    files = Path(__file__).parent / f"model_{TOGETHER}"
    files.with_suffix(".names").write_text("\n".join(names) + "\n")
    files.with_suffix(".given").write_bytes(b"".join(given))
    files.with_suffix(".wanted").write_bytes(wanted.float().numpy().tobytes())


main()
