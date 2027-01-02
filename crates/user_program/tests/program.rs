//! What Trognon says of a program before it runs (ADR 0050, ADR 0053, ADR 0057).

use std::collections::HashMap;
use trognon_user_program::{Format::*, Id, Inside, Kind, One, Place, Program, Range, Set, Size, Step, Two, Writing, Wrong};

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

/// A place that adds the one before to itself `doublings` times, then adds 0 `more` times, in a table that is too small for it.
/// Gives whether it is always inside.
fn far_place(doublings: usize, more: usize) -> bool {
    let mut w = Writing::new();
    let [count, zero] = [4.0, 0.0].map(|x| w.number(x));
    let size = w.at_most(8);
    let a = w.given(Set::Natural, &[size]);
    let i = w.within(count);
    let mut place = i;
    for _ in 0..doublings {
        place = w.two(Two::Add, place, place);
    }
    for _ in 0..more {
        place = w.two(Two::Add, place, zero);
    }
    let read = w.read(a, &[place]);
    w.for_all(read, &[i]);
    let p = w.end().unwrap();
    !p.inside(read).contains(&Inside::Unsure)
}

/// A step that serves twice is looked at once, or a program of a few lines would never be prepared.
#[test]
fn a_place_that_is_added_to_itself_is_looked_at_quickly() {
    assert!(!far_place(40, 0));
}
#[test]
fn a_place_can_need_thousands_of_steps() {
    assert!(!far_place(0, 100_000));
}

/// What is left of i divided by a number that a table gives, times a number of 16 bits. `divisors` says what the table holds.
fn rest_times_a_real(divisors: Option<Range>) -> (Program, Id, Id) {
    let mut w = Writing::new();
    let one = w.number(1.0);
    let zero = w.number(0.0);
    let count = w.number(10_000.0);
    let (of, reals) = (w.constant(NATURAL, &[one]), w.given(Set::Real(Bfloat16), &[count]));
    if let Some(range) = divisors {
        w.holds(of, range);
    }
    let i = w.within(count);
    let by = w.read(of, &[zero]);
    let quotient = w.two(Two::Divide, i, by);
    let quotient = w.one(One::Floor, quotient);
    let all = w.two(Two::Multiply, by, quotient);
    let rest = w.two(Two::Subtract, i, all);
    let x = w.read(reals, &[i]);
    let result = w.two(Two::Multiply, x, rest);
    w.for_all(result, &[i]);
    (good(w), rest, result)
}

/// The format of a result follows from the formats that go in (ADR 0057). What a table holds, or what Trognon understands of a
/// calculation, changes the range of a number and not the format of the results.
#[test]
fn what_is_known_of_a_number_does_not_change_the_format() {
    let small = Range::new(16.0, 16.0);
    let [(p, rest, result), (q, same_rest, same)] = [None, Some(small)].map(rest_times_a_real);
    assert_eq!(q.known(same_rest).range.high, 15.0, "the range is known");
    assert!(p.known(rest).range.high > 15.0);
    assert_eq!([p.known(result).format, q.known(same).format], [Real32; 2]);
}

/// A condition that is never true guards a place that is always outside. Nobody reads it, so it is no mistake.
#[test]
fn a_place_outside_that_nobody_reads_is_accepted() {
    let mut w = Writing::new();
    let [count, four, eight, zero] = [32.0, 4.0, 8.0, 0.0].map(|x| w.number(x));
    let a = table(&mut w, NATURAL, &[8.0]);
    let i = w.within(count);
    let quotient = w.two(Two::Divide, i, four);
    let quotient = w.one(One::Floor, quotient);
    let all = w.two(Two::Multiply, four, quotient);
    let rest = w.two(Two::Subtract, i, all);
    let place = w.two(Two::Add, rest, eight);
    let is_never = w.two(Two::Less, i, zero);
    let read = w.read(a, &[place]);
    let value = w.choose(is_never, read, zero);
    w.for_all(value, &[i]);
    good(w);
}

/// Whether a read of a table of 8 numbers at i is always inside, on one side of a condition on i, which goes up to 31.
fn is_inside_on(side: bool, guard: f64) -> bool {
    let mut w = Writing::new();
    let [count, guard, zero] = [32.0, guard, 0.0].map(|x| w.number(x));
    let a = table(&mut w, NATURAL, &[8.0]);
    let i = w.within(count);
    let is_small = w.two(Two::Less, i, guard);
    let read = w.read(a, &[i]);
    let value = if side { w.choose(is_small, read, zero) } else { w.choose(is_small, zero, read) };
    w.for_all(value, &[i]);
    !good(w).inside(read).contains(&Inside::Unsure)
}

