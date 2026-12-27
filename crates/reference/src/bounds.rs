//! Two exact numbers with the right result between them.

use crate::{exact::*, natural::broken};
#[cfg(verus_only)]
use crate::{maths::*, natural::Natural};
use vstd::prelude::*;

verus! {

pub struct Bounds { pub low: Exact, pub high: Exact }

/// What multiplying needs: a product is between the products of the bounds.
proof fn product_is_between(x: real, y: real, a: real, b: real, c: real, d: real, least: real, most: real)
    requires
        a <= x <= b, c <= y <= d,
        least <= a * c <= most, least <= a * d <= most, least <= b * c <= most, least <= b * d <= most,
    ensures least <= x * y <= most,
{
    // Along x, then along y, a product grows or goes down all the way.
    if c >= 0real {
        assert(a * c <= x * c <= b * c) by (nonlinear_arith) requires a <= x, x <= b, c >= 0real;
    } else {
        assert(b * c <= x * c <= a * c) by (nonlinear_arith) requires a <= x, x <= b, c < 0real;
    }
    if d >= 0real {
        assert(a * d <= x * d <= b * d) by (nonlinear_arith) requires a <= x, x <= b, d >= 0real;
    } else {
        assert(b * d <= x * d <= a * d) by (nonlinear_arith) requires a <= x, x <= b, d < 0real;
    }
    if x >= 0real {
        assert(x * c <= x * y <= x * d) by (nonlinear_arith) requires c <= y, y <= d, x >= 0real;
    } else {
        assert(x * d <= x * y <= x * c) by (nonlinear_arith) requires c <= y, y <= d, x < 0real;
    }
}

/// The same for 1 / y, when y keeps one sign.
proof fn inverse_is_between(y: real, c: real, d: real)
    requires c <= y <= d, c > 0real || d < 0real,
    ensures 1real / d <= 1real / y <= 1real / c,
{
    assert(1real / d <= 1real / y && 1real / y <= 1real / c) by (nonlinear_arith)
        requires c <= y, y <= d, c > 0real || d < 0real;
}

proof fn quotient_is_product(x: real, y: real)
    requires y != 0real,
    ensures x / y == x * (1real / y),
{
    assert(x / y == x * (1real / y)) by (nonlinear_arith) requires y != 0real;
}

fn smallest(a: Exact, b: Exact) -> (r: Exact)
    requires a.is_good(), b.is_good(),
    ensures r.is_good(), r.val() <= a.val(), r.val() <= b.val(),
{
    if a.is_less(&b) { a } else { b }
}

fn largest(a: Exact, b: Exact) -> (r: Exact)
    requires a.is_good(), b.is_good(),
    ensures r.is_good(), r.val() >= a.val(), r.val() >= b.val(),
{
    if a.is_less(&b) { b } else { a }
}

/// A few bits under the last one that is kept in a sum of these two.
#[verifier::external_body]
fn largest_top(a: &Bounds, b: &Bounds, bits: u64) -> i64 {
    let top = [&a.low, &a.high, &b.low, &b.high].map(Exact::guessed_top).into_iter().max().unwrap_or(0);
    (top - bits as i64 - 4).max(-0x1000_0000_0000_0000)
}

impl Bounds {
    pub open spec fn is_good(&self) -> bool { self.low.is_good() && self.high.is_good() }
    pub open spec fn hold(&self, x: real) -> bool { self.is_good() && self.low.val() <= x <= self.high.val() }

    pub fn only(x: &Exact) -> (r: Bounds)
        requires x.is_good(),
        ensures r.hold(x.val()), r.low.val() == x.val() == r.high.val(),
    {
        Bounds { low: x.copy(), high: x.copy() }
    }

    pub fn whole(x: u64) -> (r: Bounds)
        ensures r.hold(x as real), r.low.val() == x as real == r.high.val(),
    {
        Bounds { low: Exact::whole(x), high: Exact::whole(x) }
    }

    pub fn copy(&self) -> (r: Bounds)
        requires self.is_good(),
        ensures r.is_good(), r.low.val() == self.low.val(), r.high.val() == self.high.val(),
    {
        Bounds { low: self.low.copy(), high: self.high.copy() }
    }

    /// Keeps about this many bits.
    pub fn rounded(&self, bits: u64) -> (r: Bounds)
        requires self.is_good(),
        ensures r.is_good(), r.low.val() <= self.low.val(), self.high.val() <= r.high.val(),
    {
        Bounds { low: self.low.around(bits).0, high: self.high.around(bits).1 }
    }

    /// Bounds around the numbers of both.
    pub fn either(&self, other: &Bounds) -> (r: Bounds)
        requires self.is_good(), other.is_good(),
        ensures
            r.is_good(),
            forall|x: real| #[trigger] self.hold(x) ==> r.hold(x),
            forall|x: real| #[trigger] other.hold(x) ==> r.hold(x),
    {
        Bounds { low: smallest(self.low.copy(), other.low.copy()), high: largest(self.high.copy(), other.high.copy()) }
    }

    pub fn opposite(&self) -> (r: Bounds)
        requires self.is_good(),
        ensures r.is_good(), forall|x: real| #[trigger] self.hold(x) ==> r.hold(-x),
    {
        Bounds { low: self.high.opposite(), high: self.low.opposite() }
    }

    pub fn moved(&self, k: i64) -> (r: Bounds)
        requires self.is_good(), is_near(k as int),
        ensures r.is_good(), forall|x: real| #[trigger] self.hold(x) ==> r.hold(x * two_to(k as int)),
    {
        let r = Bounds { low: self.low.moved(k), high: self.high.moved(k) };
        proof {
            let t = two_to(k as int);
            two_to_is_positive(k as int);
            assert forall|x: real| #[trigger] self.hold(x) implies r.hold(x * t) by {
                let (a, b) = (self.low.val(), self.high.val());
                assert(a * t <= x * t <= b * t) by (nonlinear_arith) requires a <= x, x <= b, t > 0real;
            }
        }
        r
    }

    pub fn plus(&self, other: &Bounds, bits: u64) -> (r: Bounds)
        requires self.is_good(), other.is_good(),
        ensures r.is_good(), forall|x: real, y: real| #![trigger self.hold(x), other.hold(y)] self.hold(x) && other.hold(y) ==> r.hold(x + y),
    {
        // What is too small to change the bits that are kept is only said to be small.
        let least = largest_top(self, other, bits);
        let (a, b) = (self.low.no_closer(least).0, other.low.no_closer(least).0);
        let (c, d) = (self.high.no_closer(least).1, other.high.no_closer(least).1);
        Bounds { low: a.plus(&b), high: c.plus(&d) }.rounded(bits)
    }

    pub fn times(&self, other: &Bounds, bits: u64) -> (r: Bounds)
        requires self.is_good(), other.is_good(),
        ensures r.is_good(), forall|x: real, y: real| #![trigger self.hold(x), other.hold(y)] self.hold(x) && other.hold(y) ==> r.hold(x * y),
    {
        let (a, b) = (self.low.times(&other.low), self.low.times(&other.high));
        let (c, d) = (self.high.times(&other.low), self.high.times(&other.high));
        let low = smallest(smallest(a.copy(), b.copy()), smallest(c.copy(), d.copy()));
        let high = largest(largest(a, b), largest(c, d));
        let r = Bounds { low, high }.rounded(bits);
        proof {
            assert forall|x: real, y: real| #![trigger self.hold(x), other.hold(y)] self.hold(x) && other.hold(y) implies r.hold(x * y) by {
                product_is_between(x, y, self.low.val(), self.high.val(), other.low.val(), other.high.val(), r.low.val(), r.high.val());
            }
        }
        r
    }

    /// None when `other` can be 0.
    pub fn over(&self, other: &Bounds, bits: u64) -> (r: Option<Bounds>)
        requires self.is_good(), other.is_good(), bits < 0x1_0000_0000,
        ensures
            r matches Some(b) ==> b.is_good() && forall|x: real, y: real| #![trigger self.hold(x), other.hold(y)] self.hold(x) && other.hold(y) ==> y != 0real && b.hold(x / y),
    {
        if !other.low.is_positive() && !other.high.opposite().is_positive() { return None; }
        if other.high.is_zero() || other.low.is_zero() || other.high.is_less(&other.low) { return None; }
        let (a, b) = (self.low.quotient(&other.low, bits), self.low.quotient(&other.high, bits));
        let (c, d) = (self.high.quotient(&other.low, bits), self.high.quotient(&other.high, bits));
        let low = smallest(smallest(a.0, b.0), smallest(c.0, d.0));
        let high = largest(largest(a.1, b.1), largest(c.1, d.1));
        let r = Bounds { low, high }.rounded(bits);
        proof {
            let (p, q) = (other.low.val(), other.high.val());
            assert forall|x: real, y: real| #![trigger self.hold(x), other.hold(y)] self.hold(x) && other.hold(y) implies y != 0real && r.hold(x / y) by {
                inverse_is_between(y, p, q);
                quotient_is_product(x, y);
                quotient_is_product(self.low.val(), p);
                quotient_is_product(self.low.val(), q);
                quotient_is_product(self.high.val(), p);
                quotient_is_product(self.high.val(), q);
                product_is_between(x, 1real / y, self.low.val(), self.high.val(), 1real / q, 1real / p, r.low.val(), r.high.val());
            }
        }
        Some(r)
    }

    /// The larger of the two distances to 0.
    fn most(&self) -> (r: Exact)
        requires self.is_good(),
        ensures r.is_good(), forall|x: real| #[trigger] self.hold(x) ==> far(x, 0real) <= r.val(),
    {
        largest(self.high.copy(), self.low.opposite())
    }

    /// The same bounds, further by twice what `by` can be.
    fn wider(&self, by: &Bounds) -> (r: Bounds)
        requires self.is_good(), by.is_good(),
        ensures r.is_good(), forall|x: real, y: real, z: real| #![trigger self.hold(x), by.hold(z), far(y, x)] self.hold(x) && by.hold(z) && far(y, x) <= 2real * far(z, 0real) ==> r.hold(y),
    {
        let most = by.most();
        let twice = most.plus(&most);
        Bounds { low: self.low.minus(&twice), high: self.high.plus(&twice) }
    }

    fn is_within_one(&self) -> (r: bool)
        requires self.is_good(),
        ensures r ==> forall|x: real| #[trigger] self.hold(x) ==> -1real <= x <= 1real,
    {
        let one = Exact::whole(1);
        !one.is_less(&self.high) && !self.low.is_less(&one.opposite())
    }

    /// How many times it has to be halved to be at most 1, without proof.
    #[verifier::external_body]
    fn guessed_halvings(&self) -> u64 {
        let size = |x: &Exact| x.e.saturating_add(x.m.guessed_bits() as i64);
        size(&self.low).max(size(&self.high)).max(0) as u64
    }

    /// Whether another term would still change a result with this many bits, without proof.
    #[verifier::external_body]
    fn guessed_counts(&self, bits: u64) -> bool {
        let size = |x: &Exact| if x.m.guessed_bits() == 0 { i64::MIN } else { x.e + x.m.guessed_bits() as i64 };
        size(&self.low).max(size(&self.high)) > -(bits as i64) - 32
    }
}

