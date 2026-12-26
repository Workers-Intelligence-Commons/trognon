//! What Trognon says of a program before it runs (ADR 0050, ADR 0053, ADR 0057).

use trognon_program::{Format::*, Id, Kind, One, Place, Program, Set, Size, Two, Writing, Wrong};

const NATURAL: Set = Set::Natural;

fn number(w: &mut Writing, x: f64) -> Id {
    w.number(x)
}
fn sum(w: &mut Writing, i: Id, x: Id) -> Id {
    let zero = w.number(0.0);
    let before = w.before(i, zero);
    let next = w.two(Two::Add, before, x);
    w.next(before, next);
    w.last(before)
}
fn index(w: &mut Writing, most: f64) -> Id {
    let limit = w.number(most);
    w.within(limit)
}
fn table(w: &mut Writing, set: Set, sizes: &[f64]) -> Id {
    let sizes: Vec<Id> = sizes.iter().map(|&x| w.number(x)).collect();
    w.given(set, &sizes)
}
fn good(w: Writing) -> Program {
    w.end().unwrap_or_else(|mistake| panic!("{mistake}"))
}
fn wrong(w: Writing) -> Wrong {
    w.end().expect_err("this program has a mistake").wrong
}

/// Σ x[n] w[n, m] for each m, with these formats.
fn product(x: Set, by: Set) -> Kind {
    let mut w = Writing::new();
    let (x, by) = (table(&mut w, x, &[8.0]), table(&mut w, by, &[8.0, 4.0]));
    let (n, m) = (index(&mut w, 8.0), index(&mut w, 4.0));
    let (a, b) = (w.read(x, &[n]), w.read(by, &[n, m]));
    let term = w.two(Two::Multiply, a, b);
    let all = sum(&mut w, n, term);
    let result = w.for_all(all, &[m]);
    let p = good(w);
    assert_eq!(p.known(all).free, [m]);
    assert_eq!(p.known(result).free, []);
    assert_eq!(p.known(result).sizes.len(), 1);
    p.known(result).kind
}

#[test]
fn a_result_has_the_smallest_format_that_contains_what_goes_in() {
    let cases = [
        (Real32, Real32, Real32),
        (Real16, Real16, Real16),
        (Bfloat16, Bfloat16, Bfloat16),
        (Real16, Bfloat16, Real32),
        (Real16, Real8, Real16),
        (Real8, Bfloat16, Bfloat16),
        (Real16, Real32, Real32),
        // Both formats of 16 bits fit, and neither contains the other.
        (Real4, Real8, Real32),
        (Real4, Real4, Real32),
    ];
    for (x, by, result) in cases {
        assert_eq!(
            product(Set::Real(x), Set::Real(by)),
            Kind::Real(result),
            "{x:?} with {by:?}"
        );
    }
}

#[test]
fn reading_a_format_that_stores_gives_its_own_numbers() {
    let mut w = Writing::new();
    let x = table(&mut w, Set::Real(Real4), &[8.0]);
    let i = index(&mut w, 8.0);
    let one = w.read(x, &[i]);
    assert_eq!(good(w).known(one).kind, Kind::Real(Real4));
}

#[test]
fn a_whole_number_keeps_16_bits_only_when_they_contain_it() {
    for (most, result) in [(2049.0, Real16), (2050.0, Real32)] {
        let mut w = Writing::new();
        let x = table(&mut w, Set::Real(Real16), &[]);
        let i = index(&mut w, most);
        let x = w.read(x, &[]);
        let y = w.two(Two::Multiply, x, i);
        assert_eq!(
            good(w).known(y).kind,
            Kind::Real(result),
            "up to {}",
            most - 1.0
        );
    }
}

