//! What is known of a value of a program: two bounds, or one of the values that are not real numbers.

#[cfg(verus_only)]
use crate::maths;
use crate::{bounds::*, exact::*, maths::Value};
use vstd::prelude::*;

verus! {

pub enum Around {
    /// When 0 is between the bounds, the sign of zero is not known.
    Real(Bounds),
    /// Exactly zero, and whether it has a minus.
    Zero(bool),
    Infinity,
    MinusInfinity,
    Nan,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum One { Exp, Log, Sin, Cos, Floor }

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Two { Add, Subtract, Multiply, Divide, Less, Equal }

pub open spec fn one_value(what: One, a: Value) -> Value {
    match what {
        One::Exp => maths::exp_value(a),
        One::Log => maths::log_value(a),
        One::Sin => maths::turned_value(a, true),
        One::Cos => maths::turned_value(a, false),
        One::Floor => maths::floor(a),
    }
}

pub open spec fn two_value(what: Two, a: Value, b: Value) -> Value {
    match what {
        Two::Add => maths::add(a, b),
        Two::Subtract => maths::add(a, maths::opposite(b)),
        Two::Multiply => maths::multiply(a, b),
        Two::Divide => maths::divide(a, b),
        Two::Less => maths::less(a, b),
        Two::Equal => maths::equal(a, b),
    }
}

fn infinity(is_positive: bool) -> (r: Around)
    ensures r.hold(maths::infinity(is_positive)),
{
    if is_positive { Around::Infinity } else { Around::MinusInfinity }
}

fn truth(x: bool) -> (r: Around)
    ensures r.is_good(), r.hold(maths::truth(x)),
{
    Around::whole(if x { 1 } else { 0 })
}

/// The number between these bounds, where zero takes the given sign when it is known.
fn signed(b: Bounds, minus: Option<bool>, Ghost(x): Ghost<real>, Ghost(is_minus): Ghost<bool>) -> (r: Around)
    requires b.hold(x), minus matches Some(m) ==> m == is_minus,
    ensures r.is_good(), r.hold(maths::signed(x, is_minus)),
{
    if let Some(minus) = minus {
        if b.low.is_zero() && b.high.is_zero() { return Around::Zero(minus); }
    }
    Around::Real(b)
}

impl Around {
    pub open spec fn hold(&self, v: Value) -> bool {
        match (self, v) {
            (Around::Real(b), Value::Real(x)) => b.hold(x),
            (Around::Real(b), Value::MinusZero) => b.hold(0real),
            (Around::Zero(minus), Value::Real(x)) => !minus && x == 0real,
            (Around::Zero(minus), Value::MinusZero) => *minus,
            (Around::Infinity, Value::Infinity) => true,
            (Around::MinusInfinity, Value::MinusInfinity) => true,
            (Around::Nan, Value::Nan) => true,
            _ => false,
        }
    }

    pub open spec fn is_good(&self) -> bool { self matches Around::Real(b) ==> b.is_good() }

    pub open spec fn is_real(&self) -> bool { self is Real || self is Zero }

    pub fn copy(&self) -> (r: Around)
        requires self.is_good(),
        ensures r.is_good(), forall|v: Value| #[trigger] self.hold(v) ==> r.hold(v),
    {
        match self {
            Around::Real(b) => Around::Real(b.copy()),
            Around::Zero(minus) => Around::Zero(*minus),
            Around::Infinity => Around::Infinity,
            Around::MinusInfinity => Around::MinusInfinity,
            Around::Nan => Around::Nan,
        }
    }

    pub fn whole(x: u64) -> (r: Around)
        ensures r.is_good(), r.hold(Value::Real(x as real)),
    {
        if x == 0 { Around::Zero(false) } else { Around::Real(Bounds::whole(x)) }
    }

    fn opposite(&self, Ghost(v): Ghost<Value>) -> (r: Around)
        requires self.hold(v),
        ensures r.is_good(), r.hold(maths::opposite(v)),
    {
        match self {
            Around::Real(b) => {
                let r = b.opposite();
                proof { let x = maths::plain(v)->Real_0; assert(b.hold(x)); assert(r.hold(-x)); }
                Around::Real(r)
            }
            Around::Zero(minus) => Around::Zero(!*minus),
            Around::Infinity => Around::MinusInfinity,
            Around::MinusInfinity => Around::Infinity,
            Around::Nan => Around::Nan,
        }
    }

    /// The bounds of a real number, without the sign of zero.
    pub fn bounds(&self, Ghost(v): Ghost<Value>) -> (r: Option<Bounds>)
        requires self.hold(v),
        ensures match r {
            Some(b) => self.is_real() && b.is_good() && maths::plain(v) is Real && b.hold(maths::plain(v)->Real_0),
            None => !self.is_real() && !(maths::plain(v) is Real) && maths::plain(v) == v,
        },
    {
        match self {
            Around::Real(b) => {
                let r = b.copy();
                assert(b.hold(maths::plain(v)->Real_0));
                Some(r)
            }
            Around::Zero(_) => Some(Bounds::whole(0)),
            _ => None,
        }
    }

    /// Whether the value has a minus. None when it is not known.
    fn minus(&self, Ghost(v): Ghost<Value>) -> (r: Option<bool>)
        requires self.hold(v),
        ensures r matches Some(m) ==> m == maths::has_minus(v),
    {
        match self {
            Around::Real(b) => if b.low.is_positive() { Some(false) } else if b.high.opposite().is_positive() { Some(true) } else { None },
            Around::Zero(minus) => Some(*minus),
            Around::Infinity | Around::Nan => Some(false),
            Around::MinusInfinity => Some(true),
        }
    }
}

/// Whether a real number is zero. None when more digits are needed.
pub fn is_zero(b: &Bounds, Ghost(x): Ghost<real>) -> (r: Option<bool>)
    requires b.hold(x),
    ensures r matches Some(z) ==> z == (x == 0real),
{
    if b.low.is_positive() || b.high.opposite().is_positive() { return Some(false); }
    if b.low.is_zero() && b.high.is_zero() { Some(true) } else { None }
}

/// Whether the signs of two values differ.
fn differ(a: Option<bool>, b: Option<bool>) -> (r: Option<bool>)
    ensures
        r is Some <==> a is Some && b is Some,
        r is Some ==> r->Some_0 == (a->Some_0 != b->Some_0),
{
    match (a, b) { (Some(a), Some(b)) => Some(a != b), _ => None }
}

/// None when more digits are needed to decide.
pub fn one(what: One, a: &Around, bits: u64, Ghost(v): Ghost<Value>) -> (r: Option<Around>)
    requires a.hold(v), bits < 0x10_0000,
    ensures r matches Some(b) ==> b.is_good() && b.hold(one_value(what, v)),
{
    let ghost x = maths::plain(v)->Real_0;
    let b = match a.bounds(Ghost(v)) {
        Some(b) => b,
        None => return Some(match (what, a) {
            (One::Exp, Around::MinusInfinity) => Around::whole(0),
            (One::Log, Around::MinusInfinity) | (One::Sin, _) | (One::Cos, _) => Around::Nan,
            _ => a.copy(),
        }),
    };
    match what {
        One::Floor => {
            if let Around::Zero(minus) = a {
                proof {
                    maths::is_whole_zero();
                    maths::floor_is_alone(0real, 0real);
                }
                return Some(Around::Zero(*minus));
            }
            let (low, high) = (b.low.floor(), b.high.floor());
            if low.is_less(&high) || high.is_less(&low) { return None; }
            proof {
                maths::floor_is_alone(low.val(), x);
                maths::is_whole_zero();
                maths::floor_is_alone(0real, 0real);
            }
            if b.low.is_positive() && low.is_zero() { return Some(Around::Zero(false)); }
            Some(Around::Real(Bounds { low, high }))
        }
        One::Exp => if farthest().is_less(&b.high) { None } else { Some(Around::Real(exp_of(&b, bits, Ghost(x)))) },
        One::Log => {
            if b.low.is_positive() { return Some(Around::Real(log_of(&b, bits, Ghost(x)))); }
            if b.high.opposite().is_positive() { return Some(Around::Nan); }
            if b.low.is_zero() && b.high.is_zero() { Some(Around::MinusInfinity) } else { None }
        }
        One::Sin => {
            if let Around::Zero(minus) = a { return Some(Around::Zero(*minus)); }
            proof { maths::sine_of_zero(); }
            Some(Around::Real(sin_cos_of(&b, bits, Ghost(x)).0))
        }
        One::Cos => Some(Around::Real(sin_cos_of(&b, bits, Ghost(x)).1)),
    }
}

fn add(a: &Around, b: &Around, bits: u64, Ghost(v): Ghost<Value>, Ghost(w): Ghost<Value>) -> (r: Around)
    requires a.hold(v), b.hold(w),
    ensures r.is_good(), r.hold(maths::add(v, w)),
{
    if let (Around::Zero(p), Around::Zero(q)) = (a, b) { return Around::Zero(*p && *q); }
    match (a.bounds(Ghost(v)), b.bounds(Ghost(w))) {
        (Some(x), Some(y)) => {
            let r = x.plus(&y, bits);
            proof { assert(x.hold(maths::plain(v)->Real_0) && y.hold(maths::plain(w)->Real_0)); }
            // A number that is not 0 and its opposite give the positive zero.
            if r.low.is_zero() && r.high.is_zero() && (x.low.is_positive() || x.high.opposite().is_positive()) {
                return Around::Zero(false);
            }
            Around::Real(r)
        }
        (Some(_), None) => b.copy(),
        (None, Some(_)) => a.copy(),
        (None, None) => match (a, b) {
            (Around::Infinity, Around::Infinity) => Around::Infinity,
            (Around::MinusInfinity, Around::MinusInfinity) => Around::MinusInfinity,
            _ => Around::Nan,
        },
    }
}

fn multiply(a: &Around, b: &Around, bits: u64, Ghost(v): Ghost<Value>, Ghost(w): Ghost<Value>) -> (r: Option<Around>)
    requires a.hold(v), b.hold(w),
    ensures r matches Some(c) ==> c.is_good() && c.hold(maths::multiply(v, w)),
{
    if matches!(a, Around::Nan) || matches!(b, Around::Nan) { return Some(Around::Nan); }
    let minus = differ(a.minus(Ghost(v)), b.minus(Ghost(w)));
    let ghost is_minus = maths::has_minus(v) != maths::has_minus(w);
    let ghost (x0, y0) = (maths::plain(v)->Real_0, maths::plain(w)->Real_0);
    let finite = match (a.bounds(Ghost(v)), b.bounds(Ghost(w))) {
        (Some(x), Some(y)) => {
            let r = x.times(&y, bits);
            proof { assert(x.hold(x0) && y.hold(y0)); }
            return Some(signed(r, minus, Ghost(x0 * y0), Ghost(is_minus)));
        }
        (Some(x), None) => is_zero(&x, Ghost(x0)),
        (None, Some(y)) => is_zero(&y, Ghost(y0)),
        (None, None) => Some(false),
    };
    match (finite, minus) {
        (Some(true), _) => Some(Around::Nan),
        (Some(false), Some(minus)) => Some(infinity(!minus)),
        _ => None,
    }
}

/// None also when the sign of the result is the one of a zero whose sign is not known.
fn divide(a: &Around, b: &Around, bits: u64, Ghost(v): Ghost<Value>, Ghost(w): Ghost<Value>) -> (r: Option<Around>)
    requires a.hold(v), b.hold(w), bits < 0x10_0000,
    ensures r matches Some(c) ==> c.is_good() && c.hold(maths::divide(v, w)),
{
    if matches!(a, Around::Nan) || matches!(b, Around::Nan) { return Some(Around::Nan); }
    let minus = differ(a.minus(Ghost(v)), b.minus(Ghost(w)));
    let ghost is_minus = maths::has_minus(v) != maths::has_minus(w);
    let ghost (x0, y0) = (maths::plain(v)->Real_0, maths::plain(w)->Real_0);
    match (a.bounds(Ghost(v)), b.bounds(Ghost(w))) {
        (Some(x), Some(y)) => {
            if let Some(all) = x.over(&y, bits) {
                proof { assert(x.hold(x0) && y.hold(y0)); }
                return Some(signed(all, minus, Ghost(x0 / y0), Ghost(is_minus)));
            }
            match (is_zero(&y, Ghost(y0)), is_zero(&x, Ghost(x0)), minus) {
                (Some(true), Some(true), _) => Some(Around::Nan),
                (Some(true), Some(false), Some(minus)) => Some(infinity(!minus)),
                _ => None,
            }
        }
        (Some(_), None) => Some(signed(Bounds::whole(0), minus, Ghost(0real), Ghost(is_minus))),
        (None, Some(_)) => match minus { Some(minus) => Some(infinity(!minus)), None => None },
        (None, None) => Some(Around::Nan),
    }
}

fn less(a: &Around, b: &Around, Ghost(v): Ghost<Value>, Ghost(w): Ghost<Value>) -> (r: Option<Around>)
    requires a.hold(v), b.hold(w),
    ensures r matches Some(c) ==> c.is_good() && c.hold(maths::less(v, w)),
{
    if let (Some(x), Some(y)) = (a.bounds(Ghost(v)), b.bounds(Ghost(w))) {
        if x.high.is_less(&y.low) { return Some(truth(true)); }
        return if !x.low.is_less(&y.high) { Some(truth(false)) } else { None };
    }
    Some(truth(match (a, b) {
        (Around::Nan, _) | (_, Around::Nan) => false,
        (Around::MinusInfinity, Around::MinusInfinity) => false,
        (Around::MinusInfinity, _) => true,
        (Around::Infinity, Around::Infinity) => false,
        (_, Around::Infinity) => true,
        _ => false,
    }))
}

fn equal(a: &Around, b: &Around, Ghost(v): Ghost<Value>, Ghost(w): Ghost<Value>) -> (r: Option<Around>)
    requires a.hold(v), b.hold(w),
    ensures r matches Some(c) ==> c.is_good() && c.hold(maths::equal(v, w)),
{
    if let (Some(x), Some(y)) = (a.bounds(Ghost(v)), b.bounds(Ghost(w))) {
        if x.high.is_less(&y.low) || y.high.is_less(&x.low) { return Some(truth(false)); }
        // Each one is at least the other, so both are one number.
        return if !x.low.is_less(&y.high) && !y.low.is_less(&x.high) { Some(truth(true)) } else { None };
    }
    Some(truth(match (a, b) {
        (Around::Infinity, Around::Infinity) | (Around::MinusInfinity, Around::MinusInfinity) => true,
        _ => false,
    }))
}

pub fn two(what: Two, a: &Around, b: &Around, bits: u64, Ghost(v): Ghost<Value>, Ghost(w): Ghost<Value>) -> (r: Option<Around>)
    requires a.hold(v), b.hold(w), bits < 0x10_0000,
    ensures r matches Some(c) ==> c.is_good() && c.hold(two_value(what, v, w)),
{
    match what {
        Two::Add => Some(add(a, b, bits, Ghost(v), Ghost(w))),
        Two::Subtract => Some(add(a, &b.opposite(Ghost(w)), bits, Ghost(v), Ghost(maths::opposite(w)))),
        Two::Multiply => multiply(a, b, bits, Ghost(v), Ghost(w)),
        Two::Divide => divide(a, b, bits, Ghost(v), Ghost(w)),
        Two::Less => less(a, b, Ghost(v), Ghost(w)),
        Two::Equal => equal(a, b, Ghost(v), Ghost(w)),
    }
}

pub enum Whole { Is(u64), No, Undecided }

/// Whether it is a whole number that is not negative.
pub fn whole(a: &Around, Ghost(v): Ghost<Value>) -> (r: Whole)
    requires a.hold(v),
    ensures r matches Whole::Is(n) ==> maths::plain(v) == Value::Real(n as real),
{
    let b = match a.bounds(Ghost(v)) { Some(b) => b, None => return Whole::No };
    if b.low.is_less(&b.high) { return Whole::Undecided; }
    let guess = guessed_whole(&b.low);
    let n = Exact::whole(guess);
    if n.is_less(&b.high) || b.low.is_less(&n) { Whole::No } else { Whole::Is(guess) }
}

#[verifier::external_body]
fn guessed_whole(x: &Exact) -> u64 {
    let low = if x.e < 0 { x.m.guessed_halved((-x.e) as u64) } else { x.m.copy() };
    let all = low.digits.iter().take(2).rev().fold(0, |all, &d| all << 32 | d as u64);
    if x.is_negative { 0 } else { all.checked_shl(x.e.clamp(0, 64) as u32).unwrap_or(0) }
}

} // verus!
