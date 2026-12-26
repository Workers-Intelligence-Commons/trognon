#include "model.h"
#include <math.h>

#define ADD trognon_add
#define MINUS trognon_subtract
#define TIMES trognon_multiply
#define OVER trognon_divide
#define IF trognon_if
#define AT trognon_at
#define ALL trognon_for_all
#define IN trognon_in
#define W(name) c->find(c->from, name, c->layer)

typedef struct {
    const qwen4_sizes *z;
    qwen4_find find;
    void *from;
    trognon_let tokens;
    int layer;
} context;

static trognon_let sigmoid(trognon_let x) { return OVER(1, ADD(1, trognon_exp(MINUS(0, x)))); }
static trognon_let silu(trognon_let x) { return TIMES(x, sigmoid(x)); }
static trognon_let normalized(trognon_let n, trognon_let x, double floor)
{
    return OVER(x, ROOT(ADD(OVER(SUM(n, TIMES(x, x)), trognon_size_of(n)), floor)));
}
// The rows of a file are what comes out of a product.
static trognon_let product(trognon_let n, trognon_let x, weights_of_file w, trognon_let out) { return SUM(n, TIMES(x, weight_at(w, out, n))); }
static trognon_let one_row(weights_of_file w, trognon_let place) { return weight_at(w, trognon_number(0), place); }

// The place n of the stream s, when the streams follow each other.
static trognon_let of_stream(const context *c, trognon_let s, trognon_let n) { return ADD(TIMES(s, c->z->width), n); }

// What a block reads of the streams, and how much each stream takes of its result.
typedef struct { trognon_let input, takes; } reading;
static reading read_streams(const context *c, const char *scale, const char *down, const char *up, int takes, trognon_let t, trognon_let streams, trognon_let n, trognon_let to)
{
    const qwen4_sizes *z = c->z;
    trognon_let s = IN(z->streams), i = IN(z->small), place = of_stream(c, s, n);
    weights_of_file by = W(down);
    trognon_let x = ALL(TIMES(normalized(n, AT(streams, t, s, n), z->floor), one_row(W(scale), place)), t, s, n);
    x = AT(x, t, s, n);
#define FROM_ALL(row) OVER(SUM(s, SUM(n, TIMES(x, weight_at(by, row, place)))), z->streams)
    trognon_let small = AT(ALL(silu(FROM_ALL(i)), t, i), t, i);
    trognon_let opened = TIMES(x, sigmoid(SUM(i, TIMES(small, weight_at(W(up), place, i)))));
    reading r = {AT(ALL(OVER(SUM(s, opened), z->streams), t, n), t, n), trognon_number(0)};
    if (takes) r.takes = TIMES(2, sigmoid(FROM_ALL(ADD(z->small, to))));
#undef FROM_ALL
    return r;
}

// The number at the place p of the kept rows followed by the new ones. `count` rows are kept.
#define FOLLOWED(p, ...) IF(trognon_less(p, count), AT(kept, p, __VA_ARGS__), AT(new, MINUS(p, count), __VA_ARGS__))

