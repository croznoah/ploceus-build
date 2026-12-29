//! B-spline and NURBS curves and surfaces (The NURBS Book's algorithms).
//!
//! Splines carry what has no closed form: intersection curves found by marching (fitted
//! within a tolerance stored with them), sweeps along free paths, lofts and spline outlines.
//! Analytic geometry stays analytic; a spline is never used where a plane, cylinder, cone,
//! sphere or torus would do.
//!
//! A closed curve has the parameter domain [0, 2pi] and wraps around, like a circle, so the
//! code that handles periodic curves handles it unchanged.

use crate::math::Math;
use crate::basis::Basis;
use crate::fingerprint::Fingerprint;
use crate::frame::{Frame, Mirror};
use crate::vec::{Vec2, Vec3, v3};
use std::f64::consts::TAU;
use std::sync::Arc;
use std::ops::{Add, Mul, Sub};

pub trait Pt: Copy + Add<Output = Self> + Sub<Output = Self> + Mul<f64, Output = Self> + Default {}
impl Pt for Vec2 {}
impl Pt for Vec3 {}

pub const MAX_DEG: usize = 7;


/// The span i with knots[i] <= t < knots[i + 1], kept inside [p, n - 1] (n control points).
pub fn find_span(p: usize, knots: &[f64], n: usize, t: f64) -> usize {
    if t >= knots[n] {
        // The last non-empty span.
        let mut i = n - 1;
        while i > p && knots[i] >= knots[n] {
            i -= 1;
        }
        return i;
    }
    if t <= knots[p] {
        let mut i = p;
        while i + 1 < n && knots[i + 1] <= knots[p] {
            i += 1;
        }
        return i;
    }
    let (mut lo, mut hi) = (p, n);
    let mut mid = (lo + hi) / 2;
    while t < knots[mid] || t >= knots[mid + 1] {
        if t < knots[mid] {
            hi = mid;
        } else {
            lo = mid;
        }
        mid = (lo + hi) / 2;
    }
    mid
}

/// Basis functions and their derivatives up to order `nd` (<= 2) at t in span `i`:
/// ders[k][j] is the k-th derivative of N_{i-p+j}.
pub fn ders_basis(i: usize, t: f64, p: usize, nd: usize, knots: &[f64]) -> [[f64; MAX_DEG + 1]; 3] {
    // The same steps with the degree and order known when compiled (fully unrolled).
    macro_rules! by_order {
        ($p:literal) => {
            match nd {
                0 => ders_basis_n::<$p, 0>(i, t, knots),
                1 => ders_basis_n::<$p, 1>(i, t, knots),
                _ => ders_basis_n::<$p, 2>(i, t, knots),
            }
        };
    }
    match p {
        1 => by_order!(1),
        2 => by_order!(2),
        3 => by_order!(3),
        4 => by_order!(4),
        5 => by_order!(5),
        _ => ders_basis_any(i, t, p, nd, knots),
    }
}

#[inline(always)]
fn ders_basis_n<const P: usize, const ND: usize>(i: usize, t: f64, knots: &[f64]) -> [[f64; MAX_DEG + 1]; 3] {
    // The same arithmetic as `ders_basis_any` (to the bit), without its full tables: the
    // functions of the two degrees below are kept as the recurrence passes them.
    let k = &knots[i + 1 - P..i + P + 1]; // k[P - j] = knots[i + 1 - j], k[P - 1 + j] = knots[i + j]
    let left = |j: usize| t - k[P - j];
    let right = |j: usize| k[P - 1 + j] - t;
    let over = |x: f64, d: f64| if d != 0.0 { x / d } else { 0.0 };
    let mut n = [0.0; MAX_DEG + 1];
    let (mut n1, mut n2) = ([0.0; MAX_DEG + 1], [0.0; MAX_DEG + 1]);
    n[0] = 1.0;
    for j in 1..=P {
        if ND >= 2 && j + 1 == P {
            n2 = n;
        }
        if ND >= 1 && j == P {
            n1 = n;
        }
        let mut saved = 0.0;
        for r in 0..j {
            let temp = over(n[r], right(r + 1) + left(j - r));
            n[r] = saved + right(r + 1) * temp;
            saved = left(j - r) * temp;
        }
        n[j] = saved;
    }
    let mut ders = [[0.0; MAX_DEG + 1]; 3];
    ders[0] = n;
    if ND == 0 {
        return ders;
    }
    for r in 0..=P {
        let a0 = if r >= 1 { over(1.0, right(r) + left(P + 1 - r)) } else { 0.0 };
        let a1 = if r < P { over(-1.0, right(r + 1) + left(P - r)) } else { 0.0 };
        let mut d = 0.0;
        if r >= 1 {
            d = a0 * n1[r - 1];
        }
        if r < P {
            d += a1 * n1[r];
        }
        ders[1][r] = d * P as f64;
        if ND >= 2 && P >= 2 {
            // Widths of the degree below's spans.
            let w = |q: usize| right(q + 1) + left(P - 1 - q);
            let mut d = 0.0;
            if r >= 2 {
                d = over(a0, w(r - 2)) * n2[r - 2];
            }
            if r >= 1 && r < P {
                d += over(a1 - a0, w(r - 1)) * n2[r - 1];
            }
            if r + 2 <= P {
                d += over(-a1, w(r)) * n2[r];
            }
            ders[2][r] = d * (P as f64 * (P - 1) as f64);
        }
    }
    ders
}
fn ders_basis_any(i: usize, t: f64, p: usize, nd: usize, knots: &[f64]) -> [[f64; MAX_DEG + 1]; 3] {
    let mut ndu = [[0.0; MAX_DEG + 1]; MAX_DEG + 1];
    let mut left = [0.0; MAX_DEG + 1];
    let mut right = [0.0; MAX_DEG + 1];
    ndu[0][0] = 1.0;
    for j in 1..=p {
        left[j] = t - knots[i + 1 - j];
        right[j] = knots[i + j] - t;
        let mut saved = 0.0;
        for r in 0..j {
            ndu[j][r] = right[r + 1] + left[j - r];
            let temp = if ndu[j][r] != 0.0 { ndu[r][j - 1] / ndu[j][r] } else { 0.0 };
            ndu[r][j] = saved + right[r + 1] * temp;
            saved = left[j - r] * temp;
        }
        ndu[j][j] = saved;
    }
    let mut ders = [[0.0; MAX_DEG + 1]; 3];
    for j in 0..=p {
        ders[0][j] = ndu[j][p];
    }
    let nd = nd.min(p).min(2);
    let mut a = [[0.0; MAX_DEG + 1]; 2];
    for r in 0..=p {
        let (mut s1, mut s2) = (0usize, 1usize);
        a[0][0] = 1.0;
        for k in 1..=nd {
            let mut d = 0.0;
            let rk = r as isize - k as isize;
            let pk = p - k;
            if r >= k {
                let rk = rk as usize;
                a[s2][0] = if ndu[pk + 1][rk] != 0.0 { a[s1][0] / ndu[pk + 1][rk] } else { 0.0 };
                d = a[s2][0] * ndu[rk][pk];
            }
            let j1 = if rk >= -1 { 1 } else { (-rk) as usize };
            let j2 = if r as isize - 1 <= pk as isize { k - 1 } else { p - r };
            for j in j1..=j2 {
                let idx = (rk + j as isize) as usize;
                a[s2][j] = if ndu[pk + 1][idx] != 0.0 { (a[s1][j] - a[s1][j - 1]) / ndu[pk + 1][idx] } else { 0.0 };
                d += a[s2][j] * ndu[idx][pk];
            }
            if r <= pk {
                a[s2][k] = if ndu[pk + 1][r] != 0.0 { -a[s1][k - 1] / ndu[pk + 1][r] } else { 0.0 };
                d += a[s2][k] * ndu[r][pk];
            }
            ders[k][r] = d;
            std::mem::swap(&mut s1, &mut s2);
        }
    }
    let mut f = p as f64;
    for k in 1..=nd {
        for j in 0..=p {
            ders[k][j] *= f;
        }
        f *= (p - k) as f64;
    }
    ders
}

/// Point, first and second derivative of a (rational, if `w` is not empty) B-spline curve.
pub fn curve_derivs<P: Pt>(p: usize, knots: &[f64], ctrl: &[P], w: &[f64], t: f64) -> [P; 3] {
    let n = ctrl.len();
    let span = find_span(p, knots, n, t);
    let d = ders_basis(span, t, p, 2, knots);
    combine(p, span, &d, ctrl, w)
}

/// The point and derivatives the basis functions `d` of span `span` give.
#[inline(always)]
fn combine<P: Pt>(p: usize, span: usize, d: &crate::basis::Ders, ctrl: &[P], w: &[f64]) -> [P; 3] {
    let mut a = [P::default(); 3];
    let mut ws = [0.0; 3];
    for j in 0..=p {
        let i = span - p + j;
        let wi = if w.is_empty() { 1.0 } else { w[i] };
        for k in 0..3 {
            a[k] = a[k] + ctrl[i] * (d[k][j] * wi);
            ws[k] += d[k][j] * wi;
        }
    }
    if w.is_empty() {
        return a;
    }
    let c0 = a[0] * (1.0 / ws[0]);
    let c1 = (a[1] - c0 * ws[1]) * (1.0 / ws[0]);
    let c2 = (a[2] - c1 * (2.0 * ws[1]) - c0 * ws[2]) * (1.0 / ws[0]);
    [c0, c1, c2]
}

/// A clamped knot vector for `n` control points of degree `p` with the given interior knots.
pub fn clamped_knots(p: usize, t0: f64, t1: f64, interior: &[f64]) -> Vec<f64> {
    let mut k = vec![t0; p + 1];
    k.extend_from_slice(interior);
    k.extend(std::iter::repeat_n(t1, p + 1));
    k
}

// ---------------------------------------------------------------------------------------
// Curves

#[derive(Clone, Debug, PartialEq)]
pub struct SplineCurve {
    pub degree: usize,
    pub knots: Vec<f64>,
    pub ctrl: Vec<Vec3>,
    /// Empty for a polynomial curve.
    pub weights: Vec<f64>,
    /// Closed: domain [0, 2pi], wrapping round.
    pub closed: bool,
    /// How far the curve may be from the exact geometry it stands for (0: exact).
    pub tol: f64,
    /// (t, point) a few per span: seeds for projection, cheap bounds.
    samples: Vec<(f64, Vec3)>,
    /// Balls round runs of `LUMP` samples: (centre, radius, longest step from a sample of it
    /// to a neighbour). A nearest-point search looks only into those near enough.
    lumps: Vec<(Vec3, f64, f64)>,
    /// Balls round runs of `HEAP` lumps, and all in them, where there are many: (centre,
    /// radius, longest step). What is too far off is passed over a heap at a time.
    heaps: Vec<(Vec3, f64, f64)>,
    hulls: Hulls,
    basis: Basis,
    fp: FpCache,
}

type Box3 = (Vec3, Vec3);

/// The boxes of a curve's control points, `RUN` spans to a box, and the boxes of `HEAP` of
/// those: found when first asked for (derived data, excluded from equality). None where a
/// weight is not positive: the curve may then leave them.
#[derive(Clone, Default)]
struct Hulls(std::sync::OnceLock<Option<(Vec<Box3>, Vec<Box3>)>>);

impl PartialEq for Hulls {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}
impl std::fmt::Debug for Hulls {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Hulls")
    }
}

const LUMP: usize = 12;
const HEAP: usize = 24;
/// Up to this many lumps are looked through one by one.
const FEW: usize = 64;

fn lumps(samples: &[(f64, Vec3)]) -> Vec<(Vec3, f64, f64)> {
    let step = |i: usize, j: usize| samples[i].1.distance(samples[j].1);
    (0..samples.len())
        .step_by(LUMP)
        .map(|from| {
            let to = (from + LUMP).min(samples.len());
            let (lo, hi) = samples[from..to].iter().fold((samples[from].1, samples[from].1), |(l, h), s| (l.min(s.1), h.max(s.1)));
            let c = (lo + hi) * 0.5;
            let r = samples[from..to].iter().map(|s| s.1.distance(c)).fold(0.0, f64::max);
            let widest = (from..to).map(|k| step(k, k.saturating_sub(1)).max(step(k, (k + 1).min(samples.len() - 1)))).fold(0.0, f64::max);
            // (A hair wider, for round-off here and where the curve is moved.)
            (c, r * (1.0 + 1e-9) + 1e-9, widest * (1.0 + 1e-9) + 1e-9)
        })
        .collect()
}

fn heaps(lumps: &[(Vec3, f64, f64)]) -> Vec<(Vec3, f64, f64)> {
    if lumps.len() <= FEW {
        return Vec::new();
    }
    lumps
        .chunks(HEAP)
        .map(|l| {
            let (lo, hi) = l.iter().fold((l[0].0, l[0].0), |(lo, hi), x| (lo.min(x.0), hi.max(x.0)));
            let c = (lo + hi) * 0.5;
            let r = l.iter().map(|x| x.0.distance(c) + x.1).fold(0.0, f64::max);
            (c, r * (1.0 + 1e-9) + 1e-9, l.iter().map(|x| x.2).fold(0.0, f64::max))
        })
        .collect()
}

impl SplineCurve {
    pub fn new(degree: usize, knots: Vec<f64>, ctrl: Vec<Vec3>, weights: Vec<f64>, closed: bool, tol: f64) -> SplineCurve {
        assert!(degree >= 1 && degree <= MAX_DEG, "spline degree {degree}");
        assert_eq!(knots.len(), ctrl.len() + degree + 1, "knot count");
        assert!(weights.is_empty() || weights.len() == ctrl.len());
        let basis = Basis::new(degree, &knots, ctrl.len());
        let mut c = SplineCurve { degree, knots, ctrl, weights, closed, tol, samples: Vec::new(), lumps: Vec::new(), heaps: Vec::new(), hulls: Hulls::default(), basis, fp: FpCache::default() };
        if closed {
            let (a, b) = c.domain();
            assert!(a.abs() < 1e-12 && (b - TAU).abs() < 1e-9, "a closed spline runs over [0, 2pi]");
        }
        let spans = c.spans();
        let mut s = Vec::with_capacity(spans.len() * 4 + 1);
        for &(a, b) in &spans {
            let k = 4 * c.degree.max(1);
            for j in 0..k {
                let t = a + (b - a) * j as f64 / k as f64;
                s.push((t, c.eval_raw(t)));
            }
        }
        let (_, b) = c.domain();
        s.push((b, c.eval_raw(b)));
        c.lumps = lumps(&s);
        c.heaps = heaps(&c.lumps);
        c.samples = s;
        c
    }

    /// A chain of cubic Hermite pieces through `pts` with derivatives `ders` at parameters
    /// `params` (increasing). Closed when the last point repeats the first; the parameters
    /// are then mapped onto [0, 2pi] (and the derivatives scaled to match).
    pub fn hermite(params: &[f64], pts: &[Vec3], ders: &[Vec3], closed: bool, tol: f64) -> SplineCurve {
        let n = pts.len();
        assert!(n >= 2 && params.len() == n && ders.len() == n);
        let (t0, t1) = (params[0], params[n - 1]);
        let (map, scale) = if closed { (TAU / (t1 - t0), (t1 - t0) / TAU) } else { (1.0, 1.0) };
        let ts: Vec<f64> = params.iter().map(|t| if closed { (t - t0) * map } else { *t }).collect();
        let ds: Vec<Vec3> = ders.iter().map(|d| *d * scale).collect();
        let mut ctrl = Vec::with_capacity(2 * n);
        ctrl.push(pts[0]);
        let mut interior = Vec::with_capacity(2 * n);
        for i in 0..n - 1 {
            let h = ts[i + 1] - ts[i];
            ctrl.push(pts[i] + ds[i] * (h / 3.0));
            ctrl.push(pts[i + 1] - ds[i + 1] * (h / 3.0));
            if i + 1 < n - 1 {
                interior.push(ts[i + 1]);
                interior.push(ts[i + 1]);
            }
        }
        ctrl.push(pts[n - 1]);
        let knots = clamped_knots(3, ts[0], ts[n - 1], &interior);
        SplineCurve::new(3, knots, ctrl, Vec::new(), closed, tol)
    }

    /// The smooth (C2) cubic through `pts`: closed (periodic) or open with natural ends.
    /// Parameters by chord length (a closed one then mapped onto [0, 2pi]).
    pub fn interpolate(pts: &[Vec3], closed: bool) -> SplineCurve {
        let mut pts: Vec<Vec3> = pts.to_vec();
        if closed && pts.len() > 2 && pts[0].distance(pts[pts.len() - 1]) < 1e-9 {
            pts.pop();
        }
        let n = pts.len();
        let m = if closed { n } else { n - 1 }; // number of pieces
        let p = |i: usize| pts[i % n];
        let h: Vec<f64> = (0..m).map(|i| p(i + 1).distance(p(i)).max(1e-12)).collect();
        let ders = c2_derivatives(&pts, &h, closed);
        let mut params = vec![0.0];
        for i in 0..m {
            params.push(params[i] + h[i]);
        }
        let mut all: Vec<Vec3> = (0..=m).map(p).collect();
        let mut ds: Vec<Vec3> = (0..=m).map(|i| ders[i % n]).collect();
        if !closed {
            all.truncate(n);
            ds.truncate(n);
        }
        SplineCurve::hermite(&params, &all, &ds, closed, 0.0)
    }

    pub fn domain(&self) -> (f64, f64) {
        (self.knots[self.degree], self.knots[self.ctrl.len()])
    }

    /// Non-empty knot spans.
    pub fn spans(&self) -> Vec<(f64, f64)> {
        let (a, b) = self.domain();
        let mut out = Vec::new();
        let mut prev = a;
        for &k in &self.knots[self.degree + 1..self.ctrl.len()] {
            if k > prev && k < b {
                out.push((prev, k));
                prev = k;
            }
        }
        out.push((prev, b));
        out
    }

    /// Distinct knots strictly inside (t0, t1) (unwrapped for a closed curve).
    pub fn breaks(&self, t0: f64, t1: f64) -> Vec<f64> {
        let (lo, hi) = if t0 < t1 { (t0, t1) } else { (t1, t0) };
        let mut ks: Vec<f64> = self.spans().iter().map(|s| s.0).collect();
        ks.push(self.domain().1);
        let mut out = Vec::new();
        let shifts: &[f64] = if self.closed { &[-2.0, -1.0, 0.0, 1.0, 2.0] } else { &[0.0] };
        for &s in shifts {
            for &k in &ks {
                let t = k + s * TAU;
                if t > lo + 1e-12 && t < hi - 1e-12 {
                    out.push(t);
                }
            }
        }
        out.sort_by(f64::total_cmp);
        out.dedup_by(|a, b| (*a - *b).abs() < 1e-12);
        out
    }

