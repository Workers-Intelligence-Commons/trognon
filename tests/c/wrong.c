// One small program for each mistake that Trognon finds before a run. A comment names the mistake on the line that has it,
// and `wrong_programs.rs` compares the error with it.
#include "trognon.h"
#include <stddef.h>

#define NAT TROGNON_NATURAL

static void not_of_this_program(void)
{
    trognon_let nothing = {NULL};
    trognon_exp(1);
    trognon_exp(nothing); // NotOfThisProgram
}
static void unknown_set(void)
{
    trognon_let n = trognon_at_most(4);
    trognon_given((trognon_set)99, n); // UnknownSet
}
static void no_device(void)
{
    trognon_let i = trognon_in(4);
    trognon_copy(trognon_for_all(i, i), NULL); // NoDevice
}
static void table_as_number(void)
{
    trognon_let x = trognon_given(NAT, 2);
    trognon_exp(x); // TableAsNumber
}
static void not_an_index(void)
{
    trognon_let x = trognon_exp(1);
    trognon_for_all(x, x); // NotAnIndex
}
static void not_a_recursion(void)
{
    trognon_let x = trognon_exp(1);
    trognon_last(trognon_exp(x)); // NotARecursion
}
static void index_twice(void)
{
    trognon_let i = trognon_in(2);
    trognon_for_all(i, i, i); // IndexTwice
}
static void wrong_places(void)
{
    trognon_let x = trognon_given(NAT, 2, 2), i = trognon_in(2);
    trognon_at(x, i); // WrongPlaces
}
static void places_not_in_a_row(void)
{
    trognon_let x = trognon_given(NAT, 2), i = trognon_in(2);
    trognon_replace(x, x, i); // PlacesNotInARow
}
static void wrong_shape(void)
{
    trognon_let x = trognon_given(NAT, 2, 2), to = trognon_given(NAT, 2);
    trognon_replace(x, to, to); // WrongShape
}
static void table_kept_in_a_step(void)
{
    trognon_let x = trognon_given(NAT, 2), i = trognon_in(2);
    trognon_before(i, x); // TableKeptInAStep
}
static void next_twice(void)
{
    trognon_let i = trognon_in(2);
    trognon_let before = trognon_before(i, 0);
    trognon_next(before, trognon_add(before, 1));
    trognon_next(before, trognon_add(before, 2)); // NextTwice
}
static void next_missing(void)
{
    trognon_let i = trognon_in(2);
    trognon_before(i, 0); // NextMissing
    trognon_exp(1);
}
static void next_of_another_shape(void)
{
    trognon_let start = trognon_given(NAT, 2), new = trognon_given(NAT, 2, 2);
    trognon_let run = trognon_in(TROGNON_RUNS);
    trognon_let before = trognon_before(run, start); // NextOfAnotherShape
    trognon_next(before, new);
}
static void never_ends(void)
{
    trognon_let i = trognon_in(4), j = trognon_in(4);
    trognon_let before = trognon_before(i, 0); // NeverEnds
    trognon_let all = trognon_for_all(before, i);
    trognon_next(before, trognon_at(all, trognon_subtract(3, i)));
    trognon_for_all(trognon_at(all, j), j);
}
static void size_not_known(void)
{
    static const uint32_t numbers[4] = {1, 2, 3, 4};
    trognon_let n = trognon_at_most(4);
    trognon_constant(NAT, numbers, n); // SizeNotKnown
}
static void not_a_size(void)
{
    trognon_let size = trognon_number(2.5);
    trognon_in(size); // NotASize
}
static void place_not_whole(void)
{
    trognon_let x = trognon_given(NAT, 2);
    trognon_at(x, 0.5); // PlaceNotWhole
}
static void size_of_its_own_index(void)
{
    trognon_let i = trognon_in(4);
    trognon_let j = trognon_in(trognon_add(i, 1));
    trognon_for_all(trognon_add(i, j), i, j); // SizeOfItsOwnIndex
}
static void table_of_all_runs(void)
{
    trognon_let run = trognon_in(TROGNON_RUNS);
    trognon_for_all(run, run); // TableOfAllRuns
}
static void outside(void)
{
    trognon_let x = trognon_given(NAT, 2);
    trognon_at(x, 2); // Outside
}

static void (*const ALL[])(void) = {
    not_of_this_program, unknown_set, no_device, table_as_number, not_an_index, not_a_recursion, index_twice, wrong_places,
    places_not_in_a_row, wrong_shape, table_kept_in_a_step, next_twice, next_missing, next_of_another_shape, never_ends,
    size_not_known, not_a_size, place_not_whole, size_of_its_own_index, table_of_all_runs, outside,
};

int test_wrong_programs(void) { return sizeof ALL / sizeof *ALL; }
void test_write_wrong(int k) { ALL[k](); }
