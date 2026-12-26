// The text part of DeepSeek V4.1 Flash, for one text, written only with the header. The sizes are those of the small
// model whose official results are in `tests/models/deepseek_v41`.
//
// An expression keeps the indices that it depends on. So x below often means x(t, n): the number n of the token t.
#include "../programs/maths.h"
#include <math.h>

#define QUOTIENT(a, b) TROGNON_2(quotient, a, b)
#define LARGER(a, b) TROGNON_2(larger, a, b)
#define SMALLER(a, b) TROGNON_2(smaller, a, b)
#define PRODUCT(n, x, w, m) SUM(n, trognon_multiply(x, trognon_at(w, n, m)))
static trognon_let quotient(trognon_let a, trognon_let b) { return trognon_floor(trognon_divide(a, b)); }
static trognon_let larger(trognon_let a, trognon_let b) { return trognon_if(trognon_less(a, b), b, a); }
static trognon_let smaller(trognon_let a, trognon_let b) { return trognon_if(trognon_less(b, a), b, a); }

enum { WIDTH = 32, STREAMS = 4, VOCABULARY = 64, AT_ONCE = 16, LAYERS = 5 };
enum { HEADS = 4, HEAD = 32, TURNING = 8, LOW = 32, PARTS = 2, PART_LOW = 32, WINDOW = 8 };
enum { SEARCH_HEADS = 4, SEARCH_HEAD = 32, FOUND = 4, BLOCK = 4, BLOCKS = 3, BLOCK_LAYER = 3 };
enum { EXPERTS = 8, CHOSEN = 2, HIDDEN = 32, TABLE_LAYER = 0 };
enum { RING = WINDOW + AT_ONCE - 1 }; // The rows kept for the last tokens.
static const double LIMIT = 0.5, SCALE = 1.5, SMALL = 1e-6, FLOOR = 1e-20;

// How many tokens become one row of the memory that a layer reads. 0: only the last tokens.
static const int RATIO[LAYERS] = {0, 2, 2, 1, 1};
static const int WRITES[LAYERS] = {0, 1, 0, 1, 0}, SEARCHES[LAYERS] = {0, 1, 0, 1, 1};

typedef struct mixing {
    trognon_let fn, scale, base, norm;
} mixing;
typedef struct expert {
    trognon_let gate, up, down;
} expert;
typedef struct layer {
    mixing before_attention, before_experts;
    trognon_let to_low, low_scale, to_queries, to_keys, key_scale, sink, part, to_width;
    trognon_let to_row, to_share, row_scale, to_found, found_scale, to_search, to_weights;
    trognon_let to_notes, notes_base;
    expert each, shared; // `each` has one more index, the expert.
} layer;
typedef struct weights {
    trognon_let powers, embedding, near_speed, far_speed, last_scale, to_scores;
    trognon_let table_value, table_key, table_query_scale, table_key_scale;
    layer layers[LAYERS];
} weights;

// What the tokens of this run are.
typedef struct now {
    trognon_let run, t, position, all; // `all` counts the tokens given so far, with those of this run.
} now;

// What the layers leave to the ones after them.
typedef struct memory {
    trognon_let codes, shared, found; // The rows, in 4 bits, and what is used to search them.
    trognon_let chosen;               // chosen(t, r): 1 when the token t reads the row r.
    trognon_let r, block_open;
} memory;

// ---- Small functions

// The number of a table that holds x. The test judges each table from those before it, so the fewer steps there are between
// two of them, the smaller the mistakes that it sees.
#define TABLE(x, ...) trognon_at(trognon_for_all(x, __VA_ARGS__), __VA_ARGS__)

static trognon_let absolute(trognon_let x) { return LARGER(x, trognon_subtract(0, x)); }
static trognon_let sigmoid(trognon_let x)
{
    return trognon_divide(1, trognon_add(1, trognon_exp(trognon_subtract(0, x))));
}
static trognon_let between(double a, trognon_let x, double b) { return LARGER(a, SMALLER(x, b)); }

static trognon_let normalized(trognon_let n, trognon_let x, trognon_let scale)
{
    trognon_let mean = trognon_divide(SUM(n, trognon_multiply(x, x)), SUM(n, 1));
    return trognon_multiply(trognon_divide(x, ROOT(trognon_add(mean, FLOOR))), scale);
}