#[test]
fn the_places_of_an_n_gram_table_are_whole_numbers_inside_it() {
    let mut w = Writing::new();
    let tokens = table(&mut w, NATURAL, &[8.0]);
    let t = index(&mut w, 8.0);
    let token = w.read(tokens, &[t]);
    let (by, buckets) = (number(&mut w, 49157.0), number(&mut w, 1048576.0));
    let far = w.two(Two::Multiply, token, by);
    let quotient = w.two(Two::Divide, far, buckets);
    let quotient = w.one(One::Floor, quotient);
    let back = w.two(Two::Multiply, buckets, quotient);
    let place = w.two(Two::Subtract, far, back);
    let counts = table(&mut w, NATURAL, &[1048576.0]);
    w.read(counts, &[place]);
    assert_eq!(good(w).known(place).kind, Kind::Whole);
}

#[test]
fn what_a_program_keeps_between_its_runs_takes_the_sizes_of_what_is_written() {
    let mut w = Writing::new();
    let tokens = w.at_most(16);
    let (person, position) = (w.given(NATURAL, &[tokens]), w.given(NATURAL, &[tokens]));
    let (t, i) = (w.within(tokens), index(&mut w, 64.0));
    let sizes = [tokens, w.number(64.0)];
    let given = w.given(Set::Real(Real16), &sizes);
    let new = w.read(given, &[t, i]);
    let new = w.for_all(new, &[t, i]);
    let (runs, zero) = (w.runs(), w.number(0.0));
    let run = w.within(runs);
    let old = w.before(run, zero);
    let all = w.replace(old, new, &[person, position]);
    w.next(old, all);
    let (p, j) = (number(&mut w, 3.0), index(&mut w, 100000.0));
    let read = w.read(all, &[p, j, i]);
    let program = good(w);
    let sizes = &program.known(old).sizes;
    assert_eq!(sizes[..2], [Size::Endless, Size::Endless]);
    assert!(matches!(sizes[2], Size::Of(_)));
    assert_eq!(program.known(read).kind, Kind::Real(Real16));
    assert_eq!(program.known(read).free, [i, j]);
}

/// Σ over j ≤ i, where the inner size depends on the outer index.
#[test]
fn a_size_can_depend_on_another_index() {
    let mut w = Writing::new();
    let x = table(&mut w, Set::Real(Real32), &[8.0]);
    let (i, one) = (index(&mut w, 8.0), w.number(1.0));
    let size = w.two(Two::Add, i, one);
    let j = w.within(size);
    let read = w.read(x, &[j]);
    let all = sum(&mut w, j, read);
    let result = w.for_all(all, &[i]);
    let p = good(w);
    assert_eq!(p.known(all).free, [i]);
    assert_eq!(p.known(result).free, []);
}

#[test]
fn a_recursion_can_hold_another_one() {
    let mut w = Writing::new();
    let (t, l, zero) = (index(&mut w, 8.0), index(&mut w, 4.0), w.number(0.0));
    // The state of a step t is what the steps l made of the state before.
    let state = w.before(t, zero);
    let inner = w.before(l, state);
    let more = w.two(Two::Add, inner, l);
    w.next(inner, more);
    let end = w.last(inner);
    w.next(state, end);
    w.last(state);
    good(w);
}

#[test]
fn a_recursion_that_would_not_end_is_refused() {
    let mut w = Writing::new();
    let (i, zero) = (index(&mut w, 8.0), w.number(0.0));
    let before = w.before(i, zero);
    // It reads its own last value to calculate each of its values.
    let last = w.last(before);
    w.next(before, last);
    assert_eq!(wrong(w), Wrong::NeverEnds);

    let mut w = Writing::new();
    let (i, zero) = (index(&mut w, 8.0), w.number(0.0));
    let before = w.before(i, zero);
    let all = w.for_all(before, &[i]);
    let same = w.read(all, &[i]);
    w.next(before, same);
    assert_eq!(wrong(w), Wrong::NeverEnds);
}

