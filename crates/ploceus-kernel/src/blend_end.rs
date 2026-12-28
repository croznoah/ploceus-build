//! Blends that end on a face they run into.
//!
//! An open chain of blended edges ends at a vertex where its two faces meet a third (a rib's
//! top edge running into a wall, a tab's edge into the bore of a hole). Where that face is not
//! square to the edge, a tool ending in a flat cap either stops short of it (a step of uncut
//! material) or stands proud of it (a notch). As in OCCT's `PerformOneCorner`, the tool then
//! runs on past the vertex and is cut by the face's own surface: its end lies on that surface
//! exactly, so the blend's end edge is the blend surface where it meets the face.
//!
//! The surface's side is cut away near the vertex only (a local solid: a half-box, or a sector
//! of a ring about a cylinder's, cone's, sphere's or torus's axis), so the rest of the tool is
//! untouched. This runs only where the blend built with flat caps fails (`blend_sized_raw`).

use ploceus_geom::math::Math;
use crate::extrude::{ExtrudeNames, extrude};
use crate::profile::{Profile, ProfileLoop, Seg};
use crate::revolve::{RevolveNames, revolve};
use crate::topo::{Body, EdgeId, FaceId, VertexId};
use ploceus_geom::{Curve, Frame, Surface, Vec2, Vec3, v2};
use std::cell::Cell;
use std::f64::consts::{PI, TAU};

thread_local! {
    /// Set while a blend is built with its open ends cut by the faces they run into.
    static ON: Cell<bool> = const { Cell::new(false) };
}

/// Is the blend being built with ends on faces?
pub(crate) fn on() -> bool {
    ON.with(|c| c.get())
}

pub(crate) fn set(on: bool) {
    ON.with(|c| c.set(on));
}

/// `f` with blends' open ends cut by the faces they run into.
pub(crate) fn with<R>(f: impl FnOnce() -> R) -> R {
    let was = ON.with(|c| c.replace(true));
    let r = f();
    ON.with(|c| c.set(was));
    r
}

/// A face a blend's open end runs into, and which side of its surface the tool must not reach.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Wall {
    pub face: FaceId,
    pub at: Vec3,
    /// Cut away the face's outward side (open space) rather than its material.
    pub air: bool,
    /// The face meets the edge's way on square to it (it rises tangent to one of the blend's
    /// faces, as a box's rounded corner from a ledge): the face itself is in the way from the
    /// end on, so the blend need not run on past it.
    pub tangent: bool,
    /// Not in the way: the face runs on smoothly from this face of the blend's (a rounded
    /// corner's side from a flat side). The tool's side on that face only touches it, along
    /// the tool's end, which the boolean is told (`boolean_touching`); nothing is cut.
    pub carries: Option<FaceId>,
}

/// Is a stretch of a curve certain to stay `r` or more from `p`? (False: it may not.) Read
/// from the curve's own numbers, without a point of it.
fn clear_of(c: &Curve, t0: f64, t1: f64, p: Vec3, r: f64) -> bool {
    match c {
        Curve::Line { .. } => {
            let (a, b) = (c.eval(t0), c.eval(t1));
            let ab = b - a;
            let k = (p - a).dot(ab) / ab.dot(ab);
            a.distance(p) > r && b.distance(p) > r && (a + ab * k.clamp(0.0, 1.0)).distance(p) > r
        }
        Curve::Circle { frame, radius } => (frame.origin.distance(p) - radius).abs() > r,
        Curve::Spline(s) if s.weights.iter().all(|w| *w > 0.0) => {
            let mut at = s.ctrl.iter();
            let Some(&first) = at.next() else { return false };
            let (lo, hi) = at.fold((first, first), |(lo, hi), &q| (lo.min(q), hi.max(q)));
            let off = (lo - p).max(p - hi);
            off.x.max(off.y).max(off.z) > r
        }
        _ => false,
    }
}