// ---- Numbers of 8 and 4 bits

typedef struct format {
    double largest, smallest_step;
    int fraction, doublings; // How many bits follow the first one, and how often the step doubles up to the largest number.
} format;
static const format EIGHT_BITS = {448, 0x1p-9, 3, 14}, FOUR_BITS = {6, 0.5, 1, 2};
typedef struct rounded {
    trognon_let codes, shared;
} rounded;

// The nearest number of the format. Half way between two, the even one.
static trognon_let nearest(trognon_let x, format f)
{
    trognon_let size = SMALLER(absolute(x), f.largest), k = trognon_in(f.doublings), step = trognon_before(k, f.smallest_step);
    trognon_next(step, trognon_if(trognon_less(size, trognon_multiply(step, 2 << f.fraction)), step, trognon_multiply(step, 2)));
    step = trognon_last(step);
    trognon_let steps = trognon_divide(size, step), below = trognon_floor(steps), rest = trognon_subtract(steps, below);
    trognon_let up = trognon_if(trognon_equal(rest, 0.5), REMAINDER(below, 2), trognon_less(0.5, rest));
    trognon_let near = trognon_multiply(trognon_add(below, up), step);
    return trognon_if(trognon_less(x, 0), trognon_subtract(0, near), near);
}

enum { POWERS = 277 }; // Every power of two that 32 bits hold.
// The smallest power of two that is not below x, or 1 when x is 0. How many powers are below x is found by halves.
static trognon_let power_above(trognon_let powers, trognon_let x)
{
    trognon_let k = trognon_in(9), half = trognon_before(k, 256), below = trognon_before(k, 0), more = trognon_add(below, half);
    trognon_let is_below = trognon_if(trognon_less(POWERS, more), 0, trognon_less(trognon_at(powers, trognon_subtract(more, 1)), x));
    trognon_next(half, QUOTIENT(half, 2));
    trognon_next(below, trognon_if(is_below, more, below));
    return trognon_if(trognon_equal(x, 0), 1, trognon_at(powers, trognon_last(below)));
}

// Each group of numbers along n is divided by a number that it shares, then rounded.
static rounded divided(trognon_let powers, trognon_let n, trognon_let x, int group, format f)
{
    trognon_let all = trognon_for_all(x, n), k = trognon_in(group);
    trognon_let start = trognon_multiply(QUOTIENT(n, group), group);
    trognon_let largest = LARGEST(k, absolute(trognon_at(all, trognon_add(start, k))));
    trognon_let shared;
    if (group == 16) // Only the rows of the memory: the shared numbers have 8 bits too.
        shared = nearest(trognon_divide(LARGER(largest, 6.0 / 512), f.largest), EIGHT_BITS);
    else
        shared = power_above(powers, trognon_divide(LARGER(largest, f.fraction == 3 ? 1e-4 : 0), f.largest));
    return (rounded){nearest(trognon_divide(x, shared), f), shared};
}

static trognon_let in_bits(trognon_let powers, trognon_let n, trognon_let x, format f)
{
    rounded r = divided(powers, n, x, 32, f);
    return trognon_multiply(r.codes, r.shared);
}

// ---- The place of a token turns the last numbers of a head

static trognon_let turned(trognon_let n, trognon_let x, trognon_let speed, trognon_let position,
                          int direction)
{
    trognon_let k = LARGER(trognon_subtract(n, HEAD - TURNING), 0), odd = REMAINDER(k, 2);
    trognon_let angle = trognon_multiply(position, trognon_at(speed, QUOTIENT(k, 2)));
    trognon_let sign = trognon_multiply(direction, trognon_if(odd, 1, -1));
    trognon_let other =
        trognon_at(trognon_for_all(x, n),
                   trognon_if(odd, trognon_subtract(n, 1), SMALLER(trognon_add(n, 1), HEAD - 1)));
    trognon_let both = trognon_add(trognon_multiply(x, trognon_cos(angle)),
                                   trognon_multiply(trognon_multiply(sign, other), trognon_sin(angle)));
    return trognon_if(trognon_less(n, HEAD - TURNING), x, both);
}

