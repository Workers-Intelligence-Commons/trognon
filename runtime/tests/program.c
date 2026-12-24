/* What software in C does with Trognon, and the errors that it gets when it makes a mistake. */
#include "trognon.h"
#include <math.h>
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

/* Whether a call failed for this reason. */
static int is(const trognon_error *error, int code) {
    if (error && error->code == code) return 1;
    fprintf(stderr, "%d: %s\n", code, error ? error->message : "accepted");
    return 0;
}

/* Numbers of 16 bits. */
enum { HALF = 0x3800, ONE = 0x3C00, TWO = 0x4000, THREE = 0x4200 };

enum { WIDTH = 256 };
static uint16_t streams_numbers[4][WIDTH], mixed_numbers[2][WIDTH], twice_numbers[2][WIDTH];

static int holds(uint16_t row[WIDTH], uint16_t number) {
    for (int i = 0; i < WIDTH; i++)
        if (row[i] != number) return 0;
    return 1;
}

/* A program that adds each row of `streams` to the next one, both multiplied by a weight. */
typedef struct {
    trognon_program *program;
    trognon_numbers streams, weights, mixed;
} mix;

static mix begin_mix(void) {
    mix made;
    made.program = trognon_begin_program();
    made.streams = trognon_give(TROGNON_HALF, WIDTH, 4);
    made.weights = trognon_give(TROGNON_SINGLE, 2, 2);
    made.mixed = trognon_mix(made.streams, made.weights);
    trognon_want(made.mixed.value);
    fine(trognon_end_program(made.program));
    return made;
}

static void results_are_right(void) {
    /* Each row of the result is one stream, and half or twice the next one. */
    float weights[2][2] = {{1, 0.5f}, {0, 1}}, both[2] = {1, 2}, seen[2][2];
    for (int i = 0; i < WIDTH; i++) {
        streams_numbers[0][i] = ONE;
        streams_numbers[1][i] = TWO;
        streams_numbers[2][i] = THREE;
        streams_numbers[3][i] = HALF;
    }
    mix first = begin_mix();

    /* Nothing runs before every value has numbers. */
    CHECK(is(trognon_run(first.program), TROGNON_NEVER_GIVEN));
    fine(trognon_set(first.streams.value, streams_numbers));
    const trognon_error *error = trognon_run(first.program);
    CHECK(is(error, TROGNON_NEVER_GIVEN) && strstr(error->message, "number 2"));
    CHECK(is(trognon_get(first.mixed.value, mixed_numbers), TROGNON_NEVER_GIVEN));

    fine(trognon_set(first.weights.value, weights));
    fine(trognon_run(first.program));
    fine(trognon_get(first.mixed.value, mixed_numbers));
    CHECK(holds(mixed_numbers[0], TWO) && holds(mixed_numbers[1], HALF));
    /* The weights stay on the card. */
    for (int i = 0; i < WIDTH; i++) streams_numbers[0][i] = TWO;
    weights[0][0] = 100;
    fine(trognon_set(first.streams.value, streams_numbers));
    fine(trognon_run(first.program));
    fine(trognon_get(first.mixed.value, mixed_numbers));
    CHECK(holds(mixed_numbers[0], THREE) && holds(mixed_numbers[1], HALF));

    /* Another program goes on with what the first one left, and outlives it. */
    trognon_program *again = trognon_begin_program();
    trognon_numbers one = trognon_give(TROGNON_SINGLE, 1, 2);
    trognon_numbers twice = trognon_mix(first.mixed, one);
    trognon_want(twice.value);
    trognon_want(first.weights.value);
    fine(trognon_end_program(again));
    trognon_free(first.program);
    fine(trognon_set(one.value, both));
    fine(trognon_run(again));
    fine(trognon_get(twice.value, twice_numbers));
    fine(trognon_get(first.weights.value, seen));
    CHECK(holds(twice_numbers[0], THREE) && holds(twice_numbers[1], ONE));
    CHECK(seen[0][0] == 1 && seen[0][1] == 0.5f && seen[1][0] == 0 && seen[1][1] == 1);
    /* The variables of the first program still lead to the memory that both shared. */
    fine(trognon_set(first.weights.value, weights));
    CHECK(is(trognon_set(first.streams.value, streams_numbers), TROGNON_UNKNOWN_VALUE));
    trognon_free(again);
    CHECK(is(trognon_set(first.weights.value, weights), TROGNON_UNKNOWN_VALUE));
    trognon_free(NULL);
}

