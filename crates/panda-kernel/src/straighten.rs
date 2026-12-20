//! Exact lines for marched intersection pieces that are straight.
//!
//! A plane through a ruling of a ruled loft, or a plane lying along a loft's straight edge,
//! meets the loft in a straight line. Marching traces it as a fitted spline, within
//! `march::FIT_TOL` of the line but not on it, and meshing and edge matching then see two
//! slightly different curves where there is one (a crack in the mesh along the line, an
//! edge split into many pieces where it runs along an existing edge). Pieces whose points lie
//! on their chord to well inside the fit tolerance are replaced by that line, exactly.

use panda_geom::{Curve, Surface, Vec3};

/// A marched piece counts as straight when every sample is this close to its chord (mm):
/// a few fit tolerances, far below the modelling tolerance.
const STRAIGHT: f64 = 1e-7;

/// Samples along each piece for the straightness test.
const SAMPLES: usize = 24;

fn straight_between(c: &Curve, t0: f64, t1: f64) -> Option<(Vec3, Vec3)> {
    let (a, b) = (c.eval(t0), c.eval(t1));
    let d = b - a;
    let len = d.length();
    if !(len > 1e-9) {
        return None;
    }
    let dir = d * (1.0 / len);
    for k in 1..SAMPLES {
        let p = c.eval(t0 + (t1 - t0) * k as f64 / SAMPLES as f64);
        let s = (p - a).dot(dir);
        if s < -STRAIGHT || s > len + STRAIGHT || (a + dir * s).distance(p) > STRAIGHT {
            return None;
        }
    }
    Some((a, dir))
}

/// The point on both surfaces nearest `p`, by alternating projections (a few steps: `p` is
/// already within the fit tolerance). Falls back to `p`.
fn onto_both(p: Vec3, sa: &Surface, sb: &Surface) -> Vec3 {
    let mut q = p;
    for _ in 0..4 {
        let ua = sa.project(q);
        let qa = sa.eval(ua.x, ua.y);
        let ub = sb.project(qa);
        q = sb.eval(ub.x, ub.y);
    }
    if q.distance(p) < 10.0 * STRAIGHT { q } else { p }
}

/// Replace the straight pieces of marched curve `c` (on surfaces `sa` and `sb`) by exact
/// lines. Pieces of one curve that are all straight and on one line share one line, so
/// pieces split along it stay one edge carrier. Other pieces are returned as they were.
pub(crate) fn straighten(c: &Curve, pieces: Vec<(f64, f64)>, sa: &Surface, sb: &Surface) -> Vec<(Curve, f64, f64)> {
    if !matches!(c, Curve::Spline(_)) || pieces.is_empty() {
        return pieces.into_iter().map(|(t0, t1)| (c.clone(), t0, t1)).collect();
    }
    let lo = pieces.iter().map(|p| p.0.min(p.1)).fold(f64::INFINITY, f64::min);
    let hi = pieces.iter().map(|p| p.0.max(p.1)).fold(f64::NEG_INFINITY, f64::max);
    // One line for the whole run, when the curve is straight over all of it.
    let whole = straight_between(c, lo, hi).filter(|_| pieces.iter().all(|&(t0, t1)| straight_between(c, t0, t1).is_some() || c.eval(t0).distance(c.eval(t1)) <= 1e-9));
    let line_of = |a: Vec3, b: Vec3| {
        let (a, b) = (onto_both(a, sa, sb), onto_both(b, sa, sb));
        let len = a.distance(b);
        (Curve::Line { origin: a, dir: (b - a) * (1.0 / len) }, len)
    };
    let mut out = Vec::new();
    if whole.is_some() {
        let (line, _) = line_of(c.eval(lo), c.eval(hi));
        for (t0, t1) in pieces {
            let (s0, s1) = (line.project(c.eval(t0)), line.project(c.eval(t1)));
            if (s1 - s0).abs() > 1e-9 {
                out.push((line.clone(), s0.min(s1), s0.max(s1)));
            }
        }
        return out;
    }
    for (t0, t1) in pieces {
        if straight_between(c, t0, t1).is_some() {
            let (line, len) = line_of(c.eval(t0), c.eval(t1));
            out.push((line, 0.0, len));
        } else {
            out.push((c.clone(), t0, t1));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use panda_geom::{Frame, SplineCurve, v3};
    use std::sync::Arc;

    fn spline_through(pts: &[Vec3]) -> Curve {
        let ts: Vec<Vec3> = pts.windows(2).map(|w| (w[1] - w[0]).normalized()).chain(std::iter::once((pts[pts.len() - 1] - pts[pts.len() - 2]).normalized())).collect();
        let mut params = vec![0.0];
        for w in pts.windows(2) {
            params.push(params[params.len() - 1] + w[0].distance(w[1]));
        }
        Curve::Spline(Arc::new(SplineCurve::hermite(&params, pts, &ts, false, 1e-12)))
    }

    #[test]
    fn straight_marched_piece_becomes_a_line_on_both_surfaces() {
        let pts: Vec<Vec3> = (0..6).map(|k| v3(1.0 + k as f64, 2.0, 3.0 + 0.5 * k as f64)).collect();
        let c = spline_through(&pts);
        let (_, d1) = match &c {
            Curve::Spline(s) => s.domain(),
            _ => unreachable!(),
        };
        let sa = Surface::Plane { frame: Frame::from_normal(v3(0.0, 2.0, 0.0), v3(0.0, 1.0, 0.0)) };
        let sb = Surface::Plane { frame: Frame::from_normal(v3(1.0, 2.0, 3.0), v3(-0.5, 0.0, 1.0).normalized()) };
        let out = straighten(&c, vec![(0.0, 0.4 * d1), (0.4 * d1, d1)], &sa, &sb);
        assert_eq!(out.len(), 2);
        let Curve::Line { origin, dir } = &out[0].0 else { panic!("not a line: {:?}", out[0].0) };
        // Both pieces share the carrier, and meet end to end.
        assert!(matches!(&out[1].0, Curve::Line { origin: o, dir: d } if o == origin && d == dir));
        assert!((out[0].2 - out[1].1).abs() < 1e-9);
        assert!(out[0].0.eval(out[0].1).distance(pts[0]) < 1e-9);
        assert!(out[1].0.eval(out[1].2).distance(pts[5]) < 1e-9);
    }

    #[test]
    fn curved_piece_is_kept() {
        let pts: Vec<Vec3> = (0..8).map(|k| {
            let a = k as f64 * 0.2;
            v3(a.cos() * 5.0, a.sin() * 5.0, 0.0)
        }).collect();
        let c = spline_through(&pts);
        let sa = Surface::Plane { frame: Frame::WORLD };
        let out = straighten(&c, vec![(0.0, 1.0)], &sa, &sa);
        assert!(matches!(out[0].0, Curve::Spline(_)));
    }
}
