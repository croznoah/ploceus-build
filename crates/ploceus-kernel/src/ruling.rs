//! Exact lines where an analytic face touches a ruled spline face along a whole ruling.
//!
//! A ruled loft (straight lines from one outline to the next) is tangent to a plane along a
//! ruling where both outlines touch the plane at the ends of one ruling: a circle tangent to
//! a box's side at the point where the rectangle it is lofted to has its edge on that side.
//! The contact is an exact line, but the surfaces only touch there (they do not cross), so
//! marching, which follows a sign change, finds nothing, and the faces are left unsplit
//! where one passes from inside the other to outside. This finds such rulings directly: the
//! distance of a ruling's ends and middle to the other surface has a zero there, which a
//! scan in u and a golden-section search locate; the ruling is kept when it lies on the
//! other surface to well under the tolerance and the normals agree along it (a tangent
//! contact; rulings the surfaces cross along are marched as usual).

use ploceus_geom::{Curve, SplineSurface, Surface, Vec3};

/// A ruling counts as lying on the other surface when its ends and middle are this close (mm).
const ON: f64 = 1e-7;

/// Normals within this angle (rad) along the ruling: the surfaces touch there.
const TANGENT: f64 = 1e-4;

/// Scan steps across the face's u range.
const SCAN: usize = 400;

/// Signed distance from `p` to the analytic surface `a`, along its normal.
fn dist(a: &Surface, p: Vec3) -> f64 {
    let uv = a.project(p);
    let q = a.eval(uv.x, uv.y);
    (p - q).dot(a.normal(uv.x, uv.y))
}

/// Whether `s` is ruled in v: degree 1 in v (rational or not: a map linear in v in
/// homogeneous space keeps lines straight), so each v span carries straight rulings.
pub(crate) fn is_ruled(s: &SplineSurface) -> bool {
    s.dv == 1 && !s.closed_v
}

/// Rulings of the ruled spline `sp` (u in [u_lo, u_hi]) along which the analytic surface `a`
/// touches it: each as its two ends, on both surfaces.
pub(crate) fn tangent_rulings(a: &Surface, sp: &SplineSurface, u_lo: f64, u_hi: f64) -> Vec<(Vec3, Vec3)> {
    if matches!(a, Surface::Spline(_) | Surface::Torus { .. }) || !is_ruled(sp) || !(u_hi > u_lo) {
        return Vec::new();
    }
    // The v spans (distinct knots), each a band of rulings.
    let mut vs: Vec<f64> = sp.kv[sp.dv..=sp.nv].to_vec();
    vs.dedup_by(|x, y| (*x - *y).abs() < 1e-12);
    let mut out: Vec<(Vec3, Vec3)> = Vec::new();
    for w in vs.windows(2) {
        let (v0, v1) = (w[0], w[1]);
        let h = |u: f64| {
            [v0, 0.5 * (v0 + v1), v1].iter().map(|&v| dist(a, sp.eval(u, v)).abs()).fold(0.0, f64::max)
        };
        let step = (u_hi - u_lo) / SCAN as f64;
        let hs: Vec<f64> = (0..=SCAN).map(|k| h(u_lo + step * k as f64)).collect();
        for k in 0..=SCAN {
            let l = if k > 0 { hs[k - 1] } else { f64::INFINITY };
            let r = if k < SCAN { hs[k + 1] } else { f64::INFINITY };
            // Local minima (the first of a flat run), small enough to be worth refining.
            if !(hs[k] < l && hs[k] <= r) || hs[k] > 0.05 {
                continue;
            }
            let (mut lo, mut hi) = ((u_lo + step * (k as f64 - 1.0)).max(u_lo), (u_lo + step * (k as f64 + 1.0)).min(u_hi));
            let g = 0.5 * (5f64.sqrt() - 1.0);
            let (mut x1, mut x2) = (hi - g * (hi - lo), lo + g * (hi - lo));
            let (mut f1, mut f2) = (h(x1), h(x2));
            for _ in 0..90 {
                if f1 <= f2 {
                    hi = x2;
                    x2 = x1;
                    f2 = f1;
                    x1 = hi - g * (hi - lo);
                    f1 = h(x1);
                } else {
                    lo = x1;
                    x1 = x2;
                    f1 = f2;
                    x2 = lo + g * (hi - lo);
                    f2 = h(x2);
                }
                if hi - lo < 1e-15 * (1.0 + u_hi.abs()) {
                    break;
                }
            }
            let u = if f1 <= f2 { x1 } else { x2 };
            if h(u) > ON {
                continue;
            }
            let (p0, p1) = (sp.eval(u, v0), sp.eval(u, v1));
            if p0.distance(p1) < 1e-6 {
                continue;
            }
            // Tangent along the ruling: the normals agree (up to sign) at its ends and middle.
            let tangent = [v0, 0.5 * (v0 + v1), v1].iter().all(|&v| {
                let p = sp.eval(u, v);
                let (_, su, sv) = sp.derivs1(u, v);
                let Some(n) = su.cross(sv).try_normalized() else { return false };
                let uv = a.project(p);
                n.cross(a.normal(uv.x, uv.y)).length() < TANGENT
            });
            if !tangent {
                continue;
            }
            if out.iter().any(|&(q0, q1)| q0.distance(p0) < 1e-6 && q1.distance(p1) < 1e-6) {
                continue;
            }
            out.push((p0, p1));
        }
    }
    out
}

