/* The interface of Trognon. It has four functions, and it stays binary compatible.
 *
 * A program is a text that says which values it gives, which operations it applies and which
 * results it wants. For example:
 *
 *     trognon program 1
 *     give streams half 512 x 4
 *     give weights single 2 x 2
 *     want mixed = mix(streams, weights)
 *
 * `half` numbers have 16 bits and `single` numbers 32, in the format of IEEE 754 and in the
 * byte order of the machine. A value of `512 x 4` holds 4 rows of 512 numbers, one row after
 * the other, with nothing between them.
 *
 * A calculation on each number of a value is written as a formula, for example
 * `y = x / (1 + exp(-x))`. Its result has as many rows, and as many numbers in a row, as the
 * largest value, or part of a value, that it reads. It holds `half` numbers, or `single` numbers
 * when `single( )` stands around the whole formula. A division by zero, the logarithm of a
 * number that is not above zero and the root of a negative number can give anything.
 *
 * `quarter` numbers have 8 bits and `eighth` numbers 4, in the formats E4M3 and E2M1 of the Open
 * Compute Project. `power` numbers are powers of two in 8 bits, in the format E8M0. An operation
 * can read `quarter` and `eighth` numbers where it takes `half` numbers, and `power` numbers where
 * it takes `single` numbers, when a kernel suits them.
 *
 * With `quarter( )`, `eighth( )` or `power( )` around the whole formula, the result holds numbers of
 * this format instead. Each one is the nearest number of the format. When two are as near,
 * `quarter( )` and `eighth( )` take the one whose last bit is 0, and `power( )` takes the smaller
 * one. A number that is too large becomes the largest one of the format, with the same sign.
 * `power( )` of a number that is not above zero gives the smallest power. The lines that follow
 * read the stored numbers.
 *
 * `quarter` and `eighth` numbers can be multiplied by powers when they are read. For example:
 *
 *     give powers power 16 x 1024
 *     give right eighth 512 x 1024 scaled by powers
 *
 * Each power multiplies 32 numbers that follow one another in a row. So the powers have as many
 * rows, and 32 times fewer numbers in a row. The value that they scale comes on a later line, and
 * has a multiple of 32 numbers in a row. The powers come from
 * outside. The program can change neither them nor the value that they scale.
 *
 * Each product becomes a `half` number. It stays exact, unless it is too large or too small for a
 * `half` number. A code that the format keeps for an invalid number can give anything.
 *
 * Two `eighth` numbers share a byte, and the first one is in its low bits. Rows follow one another
 * without a gap, so a byte can hold the end of a row and the start of the next one. When a value
 * has an odd count of numbers, its last byte holds one number.
 *
 * `whole` numbers say places in other values, counted from 0. They have 32 bits, without a sign.
 * `give chosen whole 10 x 4 below 512` promises that they are all below 512. Trognon does not
 * check it, and a number that is not below the limit can make a kernel read or write outside a
 * value.
 *
 * With such a value, a program can read chosen rows, `x[rows chosen]`, or the numbers at chosen
 * places of each row, `x[chosen]`. It can also read a part of each row, `x[8 to 24]`, and each row
 * several times, `x[rows repeated 5]`. `x[rows chosen by 64]` reads 64 rows for each place: place 0
 * stands for the rows 0 to 63, place 1 for the rows 64 to 127, and so on.
 *
 * `memory[rows chosen] = ...` puts each row of a result at its place in a value that the program
 * gives. Two of these places must not be the same. Trognon does not check it.
 */
#ifndef TROGNON_H
#define TROGNON_H

#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/* A program ready to run. Two threads must never use the same one at the same time. */
typedef struct trognon_program trognon_program;

/* Why a call failed. Trognon keeps it until the same thread makes another call or ends, so
 * there is nothing to free. New fields can only be added at the end. */
typedef struct trognon_error {
    /* One of the codes below. Their meaning never changes. */
    int32_t code;
    /* The line of the text that the error is about, from 1. Zero when it is about none. */
    int32_t line;
    /* Where the place starts on this line, in characters, from 1. Zero without a line. */
    int32_t column;
    /* How many characters the place holds. Zero when something is missing there, and without
     * a line. */
    int32_t length;
    /* What is wrong, for a person. When there is a line, the message shows it with the place
     * underlined. Its words can change in any version. */
    const char *message;
} trognon_error;

/* Reads a program, chooses how to calculate it from measurements made on this machine, and
 * reserves its memory. What was never measured here is measured first, which can take seconds.
 * Trognon keeps what it learns in the folder that the variable TROGNON_CACHE of the environment
 * names, or else in the cache folder of the user.
 *
 * `beside` is a program already prepared, or NULL. The values that both give or want under
 * the same name then share the same memory. Programs prepared beside one another can be freed
 * in any order, but two threads must never use them at the same time.
 *
 * Gives NULL and sets `*program` when all went well. Otherwise `*program` is NULL. */
