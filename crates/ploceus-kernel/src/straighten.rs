//! Exact lines for marched intersection pieces that are straight.
//!
//! A plane through a ruling of a ruled loft, or a plane lying along a loft's straight edge,
//! meets the loft in a straight line. Marching traces it as a fitted spline, within
//! `march::FIT_TOL` of the line but not on it, and meshing and edge matching then see two
//! slightly different curves where there is one (a crack in the mesh along the line, an
//! edge split into many pieces where it runs along an existing edge). Pieces whose points lie
//! on their chord to well inside the fit tolerance are replaced by that line, exactly.

use ploceus_geom::{Curve, Surface, Vec3};

/// A marched piece counts as straight when every sample is this close to its chord (mm):
/// a few fit tolerances, far below the modelling tolerance.
const STRAIGHT: f64 = 1e-7;

/// Pieces shorter than this (mm) join their neighbour: ten times the tolerance.
const SHORT: f64 = 1e-4;

/// A marched piece along an edge ending this close to the edge's end (mm) ends there.
const END_SNAP: f64 = 1e-4;

/// Samples along each piece for the straightness test.
const SAMPLES: usize = 24;

/// The place of sample `k` of `n` along a piece, from 0 to 1. Not evenly apart: a helix of `n`
/// whole turns is at the same side of its axis at every even step, where it looks like the line
/// through them.
fn sample(k: usize, n: usize) -> f64 {
    const OFF: f64 = 0.190_983_005_625_052_6;
    let k = match k {
        0 => 0.0,
        k if k == n => k as f64,
        k if k % 2 == 1 => k as f64 + OFF,
        k => k as f64 - OFF,
    };
    k / n as f64
}

