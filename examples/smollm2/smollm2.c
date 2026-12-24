#include "smollm2.h"
#include "tokenizer.h"
#include "weights.h"
#include <math.h>
#include <stdio.h>
#include <stdlib.h>

/* How many tokens exist, and how many numbers each token of the text becomes. */
enum { TOKENS = 49152, WIDTH = 576 };
enum { LAYERS = 30, INSIDE = 1536 };
/* A query or a key has 64 numbers, which are 32 pairs. Three queries share the same keys. */
enum { KEY = 64, PAIRS = KEY / 2, GROUPS = 3, KEYS = GROUPS * KEY, QUERIES = WIDTH / GROUPS };

void check(const trognon_error *error) {
    if (!error) return;
    fprintf(stderr, "%s\n", error->message);
    exit(1);
}

/* What every layer reads: where the token is, and what turns its queries and keys by this place. */
typedef struct {
    trognon_places place, count, other, other_key;
    trognon_numbers cosines, sines;
} position;

/* What the model remembers of the text. */
static trognon_numbers keys[LAYERS], values[LAYERS];

static trognon_numbers layer_weights(int layer, const char *name, int row, int rows) {
    char whole[128];
    snprintf(whole, sizeof whole, "model.layers.%d.%s.weight", layer, name);
    return weights(whole, row, rows);
}

/* A matrix product with weights of this layer. */
static trognon_numbers project(trognon_numbers x, int layer, const char *name, int row, int rows) {
    return trognon_matrix_product(x, layer_weights(layer, name, row, rows), 1);
}

static trognon_numbers normalize(trognon_numbers x, trognon_numbers scale) {
    return trognon_rms_norm(x, scale, 0.00001, 1);
}

/* x / (1 + exp(-x)) */
static trognon_numbers swish(trognon_numbers x) {
    trognon_numbers below = trognon_plus(trognon_number(1), trognon_exp(trognon_opposite(x)));
    return trognon_over(x, below);
}

/* Turns each pair of numbers. `other` says where the other number of a pair is. */
static trognon_numbers turn(trognon_numbers x, trognon_places other, trognon_numbers cosines,
                            trognon_numbers sines) {
    trognon_numbers turned = trognon_times(trognon_columns(x, other), sines);
    return trognon_plus(trognon_times(x, cosines), turned);
}

/* Reads what the token needs from the tokens before it. */
static trognon_numbers attend(trognon_numbers stream, int layer, position at) {
    trognon_numbers cosines = trognon_rows(at.cosines, at.place, 1);
    trognon_numbers sines = trognon_rows(at.sines, at.place, 1);
    trognon_numbers read =
        normalize(stream, layer_weights(layer, "input_layernorm", WIDTH, 1));

    trognon_numbers query = project(read, layer, "self_attn.q_proj", WIDTH, WIDTH);
    query = trognon_over(turn(query, at.other, cosines, sines), trognon_number(sqrt(KEY)));

    trognon_numbers key = project(read, layer, "self_attn.k_proj", WIDTH, KEYS);
    cosines = trognon_part(cosines, 0, KEYS);
    sines = trognon_part(sines, 0, KEYS);
    keys[layer] = trognon_give(TROGNON_HALF, KEYS, LONGEST);
    trognon_put(trognon_rows(keys[layer], at.place, 1), turn(key, at.other_key, cosines, sines));

    trognon_numbers value = project(read, layer, "self_attn.v_proj", WIDTH, KEYS);
    values[layer] = trognon_give(TROGNON_HALF, KEYS, LONGEST);
    trognon_put(trognon_rows(values[layer], at.place, 1), value);

    trognon_numbers to_stream = layer_weights(layer, "self_attn.o_proj", WIDTH, WIDTH);
    trognon_numbers found[GROUPS];
    for (int i = 0; i < GROUPS; i++) {
        found[i] = trognon_attention(trognon_part(query, i * QUERIES, (i + 1) * QUERIES),
                                     trognon_part(keys[layer], i * KEY, (i + 1) * KEY),
                                     trognon_part(values[layer], i * KEY, (i + 1) * KEY), at.count, 1);
    }
    for (int i = 0; i < GROUPS; i++) {
        trognon_numbers part = trognon_part(to_stream, i * QUERIES, (i + 1) * QUERIES);
        stream = trognon_plus(stream, trognon_matrix_product(found[i], part, 1));
    }
    return stream;
}

