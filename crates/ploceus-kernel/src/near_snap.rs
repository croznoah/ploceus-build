//! Snapping near-coincident and near-tangent shapes to exact coincidence or exact
//! separation, where a boolean between them failed or came out with zero thickness.
//!
//! Faces a hair apart (1e-8 to 5e-5 mm: above round-off, at or below what the kernel
//! resolves) are seen touching at one place and apart at the next, and the boolean fails or
//! leaves a contact of zero thickness. What the shapes mean is clear from the geometry:
//! - faces that lie flat on each other (offset planes) meet: the second shape is moved
//!   onto the first, exactly (a block standing 1e-6 mm above another joins it), and so do
//!   rounds of one size a hair off one centre (two holes for one pin);
//! - surfaces that touch along a line or at a point (a cylinder lying on a face, two
//!   cylinders side by side, a ball on a face, an edge grazing a cylinder) and stand apart
//!   are apart: the gap is widened to `CLEAR`, which the kernel resolves, by moving the
//!   second shape along the contact normal (the result is two bodies side by side);
//! - such surfaces that overlap by a hair are moved to touch exactly: the intersection is
//!   then empty and the difference leaves the first shape whole, while the union is
//!   refused as a contact of zero thickness, with a fix that builds.
//!
//! Each move is a translation of under 1e-4 mm (the part's volume does not change), and
//! the result is kept only when it is a valid solid; otherwise the original refusal stands.

use crate::near::{HI, LO, grazing_edges, near_pairs};
use crate::topo::{Body, FaceId};
use ploceus_geom::{Curve, Frame, Surface, Vec3};

/// The gap separated shapes are widened to (mm): ten times the linear tolerance.
const CLEAR: f64 = 1e-4;

/// The face's outward normal sign: +1 where the surface's natural normal points out.
fn sense(b: &Body, f: FaceId) -> f64 {
    if b.faces[f.ix()].sense { 1.0 } else { -1.0 }
}

/// A convex round surface (the solid is inside it): its centre line or point.
enum Round {
    /// A cylinder (axis frame, radius).
    Axis(Frame, f64),
    /// A sphere (centre, radius).
    Ball(Vec3, f64),
}

fn round_of(b: &Body, f: FaceId) -> Option<Round> {
    if sense(b, f) < 0.0 {
        return None; // a hole: concave
    }
    match *b.surface_of(f) {
        Surface::Cylinder { frame, radius } => Some(Round::Axis(frame, radius)),
        Surface::Sphere { frame, radius } => Some(Round::Ball(frame.origin, radius)),
        _ => None,
    }
}

/// From the centre of `r` to point `p`, square to a cylinder's axis.
fn from_centre(r: &Round, p: Vec3) -> Vec3 {
    match r {
        Round::Axis(f, _) => {
            let d = p - f.origin;
            d - f.z * d.dot(f.z)
        }
        Round::Ball(c, _) => p - *c,
    }
}

fn centre(r: &Round) -> Vec3 {
    match r {
        Round::Axis(f, _) => f.origin,
        Round::Ball(c, _) => *c,
    }
}

fn radius(r: &Round) -> f64 {
    match r {
        Round::Axis(_, r) | Round::Ball(_, r) => *r,
    }
}

/// How the second shape should move for one near pair: the unit direction that widens the
/// gap, and the signed gap (positive: apart; negative: overlapping), or a coincident pair's
/// move onto the first shape.
enum Move {
    /// Tangent contact: (direction moving b away, signed gap).
    Tangent(Vec3, f64),
    /// Flat faces on each other, or rounds of one size on one centre: the move putting b's face
    /// on a's.
    Onto(Vec3),
}

