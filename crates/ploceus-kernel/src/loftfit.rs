//! Making plane B-splines compatible for a loft: pieces of a spline outline (where a loft
//! splits it to match another outline's sides), and outlines of different kinds or knots
//! (a spline against lines and arcs, splines through different numbers of points) brought
//! to one degree and one knot vector so the loft can run straight lines between their
//! control points.
//!
//! Everything goes through Bezier pieces in homogeneous coordinates (x w, y w, w): knot
//! insertion (Boehm) splits a curve into pieces exactly, degree elevation raises each piece
//! exactly, and de Casteljau splits pieces at the breakpoints of the others. The curves are
//! unchanged; only their representation is. Every interior breakpoint ends up with full
//! multiplicity (each piece its own Bezier), which a loft's surface carries as knot lines.

use ploceus_geom::{SplineCurve, Vec2, v2};

/// A plane rational B-spline: degree, knots, control points, weights.
pub(crate) type Bsp = (usize, Vec<f64>, Vec<Vec2>, Vec<f64>);

type H = [f64; 3];

fn lerp(a: H, b: H, t: f64) -> H {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t]
}

/// Insert knot `u` into (p, knots, pts) once.
fn insert(p: usize, knots: &mut Vec<f64>, pts: &mut Vec<H>, u: f64) {
    let n = pts.len();
    // The last span index k with knots[k] <= u, kept to the curve's spans.
    let mut k = p;
    while k + 1 < n && knots[k + 1] <= u {
        k += 1;
    }
    let mut q = Vec::with_capacity(n + 1);
    for i in 0..=n {
        if i + p <= k {
            q.push(pts[i]);
        } else if i > k {
            q.push(pts[i - 1]);
        } else {
            let a = (u - knots[i]) / (knots[i + p] - knots[i]);
            q.push(lerp(pts[i - 1], pts[i], a));
        }
    }
    knots.insert(k + 1, u);
    *pts = q;
}

/// The Bezier pieces of a clamped B-spline between `t0` and `t1` (t0 < t1), each as
/// (start, end, p + 1 homogeneous points).
fn beziers(p: usize, knots: &[f64], ctrl: &[Vec2], w: &[f64], t0: f64, t1: f64) -> Option<Vec<(f64, f64, Vec<H>)>> {
    let n = ctrl.len();
    if knots.len() != n + p + 1 || (1..=p).any(|i| (knots[i] - knots[0]).abs() > 1e-12 || (knots[n + i] - knots[n]).abs() > 1e-12) {
        return None;
    }
    let mut ks = knots.to_vec();
    let mut pts: Vec<H> = (0..n).map(|i| {
        let wi = if w.is_empty() { 1.0 } else { w[i] };
        [ctrl[i].x * wi, ctrl[i].y * wi, wi]
    }).collect();
    let mut cuts: Vec<f64> = knots[p + 1..n].to_vec();
    cuts.extend([t0, t1]);
    cuts.sort_by(f64::total_cmp);
    cuts.dedup_by(|a, b| (*a - *b).abs() < 1e-12);
    for u in cuts {
        if u <= knots[p] + 1e-12 || u >= knots[n] - 1e-12 {
            continue;
        }
        let have = ks.iter().filter(|&&k| (k - u).abs() < 1e-12).count();
        // Snap an almost-equal knot so its multiplicity counts.
        for k in ks.iter_mut() {
            if (*k - u).abs() < 1e-12 {
                *k = u;
            }
        }
        for _ in have..p {
            insert(p, &mut ks, &mut pts, u);
        }
    }
    // Now every distinct knot inside has multiplicity p: piece j is points j p ..= j p + p.
    let mut out = Vec::new();
    let mut distinct: Vec<f64> = ks.clone();
    distinct.dedup_by(|a, b| (*a - *b).abs() < 1e-12);
    for j in 0..distinct.len() - 1 {
        let (a, b) = (distinct[j], distinct[j + 1]);
        if a >= t0 - 1e-12 && b <= t1 + 1e-12 && b - a > 1e-12 {
            out.push((a, b, pts[j * p..=j * p + p].to_vec()));
        }
    }
    (!out.is_empty()).then_some(out)
}

