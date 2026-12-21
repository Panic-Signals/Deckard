//! `a * b + c` for the DSP. Fused (`mul_add`, one rounding) unless the `no-fma` feature
//! is on: the Maschine+'s processor (an Atom E3940) has no fused multiply-add, and
//! `mul_add` there runs a software routine many times slower than a multiply and an add.
//! The two differ only in the last bit.

pub trait Madd {
    /// `self * a + b`.
    fn madd(self, a: Self, b: Self) -> Self;
}

impl Madd for f32 {
    #[inline(always)]
    fn madd(self, a: f32, b: f32) -> f32 {
        #[cfg(feature = "no-fma")]
        return self * a + b;
        #[cfg(not(feature = "no-fma"))]
        return self.mul_add(a, b);
    }
}

impl Madd for f64 {
    #[inline(always)]
    fn madd(self, a: f64, b: f64) -> f64 {
        #[cfg(feature = "no-fma")]
        return self * a + b;
        #[cfg(not(feature = "no-fma"))]
        return self.mul_add(a, b);
    }
}

#[cfg(test)]
#[path = "madd_tests.rs"]
mod tests;
