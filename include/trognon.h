// Trognon: write a calculation as maths, and run it with the fastest code for the hardware.
#pragma once
#include <stddef.h>
#include <stdint.h>

// The version of this header. A program written for it works with every later version that has the same major number.
#define TROGNON_VERSION "0.1.0"
#define TROGNON_VERSION_MAJOR 0
#define TROGNON_VERSION_MINOR 1
#define TROGNON_VERSION_PATCH 0

#ifdef __cplusplus
#error "This header needs C11. A wrapper for another language calls the functions whose name ends with _"
#endif

typedef struct trognon_program trognon_program;
typedef struct trognon_run trognon_run;
typedef struct trognon_device trognon_device;

// ---- Errors

typedef enum trognon_error_code {
    TROGNON_NO_ERROR = 0,
    TROGNON_WRONG_PROGRAM, // The program has a mistake.
    TROGNON_NOT_GIVEN,     // A run lacks numbers that the program needs.
    TROGNON_OUTSIDE,       // A place is outside of a table, or a size is larger than its maximum.
    TROGNON_NO_ROOM,       // The memory is too small. Nothing has changed.
} trognon_error_code;

typedef struct trognon_error {
    trognon_error_code code;
    const char *message; // It lives as long as the program or the run that gave it, and always when nothing else did.
} trognon_error;

// ---- What a program is made of

// A number or a table. Everything in a program is one.
typedef struct trognon_let {
    const struct trognon_step *step;
} trognon_let;

// The numbers that the software gives or asks for.
typedef enum trognon_set {
    TROGNON_REAL_4,    // E2M1
    TROGNON_REAL_8,    // E4M3
    TROGNON_REAL_16,   // binary16
    TROGNON_REAL_32,   // binary32
    TROGNON_NATURAL,   // Whole numbers from 0, in 32 bits.
    TROGNON_BFLOAT_16, // bfloat16
} trognon_set;

// The steps that follow belong to this program, until trognon_end. This holds for the thread that calls it.
trognon_program *trognon_begin(void);
// Gives the first mistake of the program, when there is one.
trognon_error trognon_end(trognon_program *);

// Says where the next steps are written, so that an error can show the right line.
void trognon_source_location(const char *file, int line, int column);

// Every number can be written as it is: trognon_add(x, 1).
trognon_let trognon_same(trognon_let), trognon_number(double);

// ---- Calculate on numbers

#define trognon_add(a, b) TROGNON_2(trognon_add_, a, b)
#define trognon_subtract(a, b) TROGNON_2(trognon_subtract_, a, b)
#define trognon_multiply(a, b) TROGNON_2(trognon_multiply_, a, b)
#define trognon_divide(a, b) TROGNON_2(trognon_divide_, a, b)
#define trognon_less(a, b) TROGNON_2(trognon_less_, a, b)   // 1 when a < b, and 0 otherwise.
#define trognon_equal(a, b) TROGNON_2(trognon_equal_, a, b) // 1 when a = b, and 0 otherwise.
#define trognon_exp(a) TROGNON_1(trognon_exp_, a)
#define trognon_log(a) TROGNON_1(trognon_log_, a)
#define trognon_sin(a) TROGNON_1(trognon_sin_, a)
#define trognon_cos(a) TROGNON_1(trognon_cos_, a)
#define trognon_floor(a) TROGNON_1(trognon_floor_, a)
// `b` when `a` is not 0, and `c` otherwise. Only the one that is chosen is calculated.
#define trognon_if(a, b, c) (TROGNON_HERE, trognon_if_(TROGNON_LET(a), TROGNON_LET(b), TROGNON_LET(c)))

// ---- Tables

