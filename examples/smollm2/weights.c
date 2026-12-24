#include "weights.h"
#include <math.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

enum { PLACES = 1024, TOKENS = 49152, LAYERS = 30, WIDTH = 576, KEYS = 192, INSIDE = 1536 };
/* A head has 64 numbers, which are 32 pairs. */
enum { HEAD = 64, PAIRS = 32 };

/* The weights of each layer, in the order of the file of the model. */
enum { PARTS = 9 };
static const size_t sizes[PARTS] = {
    WIDTH,          /* read_scale */
    WIDTH * INSIDE, /* to_answer */
    WIDTH * INSIDE, /* to_gate */
    WIDTH * INSIDE, /* to_inside */
    WIDTH,          /* seen_scale */
    WIDTH * KEYS,   /* to_key */
    WIDTH * WIDTH,  /* to_update */
    WIDTH * WIDTH,  /* to_query */
    WIDTH * KEYS,   /* to_value */
};
enum { ALL_WEIGHTS = 134515008 };
static uint16_t weights[ALL_WEIGHTS];

static const uint32_t first_token = 0;
static const uint32_t first_place = 0;
static const uint32_t first_count = 1;
static const uint32_t all_tokens = TOKENS;

/* The place of a token turns the pairs of numbers of each head. `other` says where the other
 * number of a pair is. */
static float cosines[PLACES][WIDTH];
static float sines[PLACES][WIDTH];
static uint32_t other[WIDTH];

/* What the model remembers of a text, before it reads one. */
static const uint16_t nothing[PLACES][KEYS];

static FILE *open_file(const char *path) {
    FILE *file = fopen(path, "rb");
    if (!file) {
        perror(path);
        exit(1);
    }
    return file;
}

void read_program(const char *path, char *text, size_t size) {
    FILE *file = open_file(path);
    size_t length = fread(text, 1, size - 1, file);
    text[length] = 0;
    fclose(file);
}

static void read_weights(const char *path) {
    /* The file starts with a description, which starts with its own size. */
    FILE *file = open_file(path);
    uint64_t description = 0;
    fread(&description, sizeof description, 1, file);
    fseek(file, description, SEEK_CUR);
    size_t count = fread(weights, sizeof weights[0], ALL_WEIGHTS, file);
    fclose(file);
    if (count != ALL_WEIGHTS) {
        fprintf(stderr, "%s is not complete\n", path);
        exit(1);
    }
}

/* The file holds the first 16 bits of numbers of 32 bits. Trognon reads real numbers of 16 bits. */
static void convert_weights(void) {
    for (size_t i = 0; i < ALL_WEIGHTS; i++) {
        uint32_t bits = (uint32_t)weights[i] << 16;
        float number;
        memcpy(&number, &bits, sizeof number);
        _Float16 half = number;
        memcpy(&weights[i], &half, sizeof half);
    }
}

static void fill_turns(void) {
    for (int i = 0; i < WIDTH; i++) {
        int pair = i % PAIRS;
        int is_first = i % HEAD < PAIRS;
        double speed = pow(100000, -(double)pair / PAIRS);
        for (int place = 0; place < PLACES; place++) {
            cosines[place][i] = cos(place * speed);
            sines[place][i] = sin(place * speed);
            if (is_first) sines[place][i] = -sines[place][i];
        }
        other[i] = is_first ? i + PAIRS : i - PAIRS;
    }
}

void load_weights(const void *given[GIVEN]) {
    read_weights("model/model.safetensors");
    convert_weights();
    fill_turns();

    given[0] = &first_token;
    given[1] = &first_place;
    given[2] = &first_count;
    given[3] = &cosines;
    given[4] = &sines;
    given[5] = &other;
    given[6] = &other;
    given[7] = &all_tokens;

    int next = 8;
    for (int i = 0; i < 2 * LAYERS; i++) {
        given[next] = &nothing;
        next++;
    }

    /* The table of all the tokens comes first, then the layers, then the last scale. */
    given[next] = &weights[0];
    next++;
    size_t start = TOKENS * WIDTH;
    for (int layer = 0; layer < LAYERS; layer++) {
        for (int part = 0; part < PARTS; part++) {
            given[next] = &weights[start];
            next++;
            start += sizes[part];
        }
    }
    given[next] = &weights[start];
}