/* What a program puts in a value stays there for the next run. */
static void a_value_keeps_what_is_put_in_it(void) {
    static uint16_t memory_numbers[4][WIDTH], row_numbers[1][WIDTH];
    trognon_program *program = trognon_begin_program();
    trognon_numbers memory = trognon_give(TROGNON_HALF, WIDTH, 4);
    trognon_numbers row = trognon_give(TROGNON_HALF, WIDTH, 1);
    trognon_numbers total = trognon_give(TROGNON_HALF, WIDTH, 1);
    trognon_places place = trognon_give_places(1, 1, 4);
    trognon_put(trognon_rows(memory, place, 1), trognon_times(row, trognon_number(2)));
    trognon_put(total, trognon_plus(total, row));
    fine(trognon_end_program(program));
    fine(trognon_set(memory.value, memory_numbers));
    fine(trognon_set(total.value, row_numbers));
    for (int i = 0; i < WIDTH; i++) row_numbers[0][i] = ONE;
    fine(trognon_set(row.value, row_numbers));
    for (uint32_t i = 1; i < 4; i++) {
        fine(trognon_set(place.value, &i));
        fine(trognon_run(program));
    }
    fine(trognon_get(memory.value, memory_numbers));
    CHECK(holds(memory_numbers[0], 0) && holds(memory_numbers[1], TWO));
    CHECK(holds(memory_numbers[2], TWO) && holds(memory_numbers[3], TWO));
    fine(trognon_get(total.value, row_numbers));
    CHECK(holds(row_numbers[0], THREE));
    CHECK(is(trognon_get(row.value, row_numbers), TROGNON_UNKNOWN_VALUE));
    trognon_free(program);
}

/* Every function of the formulas gives what the one of C gives. */
static void formulas_are_right(void) {
    enum { COUNT = 8 };
    float x_numbers[COUNT] = {0.5f, 1, 2, 3, 0.25f, 4, 1.5f, 0.125f};
    float y_numbers[COUNT] = {2, 0.5f, 1, 4, 3, 0.25f, 1, 8};
    trognon_program *program = trognon_begin_program();
    trognon_numbers x = trognon_give(TROGNON_SINGLE, COUNT, 1);
    trognon_numbers y = trognon_give(TROGNON_SINGLE, COUNT, 1);
    trognon_numbers made[] = {
        trognon_plus(x, y),  trognon_minus(x, y), trognon_times(x, y), trognon_over(x, y),
        trognon_max(x, y),   trognon_opposite(x), trognon_exp(x),      trognon_log(x),
        trognon_sqrt(x),     trognon_tanh(x),     trognon_plus(trognon_sum(x), trognon_number(-1)),
    };
    enum { ALL = sizeof made / sizeof *made };
    for (int i = 0; i < ALL; i++) {
        made[i] = trognon_stored(TROGNON_SINGLE, made[i]);
        trognon_want(made[i].value);
    }
    fine(trognon_end_program(program));
    fine(trognon_set(x.value, x_numbers));
    fine(trognon_set(y.value, y_numbers));
    fine(trognon_run(program));
    double sum = 0;
    for (int i = 0; i < COUNT; i++) sum += x_numbers[i];
    for (int i = 0; i < ALL; i++) {
        float got[COUNT];
        int is_sum = i == ALL - 1;
        fine(trognon_get(made[i].value, got));
        for (int n = 0; n < (is_sum ? 1 : COUNT); n++) {
            double a = x_numbers[n], b = y_numbers[n];
            double right[ALL] = {a + b,  a - b,   a * b,   a / b,   a > b ? a : b, -a,
                                 exp(a), log(a), sqrt(a), tanh(a), sum - 1};
            if (fabs(got[n] - right[i]) > 1e-5 * (1 + fabs(right[i]))) {
                fprintf(stderr, "formula %d of %g and %g: %g\n", i, a, b, got[n]);
                exit(1);
            }
        }
    }
    trognon_free(program);
}

static trognon_numbers half(uint32_t row, uint32_t rows) {
    return trognon_give(TROGNON_HALF, row, rows);
}