// An index that goes from 0 to n - 1.
#define trognon_in(n) TROGNON_1(trognon_in_, n)
// The table of x for all the values of these indices.
#define trognon_for_all(x, ...) (TROGNON_HERE, trognon_for_all_(x, TROGNON_ALL(__VA_ARGS__)))
// The number of a table at these places.
#define trognon_at(table, ...) (TROGNON_HERE, trognon_at_(table, TROGNON_ALL(__VA_ARGS__)))
// The table, with the row k of `by` written at the places (a[k], b[k], ...). The last one written wins.
#define trognon_replace(table, by, ...) (TROGNON_HERE, trognon_replace_(table, by, TROGNON_ALL(__VA_ARGS__)))
// A table that each run gives, with these sizes.
#define trognon_given(set, ...) (TROGNON_HERE, trognon_given_(set, TROGNON_ALL(__VA_ARGS__)))
// A table that never changes, such as weights. Its numbers must stay there until trognon_end returns.
#define trognon_constant(set, numbers, ...) (TROGNON_HERE, trognon_constant_(set, numbers, TROGNON_ALL(__VA_ARGS__)))
// A size that each run gives, and that is never larger than n.
#define trognon_at_most(n) (TROGNON_HERE, trognon_at_most_(n))
// How many values an index takes.
trognon_let trognon_size_of(trognon_let index);

// ---- Primitive recursion

// The value before the step `index`. It is `start` at the first step.
#define trognon_before(index, start) TROGNON_2(trognon_before_, index, start)
// Says the value after this step.
void trognon_next(trognon_let before, trognon_let value);
// The value after the last step, or the start when there is no step.
trognon_let trognon_last(trognon_let before);

// A recursion over trognon_in(TROGNON_RUNS) keeps its value from one run to the next.
#define TROGNON_RUNS trognon_runs()
trognon_let trognon_runs(void);

// ---- Runs

trognon_run *trognon_new_run(trognon_program *);
// Gives the numbers of a table, or a size. Trognon copies them before trognon_start returns.
void trognon_read_from(trognon_run *, trognon_let, const void *numbers);
// Says where to write a result. The numbers must stay there until the run is done. The type of the pointer
// says the set. A wrapper calls trognon_write_to_ and gives the set itself.
#ifdef __FLT16_MAX__
#define trognon_write_to(run, x, to) \
    trognon_write_to_(run, x, _Generic((to), float *: TROGNON_REAL_32, uint32_t *: TROGNON_NATURAL, _Float16 *: TROGNON_REAL_16), to)
#else // This compiler has no type for numbers of 16 bits, so only trognon_write_to_ writes them.
#define trognon_write_to(run, x, to) \
    trognon_write_to_(run, x, _Generic((to), float *: TROGNON_REAL_32, uint32_t *: TROGNON_NATURAL), to)
#endif
// Starts the run and returns at once. The runs of a program are calculated in the order of their starts.
trognon_error trognon_start(trognon_run *);
// Calls `callback` once when the run is done, from a thread of Trognon, or at once when it is already done.
// A run that has started always ends with this call, even if it failed or was freed before. The callback must
// be short, for example wake a task.
void trognon_callback_when_done(trognon_run *, void (*callback)(trognon_error error, void *data), void *data);

// They can be freed in any order, because a program goes away with the last of its runs.
void trognon_free_run(trognon_run *);
void trognon_free_program(trognon_program *);

// ---- Devices

// The graphics card with this number, from 0.
trognon_device *trognon_open_device(int number);
void trognon_free_device(trognon_device *);
// The most memory that Trognon takes on this device. Without it, Trognon can take what is free.
void trognon_limit_memory(trognon_device *, uint64_t bytes);
// The same numbers, on another device.
trognon_let trognon_copy(trognon_let, trognon_device *);
// Inside trognon_copy: what these numbers are calculated from has to be there too.
trognon_let trognon_with_dependencies(trognon_let);

// ---- What Trognon finds and says

// Writes in this file which kernels the first run of each program found to be the fastest, and reads them there the next
// time instead of searching again. Call it before the first run. The file can be copied to another machine, which
// searches again when anything in it is different, for example its graphics card or its driver. NULL keeps it in memory
// only.
void trognon_write_kernels_cache(const char *path);

// Gives Trognon a kernel that the project did not write. `folder` is the path of its folder, which holds description.toml
// and the compiled code, code.spv for Vulkan or code.ptx for CUDA. Trognon compares it with its own calculations, and
// gives an error when it is wrong. The programs that end after this call use it where it is the fastest.
//
// The folder can also hold joined.spv or joined.ptx, the same code compiled so that Trognon can put what comes next in it. Each
// number of the result then goes there without a table. For Vulkan, this code gives its numbers to an empty function,
// void give(const in uvec2 result, const in uint place, const in float x). For CUDA, it has the line of assembly
// "trognon_give result, place, x;" with a register of 64 bits, one of 32 bits and a float.
trognon_error trognon_add_kernel(const char *folder);