// ---- The four streams

// What a block reads of each stream, and gives back to them. streams(t, s, n) is a table.
typedef struct mixed {
    trognon_let next_reads, streams, input, takes;
} mixed;

static mixed mix(const mixing *w, trognon_let t, trognon_let streams, trognon_let reads, trognon_let n)
{
    trognon_let s = trognon_in(STREAMS), a = trognon_in(STREAMS), b = trognon_in(STREAMS),
                i = trognon_in(WIDTH);
    trognon_let square = trognon_at(streams, t, s, i);
    square =
        trognon_divide(SUM(s, SUM(i, trognon_multiply(square, square))), STREAMS * WIDTH);
    trognon_let length = TABLE(ROOT(trognon_add(square, FLOOR)), t);

// The numbers from `first` on, with the scale of their part.
#define PART(part, place)                                                                                    \
    trognon_add(                                                                                             \
        trognon_multiply(                                                                                    \
            trognon_divide(                                                                                  \
                SUM(                                                                                 \
                    s, SUM(                                                                          \
                           i, trognon_multiply(                                                              \
                                  trognon_at(streams, t, s, i),                                              \
                                  trognon_at(w->fn, trognon_add(trognon_multiply(s, WIDTH), i), place)))),   \
                length),                                                                                     \
            trognon_at(w->scale, part)),                                                                     \
        trognon_at(w->base, place))
    trognon_let gives = trognon_add(sigmoid(PART(0, a)), SMALL);
    trognon_let takes = trognon_multiply(2, sigmoid(PART(1, trognon_add(a, STREAMS))));
    trognon_let place = trognon_add(2 * STREAMS, trognon_add(trognon_multiply(a, STREAMS), b));
    trognon_let share = TABLE(trognon_add(SOFTMAX(b, PART(2, place)), SMALL), t, a, b);
#undef PART

    // Three rounds make every row and every column add up to 1.
    for (int round = 0; round < 3; round++) {
        if (round > 0)
            share = TABLE(trognon_divide(share, trognon_add(SUM(b, share), SMALL)), t, a, b);
        share = TABLE(trognon_divide(share, trognon_add(SUM(a, share), SMALL)), t, a, b);
    }

    // share(a, b): how much of the old stream a goes into the new stream b.
    trognon_let kept = SUM(a, trognon_multiply(share, trognon_at(streams, t, a, n)));
    trognon_let input =
        TABLE(SUM(s, trognon_multiply(trognon_at(reads, t, s), trognon_at(streams, t, s, n))), t, n);
    return (mixed){trognon_for_all(gives, t, a), trognon_for_all(kept, t, b, n),
                   TABLE(normalized(n, input, trognon_at(w->norm, n)), t, n), trognon_for_all(takes, t, a)};
}

static trognon_let given_back(const mixed *m, trognon_let t, trognon_let n, trognon_let out)
{
    trognon_let s = trognon_in(STREAMS);
    out = TABLE(out, t, n);
    trognon_let new =
        trognon_add(trognon_at(m->streams, t, s, n), trognon_multiply(trognon_at(m->takes, t, s), out));
    return trognon_for_all(new, t, s, n);
}

// ---- The memory

