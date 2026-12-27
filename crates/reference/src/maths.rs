//! What the operations of a program mean, on exact numbers. Outside of the real numbers, they follow the
//! standard IEEE 754 (ADR 0053).

#[cfg(verus_only)]
use crate::exact::*;
use vstd::prelude::*;

verus! {

// The functions that no finite calculation gives, and the facts of maths assumed about them. Nothing else
// in the reference is assumed.

pub uninterp spec fn exp(x: real) -> real;
pub uninterp spec fn log(x: real) -> real;
pub uninterp spec fn sin(x: real) -> real;
pub uninterp spec fn cos(x: real) -> real;

pub axiom fn exp_is_positive(x: real) ensures exp(x) > 0real;
pub axiom fn exp_grows(x: real, y: real) requires x < y ensures exp(x) < exp(y);
pub axiom fn exp_doubles(x: real) ensures exp(2real * x) == exp(x) * exp(x);
pub axiom fn log_undoes_exp(x: real) requires x > 0real ensures exp(log(x)) == x;
pub axiom fn sin_doubles(x: real) ensures sin(2real * x) == 2real * (sin(x) * cos(x));
pub axiom fn cos_doubles(x: real) ensures cos(2real * x) == 1real - 2real * (sin(x) * sin(x));

/// xⁱ / i!
pub open spec fn term(x: real, i: nat) -> real
    decreases i,
{
    if i == 0 { 1real } else { term(x, (i - 1) as nat) * x / (i as real) }
}

pub open spec fn exp_sum(x: real, n: nat) -> real
    decreases n,
{
    if n == 0 { 0real } else { exp_sum(x, (n - 1) as nat) + term(x, (n - 1) as nat) }
}

/// The odd terms for the sine and the even ones for the cosine, each second one with a minus.
pub open spec fn turned(x: real, i: nat, is_sin: bool) -> real {
    if (i % 2 == 1) != is_sin { 0real } else if i % 4 >= 2 { -term(x, i) } else { term(x, i) }
}

pub open spec fn turned_sum(x: real, n: nat, is_sin: bool) -> real
    decreases n,
{
    if n == 0 { 0real } else { turned_sum(x, (n - 1) as nat, is_sin) + turned(x, (n - 1) as nat, is_sin) }
}

pub open spec fn far(x: real, y: real) -> real { if x < y { y - x } else { x - y } }

// What is left of each series after its first terms. When |x| ≤ 1, each term is at most half of the one
// before from the third on, so the rest is never more than twice the first term that is left out.
pub axiom fn exp_is_near_its_sum(x: real, n: nat)
    requires -1real <= x <= 1real, n >= 2,
    ensures far(exp(x), exp_sum(x, n)) <= 2real * far(term(x, n), 0real);
pub axiom fn sin_is_near_its_sum(x: real, n: nat)
    requires -1real <= x <= 1real, n >= 2,
    ensures far(sin(x), turned_sum(x, n, true)) <= 2real * far(term(x, n), 0real);
pub axiom fn cos_is_near_its_sum(x: real, n: nat)
    requires -1real <= x <= 1real, n >= 2,
    ensures far(cos(x), turned_sum(x, n, false)) <= 2real * far(term(x, n), 0real);

/// A value of a program. As in the standard IEEE 754, zero has a sign, which decides the sign of 1 / 0.
/// `Real(0real)` is the positive one.
pub enum Value { Real(real), MinusZero, Infinity, MinusInfinity, Nan }

pub use Value::*;

/// The value without the sign of zero.
pub open spec fn plain(a: Value) -> Value { if a == MinusZero { Real(0real) } else { a } }

/// Whether a value that is not NaN has a minus.
pub open spec fn has_minus(a: Value) -> bool {
    match a { Real(x) => x < 0real, MinusZero | MinusInfinity => true, _ => false }
}

/// This number, where zero takes the given sign.
pub open spec fn signed(x: real, minus: bool) -> Value { if x == 0real && minus { MinusZero } else { Real(x) } }

pub open spec fn truth(x: bool) -> Value { if x { Real(1real) } else { Real(0real) } }

pub open spec fn infinity(is_positive: bool) -> Value { if is_positive { Infinity } else { MinusInfinity } }

pub open spec fn opposite(a: Value) -> Value {
    match a { Real(x) => signed(-x, true), MinusZero => Real(0real), Infinity => MinusInfinity, MinusInfinity => Infinity, Nan => Nan }
}

pub open spec fn add(a: Value, b: Value) -> Value {
    if a == MinusZero && b == MinusZero { MinusZero } else {
        match (plain(a), plain(b)) {
            (Nan, _) | (_, Nan) | (Infinity, MinusInfinity) | (MinusInfinity, Infinity) => Nan,
            (Real(x), Real(y)) => Real(x + y),
            (Real(_), y) => y,
            (x, _) => x,
        }
    }
}

pub open spec fn multiply(a: Value, b: Value) -> Value {
    let minus = has_minus(a) != has_minus(b);
    match (plain(a), plain(b)) {
        (Nan, _) | (_, Nan) => Nan,
        (Real(x), Real(y)) => signed(x * y, minus),
        (x, y) => if x == Real(0real) || y == Real(0real) { Nan } else { infinity(!minus) },
    }
}

pub open spec fn divide(a: Value, b: Value) -> Value {
    let minus = has_minus(a) != has_minus(b);
    match (plain(a), plain(b)) {
        (Nan, _) | (_, Nan) => Nan,
        (Real(x), Real(y)) =>
            if y != 0real { signed(x / y, minus) } else if x == 0real { Nan } else { infinity(!minus) },
        (Real(_), _) => signed(0real, minus),
        (_, Real(_)) => infinity(!minus),
        _ => Nan,
    }
}

pub open spec fn less(a: Value, b: Value) -> Value {
    truth(match (plain(a), plain(b)) {
        (Nan, _) | (_, Nan) => false,
        (Real(x), Real(y)) => x < y,
        (MinusInfinity, y) => y != MinusInfinity,
        (x, Infinity) => x != Infinity,
        _ => false,
    })
}

pub open spec fn equal(a: Value, b: Value) -> Value { truth(a != Nan && plain(a) == plain(b)) }

pub open spec fn floor(a: Value) -> Value {
    match a { Real(x) => Real(floor_of(x)), _ => a }
}

pub open spec fn floor_of(x: real) -> real { choose|f: real| is_floor(f, x) }

pub proof fn floor_is_alone(f: real, x: real)
    requires is_floor(f, x),
    ensures f == floor_of(x),
{
    let g = floor_of(x);
    assert(is_floor(g, x));
    let n = choose|n: int| f == #[trigger] as_real(n);
    let m = choose|m: int| g == #[trigger] as_real(m);
    assert(n == m);
}

pub proof fn is_whole_zero()
    ensures is_floor(0real, 0real),
{
    assert(0real == as_real(0));
}

pub open spec fn exp_value(a: Value) -> Value {
    match plain(a) { Real(x) => Real(exp(x)), MinusInfinity => Real(0real), x => x }
}

pub open spec fn log_value(a: Value) -> Value {
    match plain(a) {
        Real(x) => if x > 0real { Real(log(x)) } else if x == 0real { MinusInfinity } else { Nan },
        MinusInfinity => Nan,
        x => x,
    }
}

/// The sine of zero is the same zero.
pub open spec fn turned_value(a: Value, is_sin: bool) -> Value {
    match plain(a) {
        Real(x) => if is_sin { if x == 0real { a } else { Real(sin(x)) } } else { Real(cos(x)) },
        _ => Nan,
    }
}

pub proof fn sine_of_zero()
    ensures sin(0real) == 0real,
{
    sin_is_near_its_sum(0real, 2);
    reveal_with_fuel(term, 4);
    reveal_with_fuel(turned_sum, 4);
}

} // verus!