#[test]
fn a_very_deep_program_is_accepted() {
    let mut w = Writing::new();
    let one = w.number(1.5);
    let x = table(&mut w, Set::Real(Real32), &[]);
    let mut x = w.read(x, &[]);
    for _ in 0..200_000 {
        x = w.two(Two::Add, x, one);
    }
    good(w);
}

#[test]
fn a_place_outside_of_a_table_is_refused_when_it_is_known() {
    let mut w = Writing::new();
    let x = table(&mut w, Set::Real(Real32), &[8.0]);
    let place = w.number(8.0);
    w.read(x, &[place]);
    assert_eq!(
        wrong(w),
        Wrong::Outside {
            lowest: 8.0,
            highest: 8.0,
            size: 8.0
        }
    );

    let mut w = Writing::new();
    let x = table(&mut w, Set::Real(Real32), &[8.0]);
    let place = w.number(7.0);
    w.read(x, &[place]);
    good(w);
}

#[test]
fn each_mistake_has_its_own_name() {
    type Case = (Wrong, fn(&mut Writing));
    let cases: [Case; 14] = [
        (Wrong::NotOfThisProgram, |w| {
            w.one(One::Exp, Id(9));
        }),
        (Wrong::TableAsNumber, |w| {
            let x = table(w, NATURAL, &[2.0]);
            w.one(One::Exp, x);
        }),
        (Wrong::NotAnIndex, |w| {
            let x = w.number(1.0);
            w.for_all(x, &[x]);
        }),
        (Wrong::IndexTwice, |w| {
            let i = index(w, 2.0);
            w.for_all(i, &[i, i]);
        }),
        (Wrong::NotARecursion, |w| {
            let x = w.number(1.0);
            w.last(x);
        }),
        (
            Wrong::WrongPlaces {
                given: 1,
                needed: 2,
            },
            |w| {
                let (x, i) = (table(w, NATURAL, &[2.0, 2.0]), index(w, 2.0));
                w.read(x, &[i]);
            },
        ),
        (Wrong::PlacesNotInARow, |w| {
            let (x, i) = (table(w, NATURAL, &[2.0]), index(w, 2.0));
            w.replace(x, x, &[i]);
        }),
        (Wrong::WrongShape, |w| {
            let (x, to) = (table(w, NATURAL, &[2.0, 2.0]), table(w, NATURAL, &[2.0]));
            w.replace(x, to, &[to]);
        }),
        (Wrong::TableKeptInAStep, |w| {
            let (x, i) = (table(w, NATURAL, &[2.0]), index(w, 2.0));
            w.before(i, x);
        }),
        (Wrong::NextTwice, |w| {
            let i = index(w, 2.0);
            let before = w.before(i, i);
            w.next(before, i);
            w.next(before, i);
        }),
        (Wrong::NextMissing, |w| {
            let i = index(w, 2.0);
            w.before(i, i);
        }),
        (Wrong::SizeNotKnown, |w| {
            let size = w.at_most(4);
            w.constant(NATURAL, &[size]);
        }),
        (Wrong::NotASize, |w| {
            index(w, 2.5);
        }),
        (Wrong::PlaceNotWhole, |w| {
            let (x, place) = (table(w, NATURAL, &[2.0]), w.number(0.5));
            w.read(x, &[place]);
        }),
    ];
    for (expected, write) in cases {
        let mut w = Writing::new();
        write(&mut w);
        assert_eq!(wrong(w), expected);
    }
}

#[test]
fn the_first_mistake_is_shown_with_its_place() {
    let mut w = Writing::new();
    w.is_at(Place {
        file: "model.c".into(),
        line: 12,
        column: 5,
    });
    let i = index(&mut w, 2.0);
    w.last(i);
    w.is_at(Place {
        file: "model.c".into(),
        line: 13,
        column: 0,
    });
    w.for_all(i, &[i, i]);
    let mistake = w.end().unwrap_err();
    assert_eq!(
        mistake.to_string(),
        "model.c:12:5: this must be what trognon_before gave"
    );
}