/// exp(x), or sin(x) and cos(x), from their series.
fn series(x: &Bounds, bits: u64, Ghost(of): Ghost<real>) -> (r: (Bounds, Bounds, Bounds))
    requires x.hold(of), -1real <= of <= 1real, bits < 0x1000_0000,
    ensures r.0.hold(exp(of)), r.1.hold(sin(of)), r.2.hold(cos(of)),
{
    let mut one = Bounds::whole(1);
    let (mut all, mut sine, mut cosine) = (Bounds::whole(0), Bounds::whole(0), Bounds::whole(0));
    let mut i: u64 = 0;
    while i < 2 || (i < 100_000 && one.guessed_counts(bits))
        invariant
            i <= 100_000, bits < 0x1000_0000,
            x.hold(of),
            one.hold(term(of, i as nat)),
            all.hold(exp_sum(of, i as nat)),
            sine.hold(turned_sum(of, i as nat, true)),
            cosine.hold(turned_sum(of, i as nat, false)),
        ensures i >= 2,
        decreases 100_000 - i,
    {
        all = all.plus(&one, bits);
        let signed = if i % 4 >= 2 { one.opposite() } else { one.copy() };
        proof {
            assert((i + 1 - 1) as nat == i as nat);
            assert(signed.hold(turned(of, i as nat, i % 2 == 1)));
            assert(turned_sum(of, (i + 1) as nat, true) == turned_sum(of, i as nat, true) + turned(of, i as nat, true));
            assert(turned_sum(of, (i + 1) as nat, false) == turned_sum(of, i as nat, false) + turned(of, i as nat, false));
            assert(turned(of, i as nat, i % 2 != 1) == 0real);
        }
        if i % 2 == 1 {
            sine = sine.plus(&signed, bits);
            assert(sine.hold(turned_sum(of, (i + 1) as nat, true)));
            assert(cosine.hold(turned_sum(of, (i + 1) as nat, false)));
        } else {
            cosine = cosine.plus(&signed, bits);
            assert(cosine.hold(turned_sum(of, (i + 1) as nat, false)));
            assert(sine.hold(turned_sum(of, (i + 1) as nat, true)));
        }
        let by = Bounds::whole(i + 1);
        one = match one.times(x, bits).over(&by, bits) { Some(next) => next, None => broken() };
        i = i + 1;
    }
    proof {
        exp_is_near_its_sum(of, i as nat);
        sin_is_near_its_sum(of, i as nat);
        cos_is_near_its_sum(of, i as nat);
    }
    (all.wider(&one), sine.wider(&one), cosine.wider(&one))
}