fn pair_move(a: &Body, fa: FaceId, b: &Body, fb: FaceId) -> Option<Move> {
    let (sa, sb) = (a.surface_of(fa), b.surface_of(fb));
    if let (Surface::Plane { frame: p }, Surface::Plane { frame: q }) = (sa, sb) {
        // Opposite outward normals (faces against each other) or the same (flush faces).
        let off = (q.origin - p.origin).dot(p.z);
        return Some(Move::Onto(p.z * -off));
    }
    // Rounds of one size a hair off each other's centre (two holes for one pin, an eye in its
    // fork), hollow or not: one round.
    let one_round = match (sa, sb) {
        (Surface::Cylinder { frame: f, radius: r }, Surface::Cylinder { frame: g, radius: q }) if (r - q).abs() <= LO && f.z.cross(g.z).length() <= 1e-9 => {
            let d = f.origin - g.origin;
            Some(d - f.z * d.dot(f.z))
        }
        (Surface::Sphere { frame: f, radius: r }, Surface::Sphere { frame: g, radius: q }) if (r - q).abs() <= LO => Some(f.origin - g.origin),
        _ => None,
    };
    if let Some(d) = one_round.filter(|d| d.length() <= HI) {
        return Some(Move::Onto(d));
    }
    // A plane and a convex round (either way round).
    let plane_round = |pl: &Body, pf: FaceId, rb: &Body, rf: FaceId| -> Option<(Vec3, f64)> {
        let Surface::Plane { frame } = *pl.surface_of(pf) else { return None };
        let r = round_of(rb, rf)?;
        let n = frame.z * sense(pl, pf);
        if let Round::Axis(f, _) = &r
            && f.z.dot(n).abs() > 1e-9
        {
            return None;
        }
        // Height of the round's centre over the plane, on the solid's outside.
        let h = (centre(&r) - frame.origin).dot(n);
        // Outside the plane's solid: the gap is above the plane, widened by moving the round
        // out. Inside it (a round just inside a flat wall): the round stays inside.
        Some(if h >= 0.0 { (n, h - radius(&r)) } else { (-n, -h - radius(&r)) })
    };
    if let Some((n, g)) = plane_round(a, fa, b, fb) {
        return Some(Move::Tangent(n, g));
    }
    if let Some((n, g)) = plane_round(b, fb, a, fa) {
        return Some(Move::Tangent(-n, g));
    }
    // Two convex rounds (parallel cylinders, balls, a ball against a cylinder).
    let (ra, rb) = (round_of(a, fa)?, round_of(b, fb)?);
    if let (Round::Axis(f, _), Round::Axis(g, _)) = (&ra, &rb)
        && f.z.cross(g.z).length() > 1e-9
    {
        return None;
    }
    // The line between centres, square to any axis.
    let d = match (&ra, &rb) {
        (Round::Axis(..), _) => from_centre(&ra, centre(&rb)),
        (_, Round::Axis(..)) => -from_centre(&rb, centre(&ra)),
        _ => centre(&rb) - centre(&ra),
    };
    let dist = d.length();
    let n = d.try_normalized()?;
    let (r1, r2) = (radius(&ra), radius(&rb));
    let outside = (dist - (r1 + r2)).abs();
    let inside = (dist - (r1 - r2).abs()).abs();
    Some(if outside <= inside {
        Move::Tangent(n, dist - (r1 + r2))
    } else {
        // One inside the other: apart when the inner one stays clear of the outer's wall.
        Move::Tangent(-n, (r1 - r2).abs() - dist)
    })
}

/// A straight edge of `x` grazing a convex round or flat face `f` of `y`: the direction
/// moving the edge away from the face (outward from `y`), and the signed gap.
fn edge_move(x: &Body, e: crate::topo::EdgeId, y: &Body, f: FaceId) -> Option<(Vec3, f64)> {
    let ed = &x.edges[e.ix()];
    let Curve::Line { origin, dir } = ed.curve else { return None };
    let p = ed.curve.eval(0.5 * (ed.t0 + ed.t1));
    match y.surface_of(f) {
        Surface::Plane { frame } => {
            let n = frame.z * sense(y, f);
            Some((n, (p - frame.origin).dot(n)))
        }
        _ => {
            let r = round_of(y, f)?;
            // A seam of a cylinder nearly coaxial with this one: the sides nearly coincide
            // (a radius a hair off), which no sideways move mends.
            if let Round::Axis(fr, _) = &r
                && x.edge_faces(e).iter().any(|&g| matches!(x.surface_of(g), Surface::Cylinder { frame, .. } if frame.z.cross(fr.z).length() < 1e-9 && from_centre(&r, frame.origin).length() < HI))
            {
                return None;
            }
            let off = from_centre(&r, p);
            // The edge's nearest approach to the centre line or point.
            let off = off - dir * off.dot(dir);
            let _ = origin;
            let n = off.try_normalized()?;
            Some((n, off.length() - radius(&r)))
        }
    }
}

/// `b` moved by `d`.
fn moved(b: &Body, d: Vec3) -> Body {
    b.placed(&Frame::WORLD.offset(d))
}