const trognon_error *trognon_prepare(const char *text, const trognon_program *beside,
                                     trognon_program **program);

/* Runs a program and waits for its results.
 *
 * `given` has one pointer for each `give`, in the order of the text. NULL in place of a
 * pointer keeps the numbers that the value already has.
 *
 * `wanted` has one pointer for each result, in the order in which they become results in the
 * text. A value that an operation changes is a result too, even on a line without `want`. NULL
 * in place of a pointer means that this result is not copied.
 *
 * NULL in place of a whole list is the same as NULL for each of its values.
 *
 * Trognon does not keep the pointers. Gives NULL when all went well. */
const trognon_error *trognon_run(trognon_program *program, const void *const *given,
                                 void *const *wanted);

/* Frees a program. NULL is accepted. */
void trognon_free(trognon_program *program);

/* Adds an operation or a kernel written outside Trognon. Its text says which one it is on its
 * first line, and has the same form as those of Trognon. The name of an operation needs a prefix
 * and a dot, for example `lab.reverse`. An operation has to be added before its kernels.
 *
 * Every program that the process prepares afterwards can use it. A kernel is measured and joined
 * to others like those of Trognon. Trognon does not check what it does, so whoever writes it
 * answers for it. A wrong kernel can give wrong results, write in the memory of other software
 * that uses the card, or never end.
 *
 * Gives NULL when all went well. Otherwise nothing is added. */
const trognon_error *trognon_add(const char *text);

/* The text is wrong. */
enum {
    TROGNON_NOT_UNDERSTOOD = 101,
    TROGNON_NO_VERSION = 102,
    TROGNON_UNKNOWN_VERSION = 103,
    /* The same name, or the same number of an operation, comes twice. */
    TROGNON_NAME_TAKEN = 104,
    TROGNON_UNKNOWN_VALUE = 105,
    TROGNON_UNKNOWN_OPERATION = 106,
    /* The operation takes other values, or takes twice a value that it changes. */
    TROGNON_WRONG_VALUES = 107,
    /* A number of the operation is missing, or it has none of this name. */
    TROGNON_WRONG_NUMBERS = 108,
    /* The operation gives other results, or one of them needs another name. */
    TROGNON_WRONG_RESULTS = 109,
    TROGNON_WRONG_TYPE = 110,
    TROGNON_WRONG_SIZE = 111,
    /* A result took the place of this value on a line before. */
    TROGNON_REPLACED = 112,
    /* A result takes the place of a value that its own operation reads. */
    TROGNON_OVERWRITTEN = 113,
    TROGNON_NOTHING_WANTED = 114,
    TROGNON_TOO_LARGE = 115,
    /* The program beside has another type or size for this name. */
    TROGNON_DIFFERENT_BESIDE = 116,
    /* A result takes the place of a value, or of some of its rows, of another type or size. */
    TROGNON_OTHER_PLACE = 117,
    /* Too many operations or signs depend on one another on one line. */
    TROGNON_TOO_DEEP = 118,
    /* The name of an operation from outside has no prefix. */
    TROGNON_NEEDS_PREFIX = 119,
    /* The text of an added operation or kernel uses something that does not exist, lacks
     * something or has a loop that never ends. For example, a kernel does not say which piece of
     * a value it needs or gives.
     *
     * Or the compiler refuses the code of a kernel. The compiler runs only when a program is
     * prepared. The error then has no line, and the message gives the name of the kernel and the
     * lines of its text. This kernel is removed, so the next programs do without it, and it can
     * be added again once corrected. */
    TROGNON_WRONG_ADDITION = 120,

    /* A value is left out, and it never received any numbers. */
    TROGNON_NEVER_GIVEN = 201,

    /* The machine cannot do it. */
    TROGNON_NO_DEVICE = 301,
    TROGNON_NO_MEMORY = 302,
    /* No kernel that this machine can run does the operation on values of these types and sizes. */
    TROGNON_NO_KERNEL = 303,
    TROGNON_NO_COMPILER = 304,
    /* The device or its driver failed. When this happens in a run, a given value that is also
     * one of its results has to be given again. */
    TROGNON_DEVICE_FAILED = 305,
    /* The folder where Trognon keeps what it learned cannot be used. */
    TROGNON_NO_FOLDER = 306,
    /* The device is lost. Every program that uses it has to be freed, then prepared again
     * without one of them beside it. */
    TROGNON_DEVICE_LOST = 307,

    /* A pointer that cannot be NULL is NULL. */
    TROGNON_NULL_POINTER = 401,
    /* A fault of Trognon itself. */
    TROGNON_FAULT = 402
};

#ifdef __cplusplus
}
#endif

#endif
