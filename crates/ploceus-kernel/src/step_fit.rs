//! Splines of high degree from STEP files (OpenCascade lofts come out at degree 14, some
//! exporters write degree 9 to 11), refitted at a degree Ploceus's splines carry.
//!
//! The fit works on homogeneous poles `[x w, y w, z w, w]`, so rational splines stay
//! rational. Its knots are the spline's own breaks (kept as smooth as they were, up to the
//! new degree), each span cut into 1, 2, 4, ... equal pieces until the fit is within the
//! tolerance everywhere it is sampled. The ends are kept exactly, so a closed spline stays
//! closed and an edge still meets its vertices.

use ploceus_geom::nurbs::find_span;

/// A homogeneous pole.
pub(crate) type H = [f64; 4];

/// The degree a refit spline gets.
pub(crate) const FIT_DEG: usize = 5;

/// The non-zero basis functions at `t` in span `i` (The NURBS Book A2.2), any degree.
fn basis(i: usize, t: f64, p: usize, k: &[f64]) -> Vec<f64> {
    let mut n = vec![0.0; p + 1];
    let mut left = vec![0.0; p + 1];
    let mut right = vec![0.0; p + 1];
    n[0] = 1.0;
    for j in 1..=p {
        left[j] = t - k[i + 1 - j];
        right[j] = k[i + j] - t;
        let mut saved = 0.0;
        for r in 0..j {
            let den = right[r + 1] + left[j - r];
            let tmp = if den != 0.0 { n[r] / den } else { 0.0 };
            n[r] = saved + right[r + 1] * tmp;
            saved = left[j - r] * tmp;
        }
        n[j] = saved;
    }
    n
}

/// A homogeneous spline at `t`.
pub(crate) fn eval_h(p: usize, k: &[f64], c: &[H], t: f64) -> H {
    let i = find_span(p, k, c.len(), t);
    let b = basis(i, t, p, k);
    let mut o = [0.0; 4];
    for (j, bj) in b.iter().enumerate() {
        let q = c[i - p + j];
        for d in 0..4 {
            o[d] += bj * q[d];
        }
    }
    o
}

fn proj(h: H) -> [f64; 3] {
    [h[0] / h[3], h[1] / h[3], h[2] / h[3]]
}