/// The faces at vertex `v` (other than the blend's own two, `sup`) that a blend heading `out`
/// of its edge there runs into and whose surface its flat cap would not lie on. Empty where
/// the cap lies on the face (a flat face square to the edge) or nothing is in the way. Each
/// face beside one of the blend's faces at `v`, the side `out` heads into cut away.
/// `ahead`: a point just past the end, in the corner between the blend's faces, as they would
/// run on: which side of a face meeting the edge tangent (a box's rounded corner rising from
/// a ledge) the blend heads into.
/// Also each face rising out of one of the blend's faces (an inside edge between them) within
/// `near` of `v` but not at it (a wall the blend's strip runs under just short of its end,
/// across a face narrower than the blend): its material cut away from a cutting tool
/// (`convex`), its open side from a filling one.
pub(crate) fn walls(b: &Body, v: VertexId, sup: [FaceId; 2], out: Vec3, ahead: Vec3, near: f64, convex: bool) -> Vec<Wall> {
    let p = b.vertices[v.ix()].point;
    let at_v = b.edges_at(v);
    let mut faces: Vec<FaceId> = Vec::new();
    for &e in at_v {
        let fs = b.edge_faces(e);
        if !fs.iter().any(|f| sup.contains(f)) {
            continue;
        }
        for f in fs {
            if !sup.contains(&f) && !faces.contains(&f) {
                faces.push(f);
            }
        }
    }
    let mut out_walls = Vec::new();
    for &f in &faces {
        let s = b.surface_of(f);
        if sup.iter().any(|&g| b.surface_of(g).same_domain(s, 1e-6)) {
            continue;
        }
        if matches!(s, Surface::Spline(_)) {
            continue;
        }
        let n = normal_at(b, f, p);
        // A face running on smoothly from one of the blend's faces, on the material side of
        // the other (a rounded corner's side running on below a top the blend stops along):
        // not in the way, the blend just stops there.
        let carries_on = at_v.iter().find_map(|&e| {
            let fs = b.edge_faces(e);
            let i = (0..2).find(|&i| fs.contains(&sup[i]))?;
            if !fs.contains(&f) || normal_at(b, sup[i], p).dot(n) < 1.0 - 1e-6 {
                return None;
            }
            let ed = &b.edges[e.ix()];
            let t = if ed.start == v { ed.curve.deriv(ed.t0) } else { -ed.curve.deriv(ed.t1) };
            (t.dot(normal_at(b, sup[1 - i], p)) < 0.0).then_some(sup[i])
        });
        if let Some(g) = carries_on {
            out_walls.push(Wall { face: f, at: p, air: false, tangent: true, carries: Some(g) });
            continue;
        }
        let d = out.dot(n);
        // A flat face square to the edge: the cap already lies on it.
        if matches!(s, Surface::Plane { .. }) && d.abs() > 1.0 - 1e-9 {
            continue;
        }
        let air = if d.abs() >= 0.05 {
            d > 0.0
        } else {
            // Square to the edge's way on: which side of the surface the blend heads into.
            let uv = s.project(ahead);
            let q = s.eval(uv.x, uv.y);
            let n = s.normal(uv.x, uv.y) * if b.faces[f.ix()].sense { 1.0 } else { -1.0 };
            let side = (ahead - q).dot(n);
            if side.abs() < 1e-9 {
                continue;
            }
            side > 0.0
        };
        out_walls.push(Wall { face: f, at: p, air, tangent: d.abs() < 0.05, carries: None });
    }
    // Walls rising from the blend's faces just short of the end.
    let mut round_sup: Vec<EdgeId> = sup.iter().flat_map(|&f| b.edges_of_face(f)).collect();
    round_sup.sort_unstable();
    round_sup.dedup();
    for e in round_sup {
        let ed = &b.edges[e.ix()];
        if at_v.contains(&e) || ed.start == ed.end && !ed.curve.is_periodic() {
            continue;
        }
        let fs = b.edge_faces(e);
        if fs.len() != 2 || !fs.iter().any(|f| sup.contains(f)) || fs.iter().all(|f| sup.contains(f)) {
            continue;
        }
        let f = *fs.iter().find(|f| !sup.contains(f)).unwrap();
        if out_walls.iter().any(|w| w.face == f) || faces.contains(&f) {
            continue;
        }
        // (Past the strip's corners, 1.25 `near` from the end, nothing is in it: a gear's top
        // has hundreds of edges, and few come near.)
        if clear_of(&ed.curve, ed.t0, ed.t1, p, 1.26 * near + 1e-6) {
            continue;
        }
        // Within the strip the blend covers near its end: across its edge no further than
        // its setback, along it no further than `near` either way.
        let (lo, hi) = (ed.t0.min(ed.t1), ed.t0.max(ed.t1));
        let mut t = ed.curve.project(p);
        if ed.curve.is_periodic() {
            t = lo + (t - lo).rem_euclid(TAU);
        }
        let in_strip = |x: Vec3| {
            let along = (x - p).dot(out);
            ((x - p) - out * along).length() <= 0.75 * near && along.abs() <= near
        };
        let pts: Vec<Vec3> = (0..=32).map(|k| ed.curve.eval(lo + (hi - lo) * k as f64 / 32.0)).chain([ed.curve.eval(t.clamp(lo, hi))]).collect();
        let Some(&q) = pts.iter().filter(|&&x| in_strip(x)).min_by(|a, c| a.distance(p).total_cmp(&c.distance(p))) else { continue };
        if crate::blend::edge_is_smooth(b, e) || crate::blend::edge_is_sharp_outside(b, e) {
            continue;
        }
        let s = b.surface_of(f);
        if matches!(s, Surface::Spline(_)) || sup.iter().any(|&g| b.surface_of(g).same_domain(s, 1e-6)) {
            continue;
        }
        out_walls.push(Wall { face: f, at: q, air: !convex, tangent: true, carries: None });
    }
    out_walls
}