/// Each side of a condition knows its own half of it, and a place that can be outside is always looked at (ADR 0053).
#[test]
fn each_side_of_a_condition_knows_its_own_half() {
    assert!(is_inside_on(true, 8.0));
    assert!(!is_inside_on(true, 9.0));
    assert!(!is_inside_on(false, 8.0), "the other side reads what is outside");
}

/// The time to look at conditions inside of each other, each with a read that it keeps inside, then one read where none of them
/// is true. A person can write a table of cases this way.
fn time_of_conditions(deep: usize) -> std::time::Duration {
    let mut w = Writing::new();
    let count = w.number(2.0 * deep as f64);
    let a = table(&mut w, NATURAL, &[deep as f64]);
    let i = w.within(count);
    let far = w.read(a, &[i]);
    let (mut value, mut reads) = (far, vec![]);
    for k in 1..=deep {
        let limit = w.number(k as f64);
        let is_small = w.two(Two::Less, i, limit);
        let read = w.read(a, &[i]);
        reads.push(read);
        value = w.choose(is_small, read, value);
    }
    w.for_all(value, &[i]);
    let p = good(w);
    let from = std::time::Instant::now();
    let is_inside = |read: Id| !p.inside(read).contains(&Inside::Unsure);
    is_inside(far);
    let time = from.elapsed();
    assert!(reads.iter().all(|x| is_inside(*x)));
    assert!(!is_inside(far), "nothing keeps the last one inside");
    time
}

/// The time follows the number of conditions, and not its square: 8 times more take about 8 times longer, and 64 times longer when it
/// follows the square.
#[test]
fn thousands_of_conditions_inside_of_each_other_are_looked_at_quickly() {
    // Another program can take the processor during a try, and makes it longer but never shorter. So the shortest ones count.
    let (mut few, mut many) = (std::time::Duration::MAX, std::time::Duration::MAX);
    for _ in 0..5 {
        (few, many) = (few.min(time_of_conditions(1000)), many.min(time_of_conditions(8000)));
    }
    assert!(many < few * 32, "{few:?}, and {many:?} for 8 times more");
}

/// i / n is 0 / 0 when both are 0. It is neither below 0 nor above 7, and it is no place of a table (ADR 0053).
#[test]
fn a_place_that_is_not_a_number_is_looked_at() {
    let mut w = Writing::new();
    let [count, seven, zero] = [32.0, 7.0, 0.0].map(|x| w.number(x));
    let a = table(&mut w, NATURAL, &[8.0]);
    let n = w.at_most(4);
    let i = w.within(count);
    let quotient = w.two(Two::Divide, i, n);
    let place = w.one(One::Floor, quotient);
    let (is_below, is_above) = (w.two(Two::Less, place, zero), w.two(Two::Less, seven, place));
    let read = w.read(a, &[place]);
    let value = w.choose(is_above, zero, read);
    let value = w.choose(is_below, zero, value);
    w.for_all(value, &[i]);
    assert!(good(w).inside(read).contains(&Inside::Unsure));
}

/// The conditions given with a read are all those that it needs: here i − 3 is a place when i is from 3 to 10, and k when it is
/// under 5 (ADR 0053).
#[test]
fn a_read_says_every_condition_that_it_needs() {
    for has_two_places in [false, true] {
        let mut w = Writing::new();
        let [count, three, eleven, five, zero] = [32.0, 3.0, 11.0, 5.0, 0.0].map(|x| w.number(x));
        let count_of_places = 1 + has_two_places as usize;
        let a = table(&mut w, NATURAL, &[8.0, 5.0][..count_of_places]);
        let (i, k) = (w.within(count), w.within(count));
        let conditions = [(w.two(Two::Less, i, three), false), (w.two(Two::Less, i, eleven), true), (w.two(Two::Less, k, five), true)];
        let place = w.two(Two::Subtract, i, three);
        let read = w.read(a, &[place, k][..count_of_places]);
        let value = conditions.iter().fold(read, |x, &(condition, is)| if is { w.choose(condition, x, zero) } else { w.choose(condition, zero, x) });
        w.for_all(value, &[i, k]);
        let mut found = needed(&good(w), read).expect("the conditions are enough");
        found.sort();
        assert_eq!(found, conditions[..1 + count_of_places]);
    }
}