    fn wrap(&self, t: f64) -> f64 {
        if self.closed { t.rem_euclid(TAU) } else { t }
    }

    fn eval_raw(&self, t: f64) -> Vec3 {
        // As `curve_derivs(…)[0]`, without the derivatives.
        let p = self.degree;
        let (span, d) = self.basis.at::<0>(t, &self.knots);
        let d = d[0];
        let (mut a, mut w) = (Vec3::ZERO, 0.0);
        for (j, dj) in d.iter().enumerate().take(p + 1) {
            let i = span - p + j;
            let wi = if self.weights.is_empty() { 1.0 } else { self.weights[i] };
            a = a + self.ctrl[i] * (dj * wi);
            w += dj * wi;
        }
        if self.weights.is_empty() { a } else { a * (1.0 / w) }
    }

    pub fn eval(&self, t: f64) -> Vec3 {
        self.eval_raw(self.wrap(t))
    }
    pub fn derivs(&self, t: f64) -> [Vec3; 3] {
        let (span, d) = self.basis.at::<2>(self.wrap(t), &self.knots);
        combine(self.degree, span, &d, &self.ctrl, &self.weights)
    }
    /// Position and first derivative `(C(t), C'(t))` without computing 2nd derivatives.
    pub fn derivs1(&self, t: f64) -> (Vec3, Vec3) {
        let p = self.degree;
        let (span, d) = self.basis.at::<1>(self.wrap(t), &self.knots);
        let (d0, d1) = (&d[0], &d[1]);
        if self.weights.is_empty() {
            let (mut a0, mut a1) = (Vec3::ZERO, Vec3::ZERO);
            for j in 0..=p {
                let c = self.ctrl[span - p + j];
                a0 = a0 + c * d0[j];
                a1 = a1 + c * d1[j];
            }
            return (a0, a1);
        }
        let (mut a0, mut a1) = (Vec3::ZERO, Vec3::ZERO);
        let (mut w0, mut w1) = (0.0, 0.0);
        for j in 0..=p {
            let i = span - p + j;
            let wi = self.weights[i];
            let c = self.ctrl[i];
            let f0 = wi * d0[j];
            let f1 = wi * d1[j];
            a0 = a0 + c * f0;
            a1 = a1 + c * f1;
            w0 += f0;
            w1 += f1;
        }
        let iw = 1.0 / w0;
        let c0 = a0 * iw;
        (c0, (a1 - c0 * w1) * iw)
    }
    pub fn deriv(&self, t: f64) -> Vec3 {
        self.derivs1(t).1
    }

    /// Parameter of the closest point (in [0, 2pi) for a closed curve).
    pub fn project(&self, p: Vec3) -> f64 {
        // Best few samples, each polished by Newton on (C - p) . C' = 0.
        let mut best: [(f64, usize); 3] = [(f64::INFINITY, 0); 3];
        let mut best_n = 0usize;
        // (A full ball has at least three samples, so the nearest three lie no farther than
        // its far side.)
        let n = self.samples.len();
        let nl = self.lumps.len();
        // How far off each lump is: kept where they are few, else found again for the near ones.
        let mut kept = [0.0f64; FEW];
        if nl <= FEW {
            self.lumps.iter().zip(&mut kept).for_each(|(l, a)| *a = l.0.distance(p));
        }
        let away = |i: usize| if nl <= FEW { kept[i] } else { self.lumps[i].0.distance(p) };
        // The lumps in heaps that may hold one nearer (but for its size and its step) than `x`.
        let near = |x: f64, step: f64| {
            let runs = self.heaps.len().max(1);
            (0..runs).filter(move |&h| self.heaps.get(h).is_none_or(|g| g.0.distance(p) - g.1 - step * g.2 <= x)).flat_map(move |h| if self.heaps.is_empty() { 0..nl } else { h * HEAP..((h + 1) * HEAP).min(nl) })
        };
        let full = n / LUMP;
        // (The far side of a heap whose first lump is full is no nearer than that lump's.)
        let mut reach = self.heaps.iter().enumerate().filter(|(h, _)| h * HEAP < full).map(|(_, g)| g.0.distance(p) + g.1).fold(f64::INFINITY, f64::min);
        for i in near(reach, 0.0) {
            if i < full {
                reach = reach.min(away(i) + self.lumps[i].1);
            }
        }
        for i in near(reach, 0.0) {
            if away(i) - self.lumps[i].1 > reach {
                continue;
            }
            for k in i * LUMP..((i + 1) * LUMP).min(n) {
                let d = self.samples[k].1.distance(p);
                if best_n < 3 || d < best[2].0 {
                    let mut pos = best_n.min(2);
                    if best_n < 3 {
                        best_n += 1;
                    }
                    while pos > 0 && d < best[pos - 1].0 {
                        best[pos] = best[pos - 1];
                        pos -= 1;
                    }
                    best[pos] = (d, k);
                }
            }
        }
        let (a, b) = self.domain();
        let mut out = (f64::INFINITY, self.samples[0].0);
        for &(_, k) in &best[..best_n] {
            let t = self.newton_project(p, self.samples[k].0, a, b);
            let d = self.eval(t).distance(p);
            if d < out.0 {
                out = (d, t);
            }
        }
        // Not on the curve: the nearest samples may all lie on another part of it. Every
        // sample nearer than its neighbours that could still lead closer starts a search too.
        if out.0 > 1e-6 {
            for i in near(out.0, 1.0) {
                let l = &self.lumps[i];
                if away(i) - l.1 - l.2 >= out.0 {
                    continue;
                }
                for k in i * LUMP..((i + 1) * LUMP).min(n) {
                    let q = self.samples[k].1;
                    let d = q.distance(p);
                    let (ql, qr) = (self.samples[k.saturating_sub(1)].1, self.samples[(k + 1).min(n - 1)].1);
                    if ql.distance(p) < d || qr.distance(p) < d || d - q.distance(ql).max(q.distance(qr)) >= out.0 || best[..best_n].iter().any(|x| x.1 == k) {
                        continue;
                    }
                    let t = self.newton_project(p, self.samples[k].0, a, b);
                    let e = self.eval(t).distance(p);
                    if e < out.0 {
                        out = (e, t);
                    }
                }
            }
        }
        let t = out.1;
        if self.closed { t.rem_euclid(TAU) } else { t }
    }

    fn newton_project(&self, p: Vec3, mut t: f64, a: f64, b: f64) -> f64 {
        for _ in 0..30 {
            let [c, d1, d2] = self.derivs(t);
            let r = c - p;
            let f = r.dot(d1);
            let df = d1.dot(d1) + r.dot(d2);
            if df.abs() < 1e-300 {
                break;
            }
            let mut step = -f / df;
            if df <= 0.0 {
                // Not a minimum here: move along the descent direction a little.
                step = -f.signum() * (b - a) * 1e-3;
            }
            let lim = (b - a) * 0.25;
            step = step.clamp(-lim, lim);
            let mut nt = t + step;
            if !self.closed {
                nt = nt.clamp(a, b);
            }
            if (nt - t).abs() < 1e-15 * (1.0 + t.abs()) {
                t = nt;
                break;
            }
            t = nt;
        }
        t
    }

    pub fn length(&self, t0: f64, t1: f64) -> f64 {
        let mut cuts = vec![t0.min(t1)];
        cuts.extend(self.breaks(t0, t1));
        cuts.push(t0.max(t1));
        let mut len = 0.0;
        for w in cuts.windows(2) {
            len += crate::gauss::integrate(w[0], w[1], 1, |t| self.deriv(t).length());
        }
        len
    }

    /// Axis-aligned bounds over [t0, t1]: samples, then each extreme polished.
    /// For positive-weight splines, each knot span lies inside the convex hull of its
    /// `degree + 1` active control points, so spans whose hull cannot exceed the current
    /// bound along `(axis, sign)` need not be densely sampled.
    pub fn bounds(&self, t0: f64, t1: f64) -> (Vec3, Vec3) {
        let mut cuts = vec![t0];
        cuts.extend(self.breaks(t0, t1));
        cuts.push(t1);
        let pos_weights = self.weights.is_empty() || self.weights.iter().all(|&w| w > 0.0);
        if pos_weights && cuts.len() >= 2 {
            let d = self.degree;
            let nc = self.ctrl.len();
            let mut lo = Vec3 { x: f64::INFINITY, y: f64::INFINITY, z: f64::INFINITY };
            let mut hi = Vec3 { x: f64::NEG_INFINITY, y: f64::NEG_INFINITY, z: f64::NEG_INFINITY };
            for &t in &cuts {
                let p = self.eval(t);
                lo = lo.min(p);
                hi = hi.max(p);
            }
            // Control-point bounding box for each span in `cuts.windows(2)`.
            let mut span_hulls: Vec<(Vec3, Vec3)> = Vec::with_capacity(cuts.len() - 1);
            for w in cuts.windows(2) {
                let mid = self.wrap(0.5 * (w[0] + w[1]));
                let s = find_span(d, &self.knots, nc, mid);
                let mut slo = self.ctrl[s - d];
                let mut shi = slo;
                for &c in &self.ctrl[s - d + 1..=s] {
                    slo = slo.min(c);
                    shi = shi.max(c);
                }
                span_hulls.push((slo, shi));
            }
            const G: f64 = 0.618_033_988_749_894_9;
            for axis in 0..3 {
                for sign in [1.0, -1.0] {
                    let mut best_val = if sign > 0.0 { hi[axis] } else { -lo[axis] };
                    let mut best_bracket: Option<(f64, f64)> = None;
                    for (si, w) in cuts.windows(2).enumerate() {
                        let (slo, shi) = span_hulls[si];
                        let hull_max = if sign > 0.0 { shi[axis] } else { -slo[axis] };
                        if hull_max <= best_val + 1e-12 {
                            continue;
                        }
                        let (s0, s1) = (w[0], w[1]);
                        let dt = (s1 - s0) / 8.0;
                        let mut span_best_j = 0usize;
                        let mut span_best_v = f64::NEG_INFINITY;
                        for j in 0..=8 {
                            let t = if j == 0 { s0 } else if j == 8 { s1 } else { s0 + dt * j as f64 };
                            let p = self.eval(t);
                            lo = lo.min(p);
                            hi = hi.max(p);
                            let v = sign * p[axis];
                            if v > span_best_v {
                                span_best_v = v;
                                span_best_j = j;
                            }
                        }
                        let cur_best = if sign > 0.0 { hi[axis] } else { -lo[axis] };
                        if cur_best > best_val {
                            best_val = cur_best;
                        }
                        // Only need to polish if this span's hull can beat the updated bound.
                        if hull_max > best_val + 1e-12 && span_best_v >= best_val - 1e-12 {
                            let a = if span_best_j == 0 { s0 } else { s0 + dt * (span_best_j - 1) as f64 };
                            let b = if span_best_j == 8 { s1 } else { s0 + dt * (span_best_j + 1) as f64 };
                            best_bracket = Some((a, b));
                        } else if hull_max > best_val + 1e-12 {
                            let a = if span_best_j == 0 { s0 } else { s0 + dt * (span_best_j - 1) as f64 };
                            let b = if span_best_j == 8 { s1 } else { s0 + dt * (span_best_j + 1) as f64 };
                            // Polish this candidate span too in case the interior peak beats `best_val`.
                            let (mut pa, mut pb) = (a, b);
                            let f = |t: f64| sign * self.eval(t)[axis];
                            let (mut c, mut d) = (pb - G * (pb - pa), pa + G * (pb - pa));
                            let (mut fc, mut fd) = (f(c), f(d));
                            for _ in 0..40 {
                                if fc < fd {
                                    pa = c;
                                    c = d;
                                    fc = fd;
                                    d = pa + G * (pb - pa);
                                    fd = f(d);
                                } else {
                                    pb = d;
                                    d = c;
                                    fd = fc;
                                    c = pb - G * (pb - pa);
                                    fc = f(c);
                                }
                            }
                            let p = self.eval((pa + pb) / 2.0);
                            lo = lo.min(p);
                            hi = hi.max(p);
                            best_val = if sign > 0.0 { hi[axis] } else { -lo[axis] };
                        }
                    }
                    if let Some((mut a, mut b)) = best_bracket {
                        let f = |t: f64| sign * self.eval(t)[axis];
                        let (mut c, mut d) = (b - G * (b - a), a + G * (b - a));
                        let (mut fc, mut fd) = (f(c), f(d));
                        for _ in 0..40 {
                            if fc < fd {
                                a = c;
                                c = d;
                                fc = fd;
                                d = a + G * (b - a);
                                fd = f(d);
                            } else {
                                b = d;
                                d = c;
                                fd = fc;
                                c = b - G * (b - a);
                                fc = f(c);
                            }
                        }
                        let p = self.eval((a + b) / 2.0);
                        lo = lo.min(p);
                        hi = hi.max(p);
                    }
                }
            }
            return (lo, hi);
        }
        let mut ts: Vec<f64> = vec![t0];
        for w in cuts.windows(2) {
            for j in 1..=8 {
                ts.push(w[0] + (w[1] - w[0]) * j as f64 / 8.0);
            }
        }
        let ps: Vec<Vec3> = ts.iter().map(|&t| self.eval(t)).collect();
        let (mut lo, mut hi) = (ps[0], ps[0]);
        for &p in &ps {
            lo = lo.min(p);
            hi = hi.max(p);
        }
        for axis in 0..3 {
            for sign in [1.0, -1.0] {
                let k = (0..ps.len()).max_by(|&i, &j| (sign * ps[i][axis]).total_cmp(&(sign * ps[j][axis]))).unwrap();
                let (mut a, mut b) = (ts[k.saturating_sub(1)], ts[(k + 1).min(ts.len() - 1)]);
                const G: f64 = 0.618_033_988_749_894_9;
                let f = |t: f64| sign * self.eval(t)[axis];
                let (mut c, mut d) = (b - G * (b - a), a + G * (b - a));
                let (mut fc, mut fd) = (f(c), f(d));
                for _ in 0..40 {
                    if fc < fd {
                        a = c;
                        c = d;
                        fc = fd;
                        d = a + G * (b - a);
                        fd = f(d);
                    } else {
                        b = d;
                        d = c;
                        fd = fc;
                        c = b - G * (b - a);
                        fc = f(c);
                    }
                }
                let p = self.eval((a + b) / 2.0);
                lo = lo.min(p);
                hi = hi.max(p);
            }
        }
        (lo, hi)
    }

    /// A cheap box round the whole curve: its control points (which contain it).
    pub fn hull_box(&self) -> (Vec3, Vec3) {
        let (mut lo, mut hi) = (self.ctrl[0], self.ctrl[0]);
        for &p in &self.ctrl {
            lo = lo.min(p);
            hi = hi.max(p);
        }
        (lo, hi)
    }

    /// Is every point of the curve certain to be farther than `d` from `p`? Each span lies in
    /// the box of its control points; they are tried a few spans at a time.
    pub fn clear_of(&self, p: Vec3, d: f64) -> bool {
        const RUN: usize = 8;
        let hulls = self.hulls.0.get_or_init(|| {
            if self.weights.iter().any(|&w| w <= 0.0) {
                return None;
            }
            let runs: Vec<Box3> = (0..self.ctrl.len() - self.degree)
                .step_by(RUN)
                .map(|i| {
                    let q = &self.ctrl[i..(i + RUN + self.degree).min(self.ctrl.len())];
                    q.iter().fold((q[0], q[0]), |(l, h), &c| (l.min(c), h.max(c)))
                })
                .collect();
            let all = runs.chunks(HEAP).map(|b| b.iter().fold(b[0], |(l, h), x| (l.min(x.0), h.max(x.1)))).collect();
            Some((runs, all))
        });
        let Some((runs, all)) = hulls else {
            return false;
        };
        let d = d * (1.0 + 1e-9) + 1e-12 * (1.0 + p.length());
        let off = |&(lo, hi): &Box3| (lo - p).max(p - hi).max(Vec3::ZERO).length() > d;
        all.iter().zip(runs.chunks(HEAP)).all(|(a, b)| off(a) || b.iter().all(off))
    }

    /// A box holding the curve over [t0, t1]: the control points of the spans there. `None`
    /// where the range runs past the domain (round a closed curve's seam).
    pub fn hull_box_over(&self, t0: f64, t1: f64) -> Option<(Vec3, Vec3)> {
        let ((a, b), (lo, hi)) = (self.domain(), (t0.min(t1), t0.max(t1)));
        if !(lo >= a && hi <= b) {
            return None;
        }
        let (p, n) = (self.degree, self.ctrl.len());
        let (i, j) = (find_span(p, &self.knots, n, lo), find_span(p, &self.knots, n, hi));
        let pts = &self.ctrl[i - p..=j];
        Some(pts.iter().fold((pts[0], pts[0]), |(l, h), &q| (l.min(q), h.max(q))))
    }

    /// Parameters splitting [t0, t1] so chords stay within `chord_tol` and turn at most `max_angle`.
    pub fn segment_params(&self, t0: f64, t1: f64, chord_tol: f64, max_angle: f64) -> Vec<f64> {
        let mut cuts = vec![t0];
        cuts.extend(self.breaks(t0, t1));
        cuts.push(t1);
        // Segments each span wants (fractional), then even steps in that measure: a
        // marched curve's many short spans need not each start a sample.
        let mut want = Vec::with_capacity(cuts.len());
        for w in cuts.windows(2) {
            // Curvature bound on the span from a few samples.
            let mut kmax: f64 = 0.0;
            let mut speed: f64 = 0.0;
            for j in 0..=4 {
                let t = w[0] + (w[1] - w[0]) * j as f64 / 4.0;
                let [_, d1, d2] = self.derivs(t);
                let s = d1.length().max(1e-300);
                kmax = kmax.max(d1.cross(d2).length() / (s * s * s));
                speed = speed.max(s);
            }
            let len = speed * (w[1] - w[0]).abs();
            let by_chord = if kmax * chord_tol > 1e-300 { 2.0 * (2.0 * chord_tol / kmax).sqrt() } else { f64::INFINITY };
            let by_angle = if kmax > 1e-300 { max_angle / kmax } else { f64::INFINITY };
            let step = by_chord.min(by_angle).max(1e-4);
            want.push((len / step).min(512.0));
        }
        let total: f64 = want.iter().sum();
        let n = (total.ceil() as usize).clamp(1, 4096);
        let per = total / n as f64;
        let mut out = vec![t0];
        let (mut acc, mut k) = (0.0, 1);
        for (i, w) in cuts.windows(2).enumerate() {
            let next = acc + want[i];
            while k < n && (k as f64 * per) <= next {
                let f = if want[i] > 0.0 { (k as f64 * per - acc) / want[i] } else { 1.0 };
                out.push(w[0] + (w[1] - w[0]) * f.clamp(0.0, 1.0));
                k += 1;
            }
            acc = next;
        }
        out.push(t1);
        out.dedup_by(|a, b| (*a - *b).abs() <= 1e-15);
        out
    }

