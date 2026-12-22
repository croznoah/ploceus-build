//! Gauss–Legendre quadrature. Integrands on analytic faces are smooth (trig polynomials),
//! so a fixed high-order rule over a few sub-intervals is accurate to round-off.

use crate::math::Math;
use std::sync::OnceLock;

/// (nodes, weights) on [-1, 1] for an n-point rule.
pub fn rule(n: usize) -> (Vec<f64>, Vec<f64>) {
    let mut x = vec![0.0; n];
    let mut w = vec![0.0; n];
    for i in 0..n.div_ceil(2) {
        // Initial guess (Tricomi) then Newton on P_n.
        let mut z = (std::f64::consts::PI * (i as f64 + 0.75) / (n as f64 + 0.5)).dcos();
        let mut dp = 0.0;
        for _ in 0..100 {
            let (mut p0, mut p1) = (1.0, z);
            for k in 2..=n {
                let p2 = ((2 * k - 1) as f64 * z * p1 - (k - 1) as f64 * p0) / k as f64;
                p0 = p1;
                p1 = p2;
            }
            let pn = if n == 0 { 1.0 } else if n == 1 { z } else { p1 };
            let pn1 = if n == 1 { 1.0 } else { p0 };
            dp = n as f64 * (z * pn - pn1) / (z * z - 1.0);
            let dz = pn / dp;
            z -= dz;
            if dz.abs() < 1e-16 {
                break;
            }
        }
        x[i] = -z;
        x[n - 1 - i] = z;
        let wi = 2.0 / ((1.0 - z * z) * dp * dp);
        w[i] = wi;
        w[n - 1 - i] = wi;
    }
    (x, w)
}

/// The 20-point rule, computed once.
pub fn rule20() -> &'static (Vec<f64>, Vec<f64>) {
    static R: OnceLock<(Vec<f64>, Vec<f64>)> = OnceLock::new();
    R.get_or_init(|| rule(20))
}

/// The 2-point rule, computed once: exact for polynomials up to degree 3.
pub fn rule2() -> &'static (Vec<f64>, Vec<f64>) {
    static R: OnceLock<(Vec<f64>, Vec<f64>)> = OnceLock::new();
    R.get_or_init(|| rule(2))
}

/// The 4-point rule, computed once: exact for polynomials up to degree 7.
pub fn rule4() -> &'static (Vec<f64>, Vec<f64>) {
    static R: OnceLock<(Vec<f64>, Vec<f64>)> = OnceLock::new();
    R.get_or_init(|| rule(4))
}

/// The 5-point rule, computed once: exact for polynomials up to degree 9.
pub fn rule5() -> &'static (Vec<f64>, Vec<f64>) {
    static R: OnceLock<(Vec<f64>, Vec<f64>)> = OnceLock::new();
    R.get_or_init(|| rule(5))
}

/// The 6-point rule, computed once: exact for polynomials up to degree 11.
pub fn rule6() -> &'static (Vec<f64>, Vec<f64>) {
    static R: OnceLock<(Vec<f64>, Vec<f64>)> = OnceLock::new();
    R.get_or_init(|| rule(6))
}

/// The 8-point rule, computed once: exact for polynomials up to degree 15.
pub fn rule8() -> &'static (Vec<f64>, Vec<f64>) {
    static R: OnceLock<(Vec<f64>, Vec<f64>)> = OnceLock::new();
    R.get_or_init(|| rule(8))
}

/// The 10-point rule, computed once: exact for polynomials up to degree 19.
pub fn rule10() -> &'static (Vec<f64>, Vec<f64>) {
    static R: OnceLock<(Vec<f64>, Vec<f64>)> = OnceLock::new();
    R.get_or_init(|| rule(10))
}

/// Integrate f over [a, b] with the 20-point rule on `pieces` equal sub-intervals.
pub fn integrate(a: f64, b: f64, pieces: usize, mut f: impl FnMut(f64) -> f64) -> f64 {
    let (x, w) = rule20();
    let pieces = pieces.max(1);
    let h = (b - a) / pieces as f64;
    let mut sum = 0.0;
    for k in 0..pieces {
        let lo = a + h * k as f64;
        let mid = lo + h / 2.0;
        for (xi, wi) in x.iter().zip(w) {
            sum += wi * f(mid + xi * h / 2.0);
        }
    }
    sum * h / 2.0
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn integrates_polynomials_and_trig() {
        assert!((integrate(0.0, 1.0, 1, |x| x.powi(7)) - 0.125).abs() < 1e-15);
        assert!((integrate(0.0, std::f64::consts::PI, 2, f64::sin) - 2.0).abs() < 1e-14);
        let (_, w) = rule(20);
        assert!((w.iter().sum::<f64>() - 2.0).abs() < 1e-14);
    }
}