/// A condition says nothing of what a table or a recursion calculates, because the index has other values there (ADR 0053).
#[test]
fn a_condition_around_a_table_or_a_recursion_says_nothing_inside() {
    let mut w = Writing::new();
    let [count, eight, zero] = [32.0, 8.0, 0.0].map(|x| w.number(x));
    let a = table(&mut w, NATURAL, &[8.0]);
    let i = w.within(count);
    let read = w.read(a, &[i]);
    let all = w.for_all(read, &[i]);
    let far = w.two(Two::Add, i, eight);
    let other = w.read(all, &[far]);
    let is_small = w.two(Two::Less, i, eight);
    let value = w.choose(is_small, other, zero);
    w.for_all(value, &[i]);
    assert!(good(w).inside(read).contains(&Inside::Unsure), "the table reads its own places");

    // The next value of the recursion is also read where the condition holds.
    let mut w = Writing::new();
    let [count, eight, zero] = [32.0, 8.0, 0.0].map(|x| w.number(x));
    let a = table(&mut w, NATURAL, &[8.0]);
    let i = w.within(count);
    let before = w.before(i, zero);
    let read = w.read(a, &[i]);
    let next = w.one(One::Floor, read);
    w.next(before, next);
    let last = w.last(before);
    let is_small = w.two(Two::Less, i, eight);
    let value = w.choose(is_small, next, zero);
    let value = w.two(Two::Add, last, value);
    w.for_all(value, &[i]);
    assert!(good(w).inside(read).contains(&Inside::Unsure), "the recursion goes over every place");
}

/// A table keeps what was said, and each run adds n places after the `seen` first ones. Nobody knows how large `seen` becomes, but
/// seen + t is under seen + n each time that t is under n.
#[test]
fn a_place_after_what_was_seen_is_inside() {
    let mut w = Writing::new();
    let zero = w.number(0.0);
    let (n, runs) = (w.at_most(16), w.runs());
    let run = w.within(runs);
    let seen = w.before(run, zero);
    let all = w.two(Two::Add, seen, n);
    w.next(seen, all);
    let p = w.within(all);
    let table = w.for_all(p, &[p]);
    let t = w.within(n);
    let place = w.two(Two::Add, seen, t);
    let read = w.read(table, &[place]);
    w.for_all(read, &[t]);
    assert!(!good(w).inside(read).contains(&Inside::Unsure));
}

/// The format of a result follows from the maths, also where a quotient is rounded before its whole part is taken (ADR 0057).
#[test]
fn a_quotient_that_is_rounded_does_not_change_the_format() {
    let mut w = Writing::new();
    let [eight, four, two, zero] = [8.0, 4.0, 2.0, 0.0].map(|x| w.number(x));
    let t = table(&mut w, Set::Real(Real16), &[8.0]);
    let i = w.within(eight);
    let (is_small, half) = (w.two(Two::Less, i, four), w.two(Two::Divide, i, two));
    let quotient = w.choose(is_small, half, zero);
    let k = w.one(One::Floor, quotient);
    let x = w.read(t, &[i]);
    let result = w.two(Two::Multiply, x, k);
    w.for_all(result, &[i]);
    assert_eq!(good(w).known(result).format, Real16);
}

/// Calculates a step for these values of the indices. The error is the read that is outside of its table.
fn calculated(p: &Program, id: Id, at: &HashMap<Id, f64>) -> Result<f64, Id> {
    let of = |x: Id| calculated(p, x, at);
    Ok(match p.step(id) {
        Step::Number(x) => *x,
        Step::Index { .. } | Step::Before { .. } => at[&id],
        Step::Two(what, a, b) => {
            let (a, b) = (of(*a)?, of(*b)?);
            match what {
                Two::Add => a + b,
                Two::Subtract => a - b,
                Two::Less => (a < b) as u8 as f64,
                _ => unreachable!("nobody writes it here"),
            }
        }
        Step::If { condition, yes, no } => of(if of(*condition)? != 0.0 { *yes } else { *no })?,
        Step::Last { before } => {
            let Step::Before { index, start, next: Some(next) } = p.step(*before) else { unreachable!("it has a next value") };
            let (mut value, mut inside) = (of(*start)?, at.clone());
            for k in 0..size_of(p, *index) as usize {
                inside.extend([(*index, k as f64), (*before, value)]);
                value = calculated(p, *next, &inside)?;
            }
            value
        }
        Step::At { table, places } => {
            let [place] = places[..] else { unreachable!("tables have one size here") };
            let place = of(place)?;
            let Size::Of(size) = p.known(*table).sizes[0] else { unreachable!("nothing grows") };
            if !(0.0..of(size)?).contains(&place) {
                return Err(id);
            }
            match p.step(*table) {
                Step::ForAll { value, indices } => {
                    let mut inside = at.clone();
                    inside.insert(indices[0], place);
                    calculated(p, *value, &inside)?
                }
                // What the constant holds.
                _ => (place * 5.0 + 3.0) % 8.0,
            }
        }
        _ => unreachable!("nobody writes it here"),
    })
}
fn size_of(p: &Program, index: Id) -> f64 {
    let Step::Index { limit } = p.step(index) else { unreachable!("it is an index") };
    let Step::Number(x) = p.step(*limit) else { unreachable!("sizes are written") };
    *x
}

