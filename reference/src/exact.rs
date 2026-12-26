//! Exact numbers of the form ± m × 2ᵉ, where m is a whole number.

use crate::natural::{Natural, broken};
#[cfg(verus_only)]
use vstd::arithmetic::power2::*;
use vstd::prelude::*;

verus! {

/// 2 to the power e, for any whole e.
pub open spec fn two_to(e: int) -> real {
    if e >= 0 { pow2(e as nat) as real } else { 1real / (pow2((-e) as nat) as real) }
}

pub proof fn two_to_is_positive(e: int)
    ensures two_to(e) > 0real,
{
    if e >= 0 {
        lemma_pow2_pos(e as nat);
    } else {
        lemma_pow2_pos((-e) as nat);
        let p = pow2((-e) as nat) as real;
        assert(1real / p > 0real) by (nonlinear_arith) requires p > 0real;
    }
}

pub proof fn two_to_adds_one(e: int)
    ensures two_to(e + 1) == two_to(e) * 2real,
{
    if e >= 0 {
        lemma_pow2_unfold((e + 1) as nat);
        assert(pow2((e + 1) as nat) == 2 * pow2(e as nat));
        real_of_product(2, pow2(e as nat) as int);
        assert(two_to(e + 1) == two_to(e) * 2real);
    } else {
        lemma_pow2_unfold((-e) as nat);
        lemma_pow2_pos((-e - 1) as nat);
        lemma2_to64();
        let q = pow2((-e - 1) as nat) as real;
        real_of_product(2, pow2((-e - 1) as nat) as int);
        assert(pow2((-e) as nat) as real == 2real * q);
        assert(1real / q == (1real / (2real * q)) * 2real) by (nonlinear_arith) requires q > 0real;
        if e == -1 {
            assert(q == 1real);
            assert(two_to(0) == 1real);
            assert(1real / 1real == 1real) by (nonlinear_arith);
            assert(two_to(e + 1) == two_to(e) * 2real);
        } else {
            assert((-(e + 1)) as nat == (-e - 1) as nat);
            assert(two_to(e + 1) == 1real / q);
            assert(two_to(e) == 1real / (2real * q));
        }
    }
}

pub proof fn two_to_adds(a: int, b: nat)
    ensures two_to(a + b) == two_to(a) * two_to(b as int),
    decreases b,
{
    if b == 0 {
        lemma2_to64();
        assert(two_to(0) == 1real);
        assert(two_to(a) * 1real == two_to(a)) by (nonlinear_arith);
    } else {
        two_to_adds(a, (b - 1) as nat);
        two_to_adds_one(a + (b - 1));
        two_to_adds_one(b - 1);
        assert(a + (b - 1) + 1 == a + b);
        let (x, y) = (two_to(a), two_to(b - 1));
        assert((x * y) * 2real == x * (y * 2real)) by (nonlinear_arith);
    }
}

pub proof fn two_to_adds_any(a: int, b: int)
    ensures two_to(a + b) == two_to(a) * two_to(b),
{
    if b >= 0 {
        two_to_adds(a, b as nat);
    } else {
        // 2ᵃ = 2ᵃ⁺ᵇ × 2⁻ᵇ, and 2ᵇ × 2⁻ᵇ = 1.
        two_to_adds(a + b, (-b) as nat);
        two_to_adds(b, (-b) as nat);
        lemma2_to64();
        two_to_is_positive(-b);
        let (all, back, x, y) = (two_to(a + b), two_to(-b), two_to(a), two_to(b));
        assert(x == all * back);
        assert(y * back == 1real);
        assert(x * y == all) by (nonlinear_arith) requires x == all * back, y * back == 1real;
    }
}

pub proof fn two_to_grows(a: int, b: int)
    requires a <= b,
    ensures two_to(a) <= two_to(b),
{
    two_to_adds(a, (b - a) as nat);
    two_to_is_positive(a);
    lemma_pow2_pos((b - a) as nat);
    let (x, y) = (two_to(a), two_to(b - a));
    assert(x <= x * y) by (nonlinear_arith) requires x > 0real, y >= 1real;
}

pub struct Exact { pub is_negative: bool, pub m: Natural, pub e: i64 }

/// Exponents stay far from the largest i64, so that adding a few never goes past it.
pub open spec fn is_near(e: int) -> bool { -0x1000_0000_0000_0000 <= e <= 0x1000_0000_0000_0000 }

fn near(e: i64)
    ensures is_near(e as int),
{
    if e < -0x1000_0000_0000_0000 || e > 0x1000_0000_0000_0000 { broken(); }
}

/// The size of this number, without its sign.
pub open spec fn size(m: int, e: int) -> real { (m as real) * two_to(e) }

/// size(m, e), when e goes down by k and m grows as much.
proof fn size_moves(m: int, e: int, k: nat)
    ensures size(m * pow2(k), e - k) == size(m, e),
{
    two_to_adds(e - k, k);
    let (x, a, b) = (m as real, pow2(k) as real, two_to(e - k));
    assert(e - k + k == e);
    assert((m * pow2(k)) as real == x * a) by { real_of_product(m, pow2(k) as int); }
    assert((x * a) * b == x * (b * a)) by (nonlinear_arith);
}

pub proof fn real_of_product(a: int, b: int)
    ensures (a * b) as real == (a as real) * (b as real),
{
    assert((a * b) as real == (a as real) * (b as real)) by (nonlinear_arith);
}

/// low × b ≤ a × 2ᵏ ≤ high × b, so a / b is between low and high, each one times 2⁻ᵏ.
proof fn quotient_is_right(a: &Exact, b: &Exact, k: nat, low: int, high: int, e: int)
    requires
        b.val() != 0real,
        e == a.e - b.e - k,
        low * b.m@ <= a.m@ * pow2(k) <= high * b.m@,
    ensures ({
        let q = a.val() / b.val();
        if a.is_negative != b.is_negative { -size(high, e) <= q <= -size(low, e) } else { size(low, e) <= q <= size(high, e) }
    }),
{
    let (x, y) = (size(a.m@, a.e as int), size(b.m@, b.e as int));
    a.size_is_not_negative();
    b.size_is_not_negative();
    let less = a.e as int - k as int;
    size_moves(a.m@, a.e as int, k);
    two_to_adds_any(e, b.e as int);
    assert(e + b.e == less);
    two_to_is_positive(less);
    real_of_product(low, b.m@);
    real_of_product(high, b.m@);
    let (l, h, m, t, u) = (low as real, high as real, b.m@ as real, two_to(e), two_to(b.e as int));
    let top = (a.m@ * pow2(k)) as real;
    assert((l * t) * (m * u) == (l * m) * (t * u) && (h * t) * (m * u) == (h * m) * (t * u)) by (nonlinear_arith);
    let s = t * u;
    assert((l * m) * s <= top * s && top * s <= (h * m) * s) by (nonlinear_arith)
        requires l * m <= top, top <= h * m, s > 0real;
    assert((l * t) * y <= x && x <= (h * t) * y);
    let q = x / y;
    assert(l * t <= q && q <= h * t) by (nonlinear_arith)
        requires (l * t) * y <= x, x <= (h * t) * y, y > 0real, q == x / y;
    assert((-x) / y == -q && x / (-y) == -q && (-x) / (-y) == q) by (nonlinear_arith) requires y > 0real, q == x / y;
}

impl Exact {
    pub open spec fn is_good(&self) -> bool { is_near(self.e as int) }

    pub open spec fn val(&self) -> real {
        if self.is_negative { -size(self.m@, self.e as int) } else { size(self.m@, self.e as int) }
    }

    pub fn whole(x: u64) -> (r: Exact)
        ensures r.is_good(), r.val() == x as real,
    {
        proof { lemma2_to64(); assert(x as real * 1real == x as real) by (nonlinear_arith); }
        Exact { is_negative: false, m: Natural::from(x), e: 0 }
    }

    /// Every number of f64 has this form. The tests compare both, because Verus does not see inside f64.
    #[verifier::external_body]
    pub fn from_f64(x: f64) -> (r: Exact)
        ensures r.is_good(),
    {
        assert!(x.is_finite());
        let bits = x.abs().to_bits();
        let (e, m) = ((bits >> 52) as i64, bits & ((1 << 52) - 1));
        let (e, m) = if e == 0 { (-1074, m) } else { (e - 1075, m | 1 << 52) };
        let low = m.trailing_zeros().min(63);
        Exact { is_negative: x < 0.0, m: Natural::from(m >> low), e: if m == 0 { 0 } else { e + low as i64 } }
    }

    /// The nearest f64, or almost. Only to show a number, or to guess.
    #[verifier::external_body]
    pub fn to_f64(&self) -> f64 {
        let less = self.m.guessed_bits().saturating_sub(64);
        let top = self.m.guessed_halved(less);
        let top = top.digits.iter().rev().fold(0.0, |all, &d| all * 4294967296.0 + d as f64);
        // Past these powers, every number of 64 bits is too large or too small for an f64.
        let e = (self.e + less as i64).clamp(-2000, 2000);
        // In two steps, because 2ᵉ alone can be too small for f64 when the number is not.
        let x = top * 2f64.powi((e / 2) as i32) * 2f64.powi((e - e / 2) as i32);
        if self.is_negative { -x } else { x }
    }

    pub fn copy(&self) -> (r: Exact)
        requires self.is_good(),
        ensures r.is_good(), r.val() == self.val(),
    {
        Exact { is_negative: self.is_negative, m: self.m.copy(), e: self.e }
    }

    pub fn opposite(&self) -> (r: Exact)
        requires self.is_good(),
        ensures r.is_good(), r.val() == -self.val(),
    {
        Exact { is_negative: !self.is_negative, m: self.m.copy(), e: self.e }
    }

    /// The same number times 2 to the power k.
    pub fn moved(&self, k: i64) -> (r: Exact)
        requires self.is_good(), is_near(k as int),
        ensures r.is_good(), r.val() == self.val() * two_to(k as int),
    {
        let e = self.e + k;
        near(e);
        proof {
            two_to_adds_any(self.e as int, k as int);
            let (x, a, b) = (self.m@ as real, two_to(self.e as int), two_to(k as int));
            assert(x * (a * b) == (x * a) * b) by (nonlinear_arith);
            assert((-(x * a)) * b == -((x * a) * b)) by (nonlinear_arith);
        }
        Exact { is_negative: self.is_negative, m: self.m.copy(), e }
    }

    /// The m of the same number with a smaller exponent.
    fn m_at(&self, e: i64) -> (r: Natural)
        requires self.is_good(), is_near(e as int), e <= self.e,
        ensures size(r@, e as int) == size(self.m@, self.e as int),
    {
        if e == self.e { return self.m.copy(); }
        if self.m.is_zero() {
            assert(0real * two_to(e as int) == 0real * two_to(self.e as int)) by (nonlinear_arith);
            return self.m.copy();
        }
        let k = (self.e - e) as u64;
        proof { size_moves(self.m@, self.e as int, k as nat); }
        self.m.times(&Natural::power_of_two(k))
    }

    pub fn plus(&self, other: &Exact) -> (r: Exact)
        requires self.is_good(), other.is_good(),
        ensures r.is_good(), r.val() == self.val() + other.val(),
    {
        let e = if self.e < other.e { self.e } else { other.e };
        let (a, b) = (self.m_at(e), other.m_at(e));
        proof {
            let t = two_to(e as int);
            let (x, y) = (a@ as real, b@ as real);
            assert((x + y) * t == x * t + y * t) by (nonlinear_arith);
            assert((x - y) * t == x * t - y * t) by (nonlinear_arith);
            assert((y - x) * t == y * t - x * t) by (nonlinear_arith);
        }
        if self.is_negative == other.is_negative {
            return Exact { is_negative: self.is_negative, m: a.plus(&b), e };
        }
        match a.minus(&b) {
            Some(m) => Exact { is_negative: self.is_negative, m, e },
            None => match b.minus(&a) {
                Some(m) => Exact { is_negative: other.is_negative, m, e },
                None => broken(),
            },
        }
    }

    pub fn minus(&self, other: &Exact) -> (r: Exact)
        requires self.is_good(), other.is_good(),
        ensures r.is_good(), r.val() == self.val() - other.val(),
    {
        self.plus(&other.opposite())
    }

    pub fn times(&self, other: &Exact) -> (r: Exact)
        requires self.is_good(), other.is_good(),
        ensures r.is_good(), r.val() == self.val() * other.val(),
    {
        let e = self.e + other.e;
        near(e);
        proof {
            two_to_adds_any(self.e as int, other.e as int);
            real_of_product(self.m@, other.m@);
            let (x, y, a, b) = (self.m@ as real, other.m@ as real, two_to(self.e as int), two_to(other.e as int));
            assert((x * y) * (a * b) == (x * a) * (y * b)) by (nonlinear_arith);
            let (p, q) = (x * a, y * b);
            assert((-p) * q == -(p * q) && p * (-q) == -(p * q) && (-p) * (-q) == p * q) by (nonlinear_arith);
        }
        Exact { is_negative: self.is_negative != other.is_negative, m: self.m.times(&other.m), e }
    }

    pub fn is_zero(&self) -> (r: bool)
        requires self.is_good(),
        ensures r == (self.val() == 0real),
    {
        proof {
            two_to_is_positive(self.e as int);
            self.m.is_not_negative();
            let (x, t) = (self.m@ as real, two_to(self.e as int));
            assert(x > 0real ==> x * t > 0real) by (nonlinear_arith) requires t > 0real;
            assert(x == 0real ==> x * t == 0real) by (nonlinear_arith);
        }
        self.m.is_zero()
    }

    /// Whether it is larger than 0.
    pub fn is_positive(&self) -> (r: bool)
        requires self.is_good(),
        ensures r == (self.val() > 0real),
    {
        proof { self.size_is_not_negative(); }
        !self.is_negative && !self.is_zero()
    }

    pub proof fn size_is_not_negative(&self)
        ensures size(self.m@, self.e as int) >= 0real,
    {
        two_to_is_positive(self.e as int);
        self.m.is_not_negative();
        let (x, t) = (self.m@ as real, two_to(self.e as int));
        assert(x * t >= 0real) by (nonlinear_arith) requires x >= 0real, t > 0real;
    }

    pub fn is_less(&self, other: &Exact) -> (r: bool)
        requires self.is_good(), other.is_good(),
        ensures r == (self.val() < other.val()),
    {
        // Two numbers that are far from each other are compared without writing what lies between them.
        proof { self.size_is_not_negative(); other.size_is_not_negative(); }
        if self.is_smaller(other) { return !other.is_negative; }
        if other.is_smaller(self) { return self.is_negative; }
        other.minus(self).is_positive()
    }

    /// Whether the place of the first digit is enough to say that this one is closer to 0.
    fn is_smaller(&self, other: &Exact) -> (r: bool)
        requires self.is_good(), other.is_good(),
        ensures r ==> size(self.m@, self.e as int) < size(other.m@, other.e as int),
    {
        if other.m.is_zero() { return false; }
        proof { other.size_is_not_negative(); }
        if self.m.is_zero() {
            proof {
                other.m.is_not_negative();
                two_to_is_positive(other.e as int);
                let (x, t, z) = (other.m@ as real, two_to(other.e as int), two_to(self.e as int));
                assert(0real * z < x * t) by (nonlinear_arith) requires x > 0real, t > 0real;
            }
            return true;
        }
        let (a, b) = (self.m.guessed_bits(), other.m.guessed_bits());
        if a > 0x1000_0000_0000 || b > 0x1000_0000_0000 || b == 0 { return false; }
        if self.e + a as i64 > other.e + b as i64 - 1 { return false; }
        let (above, under) = (Natural::power_of_two(a), Natural::power_of_two(b - 1));
        if self.m.minus(&above).is_some() || other.m.minus(&under).is_none() { return false; }
        proof {
            let (e, f, k, l) = (self.e as int, other.e as int, a as nat, (b - 1) as nat);
            two_to_adds(e, k);
            two_to_adds(f, l);
            two_to_grows(e + k, f + l);
            two_to_is_positive(e);
            two_to_is_positive(f);
            let (x, y, t, u, p, q) = (self.m@ as real, other.m@ as real, two_to(e), two_to(f), pow2(k) as real, pow2(l) as real);
            assert(x * t < p * t) by (nonlinear_arith) requires x < p, t > 0real;
            assert(q * u <= y * u) by (nonlinear_arith) requires q <= y, u > 0real;
            assert(p * t == t * p && q * u == u * q) by (nonlinear_arith);
        }
        true
    }

    /// Where the first digit is. It is a guess.
    #[verifier::external_body]
    pub fn guessed_top(&self) -> i64 {
        if self.m.guessed_bits() == 0 { i64::MIN / 4 } else { self.e + self.m.guessed_bits() as i64 }
    }

    /// Two numbers around this one. They are this one, except when it is closer to 0 than 2 to the power `least`.
    pub fn no_closer(&self, least: i64) -> (r: (Exact, Exact))
        requires self.is_good(),
        ensures r.0.is_good(), r.1.is_good(), r.0.val() <= self.val() <= r.1.val(),
    {
        near(least);
        let (zero, unit) = (Exact::whole(0), Exact { is_negative: false, m: Natural::from(1), e: least });
        proof { self.size_is_not_negative(); }
        if self.m.is_zero() || !self.is_smaller(&unit) { return (self.copy(), self.copy()); }
        if self.is_negative { (unit.opposite(), zero) } else { (zero, unit) }
    }

    /// Two numbers around this one that have about this many bits. They are this one when it is short.
    pub fn around(&self, bits: u64) -> (r: (Exact, Exact))
        requires self.is_good(),
        ensures r.0.is_good(), r.1.is_good(), r.0.val() <= self.val() <= r.1.val(),
    {
        let has = self.m.guessed_bits();
        if has <= bits || has > 0x1000_0000_0000_0000 { return (self.copy(), self.copy()); }
        let k = has - bits;
        let low = self.m.guessed_halved(k);
        let power = Natural::power_of_two(k);
        self.between(low, &power, &self.m, k, self.e, self.is_negative)
    }

    /// low × 2ᵏ and (low + 1) × 2ᵏ are around m, after a check. They are the same when low × 2ᵏ is m.
    fn between(&self, low: Natural, power: &Natural, m: &Natural, k: u64, e: i64, is_negative: bool) -> (r: (Exact, Exact))
        requires
            is_near(e as int), k <= 0x1000_0000_0000_0000, power@ == pow2(k as nat),
        ensures
            r.0.is_good(), r.1.is_good(),
            r.0.val() <= (if is_negative { -size(m@, e as int) } else { size(m@, e as int) }) <= r.1.val(),
    {
        let under = low.times(power);
        let high = if under.is_same(m) { low.copy() } else { low.plus(&Natural::from(1)) };
        if m.minus(&under).is_none() || high.times(power).minus(m).is_none() { broken(); }
        let far = e + k as i64;
        near(far);
        proof {
            size_moves(low@, far as int, k as nat);
            size_moves(high@, far as int, k as nat);
            two_to_is_positive(e as int);
            let t = two_to(e as int);
            let (a, b, c) = ((low@ * pow2(k as nat)) as real, m@ as real, (high@ * pow2(k as nat)) as real);
            assert(a * t <= b * t && b * t <= c * t) by (nonlinear_arith) requires a <= b, b <= c, t > 0real;
        }
        let near_zero = Exact { is_negative, m: low, e: far };
        let far_from_zero = Exact { is_negative, m: high, e: far };
        if is_negative { (far_from_zero, near_zero) } else { (near_zero, far_from_zero) }
    }

    /// Two numbers around this one divided by another. They are the same when the quotient is short.
    pub fn quotient(&self, by: &Exact, bits: u64) -> (r: (Exact, Exact))
        requires self.is_good(), by.is_good(), by.val() != 0real, bits < 0x1_0000_0000,
        ensures r.0.is_good(), r.1.is_good(), r.0.val() <= self.val() / by.val() <= r.1.val(),
    {
        let (has, takes) = (self.m.guessed_bits(), by.m.guessed_bits());
        if has > 0x100_0000_0000 || takes > 0x100_0000_0000 { broken(); }
        let k = if has >= takes + bits { 0 } else { takes + bits - has };
        let power = Natural::power_of_two(k);
        let top = self.m.times(&power);
        let low = top.guessed_quotient(&by.m);
        let e = self.e - by.e;
        near(e);
        let e = e - k as i64;
        near(e);
        let is_negative = self.is_negative != by.is_negative;
        let under = low.times(&by.m);
        let is_exact = under.is_same(&top);
        let high = if is_exact { low.copy() } else { low.plus(&Natural::from(1)) };
        if top.minus(&under).is_none() || high.times(&by.m).minus(&top).is_none() { broken(); }
        proof { quotient_is_right(self, by, k as nat, low@, high@, e as int); }
        let near_zero = Exact { is_negative, m: low, e };
        let far_from_zero = Exact { is_negative, m: high, e };
        if is_negative { (far_from_zero, near_zero) } else { (near_zero, far_from_zero) }
    }

    /// The largest whole number that is not larger.
    pub fn floor(&self) -> (r: Exact)
        requires self.is_good(),
        ensures r.is_good(), is_floor(r.val(), self.val()),
    {
        if self.e >= 0 {
            proof {
                real_of_product(self.m@, pow2(self.e as nat) as int);
                is_whole_of(self.val(), if self.is_negative { -(self.m@ * pow2(self.e as nat)) } else { self.m@ * pow2(self.e as nat) });
            }
            return self.copy();
        }
        let k = (-self.e) as u64;
        let power = Natural::power_of_two(k);
        let low = self.m.guessed_halved(k);
        let under = low.times(&power);
        let one_more = low.plus(&Natural::from(1));
        let over = one_more.times(&power);
        let is_exact = match self.m.minus(&under) { Some(left) => left.is_zero(), None => broken() };
        if self.m.minus(&over).is_some() { broken(); }
        proof {
            // low × 2ᵏ ≤ m < (low + 1) × 2ᵏ, and 2ᵏ × 2ᵉ = 1.
            size_moves(low@, 0, k as nat);
            size_moves(one_more@, 0, k as nat);
            lemma2_to64();
            two_to_is_positive(self.e as int);
            let t = two_to(self.e as int);
            let (a, b, c) = ((low@ * pow2(k as nat)) as real, self.m@ as real, (one_more@ * pow2(k as nat)) as real);
            assert(a * t <= b * t && b * t < c * t) by (nonlinear_arith) requires a <= b, b < c, t > 0real;
            assert(!is_exact ==> a * t < b * t) by (nonlinear_arith) requires !is_exact ==> a < b, t > 0real;
            assert(size(low@, 0) == low@ as real) by (nonlinear_arith) requires size(low@, 0) == (low@ as real) * 1real;
            assert(size(one_more@, 0) == one_more@ as real) by (nonlinear_arith) requires size(one_more@, 0) == (one_more@ as real) * 1real;
            is_whole_of(low@ as real, low@);
            is_whole_of(-(low@ as real), -low@);
            is_whole_of(-(one_more@ as real), -one_more@);
        }
        if self.is_negative && !is_exact {
            Exact { is_negative: true, m: one_more, e: 0 }
        } else {
            Exact { is_negative: self.is_negative, m: low, e: 0 }
        }
    }
}

pub open spec fn as_real(n: int) -> real { n as real }

pub open spec fn is_whole(x: real) -> bool { exists|n: int| x == #[trigger] as_real(n) }

proof fn is_whole_of(x: real, n: int)
    requires x == n as real,
    ensures is_whole(x),
{
    assert(x == as_real(n));
}

pub open spec fn is_floor(f: real, x: real) -> bool { is_whole(f) && f <= x < f + 1real }

} // verus!
