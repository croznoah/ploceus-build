//! Near-coincident and near-tangent faces: two shapes whose faces are a hair apart, closer
//! than the kernel's linear tolerance can tell from touching or far enough to be apart.
//!
//! Faces 1e-5 mm apart are at the tolerance itself: the boolean may see their edges as on
//! the other face at one place and off it at the next. When a boolean fails on such a pair,
//! the failure is reported as what it is, with the fix (meet exactly, or leave a real gap),
//! instead of as a kernel error.

use crate::KernelError;
use crate::topo::{Body, FaceId};
use panda_geom::{Frame, Surface, Vec3, tol};

/// Gaps in this band (mm) are "nearly touching": above round-off, below what the kernel can
/// separate reliably.
const LO: f64 = 1e-8;
const HI: f64 = 5.0 * tol::LINEAR;

/// The distance between the axes of two parallel frames (None when not parallel).
fn axis_gap(a: &Frame, b: &Frame) -> Option<f64> {
    if a.z.cross(b.z).length() > 1e-9 {
        return None;
    }
    let d = b.origin - a.origin;
    Some((d - a.z * d.dot(a.z)).length())
}

fn line_dist(f: &Frame, p: Vec3) -> f64 {
    let d = p - f.origin;
    (d - f.z * d.dot(f.z)).length()
}

/// How far apart two surfaces are where they nearly touch or nearly coincide: the smallest
/// of the gaps that make sense for the pair (offset planes, coaxial or tangent cylinders,
/// balls on planes, cylinders and balls), or None when they cross or are far apart.
pub fn near_gap(a: &Surface, b: &Surface) -> Option<f64> {
    use Surface::*;
    let tangent = |dist: f64, r1: f64, r2: f64| (dist - (r1 + r2)).abs().min((dist - (r1 - r2).abs()).abs());
    let g = match (a, b) {
        (Plane { frame: p }, Plane { frame: q }) => {
            if p.z.cross(q.z).length() > 1e-9 {
                return None;
            }
            (q.origin - p.origin).dot(p.z).abs()
        }
        (Cylinder { frame: f1, radius: r1 }, Cylinder { frame: f2, radius: r2 }) => tangent(axis_gap(f1, f2)?, *r1, *r2),
        (Plane { frame: p }, Cylinder { frame: c, radius: r }) | (Cylinder { frame: c, radius: r }, Plane { frame: p }) => {
            if p.z.dot(c.z).abs() > 1e-9 {
                return None;
            }
            ((c.origin - p.origin).dot(p.z).abs() - r).abs()
        }
        (Plane { frame: p }, Sphere { frame: s, radius: r }) | (Sphere { frame: s, radius: r }, Plane { frame: p }) => {
            ((s.origin - p.origin).dot(p.z).abs() - r).abs()
        }
        (Sphere { frame: f1, radius: r1 }, Sphere { frame: f2, radius: r2 }) => tangent(f1.origin.distance(f2.origin), *r1, *r2),
        (Cylinder { frame: c, radius: rc }, Sphere { frame: s, radius: rs }) | (Sphere { frame: s, radius: rs }, Cylinder { frame: c, radius: rc }) => {
            tangent(line_dist(c, s.origin), *rc, *rs)
        }
        _ => return None,
    };
    (LO..=HI).contains(&g).then_some(g)
}

/// A box round face `f`: its edges' bounds, and the whole ball or torus for those surfaces
/// (their faces bulge past their edges).
fn face_box(b: &Body, f: FaceId) -> (Vec3, Vec3) {
    let inf = f64::INFINITY;
    let (mut lo, mut hi) = (Vec3 { x: inf, y: inf, z: inf }, Vec3 { x: -inf, y: -inf, z: -inf });
    for &l in &b.faces[f.ix()].loops {
        for &c in &b.loops[l.ix()].coedges {
            let e = &b.edges[b.coedges[c.ix()].edge.ix()];
            let (p, q) = e.curve.bounds(e.t0, e.t1);
            lo = lo.min(p);
            hi = hi.max(q);
        }
    }
    let r = match b.surface_of(f) {
        Surface::Sphere { frame, radius } => Some((frame.origin, *radius)),
        Surface::Torus { frame, major, minor } => Some((frame.origin, major + minor)),
        _ => None,
    };
    if let Some((o, r)) = r {
        let g = Vec3 { x: r, y: r, z: r };
        lo = lo.min(o - g);
        hi = hi.max(o + g);
    }
    let pad = Vec3 { x: HI, y: HI, z: HI };
    (lo - pad, hi + pad)
}

/// The closest nearly-touching pair of faces, one from each body, whose boxes meet:
/// (face of a, face of b, gap).
pub fn nearly_touching(a: &Body, b: &Body) -> Option<(FaceId, FaceId, f64)> {
    let boxes = |x: &Body| (0..x.faces.len() as u32).map(|i| face_box(x, FaceId(i))).collect::<Vec<_>>();
    let (ba, bb) = (boxes(a), boxes(b));
    let mut best: Option<(FaceId, FaceId, f64)> = None;
    for (i, pa) in ba.iter().enumerate() {
        for (j, pb) in bb.iter().enumerate() {
            let meet = pa.0.x <= pb.1.x && pb.0.x <= pa.1.x && pa.0.y <= pb.1.y && pb.0.y <= pa.1.y && pa.0.z <= pb.1.z && pb.0.z <= pa.1.z;
            if !meet {
                continue;
            }
            let (fa, fb) = (FaceId(i as u32), FaceId(j as u32));
            if let Some(g) = near_gap(a.surface_of(fa), b.surface_of(fb))
                && best.is_none_or(|x| g < x.2)
            {
                best = Some((fa, fb, g));
            }
        }
    }
    best
}


