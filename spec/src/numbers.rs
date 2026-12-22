//! The numbers the references calculate with, and the facts assumed about them.

use vstd::prelude::*;

verus! {

// The two facts assumed without proof. Every proof about softmax rests on them.
pub uninterp spec fn exp(x: real) -> real;
pub axiom fn exp_add(a: real, b: real) ensures exp(a + b) == exp(a) * exp(b);
pub axiom fn exp_pos(a: real) ensures exp(a) > 0real;

pub open spec fn is_root(root: real, of: real) -> bool { root > 0real && root * root == of }

pub open spec fn is_tanh(r: real, x: real) -> bool { r == (exp(x) - exp(-x)) / (exp(x) + exp(-x)) }

/// A type of exact numbers. The proofs hold for any type that keeps this contract.
pub trait Num: Sized + Copy {
    spec fn val(self) -> real;
    fn zero() -> (r: Self) ensures r.val() == 0real;
    fn one() -> (r: Self) ensures r.val() == 1real;
    fn add(self, o: Self) -> (r: Self) ensures r.val() == self.val() + o.val();
    fn sub(self, o: Self) -> (r: Self) ensures r.val() == self.val() - o.val();
    fn mul(self, o: Self) -> (r: Self) ensures r.val() == self.val() * o.val();
    fn div(self, o: Self) -> (r: Self) requires o.val() != 0real ensures r.val() == self.val() / o.val();
    fn exp(self) -> (r: Self) ensures r.val() == exp(self.val());
    fn log(self) -> (r: Self) requires self.val() > 0real ensures exp(r.val()) == self.val();
    fn tanh(self) -> (r: Self) ensures is_tanh(r.val(), self.val());
    fn sqrt(self) -> (r: Self) requires self.val() > 0real ensures is_root(r.val(), self.val());
    fn gt(self, o: Self) -> (r: bool) ensures r == (self.val() > o.val());
}

pub open spec fn vals<N: Num>(s: Seq<N>) -> Seq<real> { Seq::new(s.len(), |i: int| s[i].val()) }
pub open spec fn rows<N: Num>(s: Seq<Vec<N>>) -> Seq<Seq<real>> { Seq::new(s.len(), |i: int| vals(s[i]@)) }

} // verus!

/// `f64` runs the references. It rounds, so it breaks the contract of `Num`,
/// and Verus must never see this implementation.
#[cfg(not(verus_only))]
impl Num for f64 {
    fn zero() -> f64 {
        0.0
    }
    fn one() -> f64 {
        1.0
    }
    fn add(self, o: f64) -> f64 {
        self + o
    }
    fn sub(self, o: f64) -> f64 {
        self - o
    }
    fn mul(self, o: f64) -> f64 {
        self * o
    }
    fn div(self, o: f64) -> f64 {
        self / o
    }
    fn exp(self) -> f64 {
        f64::exp(self)
    }
    fn log(self) -> f64 {
        self.ln()
    }
    fn tanh(self) -> f64 {
        f64::tanh(self)
    }
    fn sqrt(self) -> f64 {
        f64::sqrt(self)
    }
    fn gt(self, o: f64) -> bool {
        self > o
    }
}
