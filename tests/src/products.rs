//! A matrix product, written in several ways that are equal.

use trognon_user_program::{Format, Id, One, Program, Set, Two, Writing};

pub fn sum(w: &mut Writing, k: Id, term: impl FnOnce(&mut Writing) -> Id) -> Id {
    let zero = w.number(0.0);
    let before = w.before(k, zero);
    let term = term(w);
    let next = w.two(Two::Add, before, term);
    w.next(before, next);
    w.last(before)
}
pub fn times(w: &mut Writing, a: Id, b: Id) -> Id {
    w.two(Two::Multiply, a, b)
}
pub fn end(mut w: Writing, value: Id, free: &[Id]) -> Program {
    w.for_all(value, free);
    w.end().unwrap_or_else(|x| panic!("{x:?}"))
}

/// What the sum over k adds, from i, j and k and from two tables.
pub const PRODUCTS: [(&str, fn(&mut Writing, [Id; 3], [Id; 2]) -> Id); 6] = [
    ("as the kernel writes it", |w, [i, j, k], [a, b]| {
        let (x, y) = (w.read(a, &[i, k]), w.read(b, &[j, k]));
        times(w, x, y)
    }),
    ("the other way round", |w, [i, j, k], [a, b]| {
        let (x, y) = (w.read(a, &[i, k]), w.read(b, &[j, k]));
        times(w, y, x)
    }),
    ("the second one turned", |w, [i, j, k], [a, b]| {
        let (x, y) = (w.read(a, &[i, k]), w.read(b, &[k, j]));
        times(w, x, y)
    }),
    ("with a constant inside", |w, [i, j, k], [a, b]| {
        let (x, y, two) = (w.read(a, &[i, k]), w.read(b, &[j, k]), w.number(2.0));
        let x = times(w, two, x);
        times(w, x, y)
    }),
    ("divided by an exponential", |w, [i, j, k], [a, b]| {
        let (x, y) = (w.read(a, &[i, k]), w.read(b, &[j, k]));
        let y = w.one(One::Exp, y);
        w.two(Two::Divide, x, y)
    }),
    ("one matrix with itself", |w, [i, j, k], [a, _]| {
        let (x, y) = (w.read(a, &[i, k]), w.read(a, &[j, k]));
        times(w, x, y)
    }),
];

/// The program of one of these ways, its value for each i and j, and these indices. The second table is as large as the
/// first one, or turned.
pub fn product(way: usize, [rows, terms]: [f64; 2]) -> (Program, Id, [Id; 2]) {
    let mut w = Writing::new();
    let (rows, terms) = (w.number(rows), w.number(terms));
    let is_turned = PRODUCTS[way].0 == "the second one turned";
    let real = Set::Real(Format::Real32);
    let tables = [w.given(real, &[rows, terms]), w.given(real, &if is_turned { [terms, rows] } else { [rows, terms] })];
    let (i, j, k) = (w.within(rows), w.within(rows), w.within(terms));
    let value = sum(&mut w, k, |w| PRODUCTS[way].1(w, [i, j, k], tables));
    (end(w, value, &[i, j]), value, [i, j])
}