    pub fn transformed(&self, f: impl Fn(Vec3) -> Vec3) -> SplineCurve {
        SplineCurve::new(self.degree, self.knots.clone(), self.ctrl.iter().map(|&p| f(p)).collect(), self.weights.clone(), self.closed, self.tol)
    }
    /// The same curve placed by `fr`: control points and samples moved with it (a curve's
    /// points move with its control points under any affine map), not sampled again.
    pub fn placed(&self, fr: &Frame) -> SplineCurve {
        SplineCurve {
            degree: self.degree,
            knots: self.knots.clone(),
            ctrl: self.ctrl.iter().map(|&p| fr.to_world(p)).collect(),
            weights: self.weights.clone(),
            closed: self.closed,
            tol: self.tol,
            samples: self.samples.iter().map(|&(t, p)| (t, fr.to_world(p))).collect(),
            lumps: self.lumps.iter().map(|&(c, r, step)| (fr.to_world(c), r, step)).collect(),
            heaps: self.heaps.iter().map(|&(c, r, step)| (fr.to_world(c), r, step)).collect(),
            hulls: Hulls::default(),
            basis: self.basis.clone(),
            fp: FpCache::default(),
        }
    }
    pub fn mirrored(&self, m: &Mirror) -> SplineCurve {
        self.transformed(|p| m.point(p))
    }

    /// The same curve as one of degree `p` (at least its own), exactly.
    pub fn raised(&self, p: usize) -> Option<SplineCurve> {
        let q = self.degree;
        if q == p {
            return Some(self.clone());
        }
        if p < q || p > MAX_DEG || self.closed {
            return None;
        }
        let w = |i: usize| if self.weights.is_empty() { 1.0 } else { self.weights[i] };
        let mut pts: Vec<[f64; 4]> = self.ctrl.iter().enumerate().map(|(i, c)| [c.x * w(i), c.y * w(i), c.z * w(i), w(i)]).collect();
        let mut knots = self.knots.clone();
        // Bezier pieces, each raised.
        let spans = self.spans();
        for s in &spans[1..] {
            for _ in knots.iter().filter(|&&x| x == s.0).count()..q {
                insert_knot(q, &mut knots, &mut pts, s.0);
            }
        }
        if pts.len() != spans.len() * q + 1 {
            return None;
        }
        let mut out = vec![pts[0]];
        for i in 0..spans.len() {
            let mut piece = pts[i * q..=(i + 1) * q].to_vec();
            for n in q..p {
                let m = (n + 1) as f64;
                piece = (0..=n + 1)
                    .map(|j| {
                        let a = j as f64 / m;
                        let (lo, hi) = (piece[j.saturating_sub(1)], piece[j.min(n)]);
                        [0, 1, 2, 3].map(|c| if j == 0 { hi[c] } else if j == n + 1 { lo[c] } else { lo[c] * a + hi[c] * (1.0 - a) })
                    })
                    .collect();
            }
            out.extend_from_slice(&piece[1..]);
        }
        let inner: Vec<f64> = spans[1..].iter().flat_map(|s| std::iter::repeat_n(s.0, p)).collect();
        let (a, z) = self.domain();
        let ctrl = out.iter().map(|h| Vec3 { x: h[0] / h[3], y: h[1] / h[3], z: h[2] / h[3] }).collect();
        let weights = if self.weights.is_empty() { Vec::new() } else { out.iter().map(|h| h[3]).collect() };
        Some(SplineCurve::new(p, clamped_knots(p, a, z, &inner), ctrl, weights, false, self.tol))
    }

    /// This curve from `a` to `z` only, with the same parameters.
    pub fn part(&self, a: f64, z: f64) -> Option<SplineCurve> {
        let (p, (d0, d1)) = (self.degree, self.domain());
        if self.closed || !(a < z) || a < d0 || z > d1 {
            return None;
        }
        let w = |i: usize| if self.weights.is_empty() { 1.0 } else { self.weights[i] };
        let mut pts: Vec<[f64; 4]> = self.ctrl.iter().enumerate().map(|(i, c)| [c.x * w(i), c.y * w(i), c.z * w(i), w(i)]).collect();
        let mut knots = self.knots.clone();
        // A knot a hair off a cut is the cut (an edge's end found again a few ulps off the knot
        // it was made at): the span between them would have no derivative to speak of.
        let hair = 1e-10 * (d1 - d0);
        for t in [a, z] {
            if t > d0 + hair && t < d1 - hair {
                knots.iter_mut().filter(|x| (**x - t).abs() <= hair).for_each(|x| *x = t);
            }
        }
        for t in [a, z] {
            if t > d0 && t < d1 {
                for _ in knots.iter().filter(|&&x| x == t).count()..p {
                    insert_knot(p, &mut knots, &mut pts, t);
                }
            }
        }
        // The first point of the piece from `a`, and the last of the one up to `z`.
        let i = knots.iter().rposition(|&x| x == a)? - p;
        let j = knots.iter().position(|&x| x == z)? - 1;
        let inner: Vec<f64> = knots.iter().copied().filter(|&x| x > a && x < z).collect();
        let pts = &pts[i..=j];
        let ctrl = pts.iter().map(|h| Vec3 { x: h[0] / h[3], y: h[1] / h[3], z: h[2] / h[3] }).collect::<Vec<_>>();
        if ctrl.len() != inner.len() + p + 1 {
            return None;
        }
        let weights = if self.weights.is_empty() { Vec::new() } else { pts.iter().map(|h| h[3]).collect() };
        Some(SplineCurve::new(p, clamped_knots(p, a, z, &inner), ctrl, weights, false, self.tol))
    }

    /// This curve and then `next`, which starts where it ends (parameter and point), as one.
    pub fn joined(&self, next: &SplineCurve) -> Option<SplineCurve> {
        let p = self.degree.max(next.degree);
        let (a, z) = (self.raised(p)?, next.raised(p)?);
        let clamped = |c: &SplineCurve| c.knots[0] == c.knots[p] && c.knots[c.knots.len() - 1] == c.knots[c.knots.len() - 1 - p];
        if a.closed || z.closed || !clamped(&a) || !clamped(&z) || (a.domain().1 - z.domain().0).abs() > 1e-12 * (1.0 + a.domain().1.abs()) {
            return None;
        }
        let mut knots = a.knots[..a.knots.len() - 1].to_vec();
        knots.extend_from_slice(&z.knots[p + 1..]);
        let mut ctrl = a.ctrl.clone();
        ctrl.extend_from_slice(&z.ctrl[1..]);
        let weights = if a.weights.is_empty() && z.weights.is_empty() {
            Vec::new()
        } else {
            let of = |c: &SplineCurve| if c.weights.is_empty() { vec![1.0; c.ctrl.len()] } else { c.weights.clone() };
            let (wa, wz) = (of(&a), of(&z));
            let k = wa[wa.len() - 1] / wz[0];
            wa.iter().copied().chain(wz[1..].iter().map(|w| w * k)).collect()
        };
        Some(SplineCurve::new(p, knots, ctrl, weights, false, a.tol.max(z.tol)))
    }

    /// The same curve run backwards: t -> a + b - t on its domain [a, b].
    pub fn reversed(&self) -> SplineCurve {
        let (a, b) = self.domain();
        let knots: Vec<f64> = self.knots.iter().rev().map(|k| a + b - k).collect();
        let ctrl: Vec<Vec3> = self.ctrl.iter().rev().copied().collect();
        let weights: Vec<f64> = self.weights.iter().rev().copied().collect();
        SplineCurve::new(self.degree, knots, ctrl, weights, self.closed, self.tol)
    }
}

/// Derivatives at the nodes of the C2 cubic through `pts` with piece lengths `h`.
pub fn c2_derivatives(pts: &[Vec3], h: &[f64], closed: bool) -> Vec<Vec3> {
    let n = pts.len();
    let p = |i: usize| pts[i % n];
    // Rows: a D_{i-1} + b D_i + c D_{i+1} = r.
    let mut rows: Vec<(f64, f64, f64, Vec3)> = Vec::with_capacity(n);
    for i in 0..n {
        if !closed && i == 0 {
            rows.push((0.0, 2.0, 1.0, (p(1) - p(0)) * (3.0 / h[0])));
            continue;
        }
        if !closed && i == n - 1 {
            rows.push((1.0, 2.0, 0.0, (p(n - 1) - p(n - 2)) * (3.0 / h[n - 2])));
            continue;
        }
        let (hp, hn) = if closed { (h[(i + n - 1) % n], h[i % n]) } else { (h[i - 1], h[i]) };
        let prev = p(i + n - 1);
        let r = ((p(i) - prev) * (hn / hp) + (p(i + 1) - p(i)) * (hp / hn)) * 3.0;
        rows.push((hn, 2.0 * (hp + hn), hp, r));
    }
    // Dense solve (outlines and paths have tens of points), one coordinate at a time.
    let mut out = vec![Vec3::ZERO; n];
    for axis in 0..3 {
        let mut a = vec![vec![0.0; n]; n];
        let mut r = vec![0.0; n];
        for i in 0..n {
            let (lo, mid, hi, rhs) = rows[i];
            a[i][i] += mid;
            if closed || i > 0 {
                a[i][(i + n - 1) % n] += lo;
            }
            if closed || i + 1 < n {
                a[i][(i + 1) % n] += hi;
            }
            r[i] = rhs[axis];
        }
        let x = solve_dense(a, r);
        for i in 0..n {
            match axis {
                0 => out[i].x = x[i],
                1 => out[i].y = x[i],
                _ => out[i].z = x[i],
            }
        }
    }
    out
}

/// Gaussian elimination with partial pivoting.
pub fn solve_dense(mut a: Vec<Vec<f64>>, mut b: Vec<f64>) -> Vec<f64> {
    let n = b.len();
    for c in 0..n {
        let piv = (c..n).max_by(|&i, &j| a[i][c].abs().total_cmp(&a[j][c].abs())).unwrap();
        a.swap(c, piv);
        b.swap(c, piv);
        let d = a[c][c];
        if d.abs() < 1e-300 {
            continue;
        }
        for r in c + 1..n {
            let f = a[r][c] / d;
            if f == 0.0 {
                continue;
            }
            for k in c..n {
                a[r][k] -= f * a[c][k];
            }
            b[r] -= f * b[c];
        }
    }
    let mut x = vec![0.0; n];
    for r in (0..n).rev() {
        let mut s = b[r];
        for k in r + 1..n {
            s -= a[r][k] * x[k];
        }
        x[r] = if a[r][r].abs() > 1e-300 { s / a[r][r] } else { 0.0 };
    }
    x
}

// ---------------------------------------------------------------------------------------
// Surfaces

/// A tensor-product (rational, if `weights` is not empty) B-spline surface. Control points
/// are stored row by row: ctrl[i * nv + j] is P_ij (i along u, j along v).
#[derive(Clone, Debug, PartialEq)]
pub struct SplineSurface {
    pub du: usize,
    pub dv: usize,
    pub ku: Vec<f64>,
    pub kv: Vec<f64>,
    pub nu: usize,
    pub nv: usize,
    pub ctrl: Vec<Vec3>,
    pub weights: Vec<f64>,
    /// Periodic in u with period (domain length): the surface closes on itself across u.
    pub closed_u: bool,
    pub closed_v: bool,
    pub tol: f64,
    /// Sample grid (u, v, point), for projection seeds and ray tests.
    grid: Vec<(f64, f64, Vec3)>,
    /// Per grid sample, the farthest of its neighbours (mm): how far the surface it stands
    /// for may lie from it; and the most of these.
    reach: Vec<f64>,
    reach_most: f64,
    gnu: usize,
    gnv: usize,
    /// Blocks of BLOCK x BLOCK grid samples: (centre, radius, first i, first j). A large
    /// grid (a fitted sweep) is searched block by block, nearest first.
    blocks: Vec<(Vec3, f64, usize, usize)>,
    /// The surface this one carries on past its edges (`extended`): the same surface, with
    /// the same parameters, over a larger domain.
    pub base: Option<Arc<SplineSurface>>,
    /// Results of `project`, by the point's bits.
    memo: ProjMemo,
    speeds: EdgeSpeeds,
    cells: Cells,
    pub(crate) bu: Basis,
    pub(crate) bv: Basis,
    fp: FpCache,
    block_tree: BlockTree,
    edge_accel: EdgeAccel,
    flat: FlatMemo,
}

/// Whether the surface is flat, once asked. Not part of its value: a clone starts empty (its
/// control points may be moved) and equality ignores it.
#[derive(Default)]
struct FlatMemo(std::sync::OnceLock<bool>);

impl Clone for FlatMemo {
    fn clone(&self) -> Self {
        FlatMemo::default()
    }
}

impl PartialEq for FlatMemo {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

impl std::fmt::Debug for FlatMemo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("FlatMemo")
    }
}

/// `project` is a pure function of the surface and the point, and the same points come back
/// many times (a face's pcurves are sampled at the same parameters by every test that needs
/// its outline), so its answers are kept. Not part of the surface's value: a clone starts
/// empty and equality ignores it.
#[derive(Default)]
struct ProjMemo([std::sync::Mutex<ProjMap>; PROJ_SHARDS]);

type ProjMap = std::collections::HashMap<[u64; 3], Vec2, std::hash::BuildHasherDefault<BitsHasher>>;

/// Separately locked parts (by the point's bits), so threads projecting onto one surface
/// seldom wait for each other.
const PROJ_SHARDS: usize = 8;

/// Entries kept per part before it starts over (about 40 bytes each).
const PROJ_MEMO_MAX: usize = 1 << 14;

impl ProjMemo {
    fn shard(&self, k: &[u64; 3]) -> &std::sync::Mutex<ProjMap> {
        let h = (k[0] ^ k[1].rotate_left(21) ^ k[2].rotate_left(42)).wrapping_mul(0x9e37_79b9_7f4a_7c15);
        &self.0[(h >> 61) as usize % PROJ_SHARDS]
    }
    fn get(&self, k: &[u64; 3]) -> Option<Vec2> {
        self.shard(k).lock().ok()?.get(k).copied()
    }
    fn put(&self, k: [u64; 3], uv: Vec2) {
        if let Ok(mut m) = self.shard(&k).lock() {
            if m.len() >= PROJ_MEMO_MAX {
                m.clear();
            }
            m.insert(k, uv);
        }
    }
}
impl Clone for ProjMemo {
    fn clone(&self) -> Self {
        ProjMemo::default()
    }
}
impl PartialEq for ProjMemo {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}
impl std::fmt::Debug for ProjMemo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ProjMemo")
    }
}

/// How the surface's point can move along each of its four sides (u at its start and end, v at
/// its start and end), per interval of the sample grid. Made when first asked for; not part of
/// the surface's value.
#[derive(Clone, Debug, Default)]
struct EdgeSpeeds(std::sync::OnceLock<[Vec<EdgeSpeed>; 4]>);

/// Lengths the first and second derivatives over the span there do not exceed.
#[derive(Clone, Copy, Debug)]
struct EdgeSpeed {
    first: f64,
    second: f64,
    /// Whether the first derivative carries on unbroken from the interval before.
    smooth: bool,
}

impl PartialEq for EdgeSpeeds {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

/// Boxes round the pieces of the surface over the sample grid's cells (row by row), and round
/// blocks of BLOCK x BLOCK of them: for rays. Made when first asked for; not part of the
/// surface's value.
#[derive(Default)]
struct Cells(std::sync::OnceLock<[Vec<(Vec3, Vec3)>; 2]>);

impl Clone for Cells {
    fn clone(&self) -> Self {
        Cells::default()
    }
}
impl PartialEq for Cells {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}
impl std::fmt::Debug for Cells {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Cells")
    }
}

/// Cached 128-bit fingerprint of a spline's value (derived data, excluded from equality).
#[derive(Default)]
struct FpCache(std::sync::OnceLock<(u64, u64)>);

impl Clone for FpCache {
    fn clone(&self) -> Self {
        FpCache::default()
    }
}
impl PartialEq for FpCache {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}
impl std::fmt::Debug for FpCache {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("FpCache")
    }
}

/// Flat binary BVH over `SplineSurface::blocks` (lazily built on first query).
#[derive(Clone, Copy)]
struct BlockNode {
    center: Vec3,
    radius: f64,
    /// `left == usize::MAX` => leaf with block index `right`; otherwise internal node with children `left` and `right`.
    left: usize,
    right: usize,
}

#[derive(Default)]
struct BlockTree(std::sync::OnceLock<Vec<BlockNode>>);

impl Clone for BlockTree {
    fn clone(&self) -> Self {
        BlockTree::default()
    }
}
impl PartialEq for BlockTree {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}
impl std::fmt::Debug for BlockTree {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("BlockTree")
    }
}

/// Per-edge coarse chunk bounds for `nearest_on_edges`: (center, radius, max_reach, start_m, end_m).
#[derive(Default)]
struct EdgeAccel(std::sync::OnceLock<[Vec<(Vec3, f64, f64, usize, usize)>; 4]>);

impl Clone for EdgeAccel {
    fn clone(&self) -> Self {
        EdgeAccel::default()
    }
}
impl PartialEq for EdgeAccel {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}
impl std::fmt::Debug for EdgeAccel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("EdgeAccel")
    }
}

/// A cheap hasher for float bit patterns (multiply and rotate per word).
#[derive(Default)]
pub(crate) struct BitsHasher(u64);
impl std::hash::Hasher for BitsHasher {
    fn finish(&self) -> u64 {
        self.0
    }
    fn write(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.write_u64(b as u64);
        }
    }
    fn write_u64(&mut self, x: u64) {
        self.0 = (self.0.rotate_left(5) ^ x).wrapping_mul(0x51_7c_c1_b7_27_22_0a_95);
    }
    fn write_usize(&mut self, x: usize) {
        self.write_u64(x as u64);
    }
}