fn dist(a: H, b: H) -> f64 {
    let (a, b) = (proj(a), proj(b));
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

/// Solve `m x = r` for several right-hand sides (Gaussian elimination, partial pivoting).
fn solve(mut m: Vec<Vec<f64>>, mut r: Vec<Vec<f64>>) -> Option<Vec<Vec<f64>>> {
    let n = m.len();
    for c in 0..n {
        let piv = (c..n).max_by(|&a, &b| m[a][c].abs().total_cmp(&m[b][c].abs()))?;
        if m[piv][c].abs() < 1e-300 {
            return None;
        }
        m.swap(c, piv);
        r.swap(c, piv);
        for row in c + 1..n {
            let f = m[row][c] / m[c][c];
            if f == 0.0 {
                continue;
            }
            for j in c..n {
                m[row][j] -= f * m[c][j];
            }
            let (top, rest) = r.split_at_mut(row);
            for (x, y) in rest[0].iter_mut().zip(&top[c]) {
                *x -= f * y;
            }
        }
    }
    for c in (0..n).rev() {
        for row in 0..c {
            let f = m[row][c] / m[c][c];
            if f == 0.0 {
                continue;
            }
            let (top, rest) = r.split_at_mut(c);
            for (x, y) in top[row].iter_mut().zip(&rest[0]) {
                *x -= f * y;
            }
        }
        let d = m[c][c];
        for x in r[c].iter_mut() {
            *x /= d;
        }
    }
    Some(r)
}

/// Columns of homogeneous poles sharing degree `p` and clamped knots `k`, refitted at degree
/// `q` within `tol` (millimetres, measured in space): the new knots, the new columns and the
/// largest deviation found. None when no fit up to 64 pieces a span is close enough, or a
/// weight would not stay positive.
pub(crate) fn refit(p: usize, k: &[f64], cols: &[Vec<H>], q: usize, tol: f64) -> Option<(Vec<f64>, Vec<Vec<H>>, f64)> {
    let n0 = cols.first()?.len();
    let (a, z) = (k[p], k[n0]);
    // The spline's breaks with their multiplicities.
    let mut breaks: Vec<(f64, usize)> = Vec::new();
    for &x in &k[p + 1..n0] {
        match breaks.last_mut() {
            Some((y, m)) if *y == x => *m += 1,
            _ => breaks.push((x, 1)),
        }
    }
    breaks.retain(|(x, _)| *x > a && *x < z);
    let mut cuts = vec![a];
    cuts.extend(breaks.iter().map(|b| b.0));
    cuts.push(z);
    for s in [1usize, 2, 4, 8, 16, 32, 64] {
        // Knots: each break as smooth as it was (C^(p-m) becomes multiplicity q-(p-m)), and
        // every span cut into s pieces.
        let mut kn = vec![a; q + 1];
        for w in 0..cuts.len() - 1 {
            let (lo, hi) = (cuts[w], cuts[w + 1]);
            if w > 0 {
                let m = breaks[w - 1].1;
                let mult = (q as isize - p as isize + m as isize).clamp(1, q as isize) as usize;
                kn.extend(std::iter::repeat_n(lo, mult));
            }
            for j in 1..s {
                kn.push(lo + (hi - lo) * j as f64 / s as f64);
            }
        }
        kn.extend(std::iter::repeat_n(z, q + 1));
        let n = kn.len() - q - 1;
        // Samples: 3 (q + 1) a piece.
        let mut ts = Vec::new();
        for w in 0..kn.len() - 1 {
            let (lo, hi) = (kn[w], kn[w + 1]);
            if hi <= lo {
                continue;
            }
            let m = 3 * (q + 1);
            for j in 0..m {
                ts.push(lo + (hi - lo) * (j as f64 + 0.5) / m as f64);
            }
        }
        // Least squares for the inner poles, the end poles fixed at the spline's ends.
        let inner = n.saturating_sub(2);
        let ncols = cols.len();
        let mut fitted: Vec<Vec<H>> = cols.iter().map(|c| {
            let mut v = vec![[0.0; 4]; n];
            v[0] = c[0];
            v[n - 1] = c[n0 - 1];
            v
        }).collect();
        if inner > 0 {
            let mut ata = vec![vec![0.0; inner]; inner];
            let mut atb = vec![vec![0.0; 4 * ncols]; inner];
            for &t in &ts {
                let i = find_span(q, &kn, n, t);
                let b = basis(i, t, q, &kn);
                for (jc, col) in cols.iter().enumerate() {
                    let want = eval_h(p, k, col, t);
                    let mut rhs = want;
                    for (j, bj) in b.iter().enumerate() {
                        let idx = i - q + j;
                        if idx == 0 || idx == n - 1 {
                            let fixed = fitted[jc][idx];
                            for d in 0..4 {
                                rhs[d] -= bj * fixed[d];
                            }
                        }
                    }
                    for (j, bj) in b.iter().enumerate() {
                        let idx = i - q + j;
                        if idx == 0 || idx == n - 1 {
                            continue;
                        }
                        for d in 0..4 {
                            atb[idx - 1][4 * jc + d] += bj * rhs[d];
                        }
                    }
                }
                for (j1, b1) in b.iter().enumerate() {
                    let i1 = i - q + j1;
                    if i1 == 0 || i1 == n - 1 {
                        continue;
                    }
                    for (j2, b2) in b.iter().enumerate() {
                        let i2 = i - q + j2;
                        if i2 == 0 || i2 == n - 1 {
                            continue;
                        }
                        ata[i1 - 1][i2 - 1] += b1 * b2;
                    }
                }
            }
            let x = solve(ata, atb)?;
            for (jc, f) in fitted.iter_mut().enumerate() {
                for r in 0..inner {
                    for d in 0..4 {
                        f[r + 1][d] = x[r][4 * jc + d];
                    }
                }
            }
        }
        if fitted.iter().flatten().any(|h| !(h[3] > 0.0) || !h.iter().all(|x| x.is_finite())) {
            continue;
        }
        // The deviation, between and at the samples and at the knots.
        let mut worst: f64 = 0.0;
        let mut check: Vec<f64> = ts.windows(2).map(|w| 0.5 * (w[0] + w[1])).collect();
        check.extend(&ts);
        check.extend(kn.iter().copied());
        for (jc, col) in cols.iter().enumerate() {
            for &t in &check {
                worst = worst.max(dist(eval_h(p, k, col, t), eval_h(q, &kn, &fitted[jc], t)));
            }
        }
        if worst <= tol {
            return Some((kn, fitted, worst));
        }
    }
    None
}

/// Poles and weights (empty: all 1) as homogeneous poles.
pub(crate) fn to_h(c: &[ploceus_geom::Vec3], w: &[f64]) -> Vec<H> {
    c.iter().enumerate().map(|(i, p)| {
        let wi = if w.is_empty() { 1.0 } else { w[i] };
        [p.x * wi, p.y * wi, p.z * wi, wi]
    }).collect()
}

/// Homogeneous poles back to poles and weights (empty when every weight is 1).
pub(crate) fn from_h(h: &[H], rational: bool) -> (Vec<ploceus_geom::Vec3>, Vec<f64>) {
    let c = h.iter().map(|q| ploceus_geom::v3(q[0] / q[3], q[1] / q[3], q[2] / q[3])).collect();
    let w = if rational { h.iter().map(|q| q[3]).collect() } else { Vec::new() };
    (c, w)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A degree-9 polynomial curve refitted at degree 5 stays within the tolerance, keeps
    /// its ends, and matches a closed form (a polynomial in t).
    #[test]
    fn refits_a_degree_9_bezier() {
        // x = t, y = t^9 as a Bezier: poles of t^9 are (0,..,0,1); of t, i/9.
        let p = 9;
        let k: Vec<f64> = [vec![0.0; 10], vec![1.0; 10]].concat();
        let c: Vec<H> = (0..10).map(|i| [i as f64 / 9.0 * 10.0, if i == 9 { 10.0 } else { 0.0 }, 0.0, 1.0]).collect();
        let (kn, f, worst) = refit(p, &k, &[c.clone()], 5, 1e-7).expect("fits");
        assert!(worst <= 1e-7);
        for i in 0..=200 {
            let t = i as f64 / 200.0;
            let q = proj(eval_h(5, &kn, &f[0], t));
            assert!((q[0] - 10.0 * t).abs() < 1e-7 && (q[1] - 10.0 * t.powi(9)).abs() < 1e-7, "{t}: {q:?}");
        }
        assert_eq!(f[0][0], c[0]);
        assert_eq!(*f[0].last().unwrap(), c[9]);
    }

    /// A rational quarter circle raised to degree 8 (still a circle), refitted at degree 5:
    /// every point stays on the circle.
    #[test]
    fn refits_a_rational_circle() {
        // The quarter circle as a rational quadratic, then elevated by the identity
        // N(t) = sum of products: sample and fit a degree-8 interpolant instead, built by
        // refitting at degree 8 first.
        let k2 = vec![0.0, 0.0, 0.0, 1.0, 1.0, 1.0];
        let s = std::f64::consts::FRAC_1_SQRT_2;
        let c2: Vec<H> = vec![[10.0, 0.0, 0.0, 1.0], [10.0 * s, 10.0 * s, 0.0, s], [0.0, 10.0, 0.0, 1.0]];
        let (k8, c8, _) = refit(2, &k2, &[c2], 8, 1e-9).expect("degree 8 holds a conic exactly");
        let (k5, c5, worst) = refit(8, &k8, &c8, 5, 1e-7).expect("fits");
        assert!(worst <= 1e-7);
        for i in 0..=100 {
            let q = proj(eval_h(5, &k5, &c5[0], i as f64 / 100.0));
            assert!(((q[0] * q[0] + q[1] * q[1]).sqrt() - 10.0).abs() < 1e-7);
        }
    }
}