// A state replaces all the earlier tokens. For each token it forgets a little, corrects itself, then answers.
static trognon_let linear_attention(const context *c, trognon_let t, trognon_let n, trognon_let x, trognon_let out)
{
    const qwen4_sizes *z = c->z;
    int keys = z->key_heads * z->key, all = 2 * keys + z->value_heads * z->value, count = z->taps - 1;
    trognon_let h = IN(z->value_heads), i = IN(z->key), v = IN(z->value), m = IN(all), k = IN(z->taps), j = IN(count), runs = IN(TROGNON_RUNS);
    weights_of_file both = W("blk.%d.attn_qkv_gate.weight"), strengths = W("blk.%d.ssm_beta_alpha.weight");

    trognon_let new = ALL(product(n, x, both, m), t, m), kept = trognon_before(runs, 0);
    trognon_next(kept, ALL(FOLLOWED(ADD(c->tokens, j), m), j, m));
    trognon_let mixed = ALL(silu(SUM(k, TIMES(weight_at(W("blk.%d.ssm_conv1d.weight"), m, k), FOLLOWED(ADD(t, k), m)))), t, m);

    // The file puts the value heads in the order where the head h reads the keys of the head h modulo `key_heads`.
    trognon_let shared = ADD(TIMES(REMAINDER(h, z->key_heads), z->key), i), place = ADD(TIMES(h, z->value), v);
    trognon_let query = ALL(OVER(normalized(i, AT(mixed, t, shared), z->floor / z->key), z->key), t, h, i);
    trognon_let key = AT(ALL(OVER(normalized(i, AT(mixed, t, ADD(shared, keys)), z->floor / z->key), ROOT(z->key)), t, h, i), t, h, i);
    trognon_let value = AT(mixed, t, ADD(2 * keys, place));
    trognon_let strength = AT(ALL(sigmoid(product(n, x, strengths, h)), t, h), t, h);
    trognon_let fading = ADD(product(n, x, strengths, ADD(z->value_heads, h)), one_row(W("blk.%d.ssm_dt.bias"), h));
    trognon_let keep = AT(ALL(trognon_exp(TIMES(one_row(W("blk.%d.ssm_a"), h), trognon_log(ADD(1, trognon_exp(fading))))), t, h), t, h);

    trognon_let state = trognon_before(runs, 0), S = trognon_before(t, AT(state, h, v, i)), faded = TIMES(keep, S);
    trognon_let missing = MINUS(value, SUM(i, TIMES(faded, key))), after = ADD(faded, TIMES(TIMES(strength, missing), key));
    trognon_next(S, after);
    trognon_next(state, ALL(trognon_last(S), h, v, i));

    trognon_let answer = ALL(SUM(i, TIMES(after, AT(query, t, h, i))), t, h, v);
    trognon_let opened = TIMES(normalized(v, AT(answer, t, h, v), z->floor), one_row(W("blk.%d.ssm_norm.weight"), v));
    opened = AT(ALL(TIMES(opened, sigmoid(product(n, x, both, ADD(all, place)))), t, h, v), t, h, v);
    return SUM(h, SUM(v, TIMES(opened, weight_at(W("blk.%d.ssm_out.weight"), out, place))));
}

// The first numbers of a head turn two by two, by an angle that grows with the position. `x` gives the number i.
static trognon_let turned(const context *c, trognon_let i, trognon_let x, trognon_let position)
{
    int half = c->z->turning / 2;
    trognon_let row = ALL(x, i), is_first = trognon_less(i, half), pair = IF(is_first, i, MINUS(i, half));
    trognon_let angle = TIMES(position, trognon_exp(TIMES(-log(c->z->turns) / half, pair)));
    trognon_let first = MINUS(TIMES(x, trognon_cos(angle)), TIMES(AT(row, ADD(i, half)), trognon_sin(angle)));
    trognon_let second = ADD(TIMES(x, trognon_cos(angle)), TIMES(AT(row, MINUS(i, half)), trognon_sin(angle)));
    return IF(trognon_less(i, c->z->turning), IF(is_first, first, second), x);
}

// What was kept for the earlier tokens, followed by the row of each new token.
static trognon_let with_new(trognon_let rows, trognon_let positions)
{
    trognon_let kept = trognon_before(IN(TROGNON_RUNS), 0), all = trognon_replace(kept, rows, positions);
    trognon_next(kept, all);
    return all;
}