/// Sample parameters with more put in wherever a direction along them (`at`, on a few lines)
/// turns by more than 60 degrees from one to the next.
fn closer_at_turns(at: Vec<f64>, dirs: impl Fn(f64) -> [Vec3; 3]) -> Vec<f64> {
    const MOST: usize = 96;
    let turns = |a: &[Vec3; 3], b: &[Vec3; 3]| a.iter().zip(b).any(|(x, y)| x.dot(*y) < 0.5 * x.length() * y.length());
    let known: Vec<[Vec3; 3]> = at.iter().map(|&t| dirs(t)).collect();
    let mut out = vec![at[0]];
    let mut more = 0;
    for (w, d) in at.windows(2).zip(known.windows(2)) {
        // The pieces of this step still to look at, the first on top.
        let mut left = vec![(w[0], d[0], w[1], d[1], 0)];
        while let Some((a, da, b, db, depth)) = left.pop() {
            let m = 0.5 * (a + b);
            let dm = (depth < 5 && more < MOST).then(|| dirs(m));
            match dm {
                Some(dm) if turns(&da, &dm) || turns(&dm, &db) || turns(&da, &db) => {
                    more += 1;
                    left.push((m, dm, b, db, depth + 1));
                    left.push((a, da, m, dm, depth + 1));
                }
                _ => out.push(b),
            }
        }
    }
    out
}

const BLOCK: usize = 8;

/// A nearest point of the surface to some p, for `side`.
#[derive(Clone, Copy, Debug)]
struct Foot {
    u: f64,
    v: f64,
    /// The distance to p, and p's height along the normal (0 where there is none).
    d: f64,
    h: f64,
    /// `is_foot` there.
    square: bool,
}

/// One of Newton's steps of a projection (`newton_step`).
struct Step {
    u: f64,
    v: f64,
    /// Held in a corner of the domain: no step was made.
    corner: bool,
    /// A full step towards a well-defined minimum.
    sure: bool,
}

impl SplineSurface {
    #[allow(clippy::too_many_arguments)]
    pub fn new(du: usize, dv: usize, ku: Vec<f64>, kv: Vec<f64>, nu: usize, nv: usize, ctrl: Vec<Vec3>, weights: Vec<f64>, closed_u: bool, closed_v: bool, tol: f64) -> SplineSurface {
        assert!(du >= 1 && du <= MAX_DEG && dv >= 1 && dv <= MAX_DEG);
        assert_eq!(ku.len(), nu + du + 1);
        assert_eq!(kv.len(), nv + dv + 1);
        assert_eq!(ctrl.len(), nu * nv);
        assert!(weights.is_empty() || weights.len() == ctrl.len());
        let (bu, bv) = (Basis::new(du, &ku, nu), Basis::new(dv, &kv, nv));
        let mut s = SplineSurface { du, dv, ku, kv, nu, nv, ctrl, weights, closed_u, closed_v, tol, grid: Vec::new(), reach: Vec::new(), reach_most: 0.0, gnu: 0, gnv: 0, blocks: Vec::new(), base: None, memo: ProjMemo::default(), speeds: EdgeSpeeds::default(), cells: Cells::default(), bu, bv, fp: FpCache::default(), block_tree: BlockTree::default(), edge_accel: EdgeAccel::default(), flat: FlatMemo::default() };
        let (us, vs) = (sample_params(&s.ku, s.du, s.nu, 3), sample_params(&s.kv, s.dv, s.nv, 3));
        // Closer together where the surface doubles back on itself: one sample at the tip of a
        // thin lobe would stand for both its sides.
        let few = |x: &[f64]| [x[0], x[x.len() / 2], x[x.len() - 1]];
        let (across_u, across_v) = (few(&vs), few(&us));
        let us = if s.du > 1 { closer_at_turns(us, |u| across_u.map(|v| s.derivs1(u, v).1)) } else { us };
        let vs = if s.dv > 1 { closer_at_turns(vs, |v| across_v.map(|u| s.derivs1(u, v).2)) } else { vs };
        let mut g = Vec::with_capacity(us.len() * vs.len());
        for &u in &us {
            for &v in &vs {
                g.push((u, v, s.eval(u, v)));
            }
        }
        s.gnu = us.len();
        s.gnv = vs.len();
        s.grid = g;
        for i in 0..s.gnu {
            for j in 0..s.gnv {
                let p = s.grid[i * s.gnv + j].2;
                let mut far: f64 = 0.0;
                for a in i.saturating_sub(1)..=(i + 1).min(s.gnu - 1) {
                    for b in j.saturating_sub(1)..=(j + 1).min(s.gnv - 1) {
                        far = far.max(s.grid[a * s.gnv + b].2.distance(p));
                    }
                }
                s.reach.push(far);
                s.reach_most = s.reach_most.max(far);
            }
        }
        if s.grid.len() > 4 * BLOCK * BLOCK {
            for i0 in (0..s.gnu).step_by(BLOCK) {
                for j0 in (0..s.gnv).step_by(BLOCK) {
                    let (mut lo, mut hi) = (v3(f64::INFINITY, f64::INFINITY, f64::INFINITY), v3(f64::NEG_INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY));
                    for i in i0..(i0 + BLOCK).min(s.gnu) {
                        for j in j0..(j0 + BLOCK).min(s.gnv) {
                            let p = s.grid[i * s.gnv + j].2;
                            lo = lo.min(p);
                            hi = hi.max(p);
                        }
                    }
                    let c = (lo + hi) * 0.5;
                    s.blocks.push((c, (hi - lo).length() * 0.5, i0, j0));
                }
            }
        }
        s
    }

    pub fn domain_u(&self) -> (f64, f64) {
        (self.ku[self.du], self.ku[self.nu])
    }
    pub fn domain_v(&self) -> (f64, f64) {
        (self.kv[self.dv], self.kv[self.nv])
    }

    fn wrap(&self, u: f64, v: f64) -> (f64, f64) {
        let w = |x: f64, (a, b): (f64, f64), closed: bool| if closed { a + (x - a).rem_euclid(b - a) } else { x };
        (w(u, self.domain_u(), self.closed_u), w(v, self.domain_v(), self.closed_v))
    }

    /// The control rows of the span at (u, v) summed along v: per row, the weighted points and
    /// the weights, with their v-derivatives up to `ND`; and the basis functions along u.
    #[inline(always)]
    fn rows<const ND: usize, const R: usize>(&self, u: f64, v: f64) -> ([([Vec3; 3], [f64; 3]); R], crate::basis::Ders) {
        let (su, bu) = self.bu.at::<ND>(u, &self.ku);
        let (sv, bv) = self.bv.at::<ND>(v, &self.kv);
        let mut rows = [([Vec3::ZERO; 3], [0.0; 3]); R];
        // (The usual degrees: a fixed count, unrolled.)
        let at = |i: usize| (su - self.du + i) * self.nv + sv - self.dv;
        match self.dv {
            2 => self.sum_rows::<ND, 3>(&mut rows[..self.du + 1], at, &bv),
            3 => self.sum_rows::<ND, 4>(&mut rows[..self.du + 1], at, &bv),
            5 => self.sum_rows::<ND, 6>(&mut rows[..self.du + 1], at, &bv),
            _ => {
                for (i, r) in rows.iter_mut().enumerate().take(self.du + 1) {
                    for j in 0..=self.dv {
                        let w = if self.weights.is_empty() { 1.0 } else { self.weights[at(i) + j] };
                        for l in 0..=ND {
                            let f = w * bv[l][j];
                            r.0[l] = r.0[l] + self.ctrl[at(i) + j] * f;
                            r.1[l] += f;
                        }
                    }
                }
            }
        }
        (rows, bu)
    }

    /// The sums of `rows`, for rows of `C` control points starting at `at(i)`.
    #[inline(always)]
    fn sum_rows<const ND: usize, const C: usize>(&self, rows: &mut [([Vec3; 3], [f64; 3])], at: impl Fn(usize) -> usize, bv: &crate::basis::Ders) {
        for (i, r) in rows.iter_mut().enumerate() {
            let c: &[Vec3; C] = self.ctrl[at(i)..at(i) + C].try_into().expect("a row");
            if self.weights.is_empty() {
                for l in 0..=ND {
                    let b: &[f64] = &bv[l][..C];
                    let mut s = c[0] * b[0];
                    for j in 1..C {
                        s = s + c[j] * b[j];
                    }
                    r.0[l] = s;
                }
            } else {
                let w: &[f64; C] = self.weights[at(i)..at(i) + C].try_into().expect("a row");
                for l in 0..=ND {
                    let f = w[0] * bv[l][0];
                    let (mut s, mut g) = (c[0] * f, f);
                    for j in 1..C {
                        let f = w[j] * bv[l][j];
                        s = s + c[j] * f;
                        g += f;
                    }
                    (r.0[l], r.1[l]) = (s, g);
                }
            }
        }
    }

    /// S and its partial derivatives: d[k][l] = d^(k+l) S / du^k dv^l for k + l <= 2.
    pub fn derivs(&self, u: f64, v: f64) -> [[Vec3; 3]; 3] {
        match self.du {
            3 => self.derivs_n::<4>(u, v),
            5 => self.derivs_n::<6>(u, v),
            _ => self.derivs_n::<{ MAX_DEG + 1 }>(u, v),
        }
    }

    fn derivs_n<const R: usize>(&self, u: f64, v: f64) -> [[Vec3; 3]; 3] {
        let (u, v) = self.wrap(u, v);
        let rational = !self.weights.is_empty();
        let (rows, bu) = self.rows::<2, R>(u, v);
        let mut a = [[Vec3::ZERO; 3]; 3];
        let mut w = [[0.0; 3]; 3];
        for (i, r) in rows.iter().enumerate().take(self.du + 1) {
            for k in 0..3 {
                for l in 0..3 - k {
                    a[k][l] = a[k][l] + r.0[l] * bu[k][i];
                    w[k][l] += r.1[l] * bu[k][i];
                }
            }
        }
        if !rational {
            return a;
        }
        // S = A / w and its derivatives (NURBS Book eq. 4.20), unrolled for orders <= 2.
        let iw = 1.0 / w[0][0];
        let s00 = a[0][0] * iw;
        let s01 = (a[0][1] - s00 * w[0][1]) * iw;
        let s10 = (a[1][0] - s00 * w[1][0]) * iw;
        let s02 = (a[0][2] - s01 * (2.0 * w[0][1]) - s00 * w[0][2]) * iw;
        let s11 = (a[1][1] - s10 * w[0][1] - s01 * w[1][0] - s00 * w[1][1]) * iw;
        let s20 = (a[2][0] - s10 * (2.0 * w[1][0]) - s00 * w[2][0]) * iw;
        [
            [s00, s01, s02],
            [s10, s11, Vec3::ZERO],
            [s20, Vec3::ZERO, Vec3::ZERO],
        ]
    }

    /// S and its first partial derivatives (S_u, S_v): cheaper than `derivs`.
    /// Single-pass fused over rows (eliminates the intermediate `rows` stack array).
    pub fn derivs1(&self, u: f64, v: f64) -> (Vec3, Vec3, Vec3) {
        match self.dv {
            1 => self.derivs1_c::<2>(u, v),
            2 => self.derivs1_c::<3>(u, v),
            3 => self.derivs1_c::<4>(u, v),
            4 => self.derivs1_c::<5>(u, v),
            5 => self.derivs1_c::<6>(u, v),
            _ => self.derivs1_generic(u, v),
        }
    }

    #[inline(always)]
    fn derivs1_c<const C: usize>(&self, u: f64, v: f64) -> (Vec3, Vec3, Vec3) {
        let (u, v) = self.wrap(u, v);
        let (su, bu) = self.bu.at::<1>(u, &self.ku);
        let (sv, bv) = self.bv.at::<1>(v, &self.kv);
        let bu0 = &bu[0];
        let bu1 = &bu[1];
        let bv0 = &bv[0];
        let bv1 = &bv[1];
        let row0 = su - self.du;
        let col0 = sv - self.dv;
        let nv = self.nv;
        let (mut a, mut au, mut av) = (Vec3::ZERO, Vec3::ZERO, Vec3::ZERO);
        if self.weights.is_empty() {
            for i in 0..=self.du {
                let base = (row0 + i) * nv + col0;
                let pts = &self.ctrl[base..base + C];
                let mut r0 = Vec3::ZERO;
                let mut r1 = Vec3::ZERO;
                for j in 0..C {
                    let p = pts[j];
                    r0 = r0 + p * bv0[j];
                    r1 = r1 + p * bv1[j];
                }
                let ui0 = bu0[i];
                let ui1 = bu1[i];
                a = a + r0 * ui0;
                au = au + r0 * ui1;
                av = av + r1 * ui0;
            }
            return (a, au, av);
        }
        let (mut w, mut wu, mut wv) = (0.0, 0.0, 0.0);
        for i in 0..=self.du {
            let base = (row0 + i) * nv + col0;
            let pts = &self.ctrl[base..base + C];
            let ws = &self.weights[base..base + C];
            let mut r0 = Vec3::ZERO;
            let mut r1 = Vec3::ZERO;
            let mut rw0 = 0.0;
            let mut rw1 = 0.0;
            for j in 0..C {
                let wij = ws[j];
                let p = pts[j];
                let f0 = wij * bv0[j];
                let f1 = wij * bv1[j];
                r0 = r0 + p * f0;
                r1 = r1 + p * f1;
                rw0 += f0;
                rw1 += f1;
            }
            let ui0 = bu0[i];
            let ui1 = bu1[i];
            a = a + r0 * ui0;
            au = au + r0 * ui1;
            av = av + r1 * ui0;
            w += rw0 * ui0;
            wu += rw0 * ui1;
            wv += rw1 * ui0;
        }
        let iw = 1.0 / w;
        let s = a * iw;
        (s, (au - s * wu) * iw, (av - s * wv) * iw)
    }

    fn derivs1_generic(&self, u: f64, v: f64) -> (Vec3, Vec3, Vec3) {
        let (u, v) = self.wrap(u, v);
        let rational = !self.weights.is_empty();
        let (rows, bu) = self.rows::<1, { MAX_DEG + 1 }>(u, v);
        let (mut a, mut au, mut av) = (Vec3::ZERO, Vec3::ZERO, Vec3::ZERO);
        let (mut w, mut wu, mut wv) = (0.0, 0.0, 0.0);
        for (i, r) in rows.iter().enumerate().take(self.du + 1) {
            a = a + r.0[0] * bu[0][i];
            au = au + r.0[0] * bu[1][i];
            av = av + r.0[1] * bu[0][i];
            w += r.1[0] * bu[0][i];
            wu += r.1[0] * bu[1][i];
            wv += r.1[1] * bu[0][i];
        }
        if !rational {
            return (a, au, av);
        }
        let iw = 1.0 / w;
        let s = a * iw;
        (s, (au - s * wu) * iw, (av - s * wv) * iw)
    }

    pub fn eval(&self, u: f64, v: f64) -> Vec3 {
        match self.dv {
            1 => self.eval_c::<2>(u, v),
            2 => self.eval_c::<3>(u, v),
            3 => self.eval_c::<4>(u, v),
            4 => self.eval_c::<5>(u, v),
            5 => self.eval_c::<6>(u, v),
            _ => self.eval_generic(u, v),
        }
    }

    #[inline(always)]
    fn eval_c<const C: usize>(&self, u: f64, v: f64) -> Vec3 {
        let (u, v) = self.wrap(u, v);
        let (su, bu) = self.bu.at::<0>(u, &self.ku);
        let (sv, bv) = self.bv.at::<0>(v, &self.kv);
        let bu0 = &bu[0];
        let bv0 = &bv[0];
        let row0 = su - self.du;
        let col0 = sv - self.dv;
        let nv = self.nv;
        let mut a = Vec3::ZERO;
        if self.weights.is_empty() {
            for i in 0..=self.du {
                let base = (row0 + i) * nv + col0;
                let pts = &self.ctrl[base..base + C];
                let mut r0 = Vec3::ZERO;
                for j in 0..C {
                    r0 = r0 + pts[j] * bv0[j];
                }
                a = a + r0 * bu0[i];
            }
            return a;
        }
        let mut w = 0.0;
        for i in 0..=self.du {
            let base = (row0 + i) * nv + col0;
            let pts = &self.ctrl[base..base + C];
            let ws = &self.weights[base..base + C];
            let mut r0 = Vec3::ZERO;
            let mut rw0 = 0.0;
            for j in 0..C {
                let f = ws[j] * bv0[j];
                r0 = r0 + pts[j] * f;
                rw0 += f;
            }
            let ui = bu0[i];
            a = a + r0 * ui;
            w += rw0 * ui;
        }
        a * (1.0 / w)
    }

    fn eval_generic(&self, u: f64, v: f64) -> Vec3 {
        let (u, v) = self.wrap(u, v);
        let rational = !self.weights.is_empty();
        let (rows, bu) = self.rows::<0, { MAX_DEG + 1 }>(u, v);
        let (mut a, mut w) = (Vec3::ZERO, 0.0);
        for (i, r) in rows.iter().enumerate().take(self.du + 1) {
            a = a + r.0[0] * bu[0][i];
            w += r.1[0] * bu[0][i];
        }
        if rational { a * (1.0 / w) } else { a }
    }

    /// Parameters of the closest point: the nearest grid samples, polished by Newton.
    pub fn project(&self, p: Vec3) -> Vec2 {
        let key = [p.x.to_bits(), p.y.to_bits(), p.z.to_bits()];
        if let Some(uv) = self.memo.get(&key) {
            return uv;
        }
        let uv = self.project_search(p);
        self.memo.put(key, uv);
        uv
    }

    fn block_bvh(&self) -> &[BlockNode] {
        self.block_tree.0.get_or_init(|| {
            fn build(blocks: &[(Vec3, f64, usize, usize)], idx: &mut [usize], nodes: &mut Vec<BlockNode>) -> usize {
                let my = nodes.len();
                if idx.len() == 1 {
                    let b = idx[0];
                    nodes.push(BlockNode { center: blocks[b].0, radius: blocks[b].1, left: usize::MAX, right: b });
                    return my;
                }
                let mut lo = Vec3 { x: f64::INFINITY, y: f64::INFINITY, z: f64::INFINITY };
                let mut hi = Vec3 { x: f64::NEG_INFINITY, y: f64::NEG_INFINITY, z: f64::NEG_INFINITY };
                for &b in idx.iter() {
                    let c = blocks[b].0;
                    lo = lo.min(c);
                    hi = hi.max(c);
                }
                let ext = hi - lo;
                let axis = if ext.x >= ext.y && ext.x >= ext.z {
                    0
                } else if ext.y >= ext.z {
                    1
                } else {
                    2
                };
                let mid = idx.len() / 2;
                idx.select_nth_unstable_by(mid, |&a, &b| blocks[a].0[axis].total_cmp(&blocks[b].0[axis]));
                let (l_idx, r_idx) = idx.split_at_mut(mid);
                nodes.push(BlockNode { center: Vec3::ZERO, radius: 0.0, left: 0, right: 0 });
                let left = build(blocks, l_idx, nodes);
                let right = build(blocks, r_idx, nodes);
                let (cl, rl) = (nodes[left].center, nodes[left].radius);
                let (cr, rr) = (nodes[right].center, nodes[right].radius);
                let d = cl.distance(cr);
                let (center, radius) = if d + rr <= rl {
                    (cl, rl)
                } else if d + rl <= rr {
                    (cr, rr)
                } else {
                    let nr = 0.5 * (d + rl + rr);
                    let t = if d > 0.0 { (nr - rl) / d } else { 0.5 };
                    (cl + (cr - cl) * t, nr)
                };
                nodes[my] = BlockNode { center, radius, left, right };
                my
            }
            let mut idx: Vec<usize> = (0..self.blocks.len()).collect();
            let mut nodes = Vec::with_capacity(self.blocks.len() * 2);
            if !idx.is_empty() {
                build(&self.blocks, &mut idx, &mut nodes);
            }
            nodes
        })
    }