// Every `ratio` tokens become one row.
static void remember(const layer *w, const weights *all, const now *z, int ratio, trognon_let n,
                     trognon_let x, memory *m)
{
    trognon_let i = trognon_in(HEAD), row = QUOTIENT(z->position, ratio);
    trognon_let made = TABLE(PRODUCT(n, x, w->to_row, i), z->t, i);
    if (ratio > 1) {
        trognon_let k = trognon_in(ratio);
        trognon_let raw = trognon_before(z->run, 0), share = trognon_before(z->run, 0);
        trognon_let new_raw =
            trognon_replace(raw, trognon_for_all(made, z->t, i), trognon_for_all(z->position, z->t));
        trognon_let new_share =
            trognon_replace(share, trognon_for_all(PRODUCT(n, x, w->to_share, i), z->t, i),
                            trognon_for_all(z->position, z->t));
        trognon_next(raw, new_raw);
        trognon_next(share, new_share);
        trognon_let member = trognon_add(trognon_multiply(row, ratio), k);
        made = TABLE(SUM(k, trognon_multiply(SOFTMAX(k, trognon_at(new_share, member, i)),
                                             trognon_at(new_raw, member, i))), z->t, i);
    }
    trognon_let at = trognon_multiply(row, ratio), j = trognon_in(SEARCH_HEAD);
    made = TABLE(normalized(i, made, trognon_at(w->row_scale, i)), z->t, i);
    trognon_let found = TABLE(PRODUCT(i, made, w->to_found, j), z->t, j);
    found = TABLE(normalized(j, found, trognon_at(w->found_scale, j)), z->t, j);
    found = in_bits(all->powers, j, TABLE(turned(j, found, all->far_speed, at, 1), z->t, j), FOUR_BITS);
    rounded kept = divided(all->powers, i, TABLE(turned(i, made, all->far_speed, at, 1), z->t, i), 16, FOUR_BITS);

    trognon_let codes = trognon_before(z->run, 0);
    trognon_let shared = trognon_before(z->run, 0);
    trognon_let search = trognon_before(z->run, 0);
    trognon_let g = trognon_in(HEAD / 16), rows = trognon_for_all(row, z->t);
    m->codes = trognon_replace(codes, trognon_for_all(kept.codes, z->t, i), rows);
    m->shared = trognon_replace(
        shared,
        trognon_for_all(trognon_at(trognon_for_all(kept.shared, i), trognon_multiply(g, 16)), z->t, g), rows);
    m->found = trognon_replace(search, trognon_for_all(found, z->t, j), rows);
    trognon_next(codes, m->codes);
    trognon_next(shared, m->shared);
    trognon_next(search, m->found);
}

// Each token chooses the rows with the largest scores, among the complete ones.
static void search(const layer *w, const weights *all, const now *z, int l, trognon_let n, trognon_let x,
                   trognon_let low_n, trognon_let low, memory *m)
{
    trognon_let h = trognon_in(SEARCH_HEADS), j = trognon_in(SEARCH_HEAD), ratio = trognon_number(RATIO[l]);
    trognon_let query =
        TABLE(PRODUCT(low_n, low, w->to_search, trognon_add(trognon_multiply(h, SEARCH_HEAD), j)), z->t, h, j);
    query = TABLE(turned(j, query, all->far_speed, z->position, 1), z->t, h, j);
    query = TABLE(in_bits(all->powers, j, query, FOUR_BITS), z->t, h, j);
    trognon_let weight =
        TABLE(trognon_divide(PRODUCT(n, x, w->to_weights, h), sqrt(SEARCH_HEADS * SEARCH_HEAD)), z->t, h);

    // Every row that is complete at the end of this run, and those that this token can read.
    trognon_let complete = QUOTIENT(trognon_add(z->position, 1), ratio), rows = QUOTIENT(z->all, ratio);
    trognon_let r = trognon_in(rows), is_complete = trognon_less(r, complete);
    trognon_let match = LARGER(0, SUM(j, trognon_multiply(query, trognon_at(m->found, r, j))));
    trognon_let score = trognon_if(is_complete, SUM(h, trognon_multiply(weight, match)), MINUS_INFINITY);

    if (l == BLOCK_LAYER) {
        // This layer also says which blocks of rows the layers after it can read.
        trognon_let last = QUOTIENT(trognon_subtract(complete, 1), BLOCK), b = trognon_in(QUOTIENT(trognon_add(rows, BLOCK - 1), BLOCK));
        trognon_let k = trognon_in(BLOCK), row = trognon_add(trognon_multiply(b, BLOCK), k);
        trognon_let best = LARGEST(k, trognon_if(trognon_less(row, complete), trognon_at(trognon_for_all(score, r), row), 0));
        best = trognon_if(trognon_less(b, last), best, trognon_if(trognon_equal(b, last), 1e30, MINUS_INFINITY));
        m->block_open = trognon_for_all(trognon_if(trognon_less(last, b), 0, trognon_less(RANK(b, best), BLOCKS)), z->t, b);
    } else if (l > BLOCK_LAYER) {
        score = trognon_if(trognon_at(m->block_open, z->t, QUOTIENT(r, BLOCK)), score, MINUS_INFINITY);
    }
    // Two rows can have the same score. As numbers of a table they are equal, and the first one comes before.
    score = TABLE(score, z->t, r);
    m->r = r;
    m->chosen = trognon_for_all(trognon_multiply(trognon_less(RANK(r, score), FOUND), trognon_less(MINUS_INFINITY, score)), z->t, r);
}