// The text is cut into blocks. Each token reads the complete blocks with the largest scores, and the tokens of the block
// that is not complete yet.
static trognon_let chosen_attention(const context *c, trognon_let t, trognon_let n, trognon_let x, trognon_let out)
{
    const qwen4_sizes *z = c->z;
    trognon_let seen = trognon_before(IN(TROGNON_RUNS), 0), all = ADD(seen, c->tokens), position = ADD(seen, t), positions = ALL(position, t);
    trognon_next(seen, all);
    trognon_let h = IN(z->heads), k = IN(z->kept_heads), i = IN(z->head), f = IN(z->search_head), s = IN(z->search_heads);
    weights_of_file queries = W("blk.%d.attn_q.weight");

    trognon_let q = normalized(i, AT(ALL(product(n, x, queries, ADD(TIMES(h, 2 * z->head), i)), t, h, i), t, h, i), z->floor);
    q = ALL(OVER(turned(c, i, TIMES(q, one_row(W("blk.%d.attn_q_norm.weight"), i)), position), ROOT(z->head)), t, h, i);
    trognon_let gate = sigmoid(product(n, x, queries, ADD(TIMES(h, 2 * z->head), ADD(z->head, i))));
    trognon_let key = normalized(i, AT(ALL(product(n, x, W("blk.%d.attn_k.weight"), ADD(TIMES(k, z->head), i)), t, k, i), t, k, i), z->floor);
    trognon_let keys = with_new(ALL(turned(c, i, TIMES(key, one_row(W("blk.%d.attn_k_norm.weight"), i)), position), t, k, i), positions);
    trognon_let values = with_new(ALL(product(n, x, W("blk.%d.attn_v.weight"), ADD(TIMES(k, z->head), i)), t, k, i), positions);

    // The score of each complete block.
    trognon_let found = with_new(ALL(product(n, x, W("blk.%d.indexer.k_proj.weight"), f), t, f), positions);
    trognon_let b = IN(QUOTIENT(all, z->block)), m = IN(z->block), start = TIMES(b, z->block);
    trognon_let mean = AT(ALL(OVER(SUM(m, AT(found, ADD(start, m), f)), z->block), b, f), b, f);
    trognon_let blocks = ALL(turned(c, f, TIMES(normalized(f, mean, z->floor), one_row(W("blk.%d.indexer.k_norm.weight"), f)), start), b, f);
    trognon_let search = AT(ALL(product(n, x, W("blk.%d.indexer.q_proj.weight"), ADD(TIMES(s, z->search_head), f)), t, s, f), t, s, f);
    search = ALL(turned(c, f, TIMES(normalized(f, search, z->floor), one_row(W("blk.%d.indexer.q_norm.weight"), f)), position), t, s, f);
    trognon_let match = SUM(f, TIMES(AT(search, t, s, f), AT(blocks, b, f)));
    trognon_let complete = QUOTIENT(ADD(position, 1), z->block), is_complete = trognon_less(b, complete);
    trognon_let score = AT(ALL(IF(is_complete, SUM(s, LARGER(0, match)), -1), t, b), t, b);
    trognon_let chosen = ALL(IF(is_complete, trognon_less(RANK(b, score), z->blocks), 0), t, b);

    trognon_let p = IN(all), its_block = QUOTIENT(p, z->block), kept_head = QUOTIENT(h, z->heads / z->kept_heads);
    trognon_let is_read = IF(trognon_less(position, p), 0, IF(trognon_less(its_block, complete), AT(chosen, t, its_block), 1));
    trognon_let near = SUM(i, TIMES(AT(q, t, h, i), AT(keys, p, kept_head, i)));
    trognon_let share = AT(ALL(SOFTMAX(p, IF(is_read, near, -INFINITY)), t, h, p), t, h, p);
    trognon_let read = SUM(p, IF(is_read, TIMES(share, AT(values, p, kept_head, i)), 0));
    trognon_let opened = AT(ALL(TIMES(read, gate), t, h, i), t, h, i);
    return SUM(h, SUM(i, TIMES(opened, weight_at(W("blk.%d.attn_output.weight"), out, ADD(TIMES(h, z->head), i)))));
}

static trognon_let experts(const context *c, trognon_let t, trognon_let n, trognon_let x, trognon_let out)
{
    const qwen4_sizes *z = c->z;
    trognon_let e = IN(z->experts), k = IN(z->chosen), i = IN(z->hidden);
    trognon_let note = AT(ALL(product(n, x, W("blk.%d.ffn_gate_inp.weight"), e), t, e), t, e);
    trognon_let rank = AT(ALL(RANK(e, note), t, e), t, e);
    // The expert of each rank, and its share. Only these experts are calculated.
    trognon_let expert = AT(ALL(SUM(e, IF(trognon_equal(rank, k), e, 0)), t, k), t, k);
    trognon_let share = AT(ALL(SOFTMAX(k, AT(ALL(note, t, e), t, expert)), t, k), t, k), row = ADD(TIMES(expert, z->hidden), i);
    trognon_let inside = TIMES(silu(product(n, x, W("blk.%d.ffn_gate_exps.weight"), row)), product(n, x, W("blk.%d.ffn_up_exps.weight"), row));
    inside = AT(ALL(inside, t, k, i), t, k, i);
    trognon_let answer = SUM(i, TIMES(inside, weight_at(W("blk.%d.ffn_down_exps.weight"), ADD(TIMES(expert, z->width), out), i)));
    trognon_let of_experts = SUM(k, TIMES(share, answer));

    trognon_let shared = AT(ALL(TIMES(silu(product(n, x, W("blk.%d.ffn_gate_shexp.weight"), i)), product(n, x, W("blk.%d.ffn_up_shexp.weight"), i)), t, i), t, i);
    trognon_let open = AT(ALL(sigmoid(SUM(n, TIMES(x, one_row(W("blk.%d.ffn_gate_inp_shexp.weight"), n)))), t), t);
    return ADD(of_experts, TIMES(product(i, shared, W("blk.%d.ffn_down_shexp.weight"), out), open));
}