    /// The three grid samples nearest to `p` (all, if fewer), nearest first: (distance, sample).
    fn nearest_samples(&self, p: Vec3) -> Vec<(f64, usize)> {
        let mut best = [(f64::INFINITY, usize::MAX); 3];
        let mut len = 0usize;
        let consider = |k: usize, best: &mut [(f64, usize); 3], len: &mut usize| {
            let d = self.grid[k].2.distance(p);
            if *len < 3 || d < best[2].0 {
                let mut pos = (*len).min(2);
                if *len < 3 {
                    *len += 1;
                }
                while pos > 0 && (d < best[pos - 1].0 || (d == best[pos - 1].0 && k < best[pos - 1].1)) {
                    best[pos] = best[pos - 1];
                    pos -= 1;
                }
                best[pos] = (d, k);
            }
        };
        if self.blocks.is_empty() {
            for k in 0..self.grid.len() {
                consider(k, &mut best, &mut len);
            }
        } else {
            let nodes = self.block_bvh();
            let mut stack: [(f64, usize); 64] = [(0.0, 0); 64];
            let mut sp = 0usize;
            if !nodes.is_empty() {
                let lb = (p.distance(nodes[0].center) - nodes[0].radius).max(0.0);
                stack[sp] = (lb, 0);
                sp += 1;
            }
            while sp > 0 {
                sp -= 1;
                let (lb, ni) = stack[sp];
                if len == 3 && lb > best[2].0 {
                    continue;
                }
                let node = nodes[ni];
                if node.left == usize::MAX {
                    let (_, _, i0, j0) = self.blocks[node.right];
                    for i in i0..(i0 + BLOCK).min(self.gnu) {
                        for j in j0..(j0 + BLOCK).min(self.gnv) {
                            consider(i * self.gnv + j, &mut best, &mut len);
                        }
                    }
                } else {
                    let l = nodes[node.left];
                    let r = nodes[node.right];
                    let dl = (p.distance(l.center) - l.radius).max(0.0);
                    let dr = (p.distance(r.center) - r.radius).max(0.0);
                    // Push farther child first so nearer child is visited first (tightens bound faster).
                    if dl <= dr {
                        if len < 3 || dr <= best[2].0 {
                            stack[sp] = (dr, node.right);
                            sp += 1;
                        }
                        if len < 3 || dl <= best[2].0 {
                            stack[sp] = (dl, node.left);
                            sp += 1;
                        }
                    } else {
                        if len < 3 || dl <= best[2].0 {
                            stack[sp] = (dl, node.left);
                            sp += 1;
                        }
                        if len < 3 || dr <= best[2].0 {
                            stack[sp] = (dr, node.right);
                            sp += 1;
                        }
                    }
                }
            }
        }
        best[..len].to_vec()
    }

    fn project_search(&self, p: Vec3) -> Vec2 {
        let best = self.nearest_samples(p);
        let mut out = (f64::INFINITY, Vec2::ZERO);
        let polish = |start: f64, k: usize, out: &mut (f64, Vec2)| {
            let (mut u, mut v) = self.newton_project(p, self.grid[k].0, self.grid[k].1);
            let mut d = self.eval(u, v).distance(p);
            // Newton's steps find any stationary point, or none: an answer farther than where
            // it started, or not square to the surface, is no closest point.
            if d > start * (1.0 + 1e-9) + 1e-12 || d > 1e-6 && !self.is_foot(p, u, v) {
                let (a, b) = self.descend(p, k);
                let e = self.eval(a, b).distance(p);
                if e < d {
                    (u, v, d) = (a, b, e);
                }
            }
            if d < out.0 {
                *out = (d, Vec2 { x: u, y: v });
            }
        };
        for &(start, k) in &best {
            polish(start, k, &mut out);
        }
        if out.0 > 1e-6 {
            self.low_samples(p, out.0, |k| {
                let (u, v) = self.descend(p, k);
                let d = self.eval(u, v).distance(p);
                if d < out.0 {
                    out = (d, Vec2 { x: u, y: v });
                }
                out.0
            });
        }
        if out.0 > 1e-6 {
            self.nearest_on_edges(p, 1e-15, &[], &mut out);
        }
        let (u, v) = self.wrap(out.1.x, out.1.y);
        Vec2 { x: u, y: v }
    }

    /// For a point off the surface, `near` from the best place found so far: the nearest
    /// samples may all lie on another part of it (the far side of a thin rim, where the
    /// samples stand millimetres apart). Every sample nearer than its neighbours, and within
    /// their spacing of the best, starts a search too, in steps no longer than the grid's
    /// (Newton's may leap over to the other part). `start` searches from a sample and returns
    /// the best distance so far.
    fn low_samples(&self, p: Vec3, near: f64, mut start: impl FnMut(usize) -> f64) {
        let dist = |i: usize, j: usize| self.grid[i * self.gnv + j].2.distance(p);
        let mut best = near;
        let mut from = |i: usize, j: usize, best: &mut f64| {
            let (k, d) = (i * self.gnv + j, dist(i, j));
            if d - self.reach[k] >= *best {
                return;
            }
            let least = (i.saturating_sub(1)..=(i + 1).min(self.gnu - 1)).all(|a| (j.saturating_sub(1)..=(j + 1).min(self.gnv - 1)).all(|b| dist(a, b) >= d));
            if least {
                *best = start(k);
            }
        };
        if self.blocks.is_empty() {
            for i in 0..self.gnu {
                for j in 0..self.gnv {
                    from(i, j, &mut best);
                }
            }
        } else {
            let nodes = self.block_bvh();
            let mut stack = [0usize; 64];
            let mut sp = 0usize;
            if !nodes.is_empty() {
                stack[sp] = 0;
                sp += 1;
            }
            while sp > 0 {
                sp -= 1;
                let node = nodes[stack[sp]];
                if p.distance(node.center) - node.radius - self.reach_most >= best {
                    continue;
                }
                if node.left == usize::MAX {
                    let (_, _, i0, j0) = self.blocks[node.right];
                    let (i1, j1) = ((i0 + BLOCK).min(self.gnu), (j0 + BLOCK).min(self.gnv));
                    for i in i0..i1 {
                        for j in j0..j1 {
                            from(i, j, &mut best);
                        }
                    }
                } else {
                    stack[sp] = node.right;
                    sp += 1;
                    stack[sp] = node.left;
                    sp += 1;
                }
            }
        }
    }

    /// The side of the surface `p` is on, as the distance to the nearest point times the sign
    /// of its height along the normal there (0 on the surface; the distance alone where there
    /// is no normal). Marching asks for the sign at thousands of points, so the nearest point
    /// is placed only as well as the sign needs (`side_quickly`): the distance is good to
    /// about 1e-9, the sign (and 0) is as from `project`.
    pub fn side(&self, p: Vec3) -> f64 {
        // (Whether `project` remembers `p` is not asked: the answer would hang on what was
        // projected before.)
        if let Some(d) = self.side_quickly(p) {
            return d;
        }
        let uv = self.project(p);
        let (s, su, sv) = self.derivs1(uv.x, uv.y);
        let r = p - s;
        let dist = r.length();
        if dist < 1e-14 {
            return 0.0;
        }
        match su.cross(sv).try_normalized() {
            Some(n) => dist * r.dot(n).signum(),
            None => dist,
        }
    }

    /// `side` from the feet of `feet_quickly`. `None` where that leaves any doubt, and `project`
    /// has to decide: a point nearly on the surface, one level with it (past its edge), or two
    /// nearest points, as far as can be told, that see it on different sides.
    fn side_quickly(&self, p: Vec3) -> Option<f64> {
        let feet = self.feet_quickly(p)?;
        let clear = 1e-11 * (1.0 + p.length());
        let mut sign = 0.0;
        for f in &feet {
            if !(f.h.abs() > clear + 1e-8 * f.d) || sign * f.h < 0.0 {
                return None;
            }
            sign = f.h.signum();
        }
        (sign != 0.0).then_some(feet.iter().map(|f| f.d).fold(f64::INFINITY, f64::min) * sign)
    }

    /// `project`, its answer placed only to about 1e-12 of the domain: for a test that such a
    /// distance cannot sway, at a fraction of the work.
    pub fn project_nearly(&self, p: Vec3) -> Vec2 {
        if let Some(feet) = self.feet_quickly(p) {
            let ((ua, ub), (va, vb)) = (self.domain_u(), self.domain_v());
            let f = feet[0];
            if feet.iter().all(|g| (f.u - g.u).abs() < 1e-7 * (ub - ua) && (f.v - g.v).abs() < 1e-7 * (vb - va)) {
                let (u, v) = self.wrap(f.u, f.v);
                return Vec2 { x: u, y: v };
            }
        }
        self.project(p)
    }

    /// The search `project` makes, each start followed only until Newton's steps are shrinking
    /// quadratically and short: every place that may be the nearest, as far as that can tell.
    /// `None` where a start does not settle.
    fn feet_quickly(&self, p: Vec3) -> Option<Vec<Foot>> {
        let mut feet: Vec<Foot> = Vec::with_capacity(8);
        let mut out = f64::INFINITY;
        for (start, k) in self.nearest_samples(p) {
            let f = self.foot(p, self.grid[k].0, self.grid[k].1, &feet)?;
            out = out.min(f.d);
            if f.d > start * (1.0 + 1e-9) + 1e-12 || f.d > 1e-6 && !f.square {
                let g = self.foot_below(p, k, &feet)?;
                out = out.min(g.d);
                feet.push(g);
            }
            feet.push(f);
        }
        if out > 1e-6 {
            let mut lost = false;
            self.low_samples(p, out, |k| {
                match self.foot_below(p, k, &feet) {
                    Some(f) => {
                        out = out.min(f.d);
                        feet.push(f);
                    }
                    None => lost = true,
                }
                out
            });
            if lost {
                return None;
            }
            let mut edge = (out, Vec2::ZERO);
            self.nearest_on_edges(p, 1e-10, &feet, &mut edge);
            if edge.0 < out {
                out = edge.0;
                feet.push(self.foot(p, edge.1.x, edge.1.y, &feet)?);
            }
        }
        feet.retain(|f| f.d <= out + 1e-8 * (1.0 + out));
        (!feet.is_empty()).then_some(feet)
    }

    /// The point at (u, v) as a nearest point to `p`.
    fn foot_at(&self, p: Vec3, u: f64, v: f64) -> Foot {
        let (s, su, sv) = self.derivs1(u, v);
        let r = p - s;
        Foot { u, v, d: r.length(), h: su.cross(sv).try_normalized().map_or(0.0, |n| r.dot(n)), square: self.is_foot_at(p, u, v, (s, su, sv)) }
    }

    /// Where Newton's steps from (u, v) lead (as `newton_project`), to about 1e-12: one of
    /// `known`, if they come within reach of it. `None` where they do not settle quickly onto
    /// a well-defined minimum.
    fn foot(&self, p: Vec3, mut u: f64, mut v: f64, known: &[Foot]) -> Option<Foot> {
        const SETTLED: f64 = 1e-7;
        const HOME: f64 = 1e-4;
        let dom = (self.domain_u(), self.domain_v());
        let (wu, wv) = (dom.0.1 - dom.0.0, dom.1.1 - dom.1.0);
        for _ in 0..16 {
            let step = self.newton_step(p, u, v, dom)?;
            if step.corner {
                return Some(self.foot_at(p, u, v));
            }
            let (du, dv) = ((step.u - u).abs() / wu, (step.v - v).abs() / wv);
            (u, v) = (step.u, step.v);
            if step.sure {
                if du.max(dv) < 1e-2
                    && let Some(f) = known.iter().find(|f| (f.u - u).abs() < HOME * wu && (f.v - v).abs() < HOME * wv)
                {
                    return Some(*f);
                }
                if du.max(dv) < SETTLED {
                    return Some(self.foot_at(p, u, v));
                }
            }
        }
        None
    }

    /// The nearest point downhill from grid sample `k` (as `descend`), as closely as `foot`.
    fn foot_below(&self, p: Vec3, k: usize, known: &[Foot]) -> Option<Foot> {
        let (u, v, d) = self.descend_to(p, k, 1e-2);
        let f = self.foot(p, u, v, known)?;
        (f.d <= d * (1.0 + 1e-9) + 1e-12).then_some(f)
    }

    /// `EdgeSpeeds`, made now if they were not yet.
    fn edge_speeds(&self) -> &[Vec<EdgeSpeed>; 4] {
        self.speeds.0.get_or_init(|| {
            let side = |along_v: bool, end: bool| -> Vec<EdgeSpeed> {
                // d, k, n: along the edge; across it, the span at that end.
                let (d, k, n) = if along_v { (self.dv, &self.kv, self.nv) } else { (self.du, &self.ku, self.nu) };
                let (dc, kc, nc) = if along_v { (self.du, &self.ku, self.nu) } else { (self.dv, &self.kv, self.nv) };
                let at = find_span(dc, kc, nc, if end { kc[nc] } else { kc[dc] });
                let ctrl = |i: usize, j: usize| if along_v { self.ctrl[i * self.nv + j] } else { self.ctrl[j * self.nv + i] };
                let weight = |i: usize, j: usize| if self.weights.is_empty() { 1.0 } else if along_v { self.weights[i * self.nv + j] } else { self.weights[j * self.nv + i] };
                let par = |m: usize| if along_v { self.grid[m].1 } else { self.grid[m * self.gnv].0 };
                (0..(if along_v { self.gnv } else { self.gnu }) - 1)
                    .map(|m| {
                        let span = find_span(d, k, n, 0.5 * (par(m) + par(m + 1)));
                        // About a point `o` amid the control points there the edge is
                        // S = o + B / w, B's control points w_i (P_i - o). A derivative is no
                        // longer than its longest control vector: b[0], b[1] for B' and B'',
                        // g[0], g[1] for w' and w''. S' = (B' - (S - o) w') / w, and so on.
                        let (mut lo, mut hi, mut least) = (ctrl(at, span), ctrl(at, span), f64::INFINITY);
                        for i in at - dc..=at {
                            for j in span - d..=span {
                                (lo, hi, least) = (lo.min(ctrl(i, j)), hi.max(ctrl(i, j)), least.min(weight(i, j)));
                            }
                        }
                        let (o, r) = ((lo + hi) * 0.5, (hi - lo).length() * 0.5);
                        if !(least > 0.0) {
                            return EdgeSpeed { first: f64::INFINITY, second: f64::INFINITY, smooth: false };
                        }
                        let (mut b, mut g) = ([0.0f64; 2], [0.0f64; 2]);
                        for i in at - dc..=at {
                            let q = |j: usize| {
                                let f = d as f64 / (k[j + d + 1] - k[j + 1]);
                                let (w0, w1) = (weight(i, j), weight(i, j + 1));
                                (((ctrl(i, j + 1) - o) * w1 - (ctrl(i, j) - o) * w0) * f, (w1 - w0) * f)
                            };
                            for j in span - d..span {
                                let (v, w) = q(j);
                                (b[0], g[0]) = (b[0].max(v.length()), g[0].max(w.abs()));
                                if j + 1 < span {
                                    let f = (d - 1) as f64 / (k[j + d + 1] - k[j + 2]);
                                    let (v2, w2) = q(j + 1);
                                    (b[1], g[1]) = (b[1].max((v2 - v).length() * f), g[1].max((w2 - w).abs() * f));
                                }
                            }
                        }
                        let first = (b[0] + r * g[0]) / least;
                        let second = (b[1] + 2.0 * first * g[0] + r * g[1]) / least;
                        EdgeSpeed { first, second, smooth: k.iter().filter(|&&x| x == par(m)).count() < d }
                    })
                    .collect()
            };
            [side(true, false), side(true, true), side(false, false), side(false, true)]
        })
    }

    /// A point of the surface's open edges nearer to `p` than `out`, if any. A search from a
    /// sample beside such a point may slide inwards, down to a nearest point further off (a
    /// loft's bottom edge under a side that leans over it): along the edge itself it cannot.
    /// `eps`: how closely the point is placed, relative to the parameter. A point of an edge
    /// that is one of `known` is not looked for again.
    fn edge_chunks(&self) -> &[Vec<(Vec3, f64, f64, usize, usize)>; 4] {
        self.edge_accel.0.get_or_init(|| {
            const CHUNK: usize = 8;
            let sides = [(self.closed_u, 0, true), (self.closed_u, self.gnu - 1, true), (self.closed_v, 0, false), (self.closed_v, self.gnv - 1, false)];
            std::array::from_fn(|side| {
                let (closed, at, along_v) = sides[side];
                if closed {
                    return Vec::new();
                }
                let n = if along_v { self.gnv } else { self.gnu };
                let k = |m: usize| if along_v { at * self.gnv + m } else { m * self.gnv + at };
                let mut chunks = Vec::with_capacity(n.div_ceil(CHUNK));
                for m0 in (0..n).step_by(CHUNK) {
                    let m1 = (m0 + CHUNK).min(n);
                    let mut lo = self.grid[k(m0)].2;
                    let mut hi = lo;
                    let mut max_reach = 0.0f64;
                    for m in m0..m1 {
                        let idx = k(m);
                        let pt = self.grid[idx].2;
                        lo = lo.min(pt);
                        hi = hi.max(pt);
                        max_reach = max_reach.max(self.reach[idx]);
                    }
                    let c = (lo + hi) * 0.5;
                    let mut r = 0.0f64;
                    for m in m0..m1 {
                        r = r.max(self.grid[k(m)].2.distance(c));
                    }
                    chunks.push((c, r, max_reach, m0, m1));
                }
                chunks
            })
        })
    }