/// x halved until it is at most 1, and how many times.
fn halved(x: &Bounds) -> (r: (Bounds, u64))
    requires x.is_good(),
    ensures
        r.1 < 0x1000_0000,
        forall|y: real| #[trigger] x.hold(y) ==> r.0.hold(y * two_to(-(r.1 as int))) && -1real <= y * two_to(-(r.1 as int)) <= 1real,
{
    let k = x.guessed_halvings();
    if k >= 0x1000_0000 { broken(); }
    let y = x.moved(-(k as i64));
    if !y.is_within_one() { broken(); }
    (y, k)
}

proof fn doubled(x: real, k: int)
    ensures 2real * (x * two_to(-k)) == x * two_to(-(k - 1)),
{
    two_to_adds_one(-k);
    assert(-k + 1 == -(k - 1));
    let t = two_to(-k);
    assert(2real * (x * t) == x * (t * 2real)) by (nonlinear_arith);
}

proof fn not_halved(x: real)
    ensures x * two_to(0) == x,
{
    vstd::arithmetic::power2::lemma2_to64();
    assert(x * 1real == x) by (nonlinear_arith);
}

fn near_exp_of(x: &Bounds, bits: u64, Ghost(of): Ghost<real>) -> (r: Bounds)
    requires x.hold(of), bits < 0x100_0000,
    ensures r.hold(exp(of)),
{
    let (y, k) = halved(x);
    // Each doubling loses about one bit.
    let bits = bits + k % 0x100_0000 + 8;
    let mut r = series(&y, bits, Ghost(of * two_to(-(k as int)))).0;
    let mut left = k;
    while left > 0
        invariant r.hold(exp(of * two_to(-(left as int)))),
        decreases left,
    {
        proof {
            exp_doubles(of * two_to(-(left as int)));
            doubled(of, left as int);
        }
        r = r.times(&r, bits);
        left = left - 1;
    }
    proof { not_halved(of); }
    r
}