/// The refusal for a boolean that failed between nearly touching faces, if that is what
/// happened.
pub fn refusal(a: &Body, b: &Body) -> Option<KernelError> {
    let (fa, fb, g) = nearly_touching(a, b)?;
    Some(
        KernelError::new(format!(
            "the shapes nearly touch: {} and {} are {g:.1e} mm apart, too close to tell from touching (the kernel resolves {:.0e} mm)",
            a.faces[fa.ix()].tag,
            b.faces[fb.ix()].tag,
            tol::LINEAR
        ))
        .hint("make the two faces meet exactly (same size or position), or leave at least 0.01 mm between them"),
    )
}

/// Two edges of one loop with the same two ends that stay within this of each other (mm)
/// bound a sliver of face with no width to speak of.
const SLIVER: f64 = 1.5 * tol::LINEAR;

/// A face of `b` with a sliver in it: two edges of one of its loops joining the same two
/// vertices and never more than `SLIVER` apart (a lens left between two curves that nearly
/// coincide). The body may pass the topological checks, but the sliver is not geometry: its
/// mesh folds. Returns a description of the first one.
pub fn sliver_loop(b: &Body) -> Option<String> {
    for lp in &b.loops {
        let es: Vec<usize> = lp.coedges.iter().map(|&c| b.coedges[c.ix()].edge.ix()).collect();
        for (x, &ea) in es.iter().enumerate() {
            for &eb in &es[x + 1..] {
                let (e1, e2) = (&b.edges[ea], &b.edges[eb]);
                if ea == eb || e1.start == e1.end {
                    continue;
                }
                let at = |v: crate::topo::VertexId| b.vertices[v.ix()].point;
                let near = |p: crate::topo::VertexId, q: crate::topo::VertexId| at(p).distance(at(q)) <= tol::LINEAR;
                if near(e1.start, e1.end) {
                    continue;
                }
                let same_ends = (near(e1.start, e2.start) && near(e1.end, e2.end)) || (near(e1.start, e2.end) && near(e1.end, e2.start));
                if !same_ends {
                    continue;
                }
                let close = (1..8).all(|k| {
                    let p = e1.curve.eval(e1.t0 + (e1.t1 - e1.t0) * k as f64 / 8.0);
                    let mut t = e2.curve.project(p);
                    if e2.curve.is_periodic() {
                        let mid = 0.5 * (e2.t0 + e2.t1);
                        t += ((mid - t) / std::f64::consts::TAU).round() * std::f64::consts::TAU;
                    }
                    let (lo, hi) = (e2.t0.min(e2.t1), e2.t0.max(e2.t1));
                    t >= lo - 1e-9 && t <= hi + 1e-9 && e2.curve.eval(t).distance(p) <= SLIVER
                });
                if close {
                    let f = lp.face;
                    let m = e1.curve.eval(0.5 * (e1.t0 + e1.t1));
                    return Some(format!("face {} has a sliver under {SLIVER:.0e} mm wide between two edges near ({:.3}, {:.3}, {:.3})", b.faces[f.ix()].tag, m.x, m.y, m.z));
                }
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use panda_geom::v3;

    #[test]
    fn gaps_of_nearly_touching_pairs() {
        let cyl = |o: Vec3, r: f64| Surface::Cylinder { frame: Frame::WORLD.offset(o), radius: r };
        // Coaxial, radii 2e-5 apart.
        assert!((near_gap(&cyl(Vec3::ZERO, 5.0), &cyl(Vec3::ZERO, 5.00002)).unwrap() - 2e-5).abs() < 1e-12);
        // Inside tangent, 1e-5 off.
        assert!((near_gap(&cyl(Vec3::ZERO, 7.5), &cyl(v3(5.50001, 0.0, 0.0), 2.0)).unwrap() - 1e-5).abs() < 1e-9);
        // Crossing cylinders: not near.
        assert!(near_gap(&cyl(Vec3::ZERO, 5.0), &cyl(v3(3.0, 0.0, 0.0), 4.0)).is_none());
        // Exactly tangent: a real contact, not a near one.
        assert!(near_gap(&cyl(Vec3::ZERO, 5.0), &cyl(v3(9.0, 0.0, 0.0), 4.0)).is_none());
        let ball = Surface::Sphere { frame: Frame::WORLD.offset(v3(0.0, 0.0, 13.00003)), radius: 3.0 };
        let top = Surface::Plane { frame: Frame::WORLD.offset(v3(0.0, 0.0, 10.0)) };
        assert!((near_gap(&ball, &top).unwrap() - 3e-5).abs() < 1e-9);
    }
}