/* Transforms the token on its own. */
static trognon_numbers think(trognon_numbers stream, int layer) {
    trognon_numbers read =
        normalize(stream, layer_weights(layer, "post_attention_layernorm", WIDTH, 1));
    trognon_numbers gate = project(read, layer, "mlp.gate_proj", WIDTH, INSIDE);
    trognon_numbers inside = project(read, layer, "mlp.up_proj", WIDTH, INSIDE);
    inside = trognon_times(swish(gate), inside);
    return trognon_plus(stream, project(inside, layer, "mlp.down_proj", INSIDE, WIDTH));
}

static void set_position(position at) {
    static float cosines[LONGEST][WIDTH], sines[LONGEST][WIDTH];
    static uint32_t other[WIDTH];
    for (int i = 0; i < WIDTH; i++) {
        int is_first = i % KEY < PAIRS;
        double speed = pow(100000, -(double)(i % PAIRS) / PAIRS);
        for (int place = 0; place < LONGEST; place++) {
            cosines[place][i] = cos(place * speed);
            sines[place][i] = is_first ? -sin(place * speed) : sin(place * speed);
        }
        other[i] = is_first ? i + PAIRS : i - PAIRS;
    }
    check(trognon_set(at.cosines.value, cosines));
    check(trognon_set(at.sines.value, sines));
    check(trognon_set(at.other.value, other));
    check(trognon_set(at.other_key.value, other));
}

smollm2 load_model(void) {
    open_weights("model/model.safetensors");

    smollm2 model;
    model.program = trognon_begin_program();
    model.token = trognon_give_places(1, 1, TOKENS);
    model.place = trognon_give_places(1, 1, LONGEST);
    model.count = trognon_give_places(1, 1, LONGEST + 1);
    position at = {
        .place = model.place,
        .count = model.count,
        .other = trognon_give_places(WIDTH, 1, WIDTH),
        .other_key = trognon_give_places(KEYS, 1, KEYS),
        .cosines = trognon_give(TROGNON_SINGLE, WIDTH, LONGEST),
        .sines = trognon_give(TROGNON_SINGLE, WIDTH, LONGEST),
    };

    trognon_numbers table = weights("model.embed_tokens.weight", WIDTH, TOKENS);
    trognon_numbers stream = trognon_rows(table, model.token, 1);
    for (int i = 0; i < LAYERS; i++) {
        stream = attend(stream, i, at);
        stream = think(stream, i);
    }

    /* Each token gets a score. The largest one among all of them gives the next token. */
    stream = normalize(stream, weights("model.norm.weight", WIDTH, 1));
    trognon_numbers scores = trognon_matrix_product(stream, table, 1);
    trognon_places all = trognon_give_places(1, 1, TOKENS + 1);
    model.next = trognon_choose(trognon_stored(TROGNON_SINGLE, scores), all, 1);
    trognon_want(model.next.value);
    check(trognon_end_program(model.program));

    static const uint16_t nothing[LONGEST][KEYS];
    for (int i = 0; i < LAYERS; i++) {
        check(trognon_set(keys[i].value, nothing));
        check(trognon_set(values[i].value, nothing));
    }
    uint32_t count = TOKENS;
    check(trognon_set(all.value, &count));
    set_position(at);
    set_weights();
    return model;
}

uint32_t next_token(smollm2 model, uint32_t token, uint32_t place) {
    uint32_t count = place + 1, next;
    check(trognon_set(model.token.value, &token));
    check(trognon_set(model.place.value, &place));
    check(trognon_set(model.count.value, &count));
    check(trognon_run(model.program));
    check(trognon_get(model.next.value, &next));
    return next;
}