/// Moves of `b` to try, nearest-to-exact first: each a translation snapping one near pair
/// (or grazing edge) to exact coincidence, exact contact, or a clear gap. Empty when the
/// shapes have no faces a hair apart.
pub(crate) fn candidates(a: &Body, b: &Body) -> Vec<Body> {
    let mut moves: Vec<Vec3> = Vec::new();
    let mut push = |d: Vec3| {
        if d.length() <= 2.0 * CLEAR && !moves.iter().any(|m: &Vec3| m.distance(d) < 1e-9) {
            moves.push(d);
        }
    };
    let tangent = |n: Vec3, g: f64, push: &mut dyn FnMut(Vec3)| {
        if g > 0.0 {
            // Apart: widen the gap so the kernel sees it.
            push(n * (CLEAR - g));
        } else {
            // Overlapping by a hair: touch exactly.
            push(n * -g);
        }
    };
    let mut pairs = near_pairs(a, b);
    pairs.sort_by(|x, y| x.2.total_cmp(&y.2));
    for (fa, fb, g) in pairs {
        if !(LO..=HI).contains(&g) {
            continue;
        }
        match pair_move(a, fa, b, fb) {
            Some(Move::Onto(d)) => push(d),
            Some(Move::Tangent(n, g)) => tangent(n, g, &mut push),
            None => {}
        }
    }
    for (e, f, _) in grazing_edges(a, b) {
        // a's edge, b's face: b moves against the face's outward direction.
        if let Some((n, g)) = edge_move(a, e, b, f) {
            tangent(-n, g, &mut push);
        }
    }
    for (e, f, _) in grazing_edges(b, a) {
        if let Some((n, g)) = edge_move(b, e, a, f) {
            tangent(n, g, &mut push);
        }
    }
    moves.into_iter().map(|d| moved(b, d)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{BoolOp, ExtrudeNames, Profile, boolean, extrude};
    use ploceus_geom::v3;

    fn block(at: Vec3, w: f64, d: f64, h: f64, name: &str) -> Body {
        extrude(&Frame::WORLD.offset(at), &Profile::rect(w, d), h, &ExtrudeNames::new(name)).unwrap()
    }

    fn lying(at: Vec3, r: f64, l: f64, name: &str) -> Body {
        extrude(&Frame::from_normal(at - Vec3::X * (l / 2.0), Vec3::X), &Profile::circle(r, "side"), l, &ExtrudeNames::new(name)).unwrap()
    }

    /// A cylinder lying 3e-6 mm above a block's top: apart, so the union is the two side by
    /// side, and the intersection is empty.
    #[test]
    fn cylinder_a_hair_above_a_face_is_apart() {
        let a = block(Vec3::ZERO, 20.0, 15.0, 10.0, "a");
        let b = lying(v3(0.0, 0.0, 10.0 + 3.0 + 3e-6), 3.0, 10.0, "b");
        let u = boolean(&a, &b, BoolOp::Union).expect("the union of shapes apart builds");
        assert!(crate::check(&u).is_valid());
        let (va, vb) = (crate::mass_props(&a).volume, crate::mass_props(&b).volume);
        assert!((crate::mass_props(&u).volume - va - vb).abs() < 1e-6 * (va + vb));
        assert_eq!(u.shells.len(), 2);
    }

    /// The same cylinder sunk 3e-6 mm into the top: it builds, either joined along the
    /// 0.0085 mm strip it overlaps or snapped to touch (the two side by side, touching along
    /// the line, which the strict boolean refuses as a contact of zero thickness).
    #[test]
    fn cylinder_a_hair_into_a_face_builds() {
        let a = block(Vec3::ZERO, 20.0, 15.0, 10.0, "a");
        let b = lying(v3(0.0, 0.0, 10.0 + 3.0 - 3e-6), 3.0, 10.0, "b");
        let u = boolean(&a, &b, BoolOp::Union).expect("the union builds");
        assert!(crate::check(&u).is_valid());
        let (va, vb) = (crate::mass_props(&a).volume, crate::mass_props(&b).volume);
        assert!((crate::mass_props(&u).volume - va - vb).abs() < 1e-5 * (va + vb));
        if u.shells.len() == 2 {
            assert!(crate::contacts(&u).iter().any(|c| c.line));
            let e = crate::boolean_strict(&a, &b, BoolOp::Union).unwrap_err();
            assert!(e.message.starts_with("the result would have zero thickness") || e.message.starts_with("the shapes nearly touch"), "{e}");
        } else {
            assert_eq!(u.shells.len(), 1);
        }
    }
}