/// Whatever the program, a read that is said to be always inside is inside each time that it is calculated, and it is enough that
/// the conditions given with it hold (ADR 0053). Here each program is short enough to calculate every number.
#[test]
fn a_read_that_is_said_to_be_inside_never_reads_outside() {
    const PROGRAMS: usize = 5_000;
    let (mut sure, mut thanks_to_conditions, mut outside) = (0, 0, 0);
    for seed in 0..PROGRAMS {
        let mut state = seed as u64;
        // SplitMix64.
        let mut below = |most: usize| {
            state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
            let x = (state ^ (state >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            let x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
            ((x ^ (x >> 31)) % most as u64) as usize
        };
        let mut w = Writing::new();
        let [eight, twelve, six] = [8.0, 12.0, 6.0].map(|x| w.number(x));
        let a = w.constant(NATURAL, &[eight]);
        w.holds(a, Range::new(0.0, 7.0));
        let (i, k) = (w.within(twelve), w.within(six));
        let mut tables = vec![a];
        let small: Vec<Id> = [0.0, 1.0, 3.0, 5.0, 8.0].iter().map(|&x| w.number(x)).collect();
        let (mut all, mut reads) = (vec![i, k], vec![]);
        for _ in 0..4 + below(12) {
            // The last ones more often, so that the programs are deep.
            let [x, y] = [(); 2].map(|()| all[all.len() - 1 - below(all.len()).min(below(all.len()))]);
            let number = small[below(small.len())];
            let new = match below(9) {
                0 => w.two(Two::Add, x, number),
                1 => w.two(Two::Subtract, x, number),
                2..=4 => {
                    let index = [i, k][below(2)];
                    let condition = if below(2) == 0 { w.two(Two::Less, index, number) } else { w.two(Two::Less, number, index) };
                    w.choose(condition, x, y)
                }
                5 | 6 => {
                    // Mostly a place that a condition on an index can keep inside.
                    let place = if below(3) > 0 { w.two(Two::Add, [i, k][below(2)], number) } else { x };
                    let read = w.read(tables[below(tables.len())], &[place]);
                    reads.push(read);
                    read
                }
                7 => {
                    tables.push(w.for_all(x, &[[i, k][below(2)]]));
                    continue;
                }
                _ => {
                    let before = w.before(k, number);
                    let next = if below(2) == 0 { x } else { w.choose(before, x, y) };
                    w.next(before, next);
                    w.last(before)
                }
            };
            all.push(new);
        }
        let result = *all.last().unwrap();
        // One that is refused has a place that is always outside.
        let Ok(p) = w.end() else { continue };
        let everywhere = || (0..12).flat_map(|x| (0..6).map(move |y| HashMap::from([(i, x as f64), (k, y as f64)])));
        for at in everywhere() {
            if let Err(read) = calculated(&p, result, &at) {
                assert_eq!(needed(&p, read), None, "program {seed}: the read {read:?} is outside at {at:?}\n{:?}", p.steps());
                outside += 1;
            }
        }
        for read in reads {
            let (Some(conditions), Step::At { places, .. }) = (needed(&p, read), p.step(read)) else { continue };
            // A number that comes from a recursion has no value alone.
            if p.known(read).free.iter().any(|x| ![i, k].contains(x)) || !is_alone(&p, read) {
                continue;
            }
            sure += 1;
            thanks_to_conditions += !conditions.is_empty() as usize;
            for at in everywhere().filter(|at| conditions.iter().all(|&(x, is)| (calculated(&p, x, at) == Ok(1.0)) == is)) {
                if calculated(&p, places[0], &at).is_ok() {
                    assert_ne!(calculated(&p, read, &at), Err(read), "program {seed}: {conditions:?} are not enough at {at:?}\n{:?}", p.steps());
                }
            }
        }
    }
    println!("{sure} reads are sure, {thanks_to_conditions} of them thanks to conditions, and {outside} numbers read outside");
    assert!(thanks_to_conditions > PROGRAMS / 100 && outside > PROGRAMS / 100, "the programs are not varied enough");
}
/// The conditions with which every place of this read is inside. None when one of them can be outside all the same.
fn needed(p: &Program, read: Id) -> Option<Vec<(Id, bool)>> {
    let of = |x: &Inside| if let Inside::When(conditions) = x { Some(conditions.clone()) } else { None };
    Some(p.inside(read).iter().map(of).collect::<Option<Vec<_>>>()?.concat())
}
/// Whether it needs no value of a recursion that goes on around it.
fn is_alone(p: &Program, id: Id) -> bool {
    let mut left = vec![id];
    while let Some(x) = left.pop() {
        match p.step(x) {
            Step::Before { .. } => return false,
            Step::Last { .. } => {}
            x => left.extend(x.uses()),
        }
    }
    true
}

/// The number of its turns gives a limit to what adds at most so much at each one, also inside of another one. What
/// multiplies has none that is known.
#[test]
fn a_count_has_a_limit() {
    let mut w = Writing::new();
    let (i, j) = (index(&mut w, 256.0), index(&mut w, 10.0));
    let is_before = w.two(Two::Less, j, i);
    let inside = sum(&mut w, j, is_before);
    let all = sum(&mut w, i, inside);
    let (k, one) = (index(&mut w, 100.0), w.number(1.0));
    let doubled = w.before(k, one);
    let next = w.two(Two::Add, doubled, doubled);
    w.next(doubled, next);
    let doubled = w.last(doubled);
    let table = w.for_all(inside, &[i]);
    let _ = (w.read(table, &[k]), table);
    let p = good(w);
    assert_eq!(p.known(inside).range, Range::new(0.0, 10.0));
    assert_eq!(p.known(table).range, Range::new(0.0, 10.0));
    assert_eq!(p.known(all).range, Range::new(0.0, 2560.0));
    assert_eq!(p.known(doubled).range.high, f64::INFINITY);
}

/// A recursion made at random of additions, subtractions and conditions, calculated here turn by turn: every value that it takes
/// is in the range that Trognon gives.
#[test]
fn a_recursion_stays_in_its_range() {
    let mut seed = 1u64;
    let mut below = |n: u64| {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (seed >> 33) % n
    };
    let mut limited = 0;
    for _ in 0..2000 {
        let mut w = Writing::new();
        let turns = below(6);
        let (i, start) = (index(&mut w, turns as f64), below(9) as f64 - 4.0);
        let first = w.number(start);
        let before = w.before(i, first);
        // Each step with what it is made of, which the test calculates by itself.
        let mut steps = vec![(before, 0, 0, 0, 0.0), (i, 1, 0, 0, 0.0)];
        for _ in 0..3 {
            let x = below(9) as f64 - 4.0;
            steps.push((w.number(x), 2, 0, 0, x));
        }
        for _ in 0..1 + below(6) {
            let (what, a, b) = (3 + below(3), below(steps.len() as u64) as usize, below(steps.len() as u64) as usize);
            let (x, y) = (steps[a].0, steps[b].0);
            let id = match what {
                3 => w.two(Two::Add, x, y),
                4 => w.two(Two::Subtract, x, y),
                _ => {
                    let is_less = w.two(Two::Less, i, x);
                    w.choose(is_less, x, y)
                }
            };
            steps.push((id, what, a, b, 0.0));
        }
        let next = steps.last().expect("there are five or more").0;
        w.next(before, next);
        let last = w.last(before);
        let range = good(w).known(last).range;
        limited += range.is_exact() as u32;
        let mut now = start;
        for turn in 0..=turns {
            assert!(range.low <= now && now <= range.high, "{now} is not in {range:?} at the turn {turn}: {steps:?}");
            let mut all: Vec<f64> = vec![];
            for &(_, what, a, b, x) in &steps {
                all.push(match what {
                    0 => now,
                    1 => turn as f64,
                    2 => x,
                    3 => all[a] + all[b],
                    4 => all[a] - all[b],
                    _ => if (turn as f64) < all[a] { all[a] } else { all[b] },
                });
            }
            now = all[all.len() - 1];
        }
    }
    println!("{limited} of 2000 have a limit");
    assert!(limited > 0);
}
