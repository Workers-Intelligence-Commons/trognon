/* What a software in C does with Trognon, and what it is told when it does it badly. */
#include "trognon.h"
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#define CHECK(right)                                                                     \
    do {                                                                                 \
        if (!(right)) {                                                                  \
            fprintf(stderr, "%s:%d: %s\n", __FILE__, __LINE__, #right);                  \
            exit(1);                                                                     \
        }                                                                                \
    } while (0)

static void fine(const trognon_error *error) {
    if (error) {
        fprintf(stderr, "code %d: %s\n", error->code, error->message);
        exit(1);
    }
}

/* Numbers of 16 bits. */
enum { HALF = 0x3800, ONE = 0x3C00, TWO = 0x4000, THREE = 0x4200 };

enum { WIDTH = 256 };
static uint16_t streams[4][WIDTH], mixed[2][WIDTH], twice[2][WIDTH];

static int holds(uint16_t row[WIDTH], uint16_t number) {
    for (int i = 0; i < WIDTH; i++)
        if (row[i] != number) return 0;
    return 1;
}

static const char MIX[] = "trognon program 1\n"
                          "give streams half 256 x 4\n"
                          "give weights single 2 x 2\n"
                          "want mixed = mix(streams, weights)\n";

/* Reads what the program above left on the card, and changes it in place. */
static const char AGAIN[] = "trognon program 1\n"
                            "give mixed half 256 x 2\n"
                            "give weights single 2 x 2\n"
                            "give one single 1 x 2\n"
                            "want twice = mix(mixed, one)\n"
                            "want last = mix(mixed, half)\n"
                            "want weights\n";

static void results_are_right(void) {
    trognon_program *mix, *again;
    /* Each row of the result is one stream, and half or twice the next one. */
    float weights[2][2] = {{1, 0.5f}, {0, 1}}, one[2] = {1, 2}, seen[2][2];
    for (int i = 0; i < WIDTH; i++) {
        streams[0][i] = ONE;
        streams[1][i] = TWO;
        streams[2][i] = THREE;
        streams[3][i] = HALF;
    }
    const void *given[] = {streams, weights};
    void *wanted[] = {mixed};
    fine(trognon_prepare(MIX, NULL, &mix));

    /* A value that never came cannot be left out, and nothing runs. */
    const void *some[] = {streams, NULL};
    const trognon_error *error = trognon_run(mix, some, wanted);
    CHECK(error && error->code == TROGNON_NEVER_GIVEN);
    CHECK(error->line == 3 && error->column == 6 && error->length == 7);
    error = trognon_run(mix, NULL, NULL);
    CHECK(error && error->code == TROGNON_NEVER_GIVEN && error->line == 2);

    fine(trognon_run(mix, given, wanted));
    CHECK(holds(mixed[0], TWO) && holds(mixed[1], HALF));
    /* The weights stay on the card. */
    for (int i = 0; i < WIDTH; i++) streams[0][i] = TWO;
    weights[0][0] = 100;
    fine(trognon_run(mix, some, wanted));
    CHECK(holds(mixed[0], THREE) && holds(mixed[1], HALF));

    /* Another program goes on with what the first one left, and outlives it. */
    char text[sizeof AGAIN];
    strcpy(text, AGAIN);
    char *wrong = strstr(text, "half)");
    memcpy(wrong, "one) ", 5);
    fine(trognon_prepare(text, mix, &again));
    trognon_free(mix);
    const void *new[] = {NULL, NULL, one};
    void *both[] = {twice, NULL, seen};
    fine(trognon_run(again, new, both));
    CHECK(holds(twice[0], THREE) && holds(twice[1], ONE));
    CHECK(seen[0][0] == 1 && seen[0][1] == 0.5f && seen[1][0] == 0 && seen[1][1] == 1);
    trognon_free(again);
    trognon_free(NULL);
}

/* The state of a model comes out where it went in. */
static void a_value_can_come_back_in_its_place(void) {
    trognon_program *program;
    static const char text[] = "trognon program 1\n"
                               "give a half 256 x 2\n"
                               "give b half 256 x 2\n"
                               "give one single 1 x 2\n"
                               "want a = mix(b, one)\n";
    static uint16_t a[2][WIDTH], b[2][WIDTH];
    float one[2] = {1, 1};
    for (int i = 0; i < WIDTH; i++) b[0][i] = b[1][i] = TWO;
    const void *given[] = {a, b, one};
    void *wanted[] = {a};
    fine(trognon_prepare(text, NULL, &program));
    fine(trognon_run(program, given, wanted));
    CHECK(holds(a[0], TWO) && holds(a[1], TWO));
    trognon_free(program);
}

static void mistakes_are_told(void) {
    trognon_program *program = (trognon_program *)streams, *mix;
    const trognon_error *error = trognon_prepare(AGAIN, NULL, &program);
    CHECK(program == NULL && error && error->code == TROGNON_UNKNOWN_VALUE);
    CHECK(error->line == 6 && error->column == 24 && error->length == 4);
    CHECK(!strcmp(error->message, "line 6, column 24: no value is named `half`\n"
                                  "  want last = mix(mixed, half)\n"
                                  "                         ^^^^"));

    error = trognon_prepare("trognon program 1\ngive \xff half 8 x 1\n", NULL, &program);
    CHECK(error && error->code == TROGNON_NOT_UNDERSTOOD);
    CHECK(error->line == 2 && error->column == 6);

    error = trognon_prepare(NULL, NULL, &program);
    CHECK(error && error->code == TROGNON_NULL_POINTER && error->line == 0);
    CHECK(trognon_prepare(MIX, NULL, NULL)->code == TROGNON_NULL_POINTER);
    CHECK(trognon_run(NULL, NULL, NULL)->code == TROGNON_NULL_POINTER);

    fine(trognon_prepare(MIX, NULL, &mix));
    error = trognon_prepare("trognon program 1\n"
                            "give streams half 256 x 8\n"
                            "give weights single 2 x 4\n"
                            "want mixed = mix(streams, weights)\n",
                            mix, &program);
    CHECK(program == NULL && error && error->code == TROGNON_DIFFERENT_BESIDE);
    CHECK(error->line == 2 && error->column == 6);
    trognon_free(mix);

    /* One wrong text for each code. */
    static const struct {
        int code;
        const char *lines;
    } wrong[] = {
        {TROGNON_NOT_UNDERSTOOD, "trognon program 1\ngiv a half 8 x 1\n"},
        {TROGNON_NO_VERSION, "give a half 8 x 1\n"},
        {TROGNON_UNKNOWN_VERSION, "trognon program 9\n"},
        {TROGNON_NAME_TAKEN, "trognon program 1\ngive a half 8 x 1\ngive a half 8 x 1\n"},
        {TROGNON_UNKNOWN_VALUE, "trognon program 1\nwant a\n"},
        {TROGNON_UNKNOWN_OPERATION, "trognon program 1\nwant a = blend(a)\n"},
        {TROGNON_WRONG_VALUES, "trognon program 1\nwant a = mix()\n"},
        {TROGNON_WRONG_NUMBERS, "trognon program 1\nwant a = mix(roof = 1)\n"},
        {TROGNON_WRONG_RESULTS,
         "trognon program 1\ngive a half 8 x 1\ngive w single 1 x 1\nwant b, c = mix(a, w)\n"},
        {TROGNON_WRONG_TYPE,
         "trognon program 1\ngive a half 8 x 1\ngive w half 1 x 1\nwant b = mix(a, w)\n"},
        {TROGNON_WRONG_SIZE,
         "trognon program 1\ngive a half 8 x 1\ngive w single 1 x 2\nwant b = mix(a, w)\n"},
        {TROGNON_REPLACED,
         "trognon program 1\ngive a half 8 x 1\ngive b half 8 x 1\ngive w single 1 x 1\n"
         "want a = mix(b, w)\nwant c = mix(a, w)\n"},
        {TROGNON_OVERWRITTEN,
         "trognon program 1\ngive a half 8 x 1\ngive w single 1 x 1\nwant a = mix(a, w)\n"},
        {TROGNON_NOTHING_WANTED, "trognon program 1\ngive a half 8 x 1\n"},
        {TROGNON_OTHER_PLACE,
         "trognon program 1\ngive a half 8 x 1\ngive b half 8 x 2\ngive w single 1 x 1\n"
         "want b = mix(a, w)\n"},
        {TROGNON_TOO_LARGE, "trognon program 1\ngive a half 5000000000 x 1\n"},
    };
    for (size_t i = 0; i < sizeof wrong / sizeof *wrong; i++) {
        error = trognon_prepare(wrong[i].lines, NULL, &program);
        if (!error || error->code != wrong[i].code)
            fprintf(stderr, "%d: %s\n", wrong[i].code, error ? error->message : "accepted");
        CHECK(error && error->code == wrong[i].code && error->line > 0 && !program);
    }

    char deep[1024] = "trognon program 1\ngive a half 8 x 1\nwant b = ";
    for (int i = 0; i < 100; i++) strcat(deep, "mix(");
    error = trognon_prepare(deep, NULL, &program);
    CHECK(error && error->code == TROGNON_TOO_DEEP && error->line == 3);

    /* 4 GB for one value. */
    error = trognon_prepare("trognon program 1\n"
                            "give a half 65536 x 65536\n"
                            "give one single 1 x 65536\n"
                            "want b = mix(a, one)\n",
                            NULL, &program);
    CHECK(error && error->code == TROGNON_TOO_LARGE && error->line == 2);
}

int main(void) {
    results_are_right();
    a_value_can_come_back_in_its_place();
    mistakes_are_told();
    return 0;
}
