// Continues a text with Qwen4, by at most COUNT tokens.
//
//     qwen4 FIRST.gguf SECOND.gguf COUNT TEXT
//
// The second file holds the table of n-grams. It is too large for the memory, so only the rows of each token are read.
#include "gguf.h"
#include "model.h"
#include "system.h"
#include "tokens.h"
#include <math.h>
#include <stdlib.h>
#include <string.h>

enum { AT_ONCE = 16 };
#define KEY(name) "qwen4exp." name
static gguf first, second;
static double size_of(const char *key) { double x = gguf_number(&first, key, 0, -1); if (x < 0) fprintf(stderr, "no %s\n", key), exit(1); return x; }
static weights_of_file find(void *from, const char *name, int layer)
{
    char full[128];
    snprintf(full, sizeof full, name, layer);
    return gguf_table(from, full);
}
static void check(trognon_error e, const char *when) { if (e.code) fprintf(stderr, "%s: %s\n", when, e.message), exit(1); }

// The end of a run. Its message is read before the run is freed.
typedef struct { trognon_error error; int is_done; } end_of_run;
static void ended(trognon_error error, void *to) { end_of_run *e = to; e->error = error, system_tell(&e->is_done); }
static trognon_error wait_for(trognon_run *run)
{
    end_of_run e = {0};
    trognon_callback_when_done(run, ended, &e), system_wait_for(&e.is_done);
    return e.error;
}

// The n-gram tables: each head has its own rows, and a mix of the last tokens says which one is read.
typedef struct { intptr_t file; int grams, heads; uint64_t place, row, end, mix[8], start[64], count[64]; } ngrams;
static ngrams open_ngrams(void)
{
    ngrams g = {.grams = size_of(KEY("ple.ngram_size")), .heads = size_of(KEY("ple.heads_per_ngram"))};
    if (!system_open(second.path, &g.file)) fprintf(stderr, "cannot open the n-grams\n"), exit(1);
    g.place = gguf_place(&second, "per_layer_token_embd.weight", &g.row), g.end = size_of(KEY("ple.eos_token_id"));
    if (g.grams > 8 || (g.grams - 1) * g.heads > 64) fprintf(stderr, "too many n-grams\n"), exit(1);
    for (int k = 0; k < g.grams; k++) g.mix[k] = gguf_whole(&first, KEY("ple.layer_multipliers"), k);
    for (int h = 0; h < (g.grams - 1) * g.heads; h++) g.start[h] = gguf_whole(&first, KEY("ple.head_offsets"), h), g.count[h] = gguf_whole(&first, KEY("ple.head_vocab_sizes"), h);
    return g;
}
// A token that ends a text hides itself and what comes before it from the later tokens.
static void read_ngrams(const ngrams *g, const uint32_t *text, int t, float *to)
{
    static const float digit[] = {-127, -104, -83, -65, -49, -35, -22, -10, 1, 13, 25, 38, 53, 69, 89, 113};
    uint64_t mixed = text[t] * g->mix[0];
    int is_cut = 0;
    for (int n = 1; n < g->grams; n++) {
        is_cut = is_cut || t < n || text[t - n] == g->end;
        mixed ^= (is_cut ? g->end : text[t - n]) * g->mix[n];
        for (int h = (n - 1) * g->heads; h < n * g->heads; h++) {
            unsigned char row[4096];
            if (g->row > sizeof row || !system_read(g->file, g->place + (mixed % g->count[h] + g->start[h]) * g->row, row, (uint32_t)g->row)) fprintf(stderr, "cannot read the n-grams\n"), exit(1);
            for (uint64_t b = 0; b < g->row / 18; b++) {
                uint16_t bits; // Of a number of 16 bits, which not every compiler knows.
                memcpy(&bits, row + b * 18, 2);
                int exponent = bits >> 10 & 31;
                float scale = ldexpf((float)((bits & 1023) + (exponent ? 1024 : 0)), (exponent ? exponent : 1) - 25) * (bits >> 15 ? -1 : 1);
                for (int i = 0; i < 32; i++) *to++ = scale * digit[i < 16 ? row[b * 18 + 2 + i] % 16 : row[b * 18 + 2 + i - 16] / 16];
            }
        }
    }
}