    fn nearest_on_edges(&self, p: Vec3, eps: f64, known: &[Foot], out: &mut (f64, Vec2)) {
        let sides = [(self.closed_u, 0, true), (self.closed_u, self.gnu - 1, true), (self.closed_v, 0, false), (self.closed_v, self.gnv - 1, false)];
        let chunks = self.edge_chunks();
        for (side, (closed, at, along_v)) in sides.into_iter().enumerate() {
            if closed {
                continue;
            }
            let n = if along_v { self.gnv } else { self.gnu };
            let k = |m: usize| if along_v { at * self.gnv + m } else { m * self.gnv + at };
            let dist = |m: usize| self.grid[k(m)].2.distance(p);
            for &(cc, cr, max_reach, m0, m1) in &chunks[side] {
                if p.distance(cc) - cr - max_reach >= out.0 {
                    continue;
                }
                for m in m0..m1 {
                    let d = dist(m);
                    if d - self.reach[k(m)] >= out.0 || (m > 0 && dist(m - 1) < d) || (m + 1 < n && dist(m + 1) < d) {
                        continue;
                    }
                    let (gu, gv, _) = self.grid[k(m)];
                    let uv = |t: f64| if along_v { (gu, t) } else { (t, gv) };
                    let par = |m: usize| if along_v { self.grid[k(m)].1 } else { self.grid[k(m)].0 };
                    // Half the slope of the squared distance along the edge, and the distance.
                    let slope = |t: f64| {
                        let (u, v) = uv(t);
                        let (s, su, sv) = self.derivs1(u, v);
                        let along = if along_v { sv } else { su };
                        ((s - p).dot(along), s.distance(p), along)
                    };
                    let (lo, hi) = (m.saturating_sub(1), (m + 1).min(n - 1));
                    let (mut a, mut b) = (par(lo), par(hi));
                    // The point found lies between a and b, no farther along from either than the
                    // edge can run in that stretch: once that cannot bring it nearer than `out`
                    // (nearly always after a few halvings), the rest is not worked out.
                    let there = &self.edge_speeds()[side][lo..hi];
                    let speed = there.iter().fold(0.0, |x: f64, y| x.max(y.first));
                    let beyond = |d: f64, a: f64, b: f64| d - speed * (b - a) > out.0 + 1e-6;
                    // (From the sample itself, as far as the farther end.)
                    if beyond(d, 0.0, (par(m) - a).max(b - par(m))) {
                        continue;
                    }
                    // The nearest point is an end of the edge, or where the slope turns upwards.
                    let (ga, da, along) = slope(a);
                    if beyond(da, a, b) {
                        continue;
                    }
                    if !known.is_empty() && there[1..].iter().all(|x| x.smooth) {
                        // Where the slope only rises, the edge has one nearest point there.
                        let second = there.iter().fold(0.0, |x: f64, y| x.max(y.second));
                        let least = along.length() - second * (b - a);
                        let rises = least > 0.0 && least * least > 1.01 * second * (da + speed * (b - a));
                        let (gu, gv, _) = self.grid[k(m)];
                        let on = |f: &Foot| if along_v { f.u == gu && f.v > a && f.v < b } else { f.v == gv && f.u > a && f.u < b };
                        if rises && known.iter().any(on) {
                            continue;
                        }
                    }
                    let t = if ga >= 0.0 {
                        a
                    } else if slope(b).0 <= 0.0 {
                        b
                    } else {
                        let mut lost = false;
                        while b - a > eps * (1.0 + b.abs()) {
                            let c = 0.5 * (a + b);
                            if c <= a || c >= b {
                                break;
                            }
                            let (g, d, _) = slope(c);
                            if g < 0.0 { a = c } else { b = c }
                            lost = beyond(d, a, b);
                            if lost {
                                break;
                            }
                        }
                        if lost {
                            continue;
                        }
                        0.5 * (a + b)
                    };
                    let (u, v) = uv(t);
                    let d = self.eval(u, v).distance(p);
                    if d < out.0 {
                        *out = (d, Vec2 { x: u, y: v });
                    }
                }
            }
        }
    }

    /// Is the line from the surface at (u, v) to `p` square to the surface there (along each
    /// direction the point is free to move in)?
    fn is_foot(&self, p: Vec3, u: f64, v: f64) -> bool {
        self.is_foot_at(p, u, v, self.derivs1(u, v))
    }

    /// `is_foot`, where the surface at (u, v) is known.
    fn is_foot_at(&self, p: Vec3, u: f64, v: f64, (s, su, sv): (Vec3, Vec3, Vec3)) -> bool {
        let r = s - p;
        let rl = r.length();
        let free = |t: Vec3, x: f64, (a, b): (f64, f64), closed: bool| {
            let g = r.dot(t);
            // (At an open end the distance may still fall outwards.)
            if !closed && ((x <= a && g > 0.0) || (x >= b && g < 0.0)) {
                return true;
            }
            g.abs() <= 1e-5 * rl * t.length() + 1e-12
        };
        free(su, u, self.domain_u(), self.closed_u) && free(sv, v, self.domain_v(), self.closed_v)
    }

    /// The closest point downhill from grid sample `k`: damped steps, none longer than the
    /// grid's there, that only ever come nearer.
    fn descend(&self, p: Vec3, k: usize) -> (f64, f64) {
        let (u, v, d) = self.descend_to(p, k, 0.0);
        // The last digits by Newton, where it stays.
        let (a, b) = self.newton_project(p, u, v);
        if self.eval(a, b).distance(p) <= d { (a, b) } else { (u, v) }
    }

    /// `descend`'s steps, until one is shorter than `short` of the domain (or none comes
    /// nearer): where they end, and the distance there.
    fn descend_to(&self, p: Vec3, k: usize, short: f64) -> (f64, f64, f64) {
        let (mut u, mut v, _) = self.grid[k];
        let (i, j) = (k / self.gnv, k % self.gnv);
        let mu = self.grid[(i + 1).min(self.gnu - 1) * self.gnv + j].0 - self.grid[i.saturating_sub(1) * self.gnv + j].0;
        let mv = self.grid[i * self.gnv + (j + 1).min(self.gnv - 1)].1 - self.grid[i * self.gnv + j.saturating_sub(1)].1;
        let ((ua, ub), (va, vb)) = (self.domain_u(), self.domain_v());
        let mut lam = 1e-3;
        let (mut s, mut su, mut sv) = self.derivs1(u, v);
        let mut d = s.distance(p);
        for _ in 0..80 {
            let r = s - p;
            let (f, g) = (r.dot(su), r.dot(sv));
            let (b11, b12, b22) = (su.dot(su), su.dot(sv), sv.dot(sv));
            let hold = |x: f64, a: f64, b: f64, g: f64, closed: bool| !closed && ((x <= a && g > 0.0) || (x >= b && g < 0.0));
            let (hu, hv) = (hold(u, ua, ub, f, self.closed_u), hold(v, va, vb, g, self.closed_v));
            let mut moved = false;
            while lam < 1e12 {
                let (a11, a22) = (b11 * (1.0 + lam) + 1e-300, b22 * (1.0 + lam) + 1e-300);
                let (du, dv) = match (hu, hv) {
                    (true, true) => (0.0, 0.0),
                    (true, false) => (0.0, -g / a22),
                    (false, true) => (-f / a11, 0.0),
                    (false, false) => {
                        let det = a11 * a22 - b12 * b12;
                        ((-f * a22 + g * b12) / det, (-g * a11 + f * b12) / det)
                    }
                };
                let mut nu = u + du.clamp(-mu, mu);
                let mut nv = v + dv.clamp(-mv, mv);
                if !self.closed_u {
                    nu = nu.clamp(ua, ub);
                }
                if !self.closed_v {
                    nv = nv.clamp(va, vb);
                }
                let n = self.derivs1(nu, nv);
                let nd = n.0.distance(p);
                if nd < d {
                    let small = d - nd < 1e-15 * (1.0 + d) || (nu - u).abs() < short * (ub - ua) && (nv - v).abs() < short * (vb - va);
                    (u, v, d) = (nu, nv, nd);
                    (s, su, sv) = n;
                    lam = (lam * 0.1).max(1e-12);
                    moved = !small;
                    break;
                }
                lam *= 8.0;
            }
            if !moved {
                break;
            }
        }
        (u, v, d)
    }

    pub fn newton_project(&self, p: Vec3, u: f64, v: f64) -> (f64, f64) {
        self.newton_project_past(p, u, v, 0.0)
    }

    /// Newton projection that may run past an open edge of the domain by `margin` (a fraction
    /// of the domain), on the end spans' polynomials carried on.
    pub fn newton_project_past(&self, p: Vec3, mut u: f64, mut v: f64, margin: f64) -> (f64, f64) {
        let (ua, ub) = self.domain_u();
        let (va, vb) = self.domain_v();
        let (mu, mv) = ((ub - ua) * margin, (vb - va) * margin);
        let (ua, ub, va, vb) = (ua - mu, ub + mu, va - mv, vb + mv);
        // Each step depends only on (u, v): a state seen before means the steps go round
        // a cycle (round-off keeping them from settling) until the 40 run out. The state
        // they end on is then known without taking them.
        const STEPS: usize = 40;
        let mut seen = [(0u64, 0u64); STEPS + 1];
        for it in 0..STEPS {
            let key = (u.to_bits(), v.to_bits());
            if let Some(back) = (1..=it.min(16)).find(|&k| seen[it - k] == key) {
                // States repeat with period `back` from step it - back on.
                let at = it - back + (STEPS - (it - back)) % back;
                let (bu, bv) = seen[at];
                return (f64::from_bits(bu), f64::from_bits(bv));
            }
            seen[it] = key;
            let Some(step) = self.newton_step(p, u, v, ((ua, ub), (va, vb))) else { break };
            if step.corner {
                break;
            }
            let (nu, nv) = (step.u, step.v);
            let done = (nu - u).abs() < 1e-15 * (1.0 + u.abs()) && (nv - v).abs() < 1e-15 * (1.0 + v.abs());
            u = nu;
            v = nv;
            if done {
                break;
            }
        }
        (u, v)
    }

    /// One of `newton_project_past`'s steps from (u, v), over the domain ((ua, ub), (va, vb)).
    /// `None` where the surface is degenerate.
    #[inline(always)]
    fn newton_step(&self, p: Vec3, u: f64, v: f64, ((ua, ub), (va, vb)): ((f64, f64), (f64, f64))) -> Option<Step> {
        let d = self.derivs(u, v);
        let r = d[0][0] - p;
        let (su, sv) = (d[1][0], d[0][1]);
        let (f, g) = (r.dot(su), r.dot(sv));
        let a11 = su.dot(su) + r.dot(d[2][0]);
        let a12 = su.dot(sv) + r.dot(d[1][1]);
        let a22 = sv.dot(sv) + r.dot(d[0][2]);
        let det = a11 * a22 - a12 * a12;
        let (mut du, mut dv) = if det > 1e-300 && a11 > 0.0 {
            ((-f * a22 + g * a12) / det, (-g * a11 + f * a12) / det)
        } else {
            // Gradient step (Gauss-Newton without second derivatives).
            let (b11, b12, b22) = (su.dot(su), su.dot(sv), sv.dot(sv));
            let det2 = b11 * b22 - b12 * b12;
            if det2.abs() < 1e-300 {
                return None;
            }
            ((-f * b22 + g * b12) / det2, (-g * b11 + f * b12) / det2)
        };
        // On an open edge of the domain with the step pointing out of it, the closest
        // point is along that edge: a one-dimensional step there. (The coupled step's
        // other half assumes the parameter that is held could move, and can stall
        // millimetres from the point, e.g. along a loft's top edge.)
        let out_u = !self.closed_u && ((u <= ua && du < 0.0) || (u >= ub && du > 0.0));
        let out_v = !self.closed_v && ((v <= va && dv < 0.0) || (v >= vb && dv > 0.0));
        if out_u && out_v {
            return Some(Step { u, v, corner: true, sure: false });
        } else if out_v {
            dv = 0.0;
            du = -f / if a11 > 0.0 { a11 } else { su.dot(su).max(1e-300) };
        } else if out_u {
            du = 0.0;
            dv = -g / if a22 > 0.0 { a22 } else { sv.dot(sv).max(1e-300) };
        }
        let (lu, lv) = ((ub - ua) * 0.25, (vb - va) * 0.25);
        du = du.clamp(-lu, lu);
        dv = dv.clamp(-lv, lv);
        let (mut nu, mut nv) = (u + du, v + dv);
        if !self.closed_u {
            nu = nu.clamp(ua, ub);
        }
        if !self.closed_v {
            nv = nv.clamp(va, vb);
        }
        // (Along a held edge only the other direction counts.)
        let sure = match (out_u, out_v) {
            (false, false) => a11 > 0.1 * su.dot(su) && a22 > 0.1 * sv.dot(sv) && det > 1e-3 * a11 * a22,
            (false, true) => a11 > 0.1 * su.dot(su),
            _ => a22 > 0.1 * sv.dot(sv),
        };
        Some(Step { u: nu, v: nv, corner: false, sure })
    }

    /// The sample grid as quads (corner indices into `grid_point`), for ray seeds and boxes.
    pub fn grid_dims(&self) -> (usize, usize) {
        (self.gnu, self.gnv)
    }
    pub fn grid_point(&self, i: usize, j: usize) -> (f64, f64, Vec3) {
        self.grid[i * self.gnv + j]
    }

    /// The sample grid's cells (i, j) whose box `meets` accepts, in order. A cell's box holds
    /// its corners and middle, grown by twice how far the middle lies off the corners' mean.
    pub fn cells_met(&self, meets: impl Fn(Vec3, Vec3) -> bool) -> Vec<(usize, usize)> {
        let (nu, nv) = (self.gnu.saturating_sub(1), self.gnv.saturating_sub(1));
        let across = nv.div_ceil(BLOCK);
        let [cells, blocks] = self.cells.0.get_or_init(|| {
            let none = (v3(f64::INFINITY, f64::INFINITY, f64::INFINITY), v3(f64::NEG_INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY));
            let (mut cells, mut blocks) = (Vec::with_capacity(nu * nv), vec![none; nu.div_ceil(BLOCK) * across]);
            for i in 0..nu {
                for j in 0..nv {
                    let c = [self.grid_point(i, j), self.grid_point(i + 1, j), self.grid_point(i, j + 1), self.grid_point(i + 1, j + 1)];
                    let (mut lo, mut hi) = (c[0].2, c[0].2);
                    for k in &c {
                        lo = lo.min(k.2);
                        hi = hi.max(k.2);
                    }
                    let mid = self.eval((c[0].0 + c[3].0) / 2.0, (c[0].1 + c[3].1) / 2.0);
                    let bil = (c[0].2 + c[1].2 + c[2].2 + c[3].2) * 0.25;
                    let g = 2.0 * mid.distance(bil) + 1e-6 * (1.0 + (hi - lo).length());
                    let (lo, hi) = (lo.min(mid) - v3(g, g, g), hi.max(mid) + v3(g, g, g));
                    cells.push((lo, hi));
                    let b = &mut blocks[i / BLOCK * across + j / BLOCK];
                    // (A hair wider, for round-off where a box only touches.)
                    let e = 1e-9 * (1.0 + lo.length() + hi.length());
                    *b = (b.0.min(lo - v3(e, e, e)), b.1.max(hi + v3(e, e, e)));
                }
            }
            [cells, blocks]
        });
        let mut out = Vec::new();
        for (b, x) in blocks.iter().enumerate() {
            if !meets(x.0, x.1) {
                continue;
            }
            let (i0, j0) = (b / across * BLOCK, b % across * BLOCK);
            for i in i0..(i0 + BLOCK).min(nu) {
                for j in j0..(j0 + BLOCK).min(nv) {
                    let x = &cells[i * nv + j];
                    if meets(x.0, x.1) {
                        out.push((i, j));
                    }
                }
            }
        }
        out.sort_unstable();
        out
    }

    pub fn hull_box(&self) -> (Vec3, Vec3) {
        let (mut lo, mut hi) = (self.ctrl[0], self.ctrl[0]);
        for &p in &self.ctrl {
            lo = lo.min(p);
            hi = hi.max(p);
        }
        (lo, hi)
    }

    /// Distinct knots strictly inside (a, b) along u (`along_u`) or v.
    pub fn breaks(&self, along_u: bool, a: f64, b: f64) -> Vec<f64> {
        let (k, d, n, closed) = if along_u { (&self.ku, self.du, self.nu, self.closed_u) } else { (&self.kv, self.dv, self.nv, self.closed_v) };
        let (lo, hi) = if a < b { (a, b) } else { (b, a) };
        let (da, db) = (k[d], k[n]);
        let per = db - da;
        let mut out = Vec::new();
        let shifts: &[f64] = if closed { &[-2.0, -1.0, 0.0, 1.0, 2.0] } else { &[0.0] };
        for &s in shifts {
            for &x in &k[d..=n] {
                let t = x + s * per;
                if t > lo + 1e-12 && t < hi - 1e-12 {
                    out.push(t);
                }
            }
        }
        out.sort_by(f64::total_cmp);
        out.dedup_by(|a, b| (*a - *b).abs() < 1e-12);
        out
    }

    pub fn transformed(&self, f: impl Fn(Vec3) -> Vec3) -> SplineSurface {
        SplineSurface::new(self.du, self.dv, self.ku.clone(), self.kv.clone(), self.nu, self.nv, self.ctrl.iter().map(|&p| f(p)).collect(), self.weights.clone(), self.closed_u, self.closed_v, self.tol)
    }

    /// Do all its control points lie in one plane (to 1e-9 mm)?
    pub fn is_flat(&self) -> bool {
        *self.flat.0.get_or_init(|| {
            let p0 = self.ctrl[0];
            let far = self.ctrl.iter().copied().max_by(|a, c| a.distance(p0).total_cmp(&c.distance(p0))).unwrap_or(p0);
            let d = far - p0;
            let n = self.ctrl.iter().map(|&p| d.cross(p - p0)).max_by(|a, c| a.length().total_cmp(&c.length()));
            n.and_then(|n| n.try_normalized()).is_some_and(|n| self.ctrl.iter().all(|&p| (p - p0).dot(n).abs() < 1e-9))
        })
    }

    /// The same surface moved rigidly by `fr` (orthonormal, right-handed): its control points
    /// and its sample grid moved with it, not sampled again (a rigid motion keeps distances,
    /// so the blocks keep their radii). Like `transformed`, the copy does not keep `base`.
    pub fn placed_rigid(&self, fr: &Frame) -> SplineSurface {
        SplineSurface {
            du: self.du,
            dv: self.dv,
            ku: self.ku.clone(),
            kv: self.kv.clone(),
            nu: self.nu,
            nv: self.nv,
            ctrl: self.ctrl.iter().map(|&p| fr.to_world(p)).collect(),
            weights: self.weights.clone(),
            closed_u: self.closed_u,
            closed_v: self.closed_v,
            tol: self.tol,
            grid: self.grid.iter().map(|&(u, v, p)| (u, v, fr.to_world(p))).collect(),
            reach: self.reach.clone(),
            reach_most: self.reach_most,
            gnu: self.gnu,
            gnv: self.gnv,
            blocks: self.blocks.iter().map(|&(c, r, i, j)| (fr.to_world(c), r, i, j)).collect(),
            base: None,
            memo: ProjMemo::default(),
            speeds: self.speeds.clone(),
            cells: Cells::default(),
            bu: self.bu.clone(),
            bv: self.bv.clone(),
            fp: FpCache::default(),
            block_tree: BlockTree::default(),
            edge_accel: EdgeAccel::default(),
            flat: FlatMemo::default(),
        }
    }