fn straight_between(c: &Curve, t0: f64, t1: f64) -> Option<(Vec3, Vec3)> {
    let (a, b) = (c.eval(t0), c.eval(t1));
    let d = b - a;
    let len = d.length();
    if !(len > 1e-9) {
        return None;
    }
    let dir = d * (1.0 / len);
    for k in 1..SAMPLES {
        let p = c.eval(t0 + (t1 - t0) * sample(k, SAMPLES));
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

/// Whether `c` over [lo, hi] runs along curve `e` (extended past its ends), to `STRAIGHT`.
fn runs_along(c: &Curve, lo: f64, hi: f64, e: &Curve) -> bool {
    (0..=SAMPLES).all(|k| {
        let p = c.eval(lo + (hi - lo) * sample(k, SAMPLES));
        e.eval(e.project(p)).distance(p) <= STRAIGHT
    })
}

/// Whether `e`, where `c` over [lo, hi] runs along it, lies on both surfaces as nearly as a march
/// does, all the way: an edge fitted for one of them may wave about the other.
fn on_both(c: &Curve, lo: f64, hi: f64, e: &Curve, sa: &Surface, sb: &Surface) -> bool {
    let n = 8 * SAMPLES;
    let off = |s: &Surface, p: Vec3| {
        let uv = s.project(p);
        s.eval(uv.x, uv.y).distance(p)
    };
    (0..=n).all(|k| {
        let p = e.eval(e.project(c.eval(lo + (hi - lo) * sample(k, n))));
        off(sa, p) <= STRAIGHT && off(sb, p) <= STRAIGHT
    })
}

/// The parameter range on `e` of the run of `c` over [t0, t1] (which lies along `e`), low
/// end first: followed along the run so a circle's parameter does not jump at its seam.
fn range_on(c: &Curve, t0: f64, t1: f64, e: &Curve) -> (f64, f64) {
    let mut s = e.project(c.eval(t0));
    let s0 = s;
    if e.is_periodic() {
        for k in 1..=SAMPLES {
            let x = e.project(c.eval(t0 + (t1 - t0) * sample(k, SAMPLES)));
            s = x + ((s - x) / std::f64::consts::TAU).round() * std::f64::consts::TAU;
        }
    } else {
        s = e.project(c.eval(t1));
    }
    if s >= s0 { (s0, s) } else { (s, s0) }
}

/// Parameter ranges on `c` joined where they overlap, or where they meet and one is
/// shorter than `SHORT`. A march along an edge (the plane through a loft's ruling, which
/// both faces at the ruling meet) is trimmed against that edge, which it meets everywhere:
/// the breaks crowd near its ends, into pieces shorter than the tolerance, which are lost.
/// Longer pieces keep their breaks (where the curve crosses an edge of a face).
fn merged(c: &Curve, mut ranges: Vec<(f64, f64)>) -> Vec<(f64, f64)> {
    ranges.sort_by(|a, b| a.0.total_cmp(&b.0));
    let len = |r: (f64, f64)| c.eval(r.0).distance(c.eval(r.1));
    let mut out: Vec<(f64, f64)> = Vec::new();
    for r in ranges {
        match out.last_mut() {
            Some(last) if r.0 < last.1 - 1e-12 || (r.0 <= last.1 + 1e-9 && (len(*last) < SHORT || len(r) < SHORT)) => last.1 = last.1.max(r.1),
            _ => out.push(r),
        }
    }
    out
}

/// Replace marched pieces that run along a curve already there, exactly: an edge of either
/// face (a cap plane lying along a loft's bottom circle or top edge), whose own curve is
/// then used; else a straight line (a plane through a ruled loft's ruling). Straight pieces
/// of one curve that lie on one line share it, so pieces split along it stay one edge
/// carrier. Other pieces are returned as they were.
pub(crate) fn snap_marched(c: &Curve, pieces: Vec<(f64, f64)>, sa: &Surface, sb: &Surface, edges: &[&[(Curve, f64, f64)]]) -> Vec<(Curve, f64, f64)> {
    if !matches!(c, Curve::Spline(_)) || pieces.is_empty() {
        return pieces.into_iter().map(|(t0, t1)| (c.clone(), t0, t1)).collect();
    }
    let lo = pieces.iter().map(|p| p.0.min(p.1)).fold(f64::INFINITY, f64::min);
    let hi = pieces.iter().map(|p| p.0.max(p.1)).fold(f64::NEG_INFINITY, f64::max);
    // An analytic edge the whole run lies along; or a spline one, marched before (two cuts level
    // with each other, each through the same free-form side): no more exact than this march, but
    // two copies of one curve weave across each other, and break into crumbs where they do.
    let analytic = |e: &Curve| matches!(e, Curve::Line { .. } | Curve::Circle { .. });
    // (One that comes round to its own start has two parameters there: which one is not known.)
    let open_spline = |(e, e0, e1): &(Curve, f64, f64)| matches!(e, Curve::Spline(sp) if !sp.closed) && e.eval(*e0).distance(e.eval(*e1)) > SHORT;
    let every = || edges.iter().flat_map(|es| es.iter());
    let along = every()
        .find(|(e, _, _)| analytic(e) && runs_along(c, lo, hi, e))
        .or_else(|| every().find(|x| open_spline(x) && runs_along(c, lo, hi, &x.0) && on_both(c, lo, hi, &x.0, sa, sb)));
    if let Some((e, e0, e1)) = along {
        let ranges = pieces.into_iter().map(|(t0, t1)| range_on(c, t0, t1, e)).collect();
        // A march stops a few tolerances short of the vertex it runs into (the edge's end,
        // where other faces meet): the piece then ends there, at the vertex itself.
        let (lo, hi) = (e0.min(*e1), e0.max(*e1));
        // (Past the end of this run a fitted edge may part from the other surface.)
        let snap = if analytic(e) { END_SNAP } else { STRAIGHT };
        let near_end = |s: f64, end: f64| !e.is_periodic() && e.eval(s).distance(e.eval(end)) <= snap;
        return merged(e, ranges)
            .into_iter()
            .map(|(s0, s1)| (if near_end(s0, lo) { lo } else { s0 }, if near_end(s1, hi) { hi } else { s1 }))
            .filter(|(s0, s1)| s1 - s0 > 1e-12)
            .map(|(s0, s1)| (e.clone(), s0, s1))
            .collect();
    }
    straighten(c, pieces, sa, sb)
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
        let ranges = pieces
            .into_iter()
            .map(|(t0, t1)| {
                let (s0, s1) = (line.project(c.eval(t0)), line.project(c.eval(t1)));
                (s0.min(s1), s0.max(s1))
            })
            .collect();
        for (s0, s1) in merged(&line, ranges) {
            if s1 - s0 > 1e-9 {
                out.push((line.clone(), s0, s1));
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
    use ploceus_geom::math::Math;
    use super::*;
    use ploceus_geom::{Frame, SplineCurve, v3};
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
            v3(a.dcos() * 5.0, a.dsin() * 5.0, 0.0)
        }).collect();
        let c = spline_through(&pts);
        let sa = Surface::Plane { frame: Frame::WORLD };
        let out = straighten(&c, vec![(0.0, 1.0)], &sa, &sa);
        assert!(matches!(out[0].0, Curve::Spline(_)));
    }

    #[test]
    fn marched_piece_along_a_circle_edge_takes_the_circle() {
        // Densely sampled tangents: the Hermite fit is on the circle to well under STRAIGHT.
        let pts: Vec<Vec3> = (0..=100).map(|k| {
            let a = 0.5 + k as f64 * 0.01;
            v3(a.dcos() * 5.0, a.dsin() * 5.0, 0.0)
        }).collect();
        let ts: Vec<Vec3> = (0..=100).map(|k| {
            let a = 0.5 + k as f64 * 0.01;
            v3(-a.dsin(), a.dcos(), 0.0)
        }).collect();
        let params: Vec<f64> = (0..=100).map(|k| k as f64 * 0.05).collect();
        let c = Curve::Spline(Arc::new(SplineCurve::hermite(&params, &pts, &ts, false, 1e-12)));
        let circle = Curve::Circle { frame: Frame::WORLD, radius: 5.0 };
        let line = Curve::Line { origin: v3(9.0, 0.0, 0.0), dir: v3(0.0, 1.0, 0.0) };
        let edges = [(line, 0.0, 1.0), (circle.clone(), 0.0, std::f64::consts::TAU)];
        let sa = Surface::Plane { frame: Frame::WORLD };
        let out = snap_marched(&c, vec![(0.0, 2.0), (2.0, 5.0)], &sa, &sa, &[&edges[..]]);
        assert_eq!(out.len(), 2);
        for (k, (e, s0, s1)) in out.iter().enumerate() {
            assert!(matches!(e, Curve::Circle { .. }), "piece {k} not on the circle");
            assert!(s0 < s1);
        }
        assert!((out[0].1 - 0.5).abs() < 1e-6 && (out[0].2 - 0.9).abs() < 1e-6);
        assert!((out[1].1 - 0.9).abs() < 1e-6 && (out[1].2 - 1.5).abs() < 1e-6);
        // A curve off every edge is left to straighten.
        let far = snap_marched(&c, vec![(0.0, 5.0)], &sa, &sa, &[&edges[..1]]);
        assert!(matches!(far[0].0, Curve::Spline(_)));
    }
}
