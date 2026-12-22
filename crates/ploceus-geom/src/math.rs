//! Sines, logarithms and the like, the same to the last bit on every system.
//!
//! `f64::sin` and its kin ask the system's own maths library, and those differ in the last
//! bit: glibc, macOS and Windows each round some results their own way. One bit is enough to
//! put a point on the other side of a line it lies on, so a design could be valid on one
//! computer and refused on another. These are worked out by the `libm` crate instead, which is
//! plain arithmetic, and arithmetic (`+ - * / sqrt`) is exact to the bit everywhere.
//!
//! Use `x.dsin()`, not `x.sin()`, in anything a design's result depends on
//! (`tests/one_maths.rs` in this crate looks for the others).

pub trait Math: Sized {
    fn dsin(self) -> Self;
    fn dcos(self) -> Self;
    fn dsin_cos(self) -> (Self, Self);
    fn dtan(self) -> Self;
    fn dasin(self) -> Self;
    fn dacos(self) -> Self;
    fn datan(self) -> Self;
    fn datan2(self, x: Self) -> Self;
    fn dsinh(self) -> Self;
    fn dtanh(self) -> Self;
    fn dexp(self) -> Self;
    fn dln(self) -> Self;
    fn dln_1p(self) -> Self;
    fn dlog2(self) -> Self;
    fn dlog10(self) -> Self;
    fn dpowf(self, n: Self) -> Self;
    fn dhypot(self, y: Self) -> Self;
    fn dcbrt(self) -> Self;
}

impl Math for f64 {
    #[inline]
    fn dsin(self) -> f64 {
        libm::sin(self)
    }
    #[inline]
    fn dcos(self) -> f64 {
        libm::cos(self)
    }
    #[inline]
    fn dsin_cos(self) -> (f64, f64) {
        libm::sincos(self)
    }
    #[inline]
    fn dtan(self) -> f64 {
        libm::tan(self)
    }
    #[inline]
    fn dasin(self) -> f64 {
        libm::asin(self)
    }
    #[inline]
    fn dacos(self) -> f64 {
        libm::acos(self)
    }
    #[inline]
    fn datan(self) -> f64 {
        libm::atan(self)
    }
    #[inline]
    fn datan2(self, x: f64) -> f64 {
        libm::atan2(self, x)
    }
    #[inline]
    fn dsinh(self) -> f64 {
        libm::sinh(self)
    }
    #[inline]
    fn dtanh(self) -> f64 {
        libm::tanh(self)
    }
    #[inline]
    fn dexp(self) -> f64 {
        libm::exp(self)
    }
    #[inline]
    fn dln(self) -> f64 {
        libm::log(self)
    }
    #[inline]
    fn dln_1p(self) -> f64 {
        libm::log1p(self)
    }
    #[inline]
    fn dlog2(self) -> f64 {
        libm::log2(self)
    }
    #[inline]
    fn dlog10(self) -> f64 {
        libm::log10(self)
    }
    #[inline]
    fn dpowf(self, n: f64) -> f64 {
        libm::pow(self, n)
    }
    #[inline]
    fn dhypot(self, y: f64) -> f64 {
        libm::hypot(self, y)
    }
    #[inline]
    fn dcbrt(self) -> f64 {
        libm::cbrt(self)
    }
}