/// How far from 0 the power of an exponential can be. After it, the result could not be written, because its own
/// power of 2 is held in 64 bits.
pub fn farthest() -> (r: Exact)
    ensures r.is_good(), r.val() == 0x400_0000_0000_0000real,
{
    Exact::whole(0x400_0000_0000_0000)
}

pub fn exp_of(x: &Bounds, bits: u64, Ghost(of): Ghost<real>) -> (r: Bounds)
    requires x.hold(of), bits < 0x100_0000,
    ensures r.hold(exp(of)),
{
    let far = farthest().opposite();
    if !x.low.is_less(&far) { return near_exp_of(x, bits, Ghost(of)); }
    // Only that it is between 0 and the exponential of the farthest number.
    let top = if x.high.is_less(&far) { far } else { x.high.copy() };
    let r = near_exp_of(&Bounds::only(&top), bits, Ghost(top.val()));
    proof {
        exp_is_positive(of);
        if of < top.val() { exp_grows(of, top.val()); }
    }
    Bounds { low: Exact::whole(0), high: r.high }
}

pub fn sin_cos_of(x: &Bounds, bits: u64, Ghost(of): Ghost<real>) -> (r: (Bounds, Bounds))
    requires x.hold(of), bits < 0x100_0000,
    ensures r.0.hold(sin(of)), r.1.hold(cos(of)),
{
    let (y, k) = halved(x);
    // Each doubling loses about two bits.
    let bits = bits + 2 * (k % 0x100_0000) + 8;
    let (_, mut sine, mut cosine) = series(&y, bits, Ghost(of * two_to(-(k as int))));
    let mut left = k;
    let one = Bounds::whole(1);
    while left > 0
        invariant
            one.hold(1real),
            sine.hold(sin(of * two_to(-(left as int)))),
            cosine.hold(cos(of * two_to(-(left as int)))),
        decreases left,
    {
        let two = Bounds::whole(2);
        proof {
            let z = of * two_to(-(left as int));
            sin_doubles(z);
            cos_doubles(z);
            doubled(of, left as int);
            assert(1real - 2real * (sin(z) * sin(z)) == 1real + (-(2real * (sin(z) * sin(z)))));
        }
        let new = two.times(&sine.times(&cosine, bits), bits);
        cosine = one.plus(&two.times(&sine.times(&sine, bits), bits).opposite(), bits);
        sine = new;
        left = left - 1;
    }
    proof { not_halved(of); }
    (sine, cosine)
}

