//! Cubic B-spline fits of curves that have no exact form in an exchange format (STEP's
//! B_SPLINE_CURVE_WITH_KNOTS): global C2 interpolation through adaptively chosen points,
//! refined until the spline stays within a tolerance of the exact curve.

use ploceus_geom::Vec3;

/// A clamped, non-rational B-spline curve.
#[derive(Clone, Debug)]
pub struct BSpline {
    pub degree: usize,
    /// Full knot vector (ends repeated degree + 1 times), length = poles + degree + 1.
    pub knots: Vec<f64>,
    pub poles: Vec<Vec3>,
}

impl BSpline {
    /// Distinct knot values with their multiplicities (STEP's form).
    pub fn knots_with_multiplicities(&self) -> (Vec<f64>, Vec<usize>) {
        let mut ks: Vec<f64> = Vec::new();
        let mut ms: Vec<usize> = Vec::new();
        for &k in &self.knots {
            if ks.last() == Some(&k) {
                *ms.last_mut().unwrap() += 1;
            } else {
                ks.push(k);
                ms.push(1);
            }
        }
        (ks, ms)
    }

    pub fn eval(&self, u: f64) -> Vec3 {
        let p = self.degree;
        let n = self.poles.len() - 1;
        let span = find_span(n, p, u, &self.knots);
        let b = basis(span, u, p, &self.knots);
        let mut acc = Vec3::ZERO;
        for (j, w) in b.iter().enumerate() {
            acc += self.poles[span - p + j] * *w;
        }
        acc
    }
}

/// Fit `f` over [t0, t1] (a smooth curve, possibly with a singular parameterisation at its
/// ends) by a cubic B-spline that starts at `start`, ends at `end` and stays within `tol` of
/// the curve. The spline runs the same way as t.
pub fn fit_curve(f: &dyn Fn(f64) -> Vec3, t0: f64, t1: f64, start: Vec3, end: Vec3, tol: f64) -> BSpline {
    const MAX_POINTS: usize = 20_000;
    // Initial samples, then split intervals whose midpoint is far off the chord: a curve
    // whose t runs slowly near a turning point gets points where it actually goes.
    let n0 = 16;
    let mut ts: Vec<f64> = (0..=n0).map(|k| t0 + (t1 - t0) * k as f64 / n0 as f64).collect();
    let mut ps: Vec<Vec3> = ts.iter().map(|&t| f(t)).collect();
    for _ in 0..30 {
        let mut nts = vec![ts[0]];
        let mut nps = vec![ps[0]];
        let mut split = false;
        for k in 0..ts.len() - 1 {
            let tm = 0.5 * (ts[k] + ts[k + 1]);
            let pm = f(tm);
            let chord = ps[k].distance(ps[k + 1]);
            let off = dist_to_segment(pm, ps[k], ps[k + 1]);
            if (off > 0.02 * chord.max(1e-9) && off > tol) || pm.distance(ps[k]) > 0.8 * chord + 1e-9 {
                nts.push(tm);
                nps.push(pm);
                split = true;
            }
            nts.push(ts[k + 1]);
            nps.push(ps[k + 1]);
        }
        ts = nts;
        ps = nps;
        if !split || ts.len() > MAX_POINTS / 4 {
            break;
        }
    }
    loop {
        let mut q = ps.clone();
        q[0] = start;
        *q.last_mut().unwrap() = end;
        let (spline, params) = interpolate(&q);
        // Check each span against the exact curve between its two samples.
        let mut bad = vec![false; ts.len() - 1];
        for k in 0..ts.len() - 1 {
            for frac in [0.25, 0.5, 0.75] {
                let u = params[k] + (params[k + 1] - params[k]) * frac;
                let s = spline.eval(u);
                if dist_to_curve(f, s, ts[k], ts[k + 1]) > tol {
                    bad[k] = true;
                    break;
                }
            }
        }
        if !bad.iter().any(|&b| b) || ts.len() >= MAX_POINTS {
            return spline;
        }
        let mut nts = vec![ts[0]];
        let mut nps = vec![ps[0]];
        for k in 0..ts.len() - 1 {
            if bad[k] {
                let tm = 0.5 * (ts[k] + ts[k + 1]);
                nts.push(tm);
                nps.push(f(tm));
            }
            nts.push(ts[k + 1]);
            nps.push(ps[k + 1]);
        }
        ts = nts;
        ps = nps;
    }
}

fn dist_to_segment(p: Vec3, a: Vec3, b: Vec3) -> f64 {
    let d = b - a;
    let l2 = d.dot(d);
    if l2 < 1e-300 {
        return p.distance(a);
    }
    let s = ((p - a).dot(d) / l2).clamp(0.0, 1.0);
    p.distance(a + d * s)
}

/// Distance from `p` to the curve over [ta, tb]: sampled, then the best bracket refined by
/// golden-section search.
fn dist_to_curve(f: &dyn Fn(f64) -> Vec3, p: Vec3, ta: f64, tb: f64) -> f64 {
    const N: usize = 8;
    let ts: Vec<f64> = (0..=N).map(|k| ta + (tb - ta) * k as f64 / N as f64).collect();
    let ds: Vec<f64> = ts.iter().map(|&t| f(t).distance(p)).collect();
    let k = (0..=N).min_by(|&i, &j| ds[i].total_cmp(&ds[j])).unwrap();
    let (mut a, mut b) = (ts[k.saturating_sub(1)], ts[(k + 1).min(N)]);
    const G: f64 = 0.618_033_988_749_894_9;
    let d = |t: f64| f(t).distance(p);
    let (mut c, mut e) = (b - G * (b - a), a + G * (b - a));
    let (mut fc, mut fe) = (d(c), d(e));
    for _ in 0..40 {
        if fc < fe {
            b = e;
            e = c;
            fe = fc;
            c = b - G * (b - a);
            fc = d(c);
        } else {
            a = c;
            c = e;
            fc = fe;
            e = a + G * (b - a);
            fe = d(e);
        }
    }
    ds[k].min(fc).min(fe)
}

