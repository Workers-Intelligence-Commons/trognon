// A small SmolLM2 that serves several people at once, written only with what trognon.h offers. Its sizes are those of
// tests/models/smollm2/official.py.
#include "../programs/maths.h"
#include <math.h>

enum { LAYERS = 2, WIDTH = 48, HIDDEN = 64, VOCABULARY = 64 };
enum { QUERIES = 6, KEYS = 2, SIZE = 8 }; // 6 heads of queries share 2 heads of keys.

typedef trognon_let table_of(void *from, const char *name, int layer);

// The tokens of one run: for each one, its number, whose it is, and its rank in the text of this person.
typedef struct step {
    trognon_let t, run, token, person, position;
} step;

// Each row of a matrix says how one number that comes out is made.
static trognon_let product(trognon_let n, trognon_let x, trognon_let matrix, trognon_let out)
{
    return SUM(n, trognon_multiply(x, trognon_at(matrix, out, n)));
}

static trognon_let silu(trognon_let x)
{
    return trognon_multiply(x, SIGMOID(x));
}

static trognon_let normalized(trognon_let n, trognon_let x, trognon_let scale)
{
    trognon_let mean = trognon_divide(SUM(n, trognon_multiply(x, x)), WIDTH);
    return trognon_multiply(trognon_divide(x, ROOT(trognon_add(mean, 1e-5))), trognon_at(scale, n));
}

// Turns the numbers i of a head by an angle that depends on the rank of the token in the text.
static trognon_let rotary(trognon_let i, trognon_let x, trognon_let position)
{
    trognon_let half = REMAINDER(i, SIZE / 2), is_first = trognon_less(i, SIZE / 2);
    trognon_let speed = trognon_exp(trognon_multiply(half, -log(100000) / (SIZE / 2)));
    trognon_let angle = trognon_multiply(position, speed);
    trognon_let other = trognon_at(trognon_for_all(x, i), REMAINDER(trognon_add(i, SIZE / 2), SIZE));
    trognon_let sign = trognon_if(is_first, -1, 1);
    return trognon_add(trognon_multiply(x, trognon_cos(angle)),
                       trognon_multiply(trognon_multiply(sign, other), trognon_sin(angle)));
}

// What each person said before stays on the hardware from one run to the next.
static trognon_let kept(const step *s, trognon_let x, trognon_let g, trognon_let i)
{
    trognon_let old = trognon_before(s->run, 0);
    trognon_let all = trognon_replace(old, trognon_for_all(x, s->t, g, i), s->person, s->position);
    trognon_next(old, all);
    return all;
}

// x is the number n of the token t. The result is the number m of the same token.
static trognon_let attention(table_of find, void *from, int l, const step *s, trognon_let n, trognon_let x, trognon_let m)
{
    trognon_let h = trognon_in(QUERIES), g = trognon_in(KEYS), i = trognon_in(SIZE);
    trognon_let position = trognon_at(s->position, s->t), person = trognon_at(s->person, s->t);
    trognon_let q = product(n, x, find(from, "queries", l), trognon_add(trognon_multiply(h, SIZE), i));
    trognon_let k = product(n, x, find(from, "keys", l), trognon_add(trognon_multiply(g, SIZE), i));
    trognon_let v = product(n, x, find(from, "values", l), trognon_add(trognon_multiply(g, SIZE), i));
    q = rotary(i, q, position);
    k = rotary(i, k, position);
    trognon_let all_k = kept(s, k, g, i), all_v = kept(s, v, g, i);

    // Each token reads the tokens of the same person, up to its own.
    trognon_let j = trognon_in(trognon_add(position, 1));
    trognon_let shared = trognon_floor(trognon_divide(h, QUERIES / KEYS));
    trognon_let score = SUM(i, trognon_multiply(q, trognon_at(all_k, person, j, shared, i)));
    trognon_let weight = SOFTMAX(j, trognon_divide(score, sqrt(SIZE)));
    trognon_let read = SUM(j, trognon_multiply(weight, trognon_at(all_v, person, j, shared, i)));
    trognon_let place = trognon_add(trognon_multiply(h, SIZE), i);
    return SUM(h, SUM(i, trognon_multiply(read, trognon_at(find(from, "out", l), m, place))));
}

static trognon_let feed_forward(table_of find, void *from, int l, trognon_let n, trognon_let x, trognon_let m)
{
    trognon_let i = trognon_in(HIDDEN), gate = silu(product(n, x, find(from, "gate", l), i));
    trognon_let inside = trognon_multiply(gate, product(n, x, find(from, "up", l), i));
    return product(i, inside, find(from, "down", l), m);
}

// The scores of the next token, after each token of the run.
trognon_let smollm2_model(table_of find, void *from, trognon_let tokens, trognon_let token, trognon_let person,
                          trognon_let position)
{
    trognon_let t = trognon_in(tokens), n = trognon_in(WIDTH), m = trognon_in(WIDTH);
    step s = {.t = t, .run = trognon_in(TROGNON_RUNS), .token = token, .person = person, .position = position};
    trognon_let embedding = find(from, "embedding", 0);
    trognon_let x = trognon_for_all(trognon_at(embedding, trognon_at(token, t), n), t, n);
    for (int l = 0; l < LAYERS; l++) {
        trognon_let before = normalized(n, trognon_at(x, t, n), find(from, "before_attention", l));
        x = trognon_for_all(trognon_add(trognon_at(x, t, m), attention(find, from, l, &s, n, before, m)), t, m);
        before = normalized(n, trognon_at(x, t, n), find(from, "before_feed_forward", l));
        x = trognon_for_all(trognon_add(trognon_at(x, t, m), feed_forward(find, from, l, n, before, m)), t, m);
    }
    trognon_let word = trognon_in(VOCABULARY), last = normalized(n, trognon_at(x, t, n), find(from, "end", 0));
    return trognon_for_all(product(n, last, embedding, word), t, word);
}