// ---- The two kinds of blocks

static trognon_let attention(const weights *all, const now *z, int l, trognon_let n, trognon_let x, memory *m,
                             trognon_let out)
{
    const layer *w = &all->layers[l];
    trognon_let speed = RATIO[l] ? all->far_speed : all->near_speed;
    trognon_let input = TABLE(in_bits(all->powers, n, x, EIGHT_BITS), z->t, n), low_n = trognon_in(LOW), i = trognon_in(HEAD),
                h = trognon_in(HEADS);
    trognon_let low = TABLE(PRODUCT(n, input, w->to_low, low_n), z->t, low_n);
    low = TABLE(normalized(low_n, low, trognon_at(w->low_scale, low_n)), z->t, low_n);
    low = TABLE(in_bits(all->powers, low_n, low, EIGHT_BITS), z->t, low_n);

    if (WRITES[l])
        remember(w, all, z, RATIO[l], n, x, m);
    if (SEARCHES[l])
        search(w, all, z, l, n, x, low_n, low, m);

    trognon_let q =
        TABLE(PRODUCT(low_n, low, w->to_queries, trognon_add(trognon_multiply(h, HEAD), i)), z->t, h, i);
    q = TABLE(trognon_divide(turned(i, q, speed, z->position, 1), sqrt(HEAD)), z->t, h, i);
    trognon_let k = TABLE(PRODUCT(n, input, w->to_keys, i), z->t, i);
    k = TABLE(normalized(i, k, trognon_at(w->key_scale, i)), z->t, i);
    k = in_bits(all->powers, i, TABLE(turned(i, k, speed, z->position, 1), z->t, i), EIGHT_BITS);

    // The last tokens. What is read is also what is compared.
    trognon_let kept = trognon_before(z->run, 0);
    trognon_let near = trognon_replace(kept, trognon_for_all(k, z->t, i),
                                       trognon_for_all(REMAINDER(z->position, RING), z->t));
    trognon_next(kept, near);
    trognon_let back = trognon_in(SMALLER(trognon_add(z->position, 1), WINDOW));
    trognon_let recent = trognon_at(near, REMAINDER(trognon_subtract(z->position, back), RING), i);
    trognon_let much = trognon_exp(SUM(i, trognon_multiply(q, recent)));
    trognon_let total =
        trognon_add(trognon_exp(trognon_at(w->sink, h)), SUM(back, much)); // The sink reads zeros.
    trognon_let read = SUM(back, trognon_multiply(much, recent));

    if (RATIO[l]) {
        // The rows that were chosen in the memory.
        trognon_let row = trognon_multiply(trognon_at(m->codes, m->r, i),
                                           trognon_at(m->shared, m->r, QUOTIENT(i, 16)));
        trognon_let more = trognon_if(trognon_at(m->chosen, z->t, m->r), trognon_exp(SUM(i, trognon_multiply(q, row))), 0);
        total = trognon_add(total, SUM(m->r, more));
        read = trognon_add(read, SUM(m->r, trognon_multiply(more, row)));
    }
    read = TABLE(trognon_divide(read, total), z->t, h, i);
    read = in_bits(all->powers, i, TABLE(turned(i, read, speed, z->position, -1), z->t, h, i), EIGHT_BITS);

    // The heads are brought back to the width of the model in two parts.
    enum { IN_PART = HEADS * HEAD / PARTS };
    trognon_let part = trognon_in(PARTS), c = trognon_in(IN_PART), p = trognon_in(PART_LOW);
    trognon_let place = trognon_add(trognon_multiply(part, IN_PART), c),
                to = trognon_add(trognon_multiply(part, PART_LOW), p);
    trognon_let of_place = trognon_at(trognon_for_all(read, z->t, h, i), z->t, QUOTIENT(place, HEAD),
                                      REMAINDER(place, HEAD));
    trognon_let parted = TABLE(SUM(c, trognon_multiply(of_place, trognon_at(w->part, c, to))), z->t, part, p);
    parted = TABLE(in_bits(all->powers, p, parted, EIGHT_BITS), z->t, part, p);
    return SUM(part, SUM(p, trognon_multiply(parted, trognon_at(w->to_width, to, out))));
}