/// The line through `p0` and `p1`, as an edge carrier over [0, length]; snapped onto an
/// existing straight edge it runs along (to 1e-6 mm), so the two coincide exactly.
pub(crate) fn line_on(p0: Vec3, p1: Vec3, edges: &[&[(Curve, f64, f64)]]) -> (Curve, f64, f64) {
    for es in edges {
        for (e, _, _) in es.iter() {
            if let Curve::Line { origin, dir } = e {
                let off = |p: Vec3| {
                    let s = (p - *origin).dot(*dir);
                    (*origin + *dir * s).distance(p)
                };
                if off(p0) < 1e-6 && off(p1) < 1e-6 {
                    let (s0, s1) = ((p0 - *origin).dot(*dir), (p1 - *origin).dot(*dir));
                    return (e.clone(), s0.min(s1), s0.max(s1));
                }
            }
        }
    }
    let len = p0.distance(p1);
    (Curve::Line { origin: p0, dir: (p1 - p0) * (1.0 / len) }, 0.0, len)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ploceus_geom::{Frame, v3};

    /// A ruled surface from a circle of radius 15 round (0, 0, 0) to the line y = 15 at z = 5:
    /// the plane y = 15 touches it along the ruling from (0, 15, 0) to (0, 15, 5).
    #[test]
    fn plane_touching_a_ruled_loft_along_a_ruling() {
        let sections = vec![
            (crate::profile::Profile::circle(15.0, "side"), Frame::WORLD),
            (crate::profile::Profile::rect(20.0, 30.0), Frame::WORLD.offset(v3(0.0, 0.0, 5.0))),
        ];
        let b = crate::sweep::loft(&sections, false, &crate::sweep::SweepNames::new("b")).unwrap();
        let plane = Surface::Plane { frame: Frame::from_normal(v3(0.0, 15.0, 0.0), v3(0.0, 1.0, 0.0)) };
        let mut found = Vec::new();
        for f in 0..b.faces.len() {
            if let Surface::Spline(sp) = b.surface_of(crate::topo::FaceId(f as u32)) {
                let (u0, u1) = sp.domain_u();
                found.extend(tangent_rulings(&plane, sp, u0, u1));
            }
        }
        assert_eq!(found.len(), 1, "{found:?}");
        let (p0, p1) = found[0];
        let (lo, hi) = if p0.z < p1.z { (p0, p1) } else { (p1, p0) };
        assert!(lo.distance(v3(0.0, 15.0, 0.0)) < 1e-6 && hi.distance(v3(0.0, 15.0, 5.0)) < 1e-6, "{lo:?} {hi:?}");
        // A plane cutting through the loft is not a tangent contact.
        let cut = Surface::Plane { frame: Frame::from_normal(v3(0.0, 0.0, 0.0), v3(1.0, 0.0, 0.0)) };
        for f in 0..b.faces.len() {
            if let Surface::Spline(sp) = b.surface_of(crate::topo::FaceId(f as u32)) {
                let (u0, u1) = sp.domain_u();
                assert!(tangent_rulings(&cut, sp, u0, u1).is_empty());
            }
        }
    }
}