/// Face `f`'s outward normal at (or nearest) `p`.
pub(crate) fn normal_at(b: &Body, f: FaceId, p: Vec3) -> Vec3 {
    let s = b.surface_of(f);
    let uv = s.project(p);
    s.normal(uv.x, uv.y) * if b.faces[f.ix()].sense { 1.0 } else { -1.0 }
}

/// The side of `w`'s surface to cut away, within `half` of its point: a half-box for a flat
/// face, a sector of a ring about the axis of a round one. None where that is not built (a
/// spline face, the outside of a ball or a torus's tube).
pub(crate) fn side_solid(b: &Body, w: &Wall, half: f64) -> Option<Body> {
    let s = b.surface_of(w.face);
    let sign = if b.faces[w.face.ix()].sense { 1.0 } else { -1.0 };
    let names = RevolveNames { feature: "end_trim", start: "start", end: "end" };
    match *s {
        Surface::Plane { frame } => {
            let n = frame.z * sign;
            let dir = if w.air { n } else { -n };
            let x = dir.any_perpendicular().normalized();
            let f = Frame { origin: w.at, x, y: dir.cross(x), z: dir };
            extrude(&f, &Profile::rect(2.0 * half, 2.0 * half), half, &ExtrudeNames::new("end_trim")).ok()
        }
        Surface::Cylinder { frame, radius } => {
            // The surface's normal points away from the axis; is the side cut away there?
            let away = (sign > 0.0) == w.air;
            let (r0, r1) = if away { (radius, radius + half) } else { ((radius - half).max(0.0), radius) };
            let h = (w.at - frame.origin).dot(frame.z);
            let quad = [v2(r0, h - half), v2(r1, h - half), v2(r1, h + half), v2(r0, h + half)];
            sector(&frame, w.at, &polygon(&quad), radius, half, &names)
        }
        Surface::Cone { frame, radius, half_angle } => {
            let away = (sign > 0.0) == w.air;
            let h = (w.at - frame.origin).dot(frame.z);
            let on = |h: f64| v2(radius + h * half_angle.dtan(), h);
            // The normal in the (rho, h) half-plane, pointing away from the axis.
            let nm = v2(half_angle.dcos(), -half_angle.dsin()) * if away { 1.0 } else { -1.0 };
            let (a, c) = (on(h - half), on(h + half));
            let quad = [a, c, c + nm * half, a + nm * half];
            if quad.iter().any(|q| q.x < 0.0) {
                return None;
            }
            sector(&frame, w.at, &polygon(&quad), on(h).x, half, &names)
        }
        Surface::Sphere { frame, radius } => {
            // Only a ball's inside (a convex ball's material, or the air in a spherical dish).
            if (sign > 0.0) == w.air {
                return None;
            }
            let segs = vec![
                Seg::Arc { c: Vec2::ZERO, r: radius, a0: -PI / 2.0, sweep: PI, role: "face".into() },
                Seg::Line { a: v2(0.0, radius), b: v2(0.0, -radius), role: "axis".into() },
            ];
            let profile = Profile { outer: ProfileLoop { segs }, holes: vec![] };
            sector(&frame, w.at, &profile, radius, half, &names)
        }
        Surface::Torus { frame, major, minor } => {
            // Only the inside of the tube (a convex round's material).
            if (sign > 0.0) == w.air || major <= minor + 1e-6 {
                return None;
            }
            let profile = Profile { outer: crate::profile::circle_loop(v2(major, 0.0), minor, "face"), holes: vec![] };
            sector(&frame, w.at, &profile, major - minor, half, &names)
        }
        Surface::Spline(_) => None,
    }
}

