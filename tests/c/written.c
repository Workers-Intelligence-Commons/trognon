// Writes a program again, only with what the header gives to a person.
#include "trognon.h"

enum what { NUMBER, AT_MOST, RUNS, IN, SIZE_OF, EXP, LOG, SIN, COS, FLOOR, ADD, SUBTRACT, MULTIPLY, DIVIDE, LESS, EQUAL, IF, BEFORE, LAST, AT, FOR_ALL, GIVEN, CONSTANT, REPLACE };

struct step {
    int what;
    double number;
    int a, b, c;  // The steps that it uses.
    int set;
    int next;     // For BEFORE, the step after which its next value is said.
    int count;    // How many steps are in `all`.
    int all[8];
    int copy;     // 1 for a copy, 2 for a copy with what it is calculated from.
    const void *numbers;
};

#define TWO(f) (steps[s.b].what == NUMBER ? f(x[s.a], steps[s.b].number) : f(x[s.a], x[s.b]))
#define ALL(f, ...)                                                      \
    (s.count == 1 ? f(__VA_ARGS__, p[0])                                 \
     : s.count == 2 ? f(__VA_ARGS__, p[0], p[1])                         \
                    : f(__VA_ARGS__, p[0], p[1], p[2]))

// `x` gets every step, and `original` the ones that a run gives numbers to.
void test_write(const struct step *steps, int count, trognon_device *device, trognon_let *x, trognon_let *original) {
    for (int i = 0; i < count; i++) {
        struct step s = steps[i];
        trognon_let p[8];
        for (int k = 0; k < s.count; k++) p[k] = x[s.all[k]];
        switch (s.what) {
        case NUMBER: x[i] = trognon_number(s.number); break;
        case AT_MOST: x[i] = trognon_at_most((uint32_t)s.number); break;
        case RUNS: x[i] = TROGNON_RUNS; break;
        case IN: x[i] = trognon_in(x[s.a]); break;
        case SIZE_OF: x[i] = trognon_size_of(x[s.a]); break;
        case EXP: x[i] = trognon_exp(x[s.a]); break;
        case LOG: x[i] = trognon_log(x[s.a]); break;
        case SIN: x[i] = trognon_sin(x[s.a]); break;
        case COS: x[i] = trognon_cos(x[s.a]); break;
        case FLOOR: x[i] = trognon_floor(x[s.a]); break;
        case ADD: x[i] = TWO(trognon_add); break;
        case SUBTRACT: x[i] = TWO(trognon_subtract); break;
        case MULTIPLY: x[i] = TWO(trognon_multiply); break;
        case DIVIDE: x[i] = TWO(trognon_divide); break;
        case LESS: x[i] = TWO(trognon_less); break;
        case EQUAL: x[i] = TWO(trognon_equal); break;
        case IF: x[i] = trognon_if(x[s.a], x[s.b], x[s.c]); break;
        case BEFORE: x[i] = trognon_before(x[s.a], x[s.b]); break;
        case LAST: x[i] = trognon_last(x[s.a]); break;
        case AT: x[i] = s.count ? ALL(trognon_at, x[s.a]) : trognon_at_(x[s.a], 0, p); break;
        case FOR_ALL: x[i] = ALL(trognon_for_all, x[s.a]); break;
        case GIVEN: x[i] = ALL(trognon_given, (trognon_set)s.set); break;
        case CONSTANT: x[i] = ALL(trognon_constant, (trognon_set)s.set, s.numbers); break;
        case REPLACE: x[i] = ALL(trognon_replace, x[s.a], x[s.b]); break;
        }
        original[i] = x[i];
        if (s.copy) x[i] = trognon_copy(s.copy == 2 ? trognon_with_dependencies(x[i]) : x[i], device);
        for (int k = 0; k <= i; k++)
            if (steps[k].what == BEFORE && steps[k].next == i) trognon_next(x[k], x[i]);
    }
}

// The type of the pointer says the set.
void test_write_to(trognon_run *run, trognon_let x, int set, void *to) {
    switch (set) {
    case TROGNON_REAL_32: trognon_write_to(run, x, (float *)to); break;
    case TROGNON_NATURAL: trognon_write_to(run, x, (uint32_t *)to); break;
#ifdef __FLT16_MAX__
    case TROGNON_REAL_16: trognon_write_to(run, x, (_Float16 *)to); break;
#endif
    default: trognon_write_to_(run, x, (trognon_set)set, to);
    }
}