/// A number near log(x), without proof: a first one with the digits of f64, then the method of Newton.
#[verifier::external_body]
fn guessed_log(x: &Exact, bits: u64) -> (r: Exact)
    ensures r.is_good(),
{
    let has = x.m.guessed_bits();
    let top = x.m.guessed_halved(has.saturating_sub(53));
    let top = top.digits.iter().rev().fold(0.0, |all, &d| all * 4294967296.0 + d as f64);
    let e = x.e + has.saturating_sub(53) as i64;
    let first = top.ln() + e as f64 * std::f64::consts::LN_2;
    let mut r = Exact::from_f64(first);
    let mut good = 40;
    while good < bits {
        good *= 2;
        let more = exp_of(&Bounds::only(&r.opposite()), good + 32, Ghost::assume_new()).low;
        r = r.plus(&x.times(&more).minus(&Exact::whole(1))).around(good + 32).0;
    }
    r
}

/// Two numbers around log(x).
fn log_around(x: &Exact, bits: u64) -> (r: (Exact, Exact))
    requires x.is_good(), x.val() > 0real, bits < 0x10_0000,
    ensures r.0.is_good(), r.1.is_good(), r.0.val() <= log(x.val()) <= r.1.val(),
{
    let one = Exact::whole(1);
    if !x.is_less(&one) && !one.is_less(x) {
        proof {
            // exp(0) = exp(0) × exp(0), so it is 1.
            exp_doubles(0real);
            exp_is_positive(0real);
            let e = exp(0real);
            assert(e == 1real) by (nonlinear_arith) requires e == e * e, e > 0real;
            log_undoes_exp(1real);
            if log(1real) < 0real { exp_grows(log(1real), 0real); }
            if log(1real) > 0real { exp_grows(0real, log(1real)); }
        }
        return (Exact::whole(0), Exact::whole(0));
    }
    let guess = guessed_log(x, bits);
    let mut margin = Exact::whole(1).moved(-(bits as i64));
    let mut tries: u64 = 0;
    while tries < 64
        invariant x.is_good(), x.val() > 0real, guess.is_good(), margin.is_good(), bits < 0x10_0000,
        decreases 64 - tries,
    {
        let (low, high) = (guess.minus(&margin), guess.plus(&margin));
        let under = exp_of(&Bounds::only(&low), bits + 32, Ghost(low.val()));
        let over = exp_of(&Bounds::only(&high), bits + 32, Ghost(high.val()));
        if !x.is_less(&under.high) && !over.low.is_less(x) {
            proof {
                let l = log(x.val());
                log_undoes_exp(x.val());
                if l < low.val() { exp_grows(l, low.val()); }
                if l > high.val() { exp_grows(high.val(), l); }
            }
            return (low, high);
        }
        margin = margin.moved(2);
        tries = tries + 1;
    }
    broken()
}

pub fn log_of(x: &Bounds, bits: u64, Ghost(of): Ghost<real>) -> (r: Bounds)
    requires x.hold(of), x.low.val() > 0real, bits < 0x10_0000,
    ensures r.hold(log(of)),
{
    let (low, high) = (log_around(&x.low, bits).0, log_around(&x.high, bits).1);
    proof {
        let (a, b) = (x.low.val(), x.high.val());
        log_undoes_exp(a);
        log_undoes_exp(b);
        log_undoes_exp(of);
        if log(of) < log(a) { exp_grows(log(of), log(a)); }
        if log(b) < log(of) { exp_grows(log(b), log(of)); }
    }
    Bounds { low, high }
}

} // verus!