/* A result only fits in a value of the size that the header says. */
static void has_size(trognon_numbers x, uint32_t row, uint32_t rows) {
    trognon_put(half(row, rows), x);
    fine(trognon_mistake());
}

/* All the sizes differ, so two values in the place of each other would not fit. */
static void operations_take_what_the_header_says(void) {
    enum { HEADS = 2, KEY = 8, TOKENS = 5, STRENGTHS = 6, STATES = 32 };
    trognon_program *program = trognon_begin_program();
    has_size(trognon_matrix_product(half(16, 9), half(16, 12), 3), 4, 9);
    has_size(trognon_rms_norm(half(16, 9), half(16, 1), 0.1, 2), 16, 9);
    has_size(trognon_mix(half(16, 12), trognon_give(TROGNON_SINGLE, 3, 4)), 16, 4);
    trognon_places among = trognon_give_places(1, 10, 100);
    has_size(trognon_attention(half(16, 10), half(8, 60), half(3, 60), among, 2), 6, 10);
    trognon_numbers keep = trognon_give(TROGNON_SINGLE, HEADS, TOKENS);
    trognon_numbers strength = trognon_give(TROGNON_SINGLE, STRENGTHS, TOKENS);
    trognon_numbers state = trognon_give(TROGNON_SINGLE, KEY, STATES);
    trognon_numbers read = trognon_linear_attention(
        half(HEADS * KEY, TOKENS), half(STRENGTHS * KEY, TOKENS),
        half(STRENGTHS / HEADS * STATES, TOKENS), keep, strength, state);
    has_size(read, STATES, TOKENS);
    has_size(trognon_short_convolution(half(16, 9), half(16, 4), half(16, 3)), 16, 9);
    trognon_numbers scores = trognon_give(TROGNON_SINGLE, 16, 7);
    trognon_places chosen = trognon_choose(scores, trognon_give_places(1, 7, 17), 3);
    /* The numbers at the chosen places, and places that are all below 16. */
    has_size(trognon_columns(half(16, 7), chosen), 3, 7);
    trognon_free(program);
}

/* Each of these makes one mistake in a program that is otherwise fine. */
static trognon_numbers x, tall, powers;
static mix other, separate;

static void empty_variable(void) { trognon_exp((trognon_numbers){{0, 0}}); }
static void variable_of_nothing(void) { trognon_exp((trognon_numbers){{x.value.program, 1000}}); }
static void taken_twice(void) {
    trognon_numbers before = trognon_give(TROGNON_HALF, 8, 3);
    trognon_short_convolution(before, x, before);
}
static void number_below_zero(void) { trognon_rms_norm(x, trognon_exp(tall), -1, 1); }
static void too_large_a_number(void) { trognon_number(1e300); }
static void wrong_type(void) { trognon_mix(x, tall); }
static void unknown_type(void) { trognon_give((trognon_type)9, 8, 8); }
static void only_a_number(void) { trognon_want(trognon_number(1).value); }
static void wrong_size(void) { trognon_plus(x, tall); }
static void no_size(void) { trognon_give(TROGNON_HALF, 0, 8); }
static void past_the_end(void) { trognon_part(x, 0, 9); }
static void part_of_a_part(void) { trognon_part(trognon_part(x, 0, 4), 0, 2); }
static void nothing(void) {}
static void too_much_memory(void) { trognon_give(TROGNON_HALF, 65536, 65536); }
static void two_others(void) { trognon_plus(other.mixed, separate.mixed); }
static void other_place(void) { trognon_put(x, tall); }
static void not_from_outside(void) { trognon_put(trognon_exp(x), x); }
static void powers_that_change(void) {
    trognon_numbers small = trognon_give_scaled(TROGNON_EIGHTH, 64, 2, powers);
    trognon_want(trognon_exp(small).value);
    trognon_put(powers, trognon_stored(TROGNON_POWER, trognon_exp(powers)));
}
static void too_deep(void) {
    trognon_numbers deep = trognon_number(1);
    for (int i = 0; i < 100; i++) deep = trognon_exp(deep);
}
static void too_long(void) {
    trognon_numbers twice = trognon_number(1);
    for (int i = 0; i < 40; i++) twice = trognon_plus(twice, twice);
}
static void places_in_a_formula(void) {
    trognon_places places = trognon_give_places(8, 4, 8);
    trognon_exp((trognon_numbers){places.value});
}
static void group_not_whole(void) { trognon_give_scaled(TROGNON_EIGHTH, 40, 2, powers); }
static void unknown_operation(void) {
    trognon_apply((trognon_operation){0}, &x.value, 1, NULL, 0, NULL, 0);
}
static void begun_twice(void) { trognon_begin_program(); }