int main(int count, char **given)
{
    if (count != 5 || !*given[4]) return fprintf(stderr, "qwen4 FIRST.gguf SECOND.gguf COUNT TEXT\n"), 1;
    first = gguf_open(given[1]), second = gguf_open(given[2]);
    qwen4_sizes z = {
        .width = size_of(KEY("embedding_length")), .streams = size_of(KEY("hyper_connection.count")), .small = size_of(KEY("hyper_connection.low_rank")),
        .layers = size_of(KEY("block_count")) - size_of(KEY("nextn_predict_layers")), .every = size_of(KEY("full_attention_interval")),
        .taps = size_of(KEY("ssm.conv_kernel")), .key_heads = size_of(KEY("ssm.group_count")), .value_heads = size_of(KEY("ssm.time_step_rank")),
        .key = size_of(KEY("ssm.state_size")), .value = size_of(KEY("ssm.state_size")),
        .heads = size_of(KEY("attention.head_count")), .kept_heads = size_of(KEY("attention.head_count_kv")), .head = size_of(KEY("attention.key_length")),
        .turning = size_of(KEY("rope.dimension_count")), .search_heads = size_of(KEY("attention.indexer.head_count")), .search_head = size_of(KEY("attention.indexer.key_length")),
        .experts = size_of(KEY("expert_count")), .chosen = size_of(KEY("expert_used_count")), .hidden = size_of(KEY("expert_feed_forward_length")),
        .ngram_layer = size_of(KEY("ple.layers")), .far_taps = size_of(KEY("ple.conv_kernel")), .apart = size_of(KEY("ple.ngram_size")),
        .turns = size_of(KEY("rope.freq_base")), .floor = size_of(KEY("attention.layer_norm_rms_epsilon")),
    };
    z.block = gguf_number(&first, KEY("attention.compress_ratios"), z.every - 1, 0), z.blocks = size_of(KEY("attention.indexer.top_k")) / z.block;
    uint64_t count_words, end = size_of("tokenizer.ggml.eos_token_id");
    gguf_numbers(&first, "tokenizer.ggml.token_type", &count_words);
    z.words = count_words;
    tokenizer *cut = tokenizer_open(&first);
    ngrams g = open_ngrams();

    double start = system_seconds();
    trognon_program *program = trognon_begin();
    trognon_let tokens = trognon_at_most(AT_ONCE), words = trognon_given(TROGNON_NATURAL, tokens), features = trognon_given(TROGNON_REAL_32, tokens, z.width);
    trognon_let result = qwen4_model(&z, find, &first, tokens, words, features);
    gguf_read_ahead();
    check(trognon_end(program), "the program");
    gguf_read_end();
    fprintf(stderr, "%d layers, %d words, ready after %.1f s\n", z.layers, z.words, system_seconds() - start);

    size_t length = strlen(given[4]);
    int more = atoi(given[3]);
    uint32_t *text = malloc(sizeof *text * (length + more + 1));
    int known = tokenizer_read(cut, given[4], length, text), all = known + more;
    float *rows = malloc(sizeof *rows * AT_ONCE * z.width), *scores = malloc(sizeof *scores * AT_ONCE * z.words);
    for (int done = 0; done < known && known < all;) {
        uint32_t n = known - done < AT_ONCE ? known - done : AT_ONCE;
        for (uint32_t t = 0; t < n; t++) read_ngrams(&g, text, done + t, rows + t * z.width);
        start = system_seconds();
        trognon_run *run = trognon_new_run(program);
        trognon_read_from(run, tokens, &n), trognon_read_from(run, words, text + done), trognon_read_from(run, features, rows);
        trognon_write_to(run, result, scores);
        check(trognon_start(run), "the start of a run"), check(wait_for(run), "a run");
        trognon_free_run(run);
        done += n;
        fprintf(stderr, "%d tokens in %.2f s\n", (int)n, system_seconds() - start);
        if (done < known) continue;
        const float *last = scores + (n - 1) * z.words;
        int best = 0;
        for (int w = 1; w < z.words; w++) if (last[w] > last[best]) best = w;
        if ((uint64_t)best == end) break;
        tokenizer_write(cut, best, stdout), fflush(stdout);
        text[known++] = best;
    }
    trognon_free_program(program), tokenizer_close(cut);
    puts("");
}