    /// The same surface with u running backwards: S'(u, v) = S(a + b - u, v).
    pub fn reversed_u(&self) -> SplineSurface {
        let (a, b) = self.domain_u();
        let ku: Vec<f64> = self.ku.iter().rev().map(|k| a + b - k).collect();
        let mut ctrl = Vec::with_capacity(self.ctrl.len());
        let mut w = Vec::new();
        for i in (0..self.nu).rev() {
            for j in 0..self.nv {
                ctrl.push(self.ctrl[i * self.nv + j]);
                if !self.weights.is_empty() {
                    w.push(self.weights[i * self.nv + j]);
                }
            }
        }
        SplineSurface::new(self.du, self.dv, ku, self.kv.clone(), self.nu, self.nv, ctrl, w, self.closed_u, self.closed_v, self.tol)
    }

    /// The same surface carried on past its open edges: by `ext` (parameter lengths: u start,
    /// u end, v start, v end) on each end span's own polynomial, so it is smooth (C2 and
    /// more) across the old edge and has the same parameters as `this` inside the old domain.
    /// Each end span is made a Bezier piece by knot insertion, and the piece is carried on by
    /// de Casteljau's construction past its end. `None` where an end span is too short to
    /// carry on that far, or a weight would fall to zero. A closed direction is not extended.
    pub fn extended(this: &Arc<SplineSurface>, ext: [f64; 4]) -> Option<SplineSurface> {
        SplineSurface::extended_by(this, ext, false)
    }

    /// How far `extended` carries each edge on (u start, u end, v start, v end; parameter
    /// lengths): a little under three times its end span.
    pub fn carries_on_by(&self) -> [f64; 4] {
        let ends = |p: usize, k: &[f64], n: usize| {
            let (a, b) = (k[p], k[n]);
            let first = k[p..=n].iter().copied().filter(|&x| x > a).fold(b, f64::min) - a;
            let last = b - k[p..=n].iter().copied().filter(|&x| x < b).fold(a, f64::max);
            [2.99 * first, 2.99 * last]
        };
        let (u, v) = (ends(self.du, &self.ku, self.nu), ends(self.dv, &self.kv, self.nv));
        [u[0], u[1], v[0], v[1]]
    }

    /// As `extended`, but straight on from the old edge, tangent to the surface there (C1), so
    /// as far as is asked however short its end spans are.
    pub fn extended_straight(this: &Arc<SplineSurface>, ext: [f64; 4]) -> Option<SplineSurface> {
        SplineSurface::extended_by(this, ext, true)
    }

    fn extended_by(this: &Arc<SplineSurface>, ext: [f64; 4], straight: bool) -> Option<SplineSurface> {
        let rational = !this.weights.is_empty();
        let (nu, nv) = (this.nu, this.nv);
        let h = |i: usize| {
            let w = if rational { this.weights[i] } else { 1.0 };
            let p = this.ctrl[i];
            [p.x * w, p.y * w, p.z * w, w]
        };
        // Rows along u, one per v index.
        let mut ku = this.ku.clone();
        let mut cols: Vec<Vec<[f64; 4]>> = (0..nv).map(|j| (0..nu).map(|i| h(i * nv + j)).collect()).collect();
        if !this.closed_u {
            let mut k = Vec::new();
            for c in cols.iter_mut() {
                let (kk, pts) = extend_bspline(this.du, &this.ku, c, ext[0], ext[1], straight)?;
                k = kk;
                *c = pts;
            }
            ku = k;
        }
        let nu2 = cols[0].len();
        // Then along v, one per u index.
        let mut kv = this.kv.clone();
        let mut rows: Vec<Vec<[f64; 4]>> = (0..nu2).map(|i| (0..nv).map(|j| cols[j][i]).collect()).collect();
        if !this.closed_v {
            let mut k = Vec::new();
            for r in rows.iter_mut() {
                let (kk, pts) = extend_bspline(this.dv, &this.kv, r, ext[2], ext[3], straight)?;
                k = kk;
                *r = pts;
            }
            kv = k;
        }
        let nv2 = rows[0].len();
        let wmax = rows.iter().flatten().map(|p| p[3]).fold(0.0, f64::max);
        let mut ctrl = Vec::with_capacity(nu2 * nv2);
        let mut w = Vec::new();
        for r in &rows {
            for p in r {
                if p[3] <= 1e-6 * wmax {
                    return None;
                }
                ctrl.push(Vec3 { x: p[0] / p[3], y: p[1] / p[3], z: p[2] / p[3] });
                if rational {
                    w.push(p[3]);
                }
            }
        }
        let mut s = SplineSurface::new(this.du, this.dv, ku, kv, nu2, nv2, ctrl, w, this.closed_u, this.closed_v, this.tol);
        s.base = Some(this.base.clone().unwrap_or_else(|| this.clone()));
        Some(s)
    }

    /// One surface, or one carried on past the other's edges (or both carried on from one):
    /// the same surface with the same parameters where both are defined.
    pub fn same_surface(a: &Arc<SplineSurface>, b: &Arc<SplineSurface>) -> bool {
        if Arc::ptr_eq(a, b) || a == b {
            return true;
        }
        let (ra, rb) = (a.base.as_ref().unwrap_or(a), b.base.as_ref().unwrap_or(b));
        (a.base.is_some() || b.base.is_some()) && (Arc::ptr_eq(ra, rb) || ra == rb)
    }

    /// The iso-curve at fixed u (a B-spline in v) or fixed v (in u).
    pub fn iso(&self, along_v: bool, at: f64) -> SplineCurve {
        let rational = !self.weights.is_empty();
        let (d, k, n, m) = if along_v { (self.du, &self.ku, self.nu, self.nv) } else { (self.dv, &self.kv, self.nv, self.nu) };
        let span = find_span(d, k, n, at);
        let b = ders_basis(span, at, d, 0, k);
        let mut ctrl = Vec::with_capacity(m);
        let mut ws = Vec::new();
        for j in 0..m {
            let (mut a, mut w) = (Vec3::ZERO, 0.0);
            for i in 0..=d {
                let ii = span - d + i;
                let idx = if along_v { ii * self.nv + j } else { j * self.nv + ii };
                let wi = if rational { self.weights[idx] } else { 1.0 };
                a = a + self.ctrl[idx] * (b[0][i] * wi);
                w += b[0][i] * wi;
            }
            if rational {
                ctrl.push(a * (1.0 / w));
                ws.push(w);
            } else {
                ctrl.push(a);
            }
        }
        let (deg, knots) = if along_v { (self.dv, self.kv.clone()) } else { (self.du, self.ku.clone()) };
        SplineCurve::new(deg, knots, ctrl, ws, false, self.tol)
    }
}

/// Insert knot `t` once (Boehm) into a B-spline of degree `p` with homogeneous points.
fn insert_knot(p: usize, knots: &mut Vec<f64>, pts: &mut Vec<[f64; 4]>, t: f64) {
    let n = pts.len();
    let k = find_span(p, knots, n, t);
    let mut out = Vec::with_capacity(n + 1);
    for i in 0..=n {
        if i + p <= k {
            out.push(pts[i]);
        } else if i > k {
            out.push(pts[i - 1]);
        } else {
            let a = (t - knots[i]) / (knots[i + p] - knots[i]);
            let (x, y) = (pts[i - 1], pts[i]);
            out.push([0, 1, 2, 3].map(|c| (1.0 - a) * x[c] + a * y[c]));
        }
    }
    knots.insert(k + 1, t);
    *pts = out;
}

/// A clamped B-spline (degree `p`, homogeneous points) carried on by `lo` before its start
/// and `hi` past its end on its end spans' polynomials (or `straight` on): its new knots and
/// points.
fn extend_bspline(p: usize, knots: &[f64], pts: &[[f64; 4]], lo: f64, hi: f64, straight: bool) -> Option<(Vec<f64>, Vec<[f64; 4]>)> {
    let mut k = knots.to_vec();
    let mut q = pts.to_vec();
    if hi > 0.0 {
        extend_end(p, &mut k, &mut q, hi, straight)?;
    }
    if lo > 0.0 {
        // The start is the end of the reversed spline.
        let (a, b) = (k[p], k[q.len()]);
        let mut kr: Vec<f64> = k.iter().rev().map(|x| a + b - x).collect();
        let mut qr: Vec<[f64; 4]> = q.iter().rev().copied().collect();
        extend_end(p, &mut kr, &mut qr, lo, straight)?;
        let old = k.clone();
        // Back, with the knots kept exactly (round trips of a + b - x round off).
        k = kr.iter().rev().map(|x| a + b - x).map(|x| old.iter().copied().find(|&o| (o - x).abs() <= 1e-12 * (1.0 + o.abs())).unwrap_or(x)).collect();
        for x in k[..=p].iter_mut() {
            *x = a - lo;
        }
        q = qr.into_iter().rev().collect();
    }
    Some((k, q))
}

fn extend_end(p: usize, k: &mut Vec<f64>, q: &mut Vec<[f64; 4]>, by: f64, straight: bool) -> Option<()> {
    let n = q.len();
    let b = k[n];
    // The last span [a, b], as a Bezier piece: its start knot to multiplicity p.
    let a = k[..n].iter().copied().filter(|&x| x < b).fold(f64::NEG_INFINITY, f64::max);
    if !(a.is_finite() && b > a) {
        return None;
    }
    if straight {
        // Its Bezier points evenly along the end tangent (of the homogeneous curve).
        let (e, d) = (q[n - 1], [0, 1, 2, 3].map(|c| (q[n - 1][c] - q[n - 2][c]) / (b - a)));
        q.extend((1..=p).map(|j| [0, 1, 2, 3].map(|c| e[c] + d[c] * by * j as f64)));
        k.truncate(n);
        k.extend(std::iter::repeat_n(b, p));
        k.extend(std::iter::repeat_n(b + by, p + 1));
        return Some(());
    }
    // Not much further than the span is long: a polynomial wanders off past that.
    let s = (b + by - a) / (b - a);
    if s > 4.0 {
        return None;
    }
    let mult = k.iter().filter(|&&x| x == a).count();
    for _ in mult..p {
        insert_knot(p, k, q, a);
    }
    let n = q.len();
    // A new span [b, b + by] on the same polynomial: its Bezier points are the blossom
    // values f(1, .., 1, s, .., s) of the last piece (local parameter 0 at a, 1 at b),
    // de Casteljau at s on the piece's last j + 1 points.
    let last: Vec<[f64; 4]> = q[n - p - 1..].to_vec();
    for j in 1..=p {
        let mut lv: Vec<[f64; 4]> = last[p - j..].to_vec();
        for r in 1..=j {
            for i in 0..=j - r {
                lv[i] = [0, 1, 2, 3].map(|c| (1.0 - s) * lv[i][c] + s * lv[i + 1][c]);
            }
        }
        q.push(lv[0]);
    }
    // Knots: b down to multiplicity p, then the new end.
    k.truncate(n);
    k.extend(std::iter::repeat_n(b, p));
    k.extend(std::iter::repeat_n(b + by, p + 1));
    Some(())
}

fn sample_params(knots: &[f64], p: usize, n: usize, per_span: usize) -> Vec<f64> {
    let (a, b) = (knots[p], knots[n]);
    let mut ks: Vec<f64> = knots[p..=n].to_vec();
    ks.dedup();
    let mut out = Vec::new();
    for w in ks.windows(2) {
        for j in 0..per_span {
            out.push(w[0] + (w[1] - w[0]) * j as f64 / per_span as f64);
        }
    }
    out.push(b);
    if out.len() < 2 {
        out = vec![a, b];
    }
    out
}

/// The exact rational quadratic of a circular arc in the XY plane of `f`, radius `r`, from
/// angle `a0` sweeping `sweep` (either sign): (knots, control points, weights), with the
/// parameter running over [0, 1].
pub fn arc_nurbs(f: &Frame, r: f64, a0: f64, sweep: f64) -> (Vec<f64>, Vec<Vec3>, Vec<f64>) {
    let narcs = ((sweep.abs() / (std::f64::consts::FRAC_PI_2 + 1e-9)).ceil() as usize).max(1);
    let d = sweep / narcs as f64;
    let w1 = (d / 2.0).dcos();
    let at = |a: f64| f.to_world(v3(r * a.dcos(), r * a.dsin(), 0.0));
    let mut ctrl = vec![at(a0)];
    let mut w = vec![1.0];
    let mut interior = Vec::new();
    for k in 0..narcs {
        let (s, e) = (a0 + d * k as f64, a0 + d * (k + 1) as f64);
        let m = (s + e) / 2.0;
        let mid = f.to_world(v3(r * m.dcos() / w1, r * m.dsin() / w1, 0.0));
        ctrl.push(mid);
        w.push(w1);
        ctrl.push(at(e));
        w.push(1.0);
        if k + 1 < narcs {
            let t = (k + 1) as f64 / narcs as f64;
            interior.push(t);
            interior.push(t);
        }
    }
    (clamped_knots(2, 0.0, 1.0, &interior), ctrl, w)
}

/// A full turn of a rational quadratic circle (unit radius in the XY plane of `f`), its
/// parameter scaled onto [0, 2pi] so it can close on itself.
pub fn circle_nurbs(f: &Frame, r: f64) -> SplineCurve {
    let (k, c, w) = arc_nurbs(f, r, 0.0, TAU);
    SplineCurve::new(2, k.iter().map(|x| x * TAU).collect(), c, w, true, 0.0)
}

impl SplineSurface {
    /// The exact NURBS surface swept by a profile in the (radial, axial) half-plane of `f`
    /// turning a full turn about f.z: u round the axis (closed, over [0, 2pi]), v along the
    /// profile (`profile` gives knots, (r, z) control points and weights; `closed_v` for a
    /// closed profile running over [0, 2pi]).
    pub fn revolution(f: &Frame, dv: usize, kv: Vec<f64>, rz: &[(f64, f64)], wv: &[f64], closed_v: bool) -> SplineSurface {
        let (ku, cu, wu) = arc_nurbs(&Frame::WORLD, 1.0, 0.0, TAU);
        let ku: Vec<f64> = ku.iter().map(|x| x * TAU).collect();
        let (nu, nv) = (cu.len(), rz.len());
        let rational = true;
        let mut ctrl = Vec::with_capacity(nu * nv);
        let mut w = Vec::with_capacity(nu * nv);
        for i in 0..nu {
            for j in 0..nv {
                let (r, z) = rz[j];
                ctrl.push(f.origin + (f.x * cu[i].x + f.y * cu[i].y) * r + f.z * z);
                w.push(wu[i] * if wv.is_empty() { 1.0 } else { wv[j] });
            }
        }
        let _ = rational;
        SplineSurface::new(2, dv, ku, kv, nu, nv, ctrl, w, true, closed_v, 0.0)
    }

    /// A flat patch: o + x u + y v over the given window, (u, v) mapped onto [0, 1]^2.
    pub fn flat(f: &Frame, u: (f64, f64), v: (f64, f64)) -> SplineSurface {
        let k = clamped_knots(1, 0.0, 1.0, &[]);
        let at = |a: f64, b: f64| f.origin + f.x * a + f.y * b;
        let ctrl = vec![at(u.0, v.0), at(u.0, v.1), at(u.1, v.0), at(u.1, v.1)];
        SplineSurface::new(1, 1, k.clone(), k, 2, 2, ctrl, Vec::new(), false, false, 0.0)
    }
}

#[cfg(test)]
mod tests {
    use crate::math::Math;
    use super::{SplineCurve, Vec3};

    /// A long winding curve: looked through a heap of samples at a time, the nearest point is
    /// the very one found looking through all of them.
    #[test]
    fn the_nearest_point_on_a_long_curve_is_the_same_by_heaps() {
        let at = |i: usize| {
            let a = i as f64 * 0.05;
            let r = 10.0 + 3.0 * (7.3 * a).dcos();
            Vec3 { x: r * a.dcos(), y: r * a.dsin(), z: 3.0 * (7.3 * a).dsin() + 0.2 * a }
        };
        let n = 900;
        let mut knots = vec![0.0; 4];
        knots.extend((1..n - 3).map(|i| i as f64));
        knots.extend([(n - 3) as f64; 4]);
        let c = SplineCurve::new(3, knots, (0..n).map(at).collect(), Vec::new(), false, 0.0);
        assert!(c.heaps.len() > 10);
        let mut plain = c.clone();
        plain.heaps = Vec::new();
        for i in 0..400 {
            let q = at((i * 37) % n);
            let off = 0.02 * (i % 97) as f64;
            let p = Vec3 { x: q.x + off, y: q.y - 0.7 * off, z: q.z + 0.4 * off };
            assert_eq!(c.project(p).to_bits(), plain.project(p).to_bits(), "from {p:?}");
        }
    }

    /// The unrolled basis functions agree with the general ones to the bit, inside spans, at
    /// knots and across repeated knots.
    #[test]
    fn unrolled_basis_is_the_general_one() {
        for p in 1..=5usize {
            let mut knots = vec![0.0; p + 1];
            knots.extend([0.31, 0.5, 0.5, 0.92, 1.7]);
            knots.extend(vec![2.3; p + 1]);
            let n = knots.len() - p - 1;
            for k in 0..=230 {
                let t = k as f64 / 100.0;
                let i = super::find_span(p, &knots, n, t);
                for nd in 0..=2 {
                    let (a, b) = (super::ders_basis(i, t, p, nd, &knots), super::ders_basis_any(i, t, p, nd, &knots));
                    for (x, y) in a.iter().flatten().zip(b.iter().flatten()) {
                        assert_eq!(x + 0.0, y + 0.0, "degree {p}, order {nd}, t {t}");
                    }
                }
            }
        }
    }

    use super::*;
    use crate::vec::v3;