/// Global cubic interpolation (Piegl & Tiller A9.1): chord-length parameters, averaged knots.
/// Returns the spline and the parameter of each point.
fn interpolate(q: &[Vec3]) -> (BSpline, Vec<f64>) {
    let n = q.len() - 1;
    let total: f64 = q.windows(2).map(|w| w[0].distance(w[1])).sum();
    let mut params = vec![0.0; n + 1];
    for k in 1..=n {
        let step = if total > 1e-300 { q[k].distance(q[k - 1]) / total } else { 1.0 / n as f64 };
        params[k] = params[k - 1] + step;
    }
    params[n] = 1.0;
    // Fewer than four points: a lower degree through all of them.
    let p = 3.min(n);
    let mut knots = vec![0.0; p + 1];
    for j in 1..=n - p {
        knots.push(params[j..j + p].iter().sum::<f64>() / p as f64);
    }
    knots.extend(std::iter::repeat_n(1.0, p + 1));
    // Banded system A P = Q, A[k][i] = N_i(params[k]); no pivoting needed (totally positive).
    let w = 2 * p + 1;
    let mut band = vec![0.0; (n + 1) * w];
    let at = |r: usize, c: usize| r * w + (c + p - r);
    for k in 0..=n {
        let span = find_span(n, p, params[k], &knots);
        let b = basis(span, params[k], p, &knots);
        for (j, v) in b.iter().enumerate() {
            band[at(k, span - p + j)] = *v;
        }
    }
    let mut rhs: Vec<Vec3> = q.to_vec();
    for k in 0..=n {
        let piv = band[at(k, k)];
        for r in k + 1..=(k + p).min(n) {
            let fct = band[at(r, k)] / piv;
            if fct == 0.0 {
                continue;
            }
            for c in k..=(k + p).min(n) {
                band[at(r, c)] -= fct * band[at(k, c)];
            }
            let rk = rhs[k];
            rhs[r] -= rk * fct;
        }
    }
    let mut poles = vec![Vec3::ZERO; n + 1];
    for k in (0..=n).rev() {
        let mut s = rhs[k];
        for c in k + 1..=(k + p).min(n) {
            s -= poles[c] * band[at(k, c)];
        }
        poles[k] = s / band[at(k, k)];
    }
    (BSpline { degree: p, knots, poles }, params)
}

/// Knot span index containing u (n + 1 poles, degree p).
fn find_span(n: usize, p: usize, u: f64, knots: &[f64]) -> usize {
    if u >= knots[n + 1] {
        return n;
    }
    if u <= knots[p] {
        return p;
    }
    let (mut lo, mut hi) = (p, n + 1);
    let mut mid = (lo + hi) / 2;
    while u < knots[mid] || u >= knots[mid + 1] {
        if u < knots[mid] { hi = mid } else { lo = mid }
        mid = (lo + hi) / 2;
    }
    mid
}

/// The p + 1 non-zero basis functions at u in `span`.
fn basis(span: usize, u: f64, p: usize, knots: &[f64]) -> Vec<f64> {
    let mut n = vec![0.0; p + 1];
    let mut left = vec![0.0; p + 1];
    let mut right = vec![0.0; p + 1];
    n[0] = 1.0;
    for j in 1..=p {
        left[j] = u - knots[span + 1 - j];
        right[j] = knots[span + j] - u;
        let mut saved = 0.0;
        for r in 0..j {
            let den = right[r + 1] + left[j - r];
            let tmp = if den.abs() > 1e-300 { n[r] / den } else { 0.0 };
            n[r] = saved + right[r + 1] * tmp;
            saved = left[j - r] * tmp;
        }
        n[j] = saved;
    }
    n
}

#[cfg(test)]
mod tests {
    use ploceus_geom::math::Math;
    use super::*;
    use ploceus_geom::v3;

    #[test]
    fn fits_a_helix_within_tolerance() {
        let f = |t: f64| v3(10.0 * t.dcos(), 10.0 * t.dsin(), 3.0 * t);
        let (a, b) = (0.0, 5.0);
        let s = fit_curve(&f, a, b, f(a), f(b), 1e-6);
        assert!(s.eval(0.0).distance(f(a)) < 1e-12 && s.eval(1.0).distance(f(b)) < 1e-9);
        for k in 0..=997 {
            let u = k as f64 / 997.0;
            assert!(dist_to_curve(&f, s.eval(u), a, b) < 2e-6, "at {u}");
        }
    }

    #[test]
    fn fits_a_curve_with_a_singular_end() {
        // x = sqrt(t): the parameter runs slowly at t = 0 (like a section curve's turning point).
        let f = |t: f64| v3(t.sqrt() * 5.0, t * 5.0, 0.0);
        let s = fit_curve(&f, 0.0, 1.0, f(0.0), f(1.0), 1e-6);
        for k in 0..=1000 {
            let u = k as f64 / 1000.0;
            let p = s.eval(u);
            // On the parabola y = x^2 / 5 (vertical error, about the distance here).
            assert!((p.y - p.x * p.x / 5.0).abs() < 1e-5, "at {u}");
            assert!(p.x > -1e-6 && p.x < 5.0 + 1e-6, "at {u}");
        }
    }
}