/// Raise a Bezier piece to degree `to`.
fn elevate(mut b: Vec<H>, to: usize) -> Vec<H> {
    while b.len() - 1 < to {
        let n = b.len() - 1;
        let mut q = vec![b[0]];
        for i in 1..=n {
            let a = i as f64 / (n + 1) as f64;
            q.push(lerp(b[i], b[i - 1], a));
        }
        q.push(b[n]);
        b = q;
    }
    b
}

/// Split a Bezier piece at fraction `s`.
fn split(b: &[H], s: f64) -> (Vec<H>, Vec<H>) {
    let mut row = b.to_vec();
    let (mut l, mut r) = (vec![row[0]], vec![row[row.len() - 1]]);
    while row.len() > 1 {
        row = (0..row.len() - 1).map(|i| lerp(row[i], row[i + 1], s)).collect();
        l.push(row[0]);
        r.push(row[row.len() - 1]);
    }
    r.reverse();
    (l, r)
}

/// Bezier pieces back to a B-spline over [0, scale] (breakpoints at full multiplicity).
fn assemble(pieces: &[(f64, f64, Vec<H>)], p: usize) -> Bsp {
    let mut knots = vec![pieces[0].0; p + 1];
    let mut pts: Vec<H> = vec![pieces[0].2[0]];
    for (k, (_, b, q)) in pieces.iter().enumerate() {
        pts.extend(q[1..].iter().copied());
        let m = if k + 1 == pieces.len() { p + 1 } else { p };
        knots.extend(std::iter::repeat_n(*b, m));
    }
    let w: Vec<f64> = pts.iter().map(|h| h[2]).collect();
    let ctrl = pts.iter().map(|h| v2(h[0] / h[2], h[1] / h[2])).collect();
    (p, knots, ctrl, w)
}

/// The piece of a plane spline curve from `t0` to `t1` (either way round; on a closed curve
/// it may run on across its seam) as a clamped B-spline over the same parameters.
pub(crate) fn piece(curve: &SplineCurve, t0: f64, t1: f64) -> Option<Bsp> {
    let ctrl: Vec<Vec2> = curve.ctrl.iter().map(|q| v2(q.x, q.y)).collect();
    let p = curve.degree;
    let (lo, hi) = (t0.min(t1), t0.max(t1));
    let (d0, d1) = curve.domain();
    let mut pcs = if curve.closed && (lo < d0 - 1e-12 || hi > d1 + 1e-12) {
        // Across the seam: the two parts, the second shifted on by a period.
        let per = d1 - d0;
        let shift = if hi > d1 { 0.0 } else { per };
        let (lo, hi) = (lo + shift, hi + shift);
        let mut a = beziers(p, &curve.knots, &ctrl, &curve.weights, lo, d1)?;
        let b = beziers(p, &curve.knots, &ctrl, &curve.weights, d0, hi - per)?;
        a.extend(b.into_iter().map(|(x, y, q)| (x + per, y + per, q)));
        a.into_iter().map(|(x, y, q)| (x - shift, y - shift, q)).collect()
    } else {
        beziers(p, &curve.knots, &ctrl, &curve.weights, lo.max(d0), hi.min(d1))?
    };
    if t1 < t0 {
        // Reversed: the pieces in the other order, each reversed, parameters mirrored.
        pcs.reverse();
        pcs = pcs.into_iter().map(|(a, b, mut q)| {
            q.reverse();
            (t0 + t1 - b, t0 + t1 - a, q)
        }).collect();
    }
    Some(assemble(&pcs, p))
}