static void mistakes_are_told(void) {
    static const struct {
        void (*make)(void);
        int code;
        const char *function;
    } wrong[] = {
        {empty_variable, TROGNON_UNKNOWN_VALUE, "trognon_exp"},
        {variable_of_nothing, TROGNON_UNKNOWN_VALUE, "trognon_exp"},
        {taken_twice, TROGNON_WRONG_VALUES, "trognon_short_convolution"},
        {number_below_zero, TROGNON_WRONG_NUMBERS, "trognon_rms_norm"},
        {too_large_a_number, TROGNON_WRONG_NUMBERS, "trognon_number"},
        {wrong_type, TROGNON_WRONG_TYPE, "trognon_mix"},
        {unknown_type, TROGNON_WRONG_TYPE, "trognon_give"},
        {only_a_number, TROGNON_WRONG_TYPE, "trognon_want"},
        {wrong_size, TROGNON_WRONG_SIZE, "trognon_plus"},
        {no_size, TROGNON_WRONG_SIZE, "trognon_give"},
        {past_the_end, TROGNON_WRONG_SIZE, "trognon_part"},
        {part_of_a_part, TROGNON_WRONG_PART, "trognon_part"},
        {nothing, TROGNON_NOTHING_WANTED, "trognon_end_program"},
        {too_much_memory, TROGNON_TOO_LARGE, "trognon_give"},
        {two_others, TROGNON_SEPARATE_PROGRAMS, "trognon_plus"},
        {other_place, TROGNON_OTHER_PLACE, "trognon_put"},
        {not_from_outside, TROGNON_OTHER_PLACE, "trognon_put"},
        {powers_that_change, TROGNON_OTHER_PLACE, "trognon_put"},
        {too_deep, TROGNON_TOO_DEEP, "trognon_exp"},
        {too_long, TROGNON_TOO_DEEP, "trognon_plus"},
        {places_in_a_formula, TROGNON_WRONG_TYPE, "trognon_exp"},
        {group_not_whole, TROGNON_WRONG_SIZE, "trognon_give_scaled"},
        {unknown_operation, TROGNON_UNKNOWN_OPERATION, "trognon_apply"},
    };
    other = begin_mix();
    separate = begin_mix();
    for (size_t i = 0; i < sizeof wrong / sizeof *wrong; i++) {
        trognon_program *program = trognon_begin_program();
        x = trognon_give(TROGNON_HALF, 8, 4);
        tall = trognon_give(TROGNON_HALF, 8, 5);
        powers = trognon_give(TROGNON_POWER, 2, 2);
        CHECK(!trognon_mistake());
        wrong[i].make();
        const trognon_error *error;
        if (wrong[i].make != nothing) {
            error = trognon_mistake();
            CHECK(is(error, wrong[i].code));
            /* What comes after does nothing, and the first mistake stays. */
            trognon_numbers after = trognon_plus(x, tall);
            CHECK(!after.value.program && !after.value.index);
            trognon_want(x.value);
        }
        error = trognon_end_program(program);
        CHECK(is(error, wrong[i].code) && error->line == 0);
        size_t length = strlen(wrong[i].function);
        CHECK(!strncmp(error->message, wrong[i].function, length) && error->message[length] == ':');
        CHECK(is(trognon_run(program), TROGNON_WRONG_MOMENT));
        trognon_free(program);
    }

    /* The words of a message name what the function takes. */
    trognon_program *program = trognon_begin_program();
    x = trognon_give(TROGNON_HALF, 8, 4);
    trognon_matrix_product(x, trognon_give(TROGNON_HALF, 6, 4), 1);
    CHECK(!strcmp(trognon_mistake()->message,
                  "trognon_matrix_product: `left` has 8 numbers in a row, so `right` needs 8 numbers in "
                  "a row, but it has 6"));
    trognon_free(program);

    /* Calls that come at the wrong moment. */
    CHECK(!trognon_mistake());
    trognon_exp(x);
    CHECK(is(trognon_mistake(), TROGNON_WRONG_MOMENT));
    program = trognon_begin_program();
    CHECK(!trognon_mistake());
    begun_twice();
    CHECK(is(trognon_mistake(), TROGNON_WRONG_MOMENT));
    CHECK(is(trognon_end_program(program), TROGNON_WRONG_MOMENT));
    trognon_free(program);
    program = trognon_begin_program();
    CHECK(is(trognon_run(program), TROGNON_WRONG_MOMENT));
    x = trognon_give(TROGNON_HALF, 8, 4);
    CHECK(is(trognon_set(x.value, streams_numbers), TROGNON_UNKNOWN_VALUE));
    trognon_free(program);
    /* A program freed while it is written is not written any more. */
    trognon_exp(x);
    CHECK(is(trognon_mistake(), TROGNON_WRONG_MOMENT));

    CHECK(is(trognon_end_program(NULL), TROGNON_NULL_POINTER));
    CHECK(is(trognon_run(NULL), TROGNON_NULL_POINTER));
    CHECK(is(trognon_set(other.streams.value, NULL), TROGNON_NULL_POINTER));
    CHECK(is(trognon_get(other.mixed.value, NULL), TROGNON_NULL_POINTER));
    CHECK(is(trognon_set(other.mixed.value, mixed_numbers), TROGNON_UNKNOWN_VALUE));
    trognon_free(other.program);
    trognon_free(separate.program);
}

