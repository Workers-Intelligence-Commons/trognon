//! Whole numbers from 0, without a largest one.

use crate::guess;
#[cfg(verus_only)]
use vstd::arithmetic::power2::*;
use vstd::prelude::*;

verus! {

pub open spec fn base() -> int { 0x1_0000_0000 }

/// 2 to the power 32n.
pub open spec fn weight(n: nat) -> int
    decreases n,
{
    if n == 0 { 1 } else { weight((n - 1) as nat) * base() }
}

/// The number that the first n digits write.
pub open spec fn written(s: Seq<u32>, n: nat) -> int
    decreases n,
{
    if n == 0 { 0 } else { written(s, (n - 1) as nat) + digit(s, n - 1) * weight((n - 1) as nat) }
}

pub open spec fn digit(s: Seq<u32>, i: int) -> int { if 0 <= i < s.len() { s[i] as int } else { 0 } }

/// Digits in base 2³², the smallest first.
pub struct Natural { pub digits: Vec<u32> }

impl View for Natural {
    type V = int;
    open spec fn view(&self) -> int { written(self.digits@, self.digits@.len()) }
}

/// A guess was wrong, so the reference has a mistake and says nothing.
#[verifier::external_body]
pub fn broken() -> !
{
    panic!("the reference made a wrong guess")
}

proof fn weight_is_positive(n: nat)
    ensures weight(n) > 0,
    decreases n,
{
    if n > 0 { weight_is_positive((n - 1) as nat); }
}

proof fn weight_adds(a: nat, b: nat)
    ensures weight(a + b) == weight(a) * weight(b),
    decreases b,
{
    if b > 0 {
        weight_adds(a, (b - 1) as nat);
        assert(a + b - 1 == a + (b - 1));
        assert(weight(a) * (weight((b - 1) as nat) * base()) == weight(a) * weight((b - 1) as nat) * base()) by (nonlinear_arith);
    }
}

proof fn weight_is_pow2(n: nat)
    ensures weight(n) == pow2(32 * n),
    decreases n,
{
    if n == 0 {
        lemma2_to64();
    } else {
        weight_is_pow2((n - 1) as nat);
        lemma2_to64();
        lemma_pow2_adds(32 * (n - 1) as nat, 32);
        assert(32 * (n - 1) as nat + 32 == 32 * n);
    }
}

proof fn written_is_not_negative(s: Seq<u32>, n: nat)
    ensures written(s, n) >= 0,
    decreases n,
{
    if n > 0 {
        written_is_not_negative(s, (n - 1) as nat);
        weight_is_positive((n - 1) as nat);
        assert(digit(s, n - 1) * weight((n - 1) as nat) >= 0) by (nonlinear_arith)
            requires digit(s, n - 1) >= 0, weight((n - 1) as nat) > 0;
    }
}

/// Only the digits count, and what comes after the last one is 0.
proof fn written_agrees(a: Seq<u32>, b: Seq<u32>, n: nat)
    requires forall|i: int| 0 <= i < n ==> digit(a, i) == digit(b, i),
    ensures written(a, n) == written(b, n),
    decreases n,
{
    if n > 0 { written_agrees(a, b, (n - 1) as nat); }
}

proof fn written_stops(s: Seq<u32>, n: nat)
    requires n >= s.len(),
    ensures written(s, n) == written(s, s.len()),
    decreases n,
{
    if n > s.len() {
        written_stops(s, (n - 1) as nat);
        assert(digit(s, n - 1) * weight((n - 1) as nat) == 0) by (nonlinear_arith) requires digit(s, n - 1) == 0;
    }
}

proof fn written_moves(s: Seq<u32>, zeros: nat, all: Seq<u32>, n: nat)
    requires
        forall|i: int| 0 <= i < zeros ==> digit(all, i) == 0,
        forall|i: int| 0 <= i < n ==> digit(all, i + zeros) == digit(s, i),
    ensures written(all, zeros + n) == written(s, n) * weight(zeros),
    decreases zeros + n,
{
    if n > 0 {
        let m = (n - 1) as nat;
        written_moves(s, zeros, all, m);
        assert((zeros + n - 1) as nat == zeros + m);
        weight_adds(zeros, m);
        assert(digit(all, (m + zeros) as int) == digit(s, m as int));
        assert((written(s, m) + digit(s, m as int) * weight(m)) * weight(zeros)
            == written(s, m) * weight(zeros) + digit(s, m as int) * (weight(zeros) * weight(m))) by (nonlinear_arith);
    } else if zeros > 0 {
        let less = (zeros - 1) as nat;
        written_moves(s, less, all, 0);
        assert((zeros + n - 1) as nat == less);
        assert(digit(all, zeros - 1) * weight(less) == 0) by (nonlinear_arith) requires digit(all, zeros - 1) == 0;
        assert(written(s, 0) * weight(zeros) == 0) by (nonlinear_arith) requires written(s, 0) == 0;
        assert(written(s, 0) * weight(less) == 0) by (nonlinear_arith) requires written(s, 0) == 0;
    } else {
        assert(written(s, 0) * weight(zeros) == 0) by (nonlinear_arith) requires written(s, 0) == 0;
    }
}

impl Natural {
    pub proof fn is_not_negative(&self)
        ensures self@ >= 0,
    {
        written_is_not_negative(self.digits@, self.digits@.len());
    }

    pub fn zero() -> (r: Natural)
        ensures r@ == 0,
    {
        Natural { digits: Vec::new() }
    }

    pub fn from(x: u64) -> (r: Natural)
        ensures r@ == x,
    {
        let low = (x % 0x1_0000_0000) as u32;
        let high = (x / 0x1_0000_0000) as u32;
        let mut digits = Vec::new();
        digits.push(low);
        digits.push(high);
        proof {
            reveal_with_fuel(written, 3);
            reveal_with_fuel(weight, 3);
            assert(digits@.len() == 2);
            assert(digit(digits@, 0) == low && digit(digits@, 1) == high);
            assert(weight(0) == 1 && weight(1) == base());
            assert(low * 1 + high * base() == x);
        }
        Natural { digits }
    }

    fn at(&self, i: usize) -> (r: u32)
        ensures r as int == digit(self.digits@, i as int),
    {
        if i < self.digits.len() { self.digits[i] } else { 0 }
    }

    pub fn copy(&self) -> (r: Natural)
        ensures r@ == self@,
    {
        Natural { digits: self.digits.clone() }
    }

    pub fn plus(&self, other: &Natural) -> (r: Natural)
        ensures r@ == self@ + other@,
    {
        let n = if self.digits.len() < other.digits.len() { other.digits.len() } else { self.digits.len() };
        let mut digits: Vec<u32> = Vec::with_capacity(n);
        let mut carry: u64 = 0;
        for i in 0..n
            invariant
                digits@.len() == i,
                carry <= 1,
                written(self.digits@, i as nat) + written(other.digits@, i as nat)
                    == written(digits@, i as nat) + carry * weight(i as nat),
        {
            let all: u64 = self.at(i) as u64 + other.at(i) as u64 + carry;
            let low = (all % 0x1_0000_0000) as u32;
            let ghost old = digits@;
            let ghost had = carry as int;
            digits.push(low);
            carry = all / 0x1_0000_0000;
            proof {
                written_agrees(old, digits@, i as nat);
                let (a, b, w) = (digit(self.digits@, i as int), digit(other.digits@, i as int), weight(i as nat));
                assert(weight((i + 1) as nat) == w * base());
                assert(a + b + had == low + carry * base());
                assert(a * w + b * w + had * w == low * w + carry * (w * base())) by (nonlinear_arith)
                    requires a + b + had == low + carry * base();
            }
        }
        proof {
            written_stops(self.digits@, n as nat);
            written_stops(other.digits@, n as nat);
        }
        if carry > 0 {
            let ghost old = digits@;
            digits.push(carry as u32);
            proof { written_agrees(old, digits@, n as nat); }
        } else {
            assert(carry * weight(n as nat) == 0) by (nonlinear_arith) requires carry == 0;
        }
        Natural { digits }
    }

    /// This number times one digit, with zeros put before.
    fn times_digit(&self, by: u32, zeros: usize) -> (r: Natural)
        ensures r@ == self@ * by * weight(zeros as nat),
    {
        let mut digits: Vec<u32> = Vec::with_capacity(self.digits.len());
        let mut carry: u64 = 0;
        for i in 0..self.digits.len()
            invariant
                digits@.len() == i,
                carry < 0x1_0000_0000,
                written(self.digits@, i as nat) * by == written(digits@, i as nat) + carry * weight(i as nat),
        {
            let x = self.digits[i];
            proof {
                assert(x * by <= 0xffff_ffff * 0xffff_ffff) by (nonlinear_arith)
                    requires 0 <= x <= 0xffff_ffff, 0 <= by <= 0xffff_ffff;
            }
            let all: u64 = x as u64 * by as u64 + carry;
            let low = (all % 0x1_0000_0000) as u32;
            let ghost old = digits@;
            let ghost had = carry as int;
            digits.push(low);
            carry = all / 0x1_0000_0000;
            proof {
                written_agrees(old, digits@, i as nat);
                let w = weight(i as nat);
                let before = written(self.digits@, i as nat);
                assert(x * by + had == low + carry * base());
                assert((before + x * w) * by == before * by + (x * by) * w) by (nonlinear_arith);
                assert((x * by) * w + had * w == low * w + carry * (w * base())) by (nonlinear_arith)
                    requires x * by + had == low + carry * base();
            }
        }
        let ghost old = digits@;
        digits.push(carry as u32);
        proof { written_agrees(old, digits@, old.len()); }
        let mut all: Vec<u32> = Vec::new();
        for i in 0..zeros
            invariant all@.len() == i, forall|k: int| 0 <= k < i ==> all@[k] == 0,
        {
            all.push(0);
        }
        for i in 0..digits.len()
            invariant
                all@.len() == zeros + i,
                forall|k: int| 0 <= k < zeros ==> all@[k] == 0,
                forall|k: int| 0 <= k < i ==> all@[k + zeros] == digits@[k],
        {
            all.push(digits[i]);
        }
        proof { written_moves(digits@, zeros as nat, all@, digits@.len()); }
        Natural { digits: all }
    }

    pub fn times(&self, other: &Natural) -> (r: Natural)
        ensures r@ == self@ * other@,
    {
        let mut all = Natural::zero();
        proof { assert(self@ * 0 == 0); }
        for i in 0..other.digits.len()
            invariant all@ == self@ * written(other.digits@, i as nat),
        {
            let d = other.digits[i];
            let more = self.times_digit(d, i);
            proof {
                let (a, b, w) = (self@, written(other.digits@, i as nat), weight(i as nat));
                assert(a * (b + d * w) == a * b + a * d * w) by (nonlinear_arith);
            }
            all = all.plus(&more);
        }
        all
    }

    pub fn is_same(&self, other: &Natural) -> (r: bool)
        ensures r ==> self@ == other@,
    {
        let n = if self.digits.len() < other.digits.len() { other.digits.len() } else { self.digits.len() };
        for i in 0..n
            invariant forall|k: int| 0 <= k < i ==> digit(self.digits@, k) == digit(other.digits@, k),
        {
            if self.at(i) != other.at(i) { return false; }
        }
        proof {
            written_agrees(self.digits@, other.digits@, n as nat);
            written_stops(self.digits@, n as nat);
            written_stops(other.digits@, n as nat);
        }
        true
    }

    /// 2 to the power k.
    pub fn power_of_two(k: u64) -> (r: Natural)
        ensures r@ == pow2(k as nat),
    {
        let (far, near) = ((k / 32) as usize, (k % 32) as u32);
        if far as u64 != k / 32 { broken(); }
        // It would take more than 512 MB. Whoever asks for it has to compare or round first.
        if k > 0x1_0000_0000 { broken(); }
        let one = Natural::from(1);
        let digit: u32 = 1u32 << near;
        proof {
            lemma2_to64();
            lemma_pow2_strictly_increases(near as nat, 32);
            vstd::bits::lemma_u32_shl_is_mul(1, near);
            weight_is_pow2(far as nat);
            lemma_pow2_adds(near as nat, 32 * far as nat);
            assert(near as nat + 32 * far as nat == k as nat);
        }
        one.times_digit(digit, far)
    }

    #[verifier::external_body]
    pub fn guessed_minus(&self, other: &Natural) -> Natural { Natural { digits: guess::minus(&self.digits, &other.digits) } }
    #[verifier::external_body]
    pub fn guessed_quotient(&self, other: &Natural) -> Natural { Natural { digits: guess::quotient(&self.digits, &other.digits) } }
    #[verifier::external_body]
    pub fn guessed_halved(&self, k: u64) -> Natural { Natural { digits: guess::halved(&self.digits, k) } }
    /// How many bits it has, without proof.
    #[verifier::external_body]
    pub fn guessed_bits(&self) -> u64 { guess::bits(&self.digits) }

    pub fn is_zero(&self) -> (r: bool)
        ensures r == (self@ == 0),
    {
        if self.is_same(&Natural::zero()) { return true; }
        let one = Natural::from(1);
        let less = self.guessed_minus(&one);
        if !less.plus(&one).is_same(self) { broken(); }
        proof { less.is_not_negative(); }
        false
    }

    /// The difference, when `other` is not larger.
    pub fn minus(&self, other: &Natural) -> (r: Option<Natural>)
        ensures match r { Some(d) => d@ == self@ - other@ && d@ >= 0, None => self@ < other@ },
    {
        let d = self.guessed_minus(other);
        if d.plus(other).is_same(self) {
            proof { d.is_not_negative(); }
            return Some(d);
        }
        let d = other.guessed_minus(self);
        if !d.plus(self).is_same(other) || d.is_zero() { broken(); }
        proof { d.is_not_negative(); }
        None
    }
}

} // verus!