static trognon_let bent(trognon_let gate, trognon_let up)
{
    gate = SMALLER(gate, LIMIT);
    return trognon_multiply(trognon_multiply(gate, sigmoid(gate)), between(-LIMIT, up, LIMIT));
}

static trognon_let experts(const weights *all, const layer *w, trognon_let t, trognon_let n, trognon_let x, trognon_let out)
{
    trognon_let e = trognon_in(EXPERTS), i = trognon_in(HIDDEN),
                input = TABLE(in_bits(all->powers, n, x, EIGHT_BITS), t, n);

    // How much each expert is wanted. Only the best ones count.
    trognon_let note =
        TABLE(ROOT(trognon_log(trognon_add(1, trognon_exp(PRODUCT(n, x, w->to_notes, e))))), t, e);
    trognon_let chosen =
        TABLE(trognon_less(RANK(e, TABLE(trognon_add(note, trognon_at(w->notes_base, e)), t, e)), CHOSEN), t, e);
    trognon_let share = trognon_if(chosen, note, 0);
    share = TABLE(trognon_multiply(trognon_divide(share, SUM(e, share)), SCALE), t, e);

    trognon_let gate = TABLE(SUM(n, trognon_multiply(input, trognon_at(w->each.gate, e, n, i))), t, e, i);
    trognon_let up = TABLE(SUM(n, trognon_multiply(input, trognon_at(w->each.up, e, n, i))), t, e, i);
    trognon_let inside = TABLE(trognon_multiply(bent(gate, up), share), t, e, i);
    inside = TABLE(in_bits(all->powers, i, inside, EIGHT_BITS), t, e, i);
    trognon_let answer = SUM(i, trognon_multiply(inside, trognon_at(w->each.down, e, i, out)));
    trognon_let of_experts = SUM(e, trognon_if(chosen, answer, 0));

    // One more expert works for every token.
    inside = bent(TABLE(PRODUCT(n, input, w->shared.gate, i), t, i), TABLE(PRODUCT(n, input, w->shared.up, i), t, i));
    inside = TABLE(in_bits(all->powers, i, TABLE(inside, t, i), EIGHT_BITS), t, i);
    return trognon_add(of_experts, PRODUCT(i, inside, w->shared.down, out));
}

// Changes each stream with the rows of a large table, found from the last tokens.
static trognon_let with_table(const weights *w, trognon_let t, trognon_let streams, trognon_let features)
{
    trognon_let s = trognon_in(STREAMS), n = trognon_in(WIDTH), i = trognon_in(WIDTH);
    trognon_let row = TABLE(in_bits(w->powers, i, trognon_at(features, t, i), EIGHT_BITS), t, i);
    trognon_let key = TABLE(SUM(i, trognon_multiply(row, trognon_at(w->table_key, s, i, n))), t, s, n);
    key = TABLE(normalized(n, key, trognon_at(w->table_key_scale, s, n)), t, s, n);
    trognon_let query = normalized(n, trognon_at(streams, t, s, n), trognon_at(w->table_query_scale, s, n));
    query = TABLE(query, t, s, n);
    trognon_let match = TABLE(trognon_divide(SUM(n, trognon_multiply(key, query)), sqrt(WIDTH)), t, s);
    trognon_let root = ROOT(LARGER(absolute(match), SMALL));
    root = trognon_if(trognon_less(match, 0), trognon_subtract(0, root),
                      trognon_if(trognon_equal(match, 0), 0, root));
    trognon_let value = TABLE(PRODUCT(i, row, w->table_value, n), t, n);
    return trognon_for_all(trognon_add(trognon_at(streams, t, s, n), trognon_multiply(value, sigmoid(root))),
                           t, s, n);
}