/* Reads a file whole. */
static void load(const char *folder, const char *name, char text[4096]) {
    char path[1024];
    snprintf(path, sizeof path, "%s/%s", folder, name);
    FILE *file = fopen(path, "rb");
    CHECK(file);
    text[fread(text, 1, 4095, file)] = 0;
    fclose(file);
}

enum { LONG = 512 };

/* A program that writes the rows of twice `a` from their end, and adds 1. */
static const trognon_error *begin_reverse(trognon_operation reverse, trognon_program **program,
                                          trognon_numbers *a, trognon_numbers *b) {
    *program = trognon_begin_program();
    *a = trognon_give(TROGNON_HALF, LONG, 2);
    trognon_numbers twice = trognon_times(*a, trognon_number(2)), reversed;
    trognon_apply(reverse, &twice.value, 1, NULL, 0, &reversed.value, 1);
    *b = trognon_plus(reversed, trognon_number(1));
    trognon_want(b->value);
    return trognon_end_program(*program);
}

/* Someone brings an operation that Trognon does not have, and the kernel that does it. */
static void a_kernel_from_outside_works_like_the_others(const char *folder) {
    static char operation[4096], kernel[4096], wrong[4096];
    load(folder, "reverse.operation", operation);
    load(folder, "reverse.kernel", kernel);
    trognon_operation reverse = {7}, none;
    trognon_program *program;
    trognon_numbers a, b;

    const trognon_error *error = trognon_add_kernel(kernel);
    CHECK(is(error, TROGNON_UNKNOWN_OPERATION) && error->line == 6);
    strcpy(wrong, operation);
    memcpy(strstr(wrong, "lab.reverse"), "reverse    ", 11);
    error = trognon_add_operation(wrong, &reverse);
    CHECK(is(error, TROGNON_NEEDS_PREFIX) && reverse.index == 0);
    CHECK(error->line == 3 && error->column == 11 && error->length == 7);
    CHECK(is(trognon_add_operation(NULL, &reverse), TROGNON_NULL_POINTER));
    CHECK(is(trognon_add_operation(operation, NULL), TROGNON_NULL_POINTER));
    CHECK(is(trognon_add_kernel(NULL), TROGNON_NULL_POINTER));
    CHECK(is(trognon_add_operation(kernel, &reverse), TROGNON_NO_VERSION));
    CHECK(is(trognon_add_kernel(operation), TROGNON_NO_VERSION));
    CHECK(is(trognon_add_kernel("trognon kernel 99\n"), TROGNON_UNKNOWN_VERSION));
    error = trognon_add_kernel("trognon kernel 1\nkernel \xff\n");
    CHECK(is(error, TROGNON_NOT_UNDERSTOOD) && error->line == 2 && error->column == 8);
    error = trognon_add_kernel("trognon kernel 1\nkernel none\ndoes mix\ngroups all 1\n");
    CHECK(is(error, TROGNON_WRONG_ADDITION) && error->line == 2);

    fine(trognon_add_operation(operation, &reverse));
    CHECK(is(trognon_add_operation(operation, &none), TROGNON_NAME_TAKEN));
    CHECK(is(begin_reverse(reverse, &program, &a, &b), TROGNON_NO_KERNEL));
    trognon_free(program);
    /* A kernel that does not say what it reads is refused, whoever wrote it. */
    strcpy(wrong, kernel);
    *strstr(wrong, "needs input") = '#';
    error = trognon_add_kernel(wrong);
    CHECK(is(error, TROGNON_WRONG_ADDITION) && error->line == 9);
    fine(trognon_add_kernel(kernel));
    CHECK(is(trognon_add_kernel(kernel), TROGNON_NAME_TAKEN));

    /* The results can take the place of the values. */
    program = trognon_begin_program();
    trognon_value same = trognon_give(TROGNON_HALF, LONG, 2).value;
    trognon_apply(reverse, &same, 1, NULL, 0, &same, 1);
    CHECK(!trognon_mistake());
    has_size((trognon_numbers){same}, LONG, 2);
    trognon_free(program);

    /* What a call gives to the operation has to suit its text. */
    program = trognon_begin_program();
    a = trognon_give(TROGNON_HALF, LONG, 2);
    trognon_value two[2] = {a.value, a.value};
    trognon_apply(reverse, two, 2, NULL, 0, &b.value, 1);
    CHECK(is(trognon_mistake(), TROGNON_WRONG_VALUES));
    trognon_free(program);
    program = trognon_begin_program();
    a = trognon_give(TROGNON_HALF, LONG, 2);
    double number = 1;
    trognon_apply(reverse, &a.value, 1, &number, 1, &b.value, 1);
    CHECK(is(trognon_mistake(), TROGNON_WRONG_NUMBERS));
    trognon_free(program);
    program = trognon_begin_program();
    a = trognon_give(TROGNON_HALF, LONG, 2);
    trognon_apply(reverse, &a.value, 1, NULL, 0, two, 2);
    CHECK(is(trognon_mistake(), TROGNON_WRONG_RESULTS));
    trognon_free(program);

    fine(begin_reverse(reverse, &program, &a, &b));
    static uint16_t a_numbers[2][LONG], b_numbers[2][LONG];
    a_numbers[0][0] = ONE;
    a_numbers[1][300] = HALF;
    fine(trognon_set(a.value, a_numbers));
    fine(trognon_run(program));
    fine(trognon_get(b.value, b_numbers));
    for (int i = 0; i < LONG; i++) {
        CHECK(b_numbers[0][i] == (i == LONG - 1 ? THREE : ONE));
        CHECK(b_numbers[1][i] == (i == LONG - 1 - 300 ? TWO : ONE));
    }
    trognon_free(program);

    /* A kernel that does not compile is told with the line of its own text. */
    strcpy(wrong, kernel);
    memcpy(strstr(wrong, "numbers.wzyx"), "nombres.wzyx", 12);
    memcpy(strstr(wrong, "kernel mix"), "kernel bad", 10);
    for (char *port = wrong; (port = strstr(port, "mix.")); port++) memcpy(port, "bad", 3);
    fine(trognon_add_kernel(wrong));
    error = begin_reverse(reverse, &program, &a, &b);
    CHECK(is(error, TROGNON_WRONG_ADDITION));
    const char *lines = strstr(error->message, "line 23: 'nombres'");
    if (!lines) fprintf(stderr, "%s\n", error->message);
    CHECK(lines && strstr(error->message, "`bad`") && !strstr(error->message, "`mix`"));
    trognon_free(program);
    /* This kernel was removed, so the program does without it. It can be added again, corrected. */
    fine(begin_reverse(reverse, &program, &a, &b));
    trognon_free(program);
    memcpy(strstr(wrong, "nombres.wzyx"), "numbers.wzyx", 12);
    fine(trognon_add_kernel(wrong));
    fine(begin_reverse(reverse, &program, &a, &b));
    trognon_free(program);
}

int main(int count, char **arguments) {
    CHECK(count == 2);
    results_are_right();
    a_value_keeps_what_is_put_in_it();
    formulas_are_right();
    operations_take_what_the_header_says();
    mistakes_are_told();
    a_kernel_from_outside_works_like_the_others(arguments[1]);
    return 0;
}