// Adds to each stream what the tables hold for the last tokens.
static trognon_let with_ngrams(const context *c, trognon_let features, trognon_let streams)
{
    const qwen4_sizes *z = c->z;
    int count = (z->far_taps - 1) * z->apart;
    trognon_let t = IN(c->tokens), s = IN(z->streams), n = IN(z->width), m = IN(z->width), place = of_stream(c, s, n);
    trognon_let feature = AT(features, t, m), stream = AT(streams, t, s, n);
    trognon_let value = AT(ALL(product(m, feature, W("blk.%d.ple_value.weight"), n), t, n), t, n);
    trognon_let key = AT(ALL(product(m, feature, W("blk.%d.ple_key.weight"), place), t, s, n), t, s, n);
    key = TIMES(normalized(n, key, z->floor), one_row(W("blk.%d.ple_norm_key.weight"), place));
    trognon_let query = TIMES(normalized(n, stream, z->floor), one_row(W("blk.%d.ple_norm_query.weight"), place));
    trognon_let match = OVER(SUM(n, TIMES(key, query)), ROOT(z->width)), size = LARGER(match, MINUS(0, match));
    trognon_let root = ROOT(LARGER(size, 1e-6));
    trognon_let gated = AT(ALL(TIMES(value, sigmoid(IF(trognon_less(match, 0), MINUS(0, root), root))), t, s, n), t, s, n);

    // A convolution that reads one token out of `apart`.
    trognon_let new = ALL(TIMES(normalized(n, gated, z->floor), one_row(W("blk.%d.ple_norm_conv.weight"), place)), t, s, n);
    trognon_let kept = trognon_before(IN(TROGNON_RUNS), 0), j = IN(count), k = IN(z->far_taps);
    trognon_next(kept, ALL(FOLLOWED(ADD(c->tokens, j), s, n), j, s, n));
    trognon_let far = SUM(k, TIMES(weight_at(W("blk.%d.ple_conv1d.weight"), place, k), FOLLOWED(ADD(t, TIMES(k, z->apart)), s, n)));
    return ALL(ADD(ADD(stream, gated), silu(far)), t, s, n);
}

trognon_let qwen4_model(const qwen4_sizes *z, qwen4_find find, void *from, trognon_let tokens, trognon_let words, trognon_let features)
{
    context all = {z, find, from, tokens, 0}, *c = &all;
    trognon_let t = IN(tokens), s = IN(z->streams), n = IN(z->width), out = IN(z->width), word = IN(z->words);
    trognon_let streams = ALL(weight_at(W("token_embd.weight"), AT(words, t), n), t, s, n);
    for (c->layer = 0; c->layer < z->layers; c->layer++) {
        if (c->layer == z->ngram_layer) streams = with_ngrams(c, features, streams);
        int is_chosen = (c->layer + 1) % z->every == 0;
        for (int k = 0; k < 2; k++) {
            reading r = k == 0 ? read_streams(c, "blk.%d.hc_attn_norm.weight", "blk.%d.hc_attn_down_inject.weight", "blk.%d.hc_attn_up.weight", 1, t, streams, n, s)
                               : read_streams(c, "blk.%d.hc_ffn_norm.weight", "blk.%d.hc_ffn_down_inject.weight", "blk.%d.hc_ffn_up.weight", 1, t, streams, n, s);
            trognon_let new = k == 1 ? experts(c, t, n, r.input, out) : is_chosen ? chosen_attention(c, t, n, r.input, out) : linear_attention(c, t, n, r.input, out);
            new = AT(ALL(new, t, out), t, out);
            streams = ALL(ADD(AT(streams, t, s, out), TIMES(r.takes, new)), t, s, out);
        }
    }
    reading r = read_streams(c, "output_hc_norm.weight", "output_hc_down.weight", "output_hc_up.weight", 0, t, streams, n, s);
    return ALL(product(n, r.input, W("output.weight"), word), t, word);
}