typedef enum trognon_log_level { TROGNON_WARNING = 1, TROGNON_INFORMATION, TROGNON_DEBUG } trognon_log_level;
// Trognon writes nowhere by itself. `level` is the most detailed one that is wanted. The callback can be NULL.
void trognon_callback_for_logs(trognon_log_level level, void (*callback)(trognon_log_level level, const char *message, void *data), void *data);

// ---- Behind the names above. A wrapper for another language calls these functions.

trognon_let trognon_add_(trognon_let, trognon_let), trognon_subtract_(trognon_let, trognon_let);
trognon_let trognon_multiply_(trognon_let, trognon_let), trognon_divide_(trognon_let, trognon_let);
trognon_let trognon_less_(trognon_let, trognon_let), trognon_equal_(trognon_let, trognon_let);
trognon_let trognon_exp_(trognon_let), trognon_log_(trognon_let), trognon_sin_(trognon_let);
trognon_let trognon_cos_(trognon_let), trognon_floor_(trognon_let), trognon_in_(trognon_let);
trognon_let trognon_if_(trognon_let, trognon_let, trognon_let), trognon_before_(trognon_let, trognon_let);
trognon_let trognon_at_most_(uint32_t);
trognon_let trognon_for_all_(trognon_let, int count, const trognon_let *);
trognon_let trognon_at_(trognon_let, int count, const trognon_let *);
trognon_let trognon_replace_(trognon_let, trognon_let, int count, const trognon_let *);
trognon_let trognon_given_(trognon_set, int count, const trognon_let *);
trognon_let trognon_constant_(trognon_set, const void *, int count, const trognon_let *);
void trognon_write_to_(trognon_run *, trognon_let, trognon_set, void *);

#ifdef __clang__
#define TROGNON_COLUMN __builtin_COLUMN()
#else
#define TROGNON_COLUMN 0 // Not known.
#endif
#define TROGNON_HERE trognon_source_location(__FILE__, __LINE__, TROGNON_COLUMN)
#define TROGNON_LET(x) _Generic((x), trognon_let: trognon_same, default: trognon_number)(x)
#define TROGNON_1(f, a) (TROGNON_HERE, f(TROGNON_LET(a)))
#define TROGNON_2(f, a, b) (TROGNON_HERE, f(TROGNON_LET(a), TROGNON_LET(b)))
// How many there are, then all of them. Up to 8.
#define TROGNON_ALL(...) TROGNON_COUNT(__VA_ARGS__), (trognon_let[]){TROGNON_JOIN(TROGNON_LET_, TROGNON_COUNT(__VA_ARGS__))(__VA_ARGS__)}
#define TROGNON_COUNT(...) TROGNON_NINTH(__VA_ARGS__, 8, 7, 6, 5, 4, 3, 2, 1, 0)
#define TROGNON_NINTH(a, b, c, d, e, f, g, h, n, ...) n
#define TROGNON_JOIN(a, b) TROGNON_JOIN_(a, b)
#define TROGNON_JOIN_(a, b) a##b
#define TROGNON_LET_1(a) TROGNON_LET(a)
#define TROGNON_LET_2(a, ...) TROGNON_LET(a), TROGNON_LET_1(__VA_ARGS__)
#define TROGNON_LET_3(a, ...) TROGNON_LET(a), TROGNON_LET_2(__VA_ARGS__)
#define TROGNON_LET_4(a, ...) TROGNON_LET(a), TROGNON_LET_3(__VA_ARGS__)
#define TROGNON_LET_5(a, ...) TROGNON_LET(a), TROGNON_LET_4(__VA_ARGS__)
#define TROGNON_LET_6(a, ...) TROGNON_LET(a), TROGNON_LET_5(__VA_ARGS__)
#define TROGNON_LET_7(a, ...) TROGNON_LET(a), TROGNON_LET_6(__VA_ARGS__)
#define TROGNON_LET_8(a, ...) TROGNON_LET(a), TROGNON_LET_7(__VA_ARGS__)