    /// Wavy surfaces of the kinds lofts, fits and fillets make: degrees, and rational or not.
    fn wavy() -> Vec<SplineSurface> {
        [(3, 3, false), (5, 5, false), (5, 2, true), (2, 3, true), (3, 1, false)]
            .map(|(du, dv, rational)| {
                let (nu, nv) = (du + 4, dv + 4);
                let mut ctrl = Vec::new();
                let mut w = Vec::new();
                for i in 0..nu {
                    for j in 0..nv {
                        let (x, y) = (i as f64, j as f64);
                        ctrl.push(v3(5.0 * x + (y * 0.7).dsin(), 4.0 * y, 3.0 * (0.8 * x).dsin() * (0.6 * y).dcos()));
                        w.push(1.0 + 0.3 * ((3 * i + 2 * j) % 4) as f64);
                    }
                }
                let knots = |d: usize| clamped_knots(d, 0.0, 1.0, &[0.2, 0.45, 0.8]);
                SplineSurface::new(du, dv, knots(du), knots(dv), nu, nv, ctrl, if rational { w } else { Vec::new() }, false, false, 0.0)
            })
            .into()
    }

    /// Points over, under, on and past the edges of `s`.
    fn around(s: &SplineSurface) -> Vec<Vec3> {
        let mut out = Vec::new();
        for k in 0..400 {
            let f = |a: f64| (k as f64 * a + 0.31).fract();
            let (q, su, sv) = s.derivs1(f(0.618_033_988), f(0.754_877_666));
            let h = [0.0, 1e-12, 1e-9, 1e-6, 1e-3, 0.2, 2.0, 15.0][k % 8] * if k % 3 == 0 { -1.0 } else { 1.0 };
            let past = if k % 5 == 0 { v3(30.0 * f(0.37) - 15.0, 30.0 * f(0.71) - 15.0, 0.0) } else { Vec3::ZERO };
            out.push(q + su.cross(sv).try_normalized().unwrap() * h + past);
        }
        out
    }

    /// `side` has the sign a full projection gives, and `project_nearly` finds as near a point.
    #[test]
    fn quick_projections_agree_with_the_full_one() {
        for s in wavy() {
            let mut quick = 0;
            for p in around(&s) {
                quick += s.side_quickly(p).is_some() as usize;
                let (side, near) = (s.side(p), s.project_nearly(p));
                let uv = s.project(p);
                let (q, su, sv) = s.derivs1(uv.x, uv.y);
                let (r, d) = (p - q, (p - q).length());
                let want = if d < 1e-14 { 0.0 } else { d * r.dot(su.cross(sv).try_normalized().unwrap()).signum() };
                assert!((side - want).abs() < 1e-9 && (side > 0.0, side < 0.0) == (want > 0.0, want < 0.0), "{}x{} {p:?}: {side} for {want}", s.du, s.dv);
                assert!((s.eval(near.x, near.y).distance(p) - d).abs() < 1e-9, "{}x{} {p:?}: {near:?} for {uv:?}", s.du, s.dv);
            }
            assert!(quick > 200, "only {quick} settled quickly");
        }
    }

    /// The bounds that let edges and curves be passed over hold.
    #[test]
    fn bounds_hold() {
        for s in wavy() {
            for (side, speeds) in s.edge_speeds().iter().enumerate() {
                let (along_v, end) = (side < 2, side % 2 == 1);
                for (m, x) in speeds.iter().enumerate() {
                    let par = |m: usize| if along_v { s.grid[m].1 } else { s.grid[m * s.gnv].0 };
                    for k in 1..10 {
                        let t = par(m) + (par(m + 1) - par(m)) * k as f64 / 10.0;
                        let e = if end { 1.0 } else { 0.0 };
                        let d = if along_v { s.derivs(e, t) } else { s.derivs(t, e) };
                        let (d1, d2) = if along_v { (d[0][1], d[0][2]) } else { (d[1][0], d[2][0]) };
                        assert!(d1.length() <= x.first * (1.0 + 1e-9) && d2.length() <= x.second * (1.0 + 1e-9) + 1e-9, "side {side}, {m}");
                    }
                }
            }
            let c = s.iso(true, 0.4);
            for p in around(&s) {
                let d = c.eval(c.project(p)).distance(p);
                assert!(!c.clear_of(p, d), "{p:?} at {d}");
            }
        }
    }

    /// The search along the open edges gives up on a stretch only when nothing nearer is there:
    /// it finds the same point from nothing known and from a distance hardly farther known.
    #[test]
    fn a_nearer_point_on_an_edge_is_never_passed_by() {
        for s in wavy() {
            for p in around(&s) {
                let find = |known: f64| {
                    let mut out = (known, Vec2::ZERO);
                    s.nearest_on_edges(p, 1e-15, &[], &mut out);
                    out
                };
                let all = find(f64::INFINITY);
                for known in [all.0 + 1e-5, all.0 + 0.1, 1.5 * all.0 + 1e-5] {
                    assert_eq!(find(known).0, all.0, "{p:?} from {known}");
                }
            }
        }
    }

    /// The blocks a ray misses hold no cell it meets, and cells come in order.
    #[test]
    fn cells_met_are_all_of_them() {
        for s in wavy() {
            for k in 0..40 {
                let x = k as f64;
                let meets = |lo: Vec3, hi: Vec3| lo.x <= x && x <= hi.x && lo.y <= 0.5 * x && 0.5 * x <= hi.y;
                let got = s.cells_met(meets);
                let cells = &s.cells.0.get().unwrap()[0];
                let want: Vec<(usize, usize)> = (0..cells.len()).filter(|&i| meets(cells[i].0, cells[i].1)).map(|i| (i / (s.gnv - 1), i % (s.gnv - 1))).collect();
                assert_eq!(got, want);
            }
        }
    }

    #[test]
    fn hermite_chain_passes_through_points() {
        let ps: Vec<Vec3> = (0..5).map(|i| v3(i as f64, (i as f64).dsin(), 0.0)).collect();
        let ds: Vec<Vec3> = (0..5).map(|i| v3(1.0, (i as f64).dcos(), 0.0)).collect();
        let ts: Vec<f64> = (0..5).map(|i| i as f64).collect();
        let c = SplineCurve::hermite(&ts, &ps, &ds, false, 0.0);
        for i in 0..5 {
            assert!(c.eval(ts[i]).distance(ps[i]) < 1e-12);
            assert!(c.deriv(ts[i]).distance(ds[i]) < 1e-9, "{i} {:?}", c.deriv(ts[i]));
        }
        let t = c.project(v3(2.3, 2.3f64.dsin() + 0.01, 0.0));
        assert!((t - 2.3).abs() < 0.02);
    }

    #[test]
    fn rational_arc_is_exact() {
        let (k, c, w) = arc_nurbs(&Frame::WORLD, 2.0, 0.3, 4.0);
        let s = SplineCurve::new(2, k, c, w, false, 0.0);
        for j in 0..=50 {
            let p = s.eval(j as f64 / 50.0);
            assert!((p.length() - 2.0).abs() < 1e-12);
        }
        assert!((s.length(0.0, 1.0) - 8.0).abs() < 1e-6, "{}", s.length(0.0, 1.0));
        // Derivative against a difference.
        let h = 1e-6;
        let d = (s.eval(0.4 + h) - s.eval(0.4 - h)) * (0.5 / h);
        assert!(d.distance(s.deriv(0.4)) < 1e-5);
    }

    #[test]
    fn closed_interpolation_is_periodic() {
        let ps: Vec<Vec3> = (0..8).map(|i| {
            let a = TAU * i as f64 / 8.0;
            v3(3.0 * a.dcos(), 2.0 * a.dsin(), 0.0)
        }).collect();
        let c = SplineCurve::interpolate(&ps, true);
        assert!(c.closed);
        assert!(c.eval(0.0).distance(c.eval(TAU)) < 1e-12);
        assert!(c.deriv(1e-9).distance(c.deriv(TAU - 1e-9)) < 1e-6);
        for p in &ps {
            let t = c.project(*p);
            assert!(c.eval(t).distance(*p) < 1e-9);
        }
    }

    #[test]
    fn extended_surface_carries_on_smoothly() {
        // Rational (an arc in u, three spans) by a cubic with an inner knot in v.
        let (ku, cu, wu) = arc_nurbs(&Frame::WORLD, 5.0, 0.2, 4.5);
        let nu = cu.len();
        let kv = clamped_knots(3, 0.0, 2.0, &[0.7]);
        let nv = 5;
        let mut ctrl = Vec::new();
        let mut w = Vec::new();
        for i in 0..nu {
            for j in 0..nv {
                let jj = j as f64;
                ctrl.push(cu[i] * (1.0 + 0.1 * jj) + v3(0.0, 0.0, 3.0 * jj) + v3(0.2 * jj * jj, 0.0, 0.0));
                w.push(wu[i]);
            }
        }
        let s = Arc::new(SplineSurface::new(2, 3, ku, kv, nu, nv, ctrl, w, false, false, 0.0));
        let e = SplineSurface::extended(&s, [0.1, 0.15, 0.3, 0.4]).unwrap();
        assert_eq!(e.domain_u(), (-0.1, 1.15));
        assert_eq!(e.domain_v(), (-0.3, 2.4));
        assert!(SplineSurface::same_surface(&s, &Arc::new(e.clone())));
        // The same surface, with the same parameters, inside the old domain.
        for i in 0..=20 {
            for j in 0..=20 {
                let (u, v) = (i as f64 / 20.0, 2.0 * j as f64 / 20.0);
                let (a, b) = (s.derivs(u, v), e.derivs(u, v));
                for (x, y) in [(a[0][0], b[0][0]), (a[1][0], b[1][0]), (a[0][1], b[0][1]), (a[2][0], b[2][0]), (a[0][2], b[0][2]), (a[1][1], b[1][1])] {
                    assert!(x.distance(y) < 1e-9 * (1.0 + x.length()), "{u} {v}: {x:?} {y:?}");
                }
            }
        }
        // Past the edges: the end spans' polynomials carried on (what the old surface
        // evaluates to there), and second derivatives continuous across the old edges.
        for (u, v) in [(1.1, 1.0), (-0.08, 0.5), (0.5, 2.3), (0.4, -0.25), (1.12, 2.35)] {
            assert!(s.eval(u, v).distance(e.eval(u, v)) < 1e-9, "{u} {v}");
        }
        let h = 1e-7;
        for (u, v) in [(1.0, 1.0), (0.3, 2.0)] {
            let (a, b) = (e.derivs(u - h, v - h), e.derivs(u + h, v + h));
            assert!(a[2][0].distance(b[2][0]) < 1e-5 * a[2][0].length() && a[0][2].distance(b[0][2]) < 1e-5 * a[0][2].length(), "{u} {v} {:?} {:?} {:?} {:?}", a[2][0], b[2][0], a[0][2], b[0][2]);
        }
        // Too far past a short end span: refused.
        assert!(SplineSurface::extended(&s, [0.0, 2.0, 0.0, 0.0]).is_none());
    }

    /// Raising a curve's degree, joining a piece on, and carrying a surface straight on past an
    /// edge leave what was there as it was.
    #[test]
    fn raised_joined_and_carried_on_straight() {
        let v = |x: f64, y: f64, z: f64| Vec3 { x, y, z };
        let c = SplineCurve::new(2, vec![0.0, 0.0, 0.0, 0.3, 0.3, 0.7, 1.0, 1.0, 1.0], vec![v(0.0, 0.0, 0.0), v(1.0, 2.0, 0.5), v(2.0, -1.0, 1.0), v(3.0, 0.0, 0.0), v(4.0, 3.0, 2.0), v(6.0, 1.0, 1.0)], vec![1.0, 0.8, 1.2, 1.0, 0.7, 1.5], false, 0.0);
        let r = c.raised(5).unwrap();
        for (a, z) in [(0.0, 0.4), (0.3, 0.8), (0.1, 0.2), (0.75, 1.0)] {
            let q = c.part(a, z).unwrap();
            assert_eq!(q.domain(), (a, z));
            assert!((0..=10).map(|i| a + (z - a) * i as f64 / 10.0).all(|t| q.eval(t).distance(c.eval(t)) < 1e-12));
        }
        let on = SplineCurve::hermite(&[1.0, 1.5, 2.0], &[c.eval(1.0), v(7.0, 0.0, 0.0), v(8.0, 0.0, 0.0)], &[c.deriv(1.0), v(2.0, 0.0, 0.0), v(2.0, 0.0, 0.0)], false, 0.0);
        let j = c.joined(&on).unwrap();
        for i in 0..=40 {
            let t = i as f64 / 40.0;
            assert!(r.eval(t).distance(c.eval(t)) < 1e-12 && r.deriv(t).distance(c.deriv(t)) < 1e-10, "{t}");
            assert!(j.eval(t).distance(c.eval(t)) < 1e-12, "{t}");
            assert!(j.eval(1.0 + t).distance(on.eval(1.0 + t)) < 1e-12, "{t}");
        }
        assert_eq!(j.domain(), (0.0, 2.0));
        let (ku, kv) = (vec![0.0, 0.0, 0.0, 0.0, 0.98, 1.0, 1.0, 1.0, 1.0], vec![0.0, 0.0, 1.0, 1.0]);
        let ctrl: Vec<Vec3> = (0..5).flat_map(|i| (0..2).map(move |k| v(i as f64, k as f64 * 3.0, (i * i) as f64 * 0.1 + k as f64))).collect();
        let s = Arc::new(SplineSurface::new(3, 1, ku, kv, 5, 2, ctrl, Vec::new(), false, false, 0.0));
        assert!(SplineSurface::extended(&s, [0.0, 0.5, 0.0, 0.0]).is_none());
        let x = SplineSurface::extended_straight(&s, [0.0, 0.5, 0.0, 0.0]).unwrap();
        for i in 0..=20 {
            for k in 0..=4 {
                let (u, w) = (i as f64 / 20.0, k as f64 / 4.0);
                assert!(x.eval(u, w).distance(s.eval(u, w)) < 1e-12);
                let (e, d) = (s.eval(1.0, w), s.derivs1(1.0, w).1);
                assert!(x.eval(1.0 + 0.5 * u, w).distance(e + d * (0.5 * u)) < 1e-9);
            }
        }
    }

    #[test]
    fn surface_derivatives_match_differences() {
        // A rational surface: an arc in u swept along a cubic in v.
        let (ku, cu, wu) = arc_nurbs(&Frame::WORLD, 1.0, 0.0, 2.0);
        let nu = cu.len();
        let kv = clamped_knots(3, 0.0, 1.0, &[]);
        let nv = 4;
        let mut ctrl = Vec::new();
        let mut w = Vec::new();
        for i in 0..nu {
            for j in 0..nv {
                ctrl.push(cu[i] + v3(0.0, 0.0, j as f64) + v3(0.1 * (j * j) as f64, 0.0, 0.0));
                w.push(wu[i]);
            }
        }
        let s = SplineSurface::new(2, 3, ku, kv, nu, nv, ctrl, w, false, false, 0.0);
        let (u, v) = (0.37, 0.61);
        let d = s.derivs(u, v);
        let h = 1e-5;
        let fu = (s.eval(u + h, v) - s.eval(u - h, v)) * (0.5 / h);
        let fv = (s.eval(u, v + h) - s.eval(u, v - h)) * (0.5 / h);
        assert!(d[1][0].distance(fu) < 1e-6 && d[0][1].distance(fv) < 1e-6);
        let fuv = (s.derivs(u, v + h)[1][0] - s.derivs(u, v - h)[1][0]) * (0.5 / h);
        assert!(d[1][1].distance(fuv) < 1e-5, "{:?} {:?}", d[1][1], fuv);
        let fuu = (s.derivs(u + h, v)[1][0] - s.derivs(u - h, v)[1][0]) * (0.5 / h);
        assert!(d[2][0].distance(fuu) < 1e-4, "{:?} {:?}", d[2][0], fuu);
        let d2 = s.derivs(0.2, 0.7);
        let p = s.eval(0.2, 0.7) + d2[1][0].cross(d2[0][1]).normalized() * 0.01;
        let uv = s.project(p);
        assert!((uv.x - 0.2).abs() < 1e-3 && (uv.y - 0.7).abs() < 1e-3, "{uv:?}");
    }
}

impl Fingerprint for SplineCurve {
    fn fingerprint<H: std::hash::Hasher>(&self, h: &mut H) {
        let &(h1, h2) = self.fp.0.get_or_init(|| {
            // `samples` are derived from the rest.
            let SplineCurve { degree, knots, ctrl, weights, closed, tol, samples: _, lumps: _, heaps: _, hulls: _, basis: _, fp: _ } = self;
            let mut a = std::collections::hash_map::DefaultHasher::new();
            let mut b = BitsHasher(0x9e37_79b9_7f4a_7c15);
            degree.fingerprint(&mut a);
            knots.fingerprint(&mut a);
            ctrl.fingerprint(&mut a);
            weights.fingerprint(&mut a);
            closed.fingerprint(&mut a);
            tol.fingerprint(&mut a);
            degree.fingerprint(&mut b);
            knots.fingerprint(&mut b);
            ctrl.fingerprint(&mut b);
            weights.fingerprint(&mut b);
            closed.fingerprint(&mut b);
            tol.fingerprint(&mut b);
            (std::hash::Hasher::finish(&a), std::hash::Hasher::finish(&b))
        });
        h.write_u64(h1);
        h.write_u64(h2);
    }
}

impl Fingerprint for SplineSurface {
    fn fingerprint<H: std::hash::Hasher>(&self, h: &mut H) {
        let &(h1, h2) = self.fp.0.get_or_init(|| {
            // The sample grid and its blocks are derived from the rest.
            let SplineSurface { du, dv, ku, kv, nu, nv, ctrl, weights, closed_u, closed_v, tol, grid: _, reach: _, reach_most: _, gnu: _, gnv: _, blocks: _, base: _, memo: _, speeds: _, cells: _, bu: _, bv: _, fp: _, block_tree: _, edge_accel: _, flat: _ } = self;
            let mut a = std::collections::hash_map::DefaultHasher::new();
            let mut b = BitsHasher(0x9e37_79b9_7f4a_7c15);
            du.fingerprint(&mut a);
            dv.fingerprint(&mut a);
            ku.fingerprint(&mut a);
            kv.fingerprint(&mut a);
            nu.fingerprint(&mut a);
            nv.fingerprint(&mut a);
            ctrl.fingerprint(&mut a);
            weights.fingerprint(&mut a);
            closed_u.fingerprint(&mut a);
            closed_v.fingerprint(&mut a);
            tol.fingerprint(&mut a);
            du.fingerprint(&mut b);
            dv.fingerprint(&mut b);
            ku.fingerprint(&mut b);
            kv.fingerprint(&mut b);
            nu.fingerprint(&mut b);
            nv.fingerprint(&mut b);
            ctrl.fingerprint(&mut b);
            weights.fingerprint(&mut b);
            closed_u.fingerprint(&mut b);
            closed_v.fingerprint(&mut b);
            tol.fingerprint(&mut b);
            (std::hash::Hasher::finish(&a), std::hash::Hasher::finish(&b))
        });
        h.write_u64(h1);
        h.write_u64(h2);
    }
}
