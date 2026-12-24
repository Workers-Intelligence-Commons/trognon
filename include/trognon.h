/**
 * @file trognon.h
 * @brief The interface of Trognon, a library that runs AI models as fast as the hardware allows.
 *
 * Software describes a calculation as a program, gives it numbers, runs it and reads its results.
 * This program multiplies two matrices, then applies a formula to each number of the result:
 *
 * @code{.c}
 * #include "trognon.h"
 * #include <stdio.h>
 *
 * static void check(const trognon_error *error) {
 *     if (error) printf("%s\n", error->message);
 * }
 *
 * int main(void) {
 *     float x_numbers[2][3] = {{1, 2, 3}, {4, 5, 6}};
 *     float weights_numbers[1][3] = {{1, 0, -1}};
 *     float y_numbers[2][1];
 *
 *     trognon_program *program = trognon_begin_program();
 *     trognon_numbers x = trognon_give(TROGNON_SINGLE, 3, 2);
 *     trognon_numbers weights = trognon_give(TROGNON_SINGLE, 3, 1);
 *     trognon_numbers left = trognon_stored(TROGNON_HALF, x);
 *     trognon_numbers right = trognon_stored(TROGNON_HALF, weights);
 *     trognon_numbers product = trognon_matrix_product(left, right, 1);
 *     trognon_numbers y = trognon_stored(TROGNON_SINGLE, trognon_exp(product));
 *     trognon_want(y.value);
 *     check(trognon_end_program(program));
 *
 *     check(trognon_set(x.value, x_numbers));
 *     check(trognon_set(weights.value, weights_numbers));
 *     check(trognon_run(program));
 *     check(trognon_get(y.value, y_numbers));
 *     printf("%f %f\n", y_numbers[0][0], y_numbers[1][0]);
 *
 *     trognon_free(program);
 *     return 0;
 * }
 * @endcode
 *
 * @section values Values
 *
 * A value is a table of numbers. Its size is said with two counts: how many numbers a row holds,
 * then how many rows there are. In memory, the rows follow one another with nothing between them.
 *
 * Each value is a variable of the software. ::trognon_numbers holds numbers to calculate with, and
 * ::trognon_places holds whole numbers that say places in other values. The compiler refuses one in
 * place of the other. The functions that accept both take the field `value` that both have.
 *
 * @section mistakes Mistakes
 *
 * The functions that add something to a program do not return an error. When one of them finds a mistake,
 * it adds nothing, and the value that it gives stands for no value. The next ones then add nothing
 * either, and trognon_end_program() gives this first mistake. To know at once which call is wrong, call
 * trognon_mistake() after each one, for example in a library for another language.
 *
 * The functions that return a ::trognon_error give NULL when all went well.
 *
 * @section threads Threads
 *
 * Each thread writes its own program, one at a time. Two threads must never use the same program at
 * the same time, or two programs that share memory.
 *
 * @section compatibility Compatibility
 *
 * Software compiled with this version works with the later ones without being compiled again. The
 * meaning of a function or of a code never changes.
 */
#ifndef TROGNON_H
#define TROGNON_H