/// One degree and one knot vector over [0, scale] for all of `parts`, each on its own
/// domain mapped proportionally; the curves themselves unchanged.
pub(crate) fn common(parts: &[Bsp], scale: f64) -> Option<Vec<Bsp>> {
    let deg = parts.iter().map(|b| b.0).max()?;
    let mut all: Vec<Vec<(f64, f64, Vec<H>)>> = Vec::new();
    for (p, knots, ctrl, w) in parts {
        let (a, b) = (knots[*p], knots[ctrl.len()]);
        let pcs = beziers(*p, knots, ctrl, w, a, b)?;
        let map = |t: f64| (t - a) / (b - a) * scale;
        all.push(pcs.into_iter().map(|(x, y, q)| (map(x), map(y), elevate(q, deg))).collect());
    }
    let mut breaks: Vec<f64> = all.iter().flat_map(|pcs| pcs.iter().map(|x| x.0)).collect();
    breaks.push(scale);
    breaks.sort_by(f64::total_cmp);
    breaks.dedup_by(|a, b| (*a - *b).abs() < 1e-9 * scale.max(1.0));
    let mut out = Vec::new();
    for pcs in all {
        let mut fine = Vec::new();
        for (a, b, q) in pcs {
            let mut rest = q;
            let mut from = a;
            for &x in breaks.iter().filter(|&&x| x > a + 1e-9 * scale.max(1.0) && x < b - 1e-9 * scale.max(1.0)) {
                let (l, r) = split(&rest, (x - from) / (b - from));
                fine.push((from, x, l));
                rest = r;
                from = x;
            }
            fine.push((from, b, rest));
        }
        // Snap the breakpoints to the shared ones so the knot vectors agree exactly.
        for f in fine.iter_mut() {
            for &x in &breaks {
                if (f.0 - x).abs() < 1e-9 * scale.max(1.0) {
                    f.0 = x;
                }
                if (f.1 - x).abs() < 1e-9 * scale.max(1.0) {
                    f.1 = x;
                }
            }
        }
        out.push(assemble(&fine, deg));
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ploceus_geom::{v3, Vec3};

    fn eval(b: &Bsp, t: f64) -> Vec2 {
        let ctrl: Vec<Vec3> = b.2.iter().map(|p| v3(p.x, p.y, 0.0)).collect();
        let p = ploceus_geom::nurbs::curve_derivs(b.0, &b.1, &ctrl, &b.3, t)[0];
        v2(p.x, p.y)
    }

    #[test]
    fn pieces_and_common_forms_are_the_same_curves() {
        let pts = [v3(0.0, 0.0, 0.0), v3(10.0, 5.0, 0.0), v3(20.0, -3.0, 0.0), v3(30.0, 8.0, 0.0), v3(35.0, 0.0, 0.0)];
        let c = SplineCurve::interpolate(&pts, false);
        let (d0, d1) = c.domain();
        let (t0, t1) = (d0 + 0.3 * (d1 - d0), d0 + 0.8 * (d1 - d0));
        for (a, b) in [(t0, t1), (t1, t0)] {
            let pc = piece(&c, a, b).unwrap();
            for i in 0..=20 {
                let t = a + (b - a) * i as f64 / 20.0;
                let s = pc.1[pc.0] + (pc.1[pc.2.len()] - pc.1[pc.0]) * i as f64 / 20.0;
                let want = c.eval(t);
                assert!(eval(&pc, s).distance(v2(want.x, want.y)) < 1e-9);
            }
        }
        // A rational quarter arc (degree 2) and the spline, made common: each unchanged.
        let arc: Bsp = (2, vec![0.0, 0.0, 0.0, 1.0, 1.0, 1.0], vec![v2(10.0, 0.0), v2(10.0, 10.0), v2(0.0, 10.0)], vec![1.0, std::f64::consts::FRAC_1_SQRT_2, 1.0]);
        let sp = piece(&c, d0, d1).unwrap();
        let cm = common(&[arc.clone(), sp.clone()], 1.0).unwrap();
        assert_eq!(cm[0].1, cm[1].1);
        assert_eq!(cm[0].0, 3);
        for i in 0..=40 {
            let s = i as f64 / 40.0;
            let p = eval(&cm[0], s);
            assert!((p.length() - 10.0).abs() < 1e-9, "{p:?}");
            let q = eval(&cm[1], s);
            let want = c.eval(d0 + (d1 - d0) * s);
            assert!(q.distance(v2(want.x, want.y)) < 1e-9);
        }
    }
}