/// A closed polygon profile.
fn polygon(pts: &[Vec2]) -> Profile {
    let segs = (0..pts.len()).map(|i| Seg::Line { a: pts[i], b: pts[(i + 1) % pts.len()], role: "face".into() }).collect();
    Profile { outer: ProfileLoop { segs }, holes: vec![] }
}

/// `profile` (in the (rho, h) half-plane of `frame`'s axis) turned about the axis over the
/// angles within `half` of point `at` (at distance `rho` from the axis, at least), or a whole
/// turn where that is most of one.
fn sector(frame: &Frame, at: Vec3, profile: &Profile, rho: f64, half: f64, names: &RevolveNames) -> Option<Body> {
    let l = at - frame.origin;
    let (lx, ly) = (l.dot(frame.x), l.dot(frame.y));
    let phi = ly.datan2(lx);
    let span = if rho > 1e-9 { 2.0 * (half / rho) } else { TAU };
    let (a0, sweep) = if span >= 1.5 * PI { (0.0, TAU) } else { (phi - 0.5 * span, span) };
    let x0 = frame.x * a0.dcos() + frame.y * a0.dsin();
    let f = Frame { origin: frame.origin, x: x0, y: frame.z.cross(x0), z: frame.z };
    revolve(&f, profile, sweep, names).ok()
}

/// Is `p` inside solid `b` (a ray's crossings, odd)? Rays along a few directions; the
/// majority, so a ray grazing an edge does not decide.
pub(crate) fn inside(b: &Body, p: Vec3) -> bool {
    let dirs = [Vec3 { x: 0.5773, y: 0.5774, z: 0.5775 }, Vec3 { x: -0.6, y: 0.37, z: 0.71 }, Vec3 { x: 0.31, y: -0.82, z: 0.48 }];
    let odd = dirs.iter().filter(|&&d| crate::query::ray_hits(b, p, d.normalized()).len() % 2 == 1).count();
    odd >= 2
}

#[cfg(test)]
mod tests {
    use super::*;
    use ploceus_geom::{SplineCurve, v3};

    /// A curve called clear of a point has no point of it nearer.
    #[test]
    fn clear_curves_are_clear() {
        let f = Frame::new(v3(3.0, 0.0, 1.0), v3(0.2, 0.1, 1.0), Vec3::X);
        let ctrl = vec![v3(0.0, 0.0, 0.0), v3(2.0, 5.0, 0.0), v3(6.0, -4.0, 2.0), v3(9.0, 1.0, 0.0)];
        let spline = SplineCurve::new(3, vec![0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0], ctrl, vec![1.0, 0.5, 2.0, 1.0], false, 1e-6);
        let curves = [
            (Curve::Line { origin: v3(1.0, 2.0, 3.0), dir: v3(0.6, 0.0, 0.8) }, -4.0, 5.0),
            (Curve::Circle { frame: f, radius: 4.0 }, 0.5, 3.0),
            (Curve::Spline(std::sync::Arc::new(spline)), 0.0, 1.0),
        ];
        let mut clear = 0;
        for (c, t0, t1) in &curves {
            for k in 0..1000 {
                let p = v3((k % 10) as f64 - 2.0, (k / 10 % 10) as f64 - 5.0, (k / 100) as f64 - 5.0);
                let d = (0..=400).map(|j| c.eval(t0 + (t1 - t0) * j as f64 / 400.0).distance(p)).fold(f64::INFINITY, f64::min);
                assert!(!clear_of(c, *t0, *t1, p, d * 1.0001 + 1e-9));
                clear += clear_of(c, *t0, *t1, p, 0.5 * d) as usize;
            }
        }
        assert!(clear > 1000, "{clear}");
    }
}