#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/**
 * @defgroup types Types
 * @brief What the functions take and give.
 * @{
 */

/** @brief A calculation that Trognon can run. trognon_begin_program() makes one. */
typedef struct trognon_program trognon_program;

/**
 * @brief A value of a program, whatever it holds.
 *
 * Its fields belong to Trognon. A variable whose fields are zero stands for no value.
 */
typedef struct trognon_value {
    uint32_t program; /**< The program that made it. */
    uint32_t index;   /**< Which one of its values it is. */
} trognon_value;

/** @brief A value that holds numbers to calculate with. */
typedef struct trognon_numbers {
    trognon_value value; /**< The same value, for the functions that accept every value. */
} trognon_numbers;

/**
 * @brief A value that holds places in other values.
 *
 * A place is a whole number of 32 bits without a sign, a `uint32_t`, and the first place is 0.
 */
typedef struct trognon_places {
    trognon_value value; /**< The same value, for the functions that accept every value. */
} trognon_places;

/** @brief An operation added from outside with trognon_add_operation(). */
typedef struct trognon_operation {
    uint32_t index; /**< It belongs to Trognon. */
} trognon_operation;

/**
 * @brief How the numbers of a value are stored.
 *
 * Operations read ::TROGNON_QUARTER and ::TROGNON_EIGHTH numbers where they take ::TROGNON_HALF
 * numbers, and ::TROGNON_POWER numbers where they take ::TROGNON_SINGLE numbers.
 *
 * A result stored in one of the three small formats becomes the nearest number of the format, or the
 * largest one when it is too large. When two are as near, ::TROGNON_QUARTER and ::TROGNON_EIGHTH take
 * the one whose last bit is 0, and ::TROGNON_POWER takes the smaller one. In the two other formats, a
 * result that is too large becomes infinite. The largest number of ::TROGNON_HALF is 65504.
 *
 * A value of `row * rows` numbers takes 2 bytes for each ::TROGNON_HALF number, 4 for each
 * ::TROGNON_SINGLE number, and 1 for each ::TROGNON_QUARTER or ::TROGNON_POWER number. With
 * ::TROGNON_EIGHTH, it takes `(row * rows + 1) / 2` bytes. Places take 4 bytes each.
 */
typedef enum trognon_type {
    /** 16 bits, in the format binary16 of IEEE 754 and in the byte order of the machine. */
    TROGNON_HALF = 1,
    /** 32 bits, in the format binary32 of IEEE 754, which is `float` in C. */
    TROGNON_SINGLE = 2,
    /** 8 bits, in the format E4M3 of the Open Compute Project. */
    TROGNON_QUARTER = 3,
    /** 4 bits, in the format E2M1 of the Open Compute Project. Two numbers share a byte, and the
     * first one is in its low bits. A byte can hold the end of a row and the start of the next one.
     * When a value has an odd count of numbers, its last byte holds one number. */
    TROGNON_EIGHTH = 4,
    /** A power of two in 8 bits, in the format E8M0 of the Open Compute Project. A number that is
     * not above zero becomes the smallest power. */
    TROGNON_POWER = 5
} trognon_type;

/**
 * @brief Why a call failed.
 *
 * It belongs to Trognon, so there is nothing to free. The next call of the same thread to a function that
 * returns a ::trognon_error erases it, even when this call succeeds. The end of the thread erases it too.
 * To keep the message, copy it before. New fields can only be added at the end.
 */
typedef struct trognon_error {
    int32_t code;   /**< One of ::trognon_code. */
    int32_t line;   /**< The line of the text that is wrong, from 1. Zero when it is about no text. */
    int32_t column; /**< Where the mistake starts on this line, in characters, from 1. */
    int32_t length; /**< How many characters are wrong. Zero when something is missing there. */
    /** What is wrong, for a person. It starts with the name of the function when a call to it is the
     * mistake. Its words can change in any version, so software must not depend on them. */
    const char *message;
} trognon_error;

/** @} */

/**
 * @defgroup programs Programs
 * @brief To begin, end, run and free a program.
 * @{
 */

/**
 * @brief Begins a program.
 *
 * Every call that makes a value then adds to this program, until trognon_end_program(). A thread writes one
 * program at a time. When it begins another one before the end of the first, neither of them can run, and
 * both still have to be freed.
 *
 * @return The program. It has to be freed with trognon_free(), even when it holds a mistake.
 */
trognon_program *trognon_begin_program(void);

/**
 * @brief Gives the first mistake of the program that this thread is writing.
 *
 * When the thread writes no program, it gives the first mistake of the calls that needed one.
 * trognon_begin_program() erases this mistake, and trognon_end_program() never gives it.
 *
 * @return NULL when there is none.
 */
const trognon_error *trognon_mistake(void);

/**
 * @brief Ends a program and makes it ready to run.
 *
 * Trognon chooses the fastest way to calculate it on this machine. What was never measured here is
 * measured first, which can take seconds. Trognon keeps what it learns in the folder that the
 * variable `TROGNON_CACHE` of the environment names, or else in the cache folder of the user.
 *
 * A program that could not end can only be freed.
 *
 * @param program The program that this thread is writing.
 * @return NULL when the program is ready. Otherwise its first mistake, or what the machine cannot do.
 */
const trognon_error *trognon_end_program(trognon_program *program);

/**
 * @brief Calculates the results of a program, and waits for them.
 *
 * A value keeps its numbers from one run to the next. Every value that the program gives needs
 * numbers before the first run.
 *
 * @param program A program that ended without a mistake.
 * @return NULL when the results are ready.
 */
const trognon_error *trognon_run(trognon_program *program);

/**
 * @brief Frees a program.
 *
 * The memory that another program shares with it stays, and the variables of this memory still work. A
 * program that did not end has to be freed by the thread that began it.
 *
 * @param program The program, or NULL.
 */
void trognon_free(trognon_program *program);

/** @} */

/**
 * @defgroup outside What goes in and out
 * @brief The values that the software gives, and the results that it wants.
 *
 * A program can also use a value that another program gives or wants, once this other program has
 * ended. It then uses the variable of the other program like its own, and both share the same memory.
 * For example, one program can read a long text, and another one can continue it from what the first
 * one left.
 *
 * When it uses values of several programs, these programs must already share memory, because one of them used
 * values of another one.
 * @{
 */

/**
 * @brief Adds a value whose numbers come from the software.
 *
 * @param type How its numbers are stored.
 * @param row How many numbers a row holds.
 * @param rows How many rows there are.
 * @return The value. It holds no numbers until trognon_set() gives them, once the program has ended. This
 * is also true of a value that the program fills itself with trognon_put(), or that an operation changes.
 * It can start with zeros, for example.
 */
trognon_numbers trognon_give(trognon_type type, uint32_t row, uint32_t rows);

/**
 * @brief Adds a value whose numbers are multiplied by powers of two when they are read.
 *
 * Many models store their weights this way. Each power multiplies 32 numbers that follow one another
 * in a row:
 *
 * @code{.c}
 * trognon_numbers powers = trognon_give(TROGNON_POWER, 512 / 32, 1024);
 * trognon_numbers right = trognon_give_scaled(TROGNON_EIGHTH, 512, 1024, powers);
 * @endcode
 *
 * Each product is read as a ::TROGNON_HALF number. It is exact, unless it is too large or too small
 * for this format. The program can change neither the powers nor the value that they multiply.
 *
 * @param type ::TROGNON_QUARTER or ::TROGNON_EIGHTH.
 * @param row How many numbers a row holds, a multiple of 32.
 * @param rows How many rows there are.
 * @param powers A value of `row / 32` numbers in a row and `rows` rows, given as ::TROGNON_POWER.
 * @return The value.
 */
trognon_numbers trognon_give_scaled(trognon_type type, uint32_t row, uint32_t rows,
                                    trognon_numbers powers);

/**
 * @brief Adds a value of places whose numbers come from the software.
 *
 * @warning Trognon does not check that the numbers are below `below`. A number that is not can make
 * the hardware read or write outside a value.
 *
 * @param row How many places a row holds.
 * @param rows How many rows there are.
 * @param below A number that every place is below. For the rows of a value, it is usually how many rows this
 * value has.
 * @return The value. trognon_set() gives it places once the program has ended.
 */
trognon_places trognon_give_places(uint32_t row, uint32_t rows, uint32_t below);

/**
 * @brief Asks for a value as a result of the program.
 *
 * @param value A whole value. For a part of one, trognon_stored() makes a value of it first.
 */
void trognon_want(trognon_value value);

/**
 * @brief Replaces all the numbers of a value that a program gives.
 *
 * @param value A variable that trognon_give(), trognon_give_scaled() or trognon_give_places() gave, once
 * its program has ended.
 * @param numbers All its numbers, one row after the other, in the type of the value. ::trognon_type says
 * how many bytes they take. Trognon copies them, so this memory can be used again after the call.
 * @return NULL when the value has its new numbers.
 */
const trognon_error *trognon_set(trognon_value value, const void *numbers);

/**
 * @brief Copies the numbers of a result.
 *
 * What trognon_put() or an operation changes is a result too, even without trognon_want().
 *
 * @param value A variable that stands for a whole result of a program that has run.
 * @param numbers Where they go, one row after the other, in the type of the value. ::trognon_type says how
 * many bytes they take. The result of a formula or of an operation holds ::TROGNON_HALF numbers, unless
 * trognon_stored() chose another type or the operation says otherwise.
 * @return NULL when the numbers are there.
 */
const trognon_error *trognon_get(trognon_value value, void *numbers);

/** @} */

/**
 * @defgroup parts Parts of a value
 * @brief To read only some numbers of a value, or in another order.
 *
 * These functions copy nothing. Formulas and operations can read their result like a whole value. They
 * then read the numbers that the value holds at that point of the program, so a part that is read after
 * trognon_put() has the new numbers.
 *
 * A whole value is needed for trognon_want(), for the powers of trognon_give_scaled() and for a value
 * that an operation changes. trognon_stored() makes a whole value of a part.
 *
 * To choose both rows and numbers in each row, choose the rows first. To choose rows twice, or numbers in
 * each row twice, call trognon_stored() between the two choices.
 * @{
 */

/**
 * @brief Reads numbers that follow one another in each row.
 *
 * @code{.c}
 * trognon_numbers first_half = trognon_part(x, 0, 32);
 * @endcode
 *
 * @param x The value to read.
 * @param from The place of the first number, from 0.
 * @param to The place after the last number, above `from` and at most the count of numbers in a row.
 * @return `to - from` numbers in a row, and as many rows as `x`.
 */
trognon_numbers trognon_part(trognon_numbers x, uint32_t from, uint32_t to);

/**
 * @brief Reads the numbers at chosen places of each row.
 *
 * Each row of `chosen` holds the places for the same row of `x`. When one of them has a single row,
 * this row serves for every row of the other.
 *
 * @param x The value to read.
 * @param chosen The places. The `below` that trognon_give_places() got for them cannot be larger than the
 * count of numbers in a row of `x`.
 * @return As many numbers in a row as `chosen`, and as many rows as the one of the two that has more.
 */
trognon_numbers trognon_columns(trognon_numbers x, trognon_places chosen);

/**
 * @brief Reads chosen rows.
 *
 * With `together` above 1, each place stands for several rows that follow one another. For example,
 * with 64, place 0 stands for the rows 0 to 63, and place 1 for the rows 64 to 127.
 *
 * @param x The value to read.
 * @param chosen The places, read one row after the other. The `below` that trognon_give_places() got for
 * them cannot be larger than the count of rows of `x` divided by `together`.
 * @param together How many rows each place stands for, 1 for a single one. The count of rows of `x` has to
 * be a multiple of it.
 * @return `together` rows for each place, as long as those of `x`.
 */
trognon_numbers trognon_rows(trognon_numbers x, trognon_places chosen, uint32_t together);

/**
 * @brief Reads each row several times. All the copies of a row come before the next row.
 *
 * @param x The value to read.
 * @param times How many times each row comes.
 * @return `times` rows for each row of `x`.
 */
trognon_numbers trognon_repeated(trognon_numbers x, uint32_t times);

/** @} */

/**
 * @defgroup memory What stays from one run to the next
 * @brief To write in a value that comes from the software.
 * @{
 */

/**
 * @brief Puts a result in a value that comes from the software, or in chosen rows of it.
 *
 * What the program reads in this value after this call are the new numbers. The other rows stay as
 * they are. For example, a model that reads a text keeps numbers about each piece of it:
 *
 * @code{.c}
 * trognon_places place = trognon_give_places(1, 1, 1024);
 * trognon_numbers keys = trognon_give(TROGNON_HALF, 64, 1024);
 * trognon_numbers key = trognon_give(TROGNON_HALF, 64, 1);
 * trognon_put(trognon_rows(keys, place, 1), key);
 * @endcode
 *
 * @warning Two of the chosen places must not be the same. Trognon does not check it.
 *
 * @param memory A value that trognon_give() gave, or rows of it that trognon_rows() chose.
 * @param x What goes there, of the same type and size. The result of a formula has the type
 * ::TROGNON_HALF, so trognon_stored() is needed first when `memory` has another type.
 */
void trognon_put(trognon_numbers memory, trognon_numbers x);

/** @} */

/**
 * @defgroup formulas Formulas
 * @brief Calculations on each number of a value.
 *
 * Formulas can be put together, for example the activation function x / (1 + exp(-x)):
 *
 * @code{.c}
 * trognon_numbers below = trognon_plus(trognon_number(1), trognon_exp(trognon_opposite(x)));
 * trognon_numbers y = trognon_over(x, below);
 * @endcode
 *
 * The values of a formula have the same size. A value with a single row can also serve for every row,
 * and a value with a single number in a row for the whole row.
 *
 * Formulas calculate with numbers of 32 bits, and a formula that reads another one keeps them. When an
 * operation, a part, trognon_put() or trognon_want() takes the result of a formula, this result is stored
 * as ::TROGNON_HALF numbers. Everything that reads it then reads the stored numbers, formulas included. To
 * store it in another format, give it to trognon_stored() and use what this gives.
 * @{
 */

/**
 * @brief Gives a number to calculate with.
 *
 * @param number The number. It is rounded to 32 bits. It cannot be infinite, or too large for `float`.
 * @return The same number for every place of a formula. Only the functions that calculate on each number can
 * take it, and one of them has to join it to a value before anything else reads it.
 */
trognon_numbers trognon_number(double number);

/**
 * @brief Calculates a + b.
 * @param a The first value.
 * @param b The second value.
 * @return The sum of each pair of numbers.
 */
trognon_numbers trognon_plus(trognon_numbers a, trognon_numbers b);

/**
 * @brief Calculates a - b.
 * @param a The first value.
 * @param b What is taken away.
 * @return The difference of each pair of numbers.
 */
trognon_numbers trognon_minus(trognon_numbers a, trognon_numbers b);

/**
 * @brief Calculates a * b, number by number.
 * @param a The first value.
 * @param b The second value.
 * @return The product of each pair of numbers.
 * @see trognon_matrix_product() for the product of two matrices.
 */
trognon_numbers trognon_times(trognon_numbers a, trognon_numbers b);

/**
 * @brief Calculates a / b.
 * @param a What is divided.
 * @param b What it is divided by. A division by zero can give anything.
 * @return The quotient of each pair of numbers.
 */
trognon_numbers trognon_over(trognon_numbers a, trognon_numbers b);

/**
 * @brief Calculates -x.
 * @param x The value.
 * @return The opposite of each number.
 */
trognon_numbers trognon_opposite(trognon_numbers x);

/**
 * @brief Calculates the larger of a and b.
 * @param a The first value.
 * @param b The second value.
 * @return The larger number of each pair.
 */
trognon_numbers trognon_max(trognon_numbers a, trognon_numbers b);

/**
 * @brief Calculates the exponential of x.
 * @param x The value.
 * @return The number e to the power of each number.
 */
trognon_numbers trognon_exp(trognon_numbers x);

/**
 * @brief Calculates the natural logarithm of x.
 * @param x The value. A number that is not above zero can give anything.
 * @return The logarithm of each number.
 */
trognon_numbers trognon_log(trognon_numbers x);

/**
 * @brief Calculates the square root of x.
 * @param x The value. A number below zero can give anything.
 * @return The square root of each number.
 */
trognon_numbers trognon_sqrt(trognon_numbers x);

/**
 * @brief Calculates the hyperbolic tangent of x.
 * @param x The value.
 * @return A number from -1 to 1 for each number.
 */
trognon_numbers trognon_tanh(trognon_numbers x);

/**
 * @brief Adds the numbers of each row.
 * @param x The value.
 * @return A single number in each row.
 */
trognon_numbers trognon_sum(trognon_numbers x);

/**
 * @brief Stores numbers in a format, whatever reads them.
 *
 * For example, an operation that takes ::TROGNON_SINGLE numbers can read a formula through it.
 *
 * @param type The format.
 * @param x The numbers to store, for example the result of a formula or a part of a value.
 * @return The nearest numbers that the format has.
 */
trognon_numbers trognon_stored(trognon_type type, trognon_numbers x);

/** @} */

/**
 * @defgroup operations Operations
 * @brief The heavy calculations of a model.
 *
 * The numbers are ::TROGNON_HALF ones where nothing else is said. A size is written
 * `numbers in a row x rows`, and a name stands for the same number everywhere in an operation.
 * @{
 */

/**
 * @brief Multiplies matrices.
 *
 * Each number of the result is the sum of the products of a row of `left` and a row of `right`, number
 * by number. So a row of `right` holds the weights of one number of the result.
 *
 * @code{.c}
 * trognon_numbers weights = trognon_give(TROGNON_HALF, 64, 256);
 * trognon_numbers y = trognon_matrix_product(x, weights, 1);
 * @endcode
 *
 * @param left `terms x rows`
 * @param right `terms x others`
 * @param matrices How many matrices follow one another in the rows of both, 1 for a single one. The first one
 * of `left` is multiplied by the first one of `right`, and so on. `rows` and `others` have to be multiples
 * of it.
 * @return `others / matrices x rows`
 */
trognon_numbers trognon_matrix_product(trognon_numbers left, trognon_numbers right,
                                       uint32_t matrices);

/**
 * @brief Divides each row by the root of the mean of its squares, then multiplies it by a scale.
 *
 * @param input `width x rows`
 * @param scale `width x 1`
 * @param floor A small number that is added to the mean of the squares, so that a row of zeros is not divided
 * by zero. It cannot be below zero.
 * @param groups How many equal groups a row is cut into, each with a mean of its own. 1 for the whole row.
 * `width` has to be a multiple of it.
 * @return `width x rows`
 */
trognon_numbers trognon_rms_norm(trognon_numbers input, trognon_numbers scale, double floor,
                                 uint32_t groups);

/**
 * @brief Adds groups of rows, each row multiplied by its weight.
 *
 * The first `count` rows of `streams` give the first row of the result, the next `count` rows give the
 * second one, and so on. Each row of `weights` holds the weights of one group.
 *
 * @param streams `width x count * rows`
 * @param weights `count x rows`, of ::TROGNON_SINGLE numbers.
 * @return `width x rows`
 */
trognon_numbers trognon_mix(trognon_numbers streams, trognon_numbers weights);

/**
 * @brief Reads what each token of a text needs from the other tokens, with softmax attention.
 *
 * A token is a piece of text. Each head of a token multiplies its query with each key, number by number,
 * and adds the products, which gives one score for each key. The softmax of these scores gives the
 * weights, and the result of the head is the sum of the values, each multiplied by its weight. All the
 * heads of a token read the same keys and values, so there are `across / key` heads.
 *
 * The scores are not divided by the square root of `key`. A model that needs it has to divide its queries
 * first, with trognon_over().
 *
 * @param queries `across x tokens`. A row holds one query for each head, one after the other.
 * @param keys `key x all_rows`
 * @param values `value x all_rows`
 * @param among `1 x tokens`, how many of the first rows of `keys` and `values` each token reads. When it is
 * larger than the count of rows, the token reads all of them. It has to be at least 1, and Trognon does
 * not check it.
 * @param sets How many sets of rows follow one another in `keys` and `values`, 1 for a single one. The first
 * tokens read the first set, the next ones the second set, and so on. `among` then counts the rows of a
 * set. `all_rows` and `tokens` have to be multiples of it.
 * @return `heads * value x tokens`
 */
trognon_numbers trognon_attention(trognon_numbers queries, trognon_numbers keys,
                                  trognon_numbers values, trognon_places among, uint32_t sets);

/**
 * @brief Reads a text in order, with a state that remembers what came before.
 *
 * Each head has its own rows of the state. For each token, which is a piece of text, a head does three
 * things in this order:
 * - It multiplies its rows of the state by its number of `keep`.
 * - It corrects them, once for each of its keys. For each row `s`, with the key `k`, the number `v` of
 *   `values` for this row and the number `a` of `strength`, `s` becomes `s + a * (v - dot(s, k)) * k`.
 *   Each correction starts from the result of the one before.
 * - It gives `dot(s, q)` for each row `s`, where `q` is its query.
 *
 * Here, `dot` multiplies two rows number by number and adds the products. The rows of `queries`, `keys`,
 * `values`, `keep` and `strength` are the tokens in their order. In each row, what belongs to the first
 * head comes first, and inside a head, what belongs to its first correction.
 *
 * `states` is the count of heads times the numbers that each head gives. `strengths` is the count of
 * heads times how often each token corrects the state of a head.
 *
 * @param queries `heads * key x tokens`
 * @param keys `strengths * key x tokens`
 * @param values `strengths / heads * states x tokens`
 * @param keep `heads x tokens`, of ::TROGNON_SINGLE numbers.
 * @param strength `strengths x tokens`, of ::TROGNON_SINGLE numbers. Each one multiplies a correction.
 * @param state `key x states`, of ::TROGNON_SINGLE numbers. The operation replaces it with the state
 * after the last token, which is a result of the program.
 * @return `states x tokens`
 */
trognon_numbers trognon_linear_attention(trognon_numbers queries, trognon_numbers keys,
                                         trognon_numbers values, trognon_numbers keep,
                                         trognon_numbers strength, trognon_numbers state);

/**
 * @brief Mixes each row with the rows just before it.
 *
 * Each number of the result is the sum of the last `taps` numbers of its column, up to its own row, each
 * multiplied by its own weight.
 *
 * @param input `width x rows`
 * @param weights `width x taps`. The first row holds the weights of the oldest numbers.
 * @param before `width x taps - 1`, the rows that came before the first one, the oldest first. The operation
 * replaces it with the last rows, for the next run, and it is a result of the program. `taps` has to be at
 * least 2.
 * @return `width x rows`
 */
trognon_numbers trognon_short_convolution(trognon_numbers input, trognon_numbers weights,
                                          trognon_numbers before);

/**
 * @brief Finds the places of the largest numbers of each row.
 *
 * When two numbers are equal, the first one is chosen first.
 *
 * @param input `width x rows`, of ::TROGNON_SINGLE numbers.
 * @param among `1 x rows`. For each row, how many of its first numbers can be chosen. `width` allows all of
 * them. trognon_give_places() makes this value with a `below` of at most `width + 1`.
 * @param count How many places each row gets, from 1 to `width`.
 * @return `count x rows`, places below `width`. In each row, the smallest place comes first, whatever the
 * numbers at these places. When a row has fewer numbers to choose from than `count`, all of them are
 * chosen, and the rest of the row of places is 0.
 */
trognon_places trognon_choose(trognon_numbers input, trognon_places among, uint32_t count);

/** @} */

/**
 * @defgroup additions Operations and kernels from outside
 * @brief To use a calculation that Trognon does not have.
 *
 * A kernel is the code that does an operation on the hardware. Both are written as texts of the same
 * form as those of Trognon. Every program that ends after an addition can use it, in the whole process.
 *
 * @warning Trognon does not check what a kernel does. A wrong one can give wrong results, write in the
 * memory of other software that uses the graphics card, or never end.
 * @{
 */

/**
 * @brief Adds an operation written outside Trognon.
 *
 * @param text The text of the operation. Its name needs a prefix and a dot, for example `lab.reverse`.
 * @param operation Where the operation goes, for trognon_apply().
 * @return NULL when it is added. Otherwise the mistake, with its place in the text.
 */
const trognon_error *trognon_add_operation(const char *text, trognon_operation *operation);

/**
 * @brief Adds a kernel written outside Trognon.
 *
 * Trognon measures it and joins it to others like its own kernels.
 *
 * @param text The text of the kernel. The operation that it does must already be there.
 * @return NULL when it is added. Otherwise the mistake, with its place in the text.
 */
const trognon_error *trognon_add_kernel(const char *text);

/**
 * @brief Applies an operation that trognon_add_operation() added.
 *
 * @param operation The operation.
 * @param values What it takes and changes, in the order of its text.
 * @param value_count How many values there are.
 * @param numbers Its decimal numbers, in the order of its text. None can be below zero. The last ones can be
 * left out when the text says which ones they usually are. NULL when there are none.
 * @param number_count How many numbers there are.
 * @param results Where its results go, in the order of its text. What it changes is not among them. This
 * list can be the same as `values`. To use a result in another function, put it in the field `value` of a
 * ::trognon_numbers, or of a ::trognon_places when it holds places. After a mistake, the
 * results stand for no value.
 * @param result_count How many results it gives.
 */
void trognon_apply(trognon_operation operation, const trognon_value *values, uint32_t value_count,
                   const double *numbers, uint32_t number_count, trognon_value *results,
                   uint32_t result_count);

/** @} */

/**
 * @defgroup codes Codes of errors
 * @brief What trognon_error::code can be. The meaning of a code never changes.
 * @{
 */

/** @brief The codes of ::trognon_error. */
enum trognon_code {
    /** The text of an operation or of a kernel cannot be read. */
    TROGNON_NOT_UNDERSTOOD = 101,
    /** The text does not start with its language and its version. */
    TROGNON_NO_VERSION = 102,
    /** This Trognon does not read this version of the language. */
    TROGNON_UNKNOWN_VERSION = 103,
    /** The same name comes twice, or was already added. */
    TROGNON_NAME_TAKEN = 104,
    /** A variable stands for no value that the function can use, for example because its program was
     * freed, or because the program does not give or want this value. */
    TROGNON_UNKNOWN_VALUE = 105,
    /** No operation has this name, or the variable stands for no operation. */
    TROGNON_UNKNOWN_OPERATION = 106,
    /** An operation takes another count of values, or takes twice a value that it changes. Or
     * trognon_give_scaled() got powers that do not come from the software or that the program changes. */
    TROGNON_WRONG_VALUES = 107,
    /** A number is missing, there is one too many, or an operation cannot take it. */
    TROGNON_WRONG_NUMBERS = 108,
    /** An operation gives another count of results. */
    TROGNON_WRONG_RESULTS = 109,
    /** A value holds numbers of another type than what is needed, the type is not one of ::trognon_type, or
     * a formula made of numbers alone stands where a value is needed. */
    TROGNON_WRONG_TYPE = 110,
    /** A size does not suit the others or the function, or is zero. */
    TROGNON_WRONG_SIZE = 111,
    /** A part of a value stands where a whole one is needed, or was already chosen in the same way. */
    TROGNON_WRONG_PART = 112,
    /** The program wants no result. */
    TROGNON_NOTHING_WANTED = 114,
    /** A size, or a number in the text of an operation or of a kernel, is too large. A single value has to
     * take less than 4 GiB, which is 4294967296 bytes. */
    TROGNON_TOO_LARGE = 115,
    /** A program uses values of two other programs that share no memory with one another. */
    TROGNON_SEPARATE_PROGRAMS = 116,
    /** A result cannot go in this value, for example because their sizes differ. */
    TROGNON_OTHER_PLACE = 117,
    /** A formula made of numbers alone is too long. The software can calculate it instead. */
    TROGNON_TOO_DEEP = 118,
    /** The name of an operation from outside has no prefix. */
    TROGNON_NEEDS_PREFIX = 119,
    /** The text of an operation or of a kernel lacks something, or uses something that does not exist.
     *
     * Or the compiler refuses the code of a kernel, which only shows when a program ends. The message
     * then gives the name of the kernel and the lines of its text. This kernel is removed, so the next
     * programs do without it, and it can be added again once corrected. */
    TROGNON_WRONG_ADDITION = 120,

    /** A value that the program gives has no numbers, or trognon_get() asks for a result before a run has
     * calculated it. */
    TROGNON_NEVER_GIVEN = 201,
    /** The call comes at the wrong moment, for example when no program was begun, or when the program
     * to run did not end. */
    TROGNON_WRONG_MOMENT = 202,

    /** No graphics card of this machine can be used. */
    TROGNON_NO_DEVICE = 301,
    /** The graphics card has not enough memory left. */
    TROGNON_NO_MEMORY = 302,
    /** No kernel that this machine can run does the operation on values of these types and sizes. */
    TROGNON_NO_KERNEL = 303,
    /** The compiler `glslang` cannot be run. */
    TROGNON_NO_COMPILER = 304,
    /** The graphics card or its driver failed. When this happens in a run, the results have no numbers any
     * more. Those that are also values that the program gives need trognon_set() before the next run. */
    TROGNON_DEVICE_FAILED = 305,
    /** The folder where Trognon keeps what it learned cannot be used. */
    TROGNON_NO_FOLDER = 306,
    /** The graphics card is lost. Every program that uses it has to be freed, then written again. */
    TROGNON_DEVICE_LOST = 307,

    /** A pointer that cannot be NULL is NULL. */
    TROGNON_NULL_POINTER = 401,
    /** A fault of Trognon itself. */
    TROGNON_FAULT = 402
};

/** @} */

#ifdef __cplusplus
}
#endif

#endif
