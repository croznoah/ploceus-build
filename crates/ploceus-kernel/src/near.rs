//! Near-coincident and near-tangent faces: two shapes whose faces are a hair apart, closer
//! than the kernel's linear tolerance can tell from touching or far enough to be apart.
//!
//! Faces 1e-5 mm apart are at the tolerance itself: the boolean may see their edges as on
//! the other face at one place and off it at the next. When a boolean fails on such a pair,
//! the failure is reported as what it is, with the fix (meet exactly, or leave a real gap),
//! instead of as a kernel error.

use crate::KernelError;
use crate::topo::{Body, FaceId};
use ploceus_geom::{Frame, Surface, Vec3, tol};

/// Gaps in this band (mm) are "nearly touching": above round-off, below what the kernel can
/// separate reliably.
pub(crate) const LO: f64 = 1e-8;
pub(crate) const HI: f64 = 5.0 * tol::LINEAR;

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
pub(crate) fn face_box(b: &Body, f: FaceId) -> (Vec3, Vec3) {
    let inf = f64::INFINITY;
    let (mut lo, mut hi) = (Vec3 { x: inf, y: inf, z: inf }, Vec3 { x: -inf, y: -inf, z: -inf });
    for &l in &b.faces[f.ix()].loops {
        for &c in &b.loops[l.ix()].coedges {
            let e = &b.edges[b.coedges[c.ix()].edge.ix()];
            let (p, q) = crate::topo::edge_box(e);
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

/// The faces of `a` that are curved and lie within `reach` of a curved one of `b`, as a hole does round its
/// pin (by their boxes, where they are not both cylinders).
pub fn round_meets(a: &Body, b: &Body, reach: f64) -> Vec<bool> {
    let round = |x: &Body| (0..x.faces.len() as u32).map(FaceId).filter(|f| !matches!(x.surface_of(*f), Surface::Plane { .. })).map(|f| (f, face_box(x, f))).collect::<Vec<_>>();
    let mut out = vec![false; a.faces.len()];
    let of_b = round(b);
    for (f, p) in round(a) {
        out[f.ix()] = of_b.iter().any(|(g, q)| {
            let boxes = [(p.0.x, p.1.x, q.0.x, q.1.x), (p.0.y, p.1.y, q.0.y, q.1.y), (p.0.z, p.1.z, q.0.z, q.1.z)];
            boxes.iter().all(|(a, b, c, d)| a - reach <= *d && c - reach <= *b)
                && match (a.surface_of(f), b.surface_of(*g)) {
                    (Surface::Cylinder { frame: s, radius: r }, Surface::Cylinder { frame: t, radius: q }) => {
                        let across = t.origin - s.origin;
                        let apart = (across - s.z * across.dot(s.z)).length();
                        s.z.cross(t.z).length() > 0.05 || (apart - (r + q)).abs().min((apart - (r - q).abs()).abs()) <= reach
                    }
                    _ => true,
                }
        });
    }
    out
}

/// How far the round pins of either part are from the far side of the other's holes they lie in, at most `most`:
/// as far as one goes before it lies against its hole, whichever way it is pushed. 0 with none.
pub fn play(a: &Body, b: &Body, most: f64) -> f64 {
    let round = |x: &Body, solid: bool| {
        let faces = (0..x.faces.len() as u32).map(FaceId).filter(|f| x.faces[f.ix()].sense == solid);
        faces.filter_map(|f| if let Surface::Cylinder { frame, radius } = x.surface_of(f) { Some((*frame, *radius, face_box(x, f))) } else { None }).collect::<Vec<_>>()
    };
    let mut out: f64 = 0.0;
    for (pins, holes) in [(round(a, true), round(b, false)), (round(b, true), round(a, false))] {
        for (s, r, p) in &pins {
            for (t, q, h) in &holes {
                let across = t.origin - s.origin;
                let apart = (across - s.z * across.dot(s.z)).length();
                let meet = p.0.x <= h.1.x && h.0.x <= p.1.x && p.0.y <= h.1.y && h.0.y <= p.1.y && p.0.z <= h.1.z && h.0.z <= p.1.z;
                let far = q - r + apart;
                if meet && q > r && apart <= q - r + 1e-6 && far <= most && s.z.cross(t.z).length() < 0.05 {
                    out = out.max(far);
                }
            }
        }
    }
    out
}

/// The closest nearly-touching pair of faces, one from each body, whose boxes meet:
/// (face of a, face of b, gap).
pub fn nearly_touching(a: &Body, b: &Body) -> Option<(FaceId, FaceId, f64)> {
    near_pairs(a, b).into_iter().min_by(|x, y| x.2.total_cmp(&y.2))
}

/// Every nearly-touching pair of faces, one from each body, whose boxes meet.
pub(crate) fn near_pairs(a: &Body, b: &Body) -> Vec<(FaceId, FaceId, f64)> {
    let boxes = |x: &Body| (0..x.faces.len() as u32).map(|i| face_box(x, FaceId(i))).collect::<Vec<_>>();
    let (ba, bb) = (boxes(a), boxes(b));
    // Only faces reaching the other body's box can touch it.
    let whole = |bx: &[(Vec3, Vec3)]| bx.iter().fold((Vec3 { x: f64::INFINITY, y: f64::INFINITY, z: f64::INFINITY }, Vec3 { x: -f64::INFINITY, y: -f64::INFINITY, z: -f64::INFINITY }), |acc, x| (acc.0.min(x.0), acc.1.max(x.1)));
    let meets = |p: &(Vec3, Vec3), q: &(Vec3, Vec3)| p.0.x <= q.1.x && q.0.x <= p.1.x && p.0.y <= q.1.y && q.0.y <= p.1.y && p.0.z <= q.1.z && q.0.z <= p.1.z;
    let (wa, wb) = (whole(&ba), whole(&bb));
    let near_a: Vec<usize> = (0..ba.len()).filter(|&i| meets(&ba[i], &wb)).collect();
    let near_b: Vec<usize> = (0..bb.len()).filter(|&j| meets(&bb[j], &wa)).collect();
    let mut out = Vec::new();
    for &i in &near_a {
        let pa = &ba[i];
        for &j in &near_b {
            let pb = &bb[j];
            let meet = pa.0.x <= pb.1.x && pb.0.x <= pa.1.x && pa.0.y <= pb.1.y && pb.0.y <= pa.1.y && pa.0.z <= pb.1.z && pb.0.z <= pa.1.z;
            if !meet {
                continue;
            }
            let (fa, fb) = (FaceId(i as u32), FaceId(j as u32));
            if let Some(g) = near_gap(a.surface_of(fa), b.surface_of(fb)) {
                out.push((fa, fb, g));
            }
        }
    }
    out
}


/// How far a straight edge (through `o` along unit `d`) passes from a surface it nearly
/// grazes: a cylinder parallel to it, a ball, or a plane parallel to it. None when it
/// crosses or is far off.
fn line_gap(o: Vec3, d: Vec3, s: &Surface) -> Option<f64> {
    let off_line = |p: Vec3| {
        let v = p - o;
        (v - d * v.dot(d)).length()
    };
    let g = match s {
        Surface::Cylinder { frame, radius } => {
            if frame.z.cross(d).length() > 1e-9 {
                return None;
            }
            (off_line(frame.origin) - radius).abs()
        }
        Surface::Sphere { frame, radius } => (off_line(frame.origin) - radius).abs(),
        Surface::Plane { frame } => {
            if frame.z.dot(d).abs() > 1e-9 {
                return None;
            }
            (o - frame.origin).dot(frame.z).abs()
        }
        _ => return None,
    };
    (LO..=HI).contains(&g).then_some(g)
}

/// The closest straight edge of `x` that nearly grazes a face of `y` (a cylinder lying a
/// hair off a block's edge): (edge's faces, face of y, gap).
fn grazing_edge(x: &Body, y: &Body) -> Option<(String, FaceId, f64, crate::topo::EdgeId)> {
    grazing_edges(x, y).into_iter().min_by(|p, q| p.2.total_cmp(&q.2)).map(|(ei, f, g)| {
        let names: Vec<String> = x.edge_faces(ei).iter().map(|&f| x.faces[f.ix()].tag.to_string()).collect();
        (format!("the edge between {}", names.join(" and ")), f, g, ei)
    })
}

/// Every straight edge of `x` nearly grazing a face of `y`: (edge, face of y, gap).
pub(crate) fn grazing_edges(x: &Body, y: &Body) -> Vec<(crate::topo::EdgeId, FaceId, f64)> {
    let mut out = Vec::new();
    let boxes: Vec<(Vec3, Vec3)> = (0..y.faces.len() as u32).map(|j| face_box(y, FaceId(j))).collect();
    for (ei, e) in x.edges.iter().enumerate() {
        let ploceus_geom::Curve::Line { origin, dir } = &e.curve else { continue };
        let (p, q) = (e.curve.eval(e.t0), e.curve.eval(e.t1));
        let pad = Vec3 { x: HI, y: HI, z: HI };
        let (lo, hi) = (p.min(q) - pad, p.max(q) + pad);
        for (j, &(flo, fhi)) in boxes.iter().enumerate() {
            let f = FaceId(j as u32);
            let meet = lo.x <= fhi.x && flo.x <= hi.x && lo.y <= fhi.y && flo.y <= hi.y && lo.z <= fhi.z && flo.z <= hi.z;
            if !meet {
                continue;
            }
            if let Some(g) = line_gap(*origin, *dir, y.surface_of(f)) {
                out.push((crate::topo::EdgeId(ei as u32), f, g));
            }
        }
    }
    out
}

/// The refusal for a boolean that failed between nearly touching faces, or an edge nearly
/// grazing a face, if that is what happened.
pub fn refusal(a: &Body, b: &Body) -> Option<KernelError> {
    let resolves = format!("too close to tell from touching (the kernel resolves {:.0e} mm)", tol::LINEAR);
    if let Some((fa, fb, g)) = nearly_touching(a, b) {
        return Some(
            KernelError::new(format!("the shapes nearly touch: {} and {} are {g:.1e} mm apart, {resolves}", a.faces[fa.ix()].tag, b.faces[fb.ix()].tag))
                .stage(crate::Stage::NearTouch)
                .kind(crate::FaultKind::NearTouch)
                .entity(crate::Entity { body: Some(0), ..crate::fault::face_entity(a, fa, "a") })
                .entity(crate::Entity { body: Some(1), ..crate::fault::face_entity(b, fb, "b") })
                .num("gap", g)
                .num("tol", tol::LINEAR)
                .hint("make the two faces meet exactly (same size or position), or leave at least 0.01 mm between them"),
        );
    }
    let ea = grazing_edge(a, b).map(|(e, f, g, ei)| (e, b.faces[f.ix()].tag.to_string(), g, crate::Entity { body: Some(0), ..crate::fault::edge_entity(a, ei, "edge") }, crate::Entity { body: Some(1), ..crate::fault::face_entity(b, f, "face") }));
    let eb = grazing_edge(b, a).map(|(e, f, g, ei)| (e, a.faces[f.ix()].tag.to_string(), g, crate::Entity { body: Some(1), ..crate::fault::edge_entity(b, ei, "edge") }, crate::Entity { body: Some(0), ..crate::fault::face_entity(a, f, "face") }));
    let (edge, face, g, ee, fe) = match (ea, eb) {
        (Some(x), Some(y)) => if x.2 <= y.2 { x } else { y },
        (Some(x), None) | (None, Some(x)) => x,
        (None, None) => return None,
    };
    Some(
        KernelError::new(format!("the shapes nearly touch: {edge} is {g:.1e} mm from {face}, {resolves}"))
            .stage(crate::Stage::NearTouch)
            .kind(crate::FaultKind::NearTouch)
            .entity(ee)
            .entity(fe)
            .num("gap", g)
            .num("tol", tol::LINEAR)
            .hint("move the face onto the edge exactly, or clear it (or cut into it) by at least 0.01 mm"),
    )
}

/// A boolean result between shapes that nearly touch which came out inside out (a lens a
/// hair thick, built with its faces' orientation flipped by round-off): the refusal for
/// it. Only looked at when the operands nearly touch, so the volume is not computed for
/// ordinary booleans.
pub fn inside_out(a: &Body, b: &Body, r: &Body) -> Option<KernelError> {
    nearly_touching(a, b)?;
    if crate::mass::body_volume(r) > 0.0 {
        return None;
    }
    refusal(a, b)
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
                // Twins (one curve over one range, its own vertices): where solids touch along a
                // line, each keeps its own copy of the edge (`boolean`); a face may use both.
                if ea == eb || e1.start == e1.end || (e1.t0 == e2.t0 && e1.t1 == e2.t1 && e1.curve == e2.curve) {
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
    use ploceus_geom::v3;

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
        // A straight edge grazing a cylinder parallel to it, 1e-5 inside.
        let side = cyl(v3(0.0, 0.0, 0.0), 3.0);
        assert!((line_gap(v3(2.99999, 0.0, 0.0), Vec3::Z, &side).unwrap() - 1e-5).abs() < 1e-12);
        assert!(line_gap(v3(2.0, 0.0, 0.0), Vec3::Z, &side).is_none());
        assert!(line_gap(v3(2.99999, 0.0, 0.0), Vec3::X, &side).is_none());
    }

    #[test]
    fn a_loose_pin_reaches_the_far_side_of_its_hole() {
        let rod = |r: f64, x: f64, h: f64| crate::extrude(&Frame::WORLD.offset(v3(x, 0.0, 0.0)), &crate::Profile::circle(r, "side"), h, &crate::ExtrudeNames::new("rod")).unwrap();
        let plate = |r: f64| crate::boolean::boolean(&rod(20.0, 0.0, 10.0), &rod(r, 0.0, 10.0), crate::boolean::BoolOp::Subtract).unwrap();
        // In the middle of a hole 1.5 mm wider all round, and off to one side in it.
        assert!((play(&rod(15.0, 0.0, 10.0), &plate(16.5), 3.0) - 1.5).abs() < 1e-9);
        assert!((play(&plate(16.5), &rod(15.0, 1.0, 10.0), 3.0) - 2.5).abs() < 1e-9);
        // Too far from it to be its pin, and outside it.
        assert_eq!(play(&rod(5.0, 0.0, 10.0), &plate(16.5), 3.0), 0.0);
        assert_eq!(play(&rod(5.0, 30.0, 10.0), &plate(6.0), 3.0), 0.0);
    }
}