// The scores of the next token, for each token given.
static trognon_let deepseek(const weights *w, trognon_let tokens, trognon_let token, trognon_let features)
{
    now z = {.run = trognon_in(TROGNON_RUNS), .t = trognon_in(tokens)};
    trognon_let seen = trognon_before(z.run, 0);
    z.all = trognon_add(seen, tokens), z.position = trognon_add(seen, z.t);
    trognon_next(seen, z.all);
    trognon_let s = trognon_in(STREAMS), n = trognon_in(WIDTH), out = trognon_in(WIDTH);

    trognon_let streams = trognon_for_all(trognon_at(w->embedding, trognon_at(token, z.t), n), z.t, s, n);
    trognon_let reads = trognon_for_all(trognon_if(trognon_equal(s, 0), 1, 0), z.t, s);
    memory m = {0};
    for (int l = 0; l < LAYERS; l++) {
        if (l == TABLE_LAYER)
            streams = with_table(w, z.t, streams, features);
        mixed a = mix(&w->layers[l].before_attention, z.t, streams, reads, n);
        streams = given_back(&a, z.t, out, attention(w, &z, l, n, a.input, &m, out));
        mixed b = mix(&w->layers[l].before_experts, z.t, streams, a.next_reads, n);
        streams = given_back(&b, z.t, out, experts(w, &w->layers[l], z.t, n, b.input, out));
        reads = b.next_reads;
    }
    trognon_let last =
        TABLE(SUM(s, trognon_multiply(trognon_at(reads, z.t, s), trognon_at(streams, z.t, s, n))), z.t, n);
    trognon_let word = trognon_in(VOCABULARY);
    last = TABLE(normalized(n, last, trognon_at(w->last_scale, n)), z.t, n);
    return trognon_for_all(PRODUCT(n, last, w->to_scores, word), z.t, word);
}

// ---- The weights

// The table with this name. The names with %d belong to a layer.
typedef trognon_let (*table_of)(void *from, const char *name, int layer);

static mixing read_mixing(table_of find, void *from, int is_first, int l)
{
#define W(name) find(from, is_first ? "a%d_" name : "e%d_" name, l)
    return (mixing){W("fn"), W("scale"), W("base"), W("norm")};
#undef W
}
static layer read_layer(table_of find, void *from, int l)
{
#define W(name) find(from, name, l)
    layer w = {.before_attention = read_mixing(find, from, 1, l), .before_experts = read_mixing(find, from, 0, l)};
    w.to_low = W("to_low_%d"), w.low_scale = W("low_scale_%d"), w.to_queries = W("to_queries_%d"), w.to_keys = W("to_keys_%d");
    w.key_scale = W("key_scale_of_%d"), w.sink = W("sinks_%d"), w.part = W("part_%d"), w.to_width = W("to_width_%d");
    if (WRITES[l]) {
        w.to_row = W("to_row_%d"), w.row_scale = W("row_scale_%d"), w.to_found = W("to_found_%d"), w.found_scale = W("found_scale_%d");
        if (RATIO[l] > 1) w.to_share = W("to_share_%d");
    }
    if (SEARCHES[l]) w.to_search = W("to_search_%d"), w.to_weights = W("to_weights_%d");
    w.to_notes = W("to_notes_%d"), w.notes_base = W("notes_base_%d");
    w.each = (expert){W("gate_%d_of_experts"), W("up_%d_of_experts"), W("down_%d_of_experts")};
    w.shared = (expert){W("gate_%d_of_all"), W("up_%d_of_all"), W("down_%d_of_all")};
    return w;
}

// The score of each word that can follow each token.
trognon_let deepseek_v41_model(table_of find, void *from, trognon_let tokens, trognon_let token, trognon_let features)
{
    int l = 0;
    weights w = {.powers = W("powers"), .embedding = W("table"), .near_speed = W("near_speed"), .far_speed = W("far_speed"), .last_scale = W("last_scale"), .to_scores = W("to_scores")};
    w.table_value = W("to_value"), w.table_key = W("to_key"), w.table_query_scale = W("query_scale"), w.table_key_scale = W("key_scale");
    for (; l < LAYERS; l++) w.layers[l] = read_layer(find, from, l);
#undef W
    return deepseek(&w, tokens, token, features);
}
