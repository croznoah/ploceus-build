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
use crate::topo::{Body, EdgeId, FaceId, Tag, VertexId};
use ploceus_geom::{Curve, Frame, PCurve, SplineSurface, Surface, Vec2, Vec3, v2};
use std::cell::Cell;
use std::sync::Arc;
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
/// `near` of `v` but not at it and within `across` of the edge (a wall the blend's strip runs
/// under just short of its end, across a face narrower than the blend): its material cut away from a cutting tool
/// (`convex`), its open side from a filling one.
pub(crate) fn walls(b: &Body, v: VertexId, sup: [FaceId; 2], out: Vec3, ahead: Vec3, [near, across]: [f64; 2], convex: bool) -> Vec<Wall> {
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
    let mut square = Vec::new();
    for &f in &faces {
        let s = b.surface_of(f);
        if sup.iter().any(|&g| b.surface_of(g).same_domain(s, 1e-6)) {
            continue;
        }
        let n = normal_at(b, f, p);
        // A face lying smoothly beside one of the blend's faces along an edge that runs straight
        // on from this one (a flat front below its rounded top edge): beside the way on, not in it.
        let beside = at_v.iter().any(|&e| {
            let fs = b.edge_faces(e);
            let ed = &b.edges[e.ix()];
            let t = if ed.start == v { ed.curve.deriv(ed.t0) } else { -ed.curve.deriv(ed.t1) };
            fs.contains(&f) && sup.iter().any(|g| fs.contains(g) && normal_at(b, *g, p).dot(n) > 1.0 - 1e-6) && t.normalized().dot(out) > 1.0 - 1e-6
        });
        if beside {
            continue;
        }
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
            square.push(Wall { face: f, at: p, air: d > 0.0, tangent: false, carries: None });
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
    // A filling blend that ends flush with the part's outline: where the outline curves away or
    // turns within the blend's width, the next face round it cuts the tool too.
    if !convex {
        let ends: Vec<FaceId> = square.iter().chain(&out_walls).filter(|w| w.air && w.carries.is_none()).map(|w| w.face).collect();
        for f in ends {
            for e in b.edges_of_face(f) {
                let ed = &b.edges[e.ix()];
                if at_v.contains(&e) || ed.start == ed.end || clear_of(&ed.curve, ed.t0, ed.t1, p, near) {
                    continue;
                }
                let fs = b.edge_faces(e);
                let Some(&g) = fs.iter().find(|&&g| g != f) else { continue };
                if sup.contains(&g) || faces.contains(&g) || out_walls.iter().any(|w| w.face == g) || matches!(b.surface_of(g), Surface::Spline(_)) {
                    continue;
                }
                let q = ed.curve.eval(ed.curve.project(p).clamp(ed.t0.min(ed.t1), ed.t0.max(ed.t1)));
                // (The other side of the plate the blend stands on is never in its way.)
                let behind = sup.iter().any(|&s| normal_at(b, s, p).dot(normal_at(b, g, q)) < -0.9);
                if q.distance(p) > near || behind || !(crate::blend::edge_is_smooth(b, e) || crate::blend::edge_is_sharp_outside(b, e)) {
                    continue;
                }
                let w = Wall { face: g, at: q, air: true, tangent: false, carries: None };
                // (Where it cannot be cut by that one, the first one alone may still do.)
                if side_solid(b, &w, near).is_some() {
                    out_walls.push(w);
                }
            }
        }
    }
    // Another face there makes the tool run on past the end (a slanted gusset beside a square
    // end): then the square one cuts it too.
    if out_walls.iter().any(|w: &Wall| !w.tangent && w.carries.is_none()) {
        out_walls.append(&mut square);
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
            ((x - p) - out * along).length() <= across && along.abs() <= near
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

/// Where face `f`, a wall beside a blend's faces `sup`, ends and the next face takes over: each
/// edge of `f` that comes down to the blend's faces, the face beyond it, and the point there,
/// where both faces rise out of the blend's faces (an inside edge between them).
pub(crate) fn joints(b: &Body, sup: [FaceId; 2], f: FaceId) -> Vec<(EdgeId, FaceId, Vec3)> {
    let rises = |f: FaceId, v: VertexId| {
        b.edges_at(v).iter().any(|&x| {
            let fs = b.edge_faces(x);
            fs.len() == 2 && fs.contains(&f) && fs.iter().any(|g| sup.contains(g)) && !crate::blend::edge_is_smooth(b, x) && !crate::blend::edge_is_sharp_outside(b, x)
        })
    };
    let mut out = Vec::new();
    for e in b.edges_of_face(f) {
        let (ed, fs) = (&b.edges[e.ix()], b.edge_faces(e));
        let Some(&n) = fs.iter().find(|&&g| g != f) else { continue };
        if fs.len() != 2 || ed.start == ed.end || sup.contains(&n) || sup.iter().any(|&g| b.surface_of(g).same_domain(b.surface_of(n), 1e-6)) {
            continue;
        }
        out.extend([ed.start, ed.end].into_iter().filter(|&v| rises(f, v) && rises(n, v)).map(|v| (e, n, b.vertices[v.ix()].point)));
    }
    out
}

/// The walls that wall `w` of a blend's end (between the faces `sup`) goes on into. A wall is
/// in the way only as far as it goes: where it ends at an outside edge that comes down to the
/// blend's faces, or runs on smoothly into the next face there, that face takes over, and
/// `w`'s surface alone, run on past the edge, would cut the blend off in the open space before
/// it (`cut_by_walls`). Each such face, at the joint; on through those faces' own joints. Only
/// joints within `reach` of `w`'s own point (its side is cut away no further, `side_solid`)
/// and `under` the blend's strip.
pub(crate) fn joined(b: &Body, sup: [FaceId; 2], w: &Wall, reach: f64, under: impl Fn(Vec3) -> bool) -> Vec<Wall> {
    let mut out: Vec<Wall> = Vec::new();
    let mut todo = vec![w.face];
    while let Some(f) = todo.pop() {
        for (e, n, j) in joints(b, sup, f) {
            if n == w.face || out.iter().any(|o| o.face == n) || j.distance(w.at) > reach || !under(j) {
                continue;
            }
            if crate::blend::edge_is_sharp_outside(b, e) || crate::blend::edge_is_smooth(b, e) {
                out.push(Wall { face: n, at: j, air: w.air, tangent: true, carries: None });
                todo.push(n);
            }
        }
    }
    out
}

/// Does face `f`'s surface, run on past its edge `e` where it goes on smoothly into face `n`,
/// leave the part: `n` curving away behind it (a flat side past the round corner it runs
/// into)? Looked at `step` past the edge at `at`.
pub(crate) fn leaves_past(b: &Body, f: FaceId, e: EdgeId, n: FaceId, at: Vec3, step: f64) -> bool {
    let ed = &b.edges[e.ix()];
    let t = ed.curve.project(at).clamp(ed.t0.min(ed.t1), ed.t0.max(ed.t1));
    let Some(into) = crate::blend::inward(b, e, t, f) else { return false };
    let (sf, sn) = (b.surface_of(f), b.surface_of(n));
    let uv = sf.project(ed.curve.eval(t) - into * step);
    let q = sf.eval(uv.x, uv.y);
    let uv = sn.project(q);
    let out = sn.normal(uv.x, uv.y) * if b.faces[n.ix()].sense { 1.0 } else { -1.0 };
    (q - sn.eval(uv.x, uv.y)).dot(out) > 1e-7 * (1.0 + step)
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
            // (Round the outside of a corner, no further than a quarter turn either way: what lies
            // behind its axis is not past it.)
            let round = if away { half.min(0.4999 * PI * radius) } else { half };
            sector(&frame, w.at, &polygon(&quad), radius, round, &names)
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
        Surface::Spline(_) => {
            let Surface::Spline(sp) = crate::rollball::carried_on(s, w.at, 1.5 * half) else { return None };
            slab(&sp, w.at, half, if w.air { sign } else { -sign })
        }
    }
}

/// The space within `half` of `at` (on `s`) to one side of a spline surface (`side`: along its
/// normal, or against it): the patch of it there, moved straight on by `half`.
fn slab(s: &Arc<SplineSurface>, at: Vec3, half: f64, side: f64) -> Option<Body> {
    let c = s.project(at);
    let (_, su, sv) = s.derivs1(c.x, c.y);
    let (hu, hv) = (half / su.length(), half / sv.length());
    let ((ua, ub), (va, vb)) = (s.domain_u(), s.domain_v());
    let (u, v) = ([(c.x - hu).max(ua), (c.x + hu).min(ub)], [(c.y - hv).max(va), (c.y + hv).min(vb)]);
    // (Not across a closed surface's seam.)
    if !(hu.is_finite() && hv.is_finite()) || (s.closed_u && (c.x - hu < ua || c.x + hu > ub)) || (s.closed_v && (c.y - hv < va || c.y + hv > vb)) {
        return None;
    }
    let n = su.cross(sv).normalized() * side;
    let up = n * half;
    // The way on has to leave the patch all over it.
    for i in 0..=8 {
        for k in 0..=8 {
            let (_, a, b) = s.derivs1(u[0] + (u[1] - u[0]) * i as f64 / 8.0, v[0] + (v[1] - v[0]) * k as f64 / 8.0);
            if a.cross(b).normalized().dot(n) * side < 0.2 {
                return None;
            }
        }
    }
    let mut t = Body::default();
    let shell = t.add_shell();
    let tag = || Tag::new("end_trim", "face");
    let far = Arc::new(s.transformed(|p| p + up));
    let corner = [(0, 0), (1, 0), (1, 1), (0, 1)].map(|(i, k)| v2(u[i], v[k]));
    let vs: Vec<[VertexId; 2]> = corner.iter().map(|q| { let p = s.eval(q.x, q.y); [t.add_vertex(p), t.add_vertex(p + up)] }).collect();
    let ups: Vec<EdgeId> = (0..4).map(|i| t.add_edge(Curve::Line { origin: s.eval(corner[i].x, corner[i].y), dir: n }, 0.0, half, vs[i][0], vs[i][1])).collect();
    // Round the patch: along u, v, u, v; each side's curve, and its range.
    let mut near_loop = Vec::new();
    let mut far_loop = Vec::new();
    for i in 0..4 {
        let j = (i + 1) % 4;
        let along_v = i % 2 == 1;
        let (at, (a, z)) = if along_v { (corner[i].x, (v[0], v[1])) } else { (corner[i].y, (u[0], u[1])) };
        let (lo, hi) = if i < 2 { (i, j) } else { (j, i) };
        let curve = [s.iso(along_v, at), far.iso(along_v, at)];
        let es = [0, 1].map(|k| t.add_edge(Curve::Spline(Arc::new(curve[k].clone())), a, z, vs[lo][k], vs[hi][k]));
        let pc = || if along_v { PCurve::Line { origin: v2(at, 0.0), dir: v2(0.0, 1.0) } } else { PCurve::Line { origin: v2(0.0, at), dir: v2(1.0, 0.0) } };
        near_loop.push((es[0], pc()));
        far_loop.push((es[1], pc()));
        let c = &curve[0];
        let ctrl: Vec<Vec3> = c.ctrl.iter().flat_map(|&p| [p, p + up]).collect();
        let w: Vec<f64> = c.weights.iter().flat_map(|&w| [w, w]).collect();
        let wall = SplineSurface::new(c.degree, 1, c.knots.clone(), vec![0.0, 0.0, 1.0, 1.0], c.ctrl.len(), 2, ctrl, w, false, false, 0.0);
        let mid = 0.5 * (a + z);
        let (cu, cv) = (0.5 * (u[0] + u[1]), 0.5 * (v[0] + v[1]));
        let outward = c.eval(mid) - s.eval(cu, cv);
        let sense = wall.derivs1(mid, 0.5).1.cross(wall.derivs1(mid, 0.5).2).dot(outward) > 0.0;
        let sid = t.add_surface(Surface::Spline(Arc::new(wall)));
        let line = |y: f64| PCurve::Line { origin: v2(0.0, y), dir: v2(1.0, 0.0) };
        let rise = |x: f64| PCurve::Line { origin: v2(x, 0.0), dir: v2(0.0, 1.0 / half) };
        crate::rollball::add_face_cycle(&mut t, shell, sid, sense, tag(), vec![(es[0], line(0.0)), (ups[hi], rise(z)), (es[1], line(1.0)), (ups[lo], rise(a))]).ok()?;
    }
    let sid = t.add_surface(Surface::Spline(s.clone()));
    crate::rollball::add_face_cycle(&mut t, shell, sid, side < 0.0, tag(), near_loop).ok()?;
    let sid = t.add_surface(Surface::Spline(far));
    crate::rollball::add_face_cycle(&mut t, shell, sid, side > 0.0, tag(), far_loop).ok()?;
    crate::check::check(&t).is_valid().then_some(t)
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
    let mut t = revolve(&f, profile, sweep, names).ok()?;
    own_frame(&mut t, &f, frame, a0);
    Some(t)
}

/// The round faces of `t`, turned about `frame`'s axis in `turned` (`frame` turned by `a0`),
/// put on `frame` itself: the same surfaces, their u moved on by `a0`. What a cut by the wall's
/// surface leaves on that surface past the wall's own edge is then the wall's face carried on,
/// and a boolean joins the two (it knows two round faces for one only in one frame).
fn own_frame(t: &mut Body, turned: &Frame, frame: &Frame, a0: f64) {
    if a0 == 0.0 {
        return;
    }
    for f in 0..t.faces.len() {
        let sid = t.faces[f].surface;
        let s = &t.surfaces[sid.ix()];
        let (Surface::Cylinder { frame: sf, .. } | Surface::Cone { frame: sf, .. } | Surface::Torus { frame: sf, .. }) = s else { continue };
        let on = Frame { origin: sf.origin, x: frame.x, y: frame.y, z: frame.z };
        let new = if sf.x == turned.x && sf.y == turned.y {
            match *s {
                Surface::Cylinder { radius, .. } => Surface::Cylinder { frame: on, radius },
                Surface::Cone { radius, half_angle, .. } => Surface::Cone { frame: on, radius, half_angle },
                Surface::Torus { major, minor, .. } => Surface::Torus { frame: on, major, minor },
                _ => continue,
            }
        } else if sf.x == frame.x && sf.y == frame.y {
            // (Done for another face on it; this face's curves are still to move.)
            s.clone()
        } else {
            continue;
        };
        let loops = t.faces[f].loops.clone();
        for l in loops {
            for c in t.loops[l.ix()].coedges.clone() {
                let pc = &t.coedges[c.ix()].pcurve;
                let moved = match pc {
                    PCurve::OnSurface { curve, t_c, uv_c, slope, vslope, track, .. } => PCurve::OnSurface {
                        curve: curve.clone(),
                        surf: new.clone(),
                        t_c: *t_c,
                        uv_c: *uv_c + v2(a0, 0.0),
                        slope: *slope,
                        vslope: *vslope,
                        track: track.as_ref().map(|tr| Arc::new(ploceus_geom::Track { t0: tr.t0, t1: tr.t1, uv: tr.uv.iter().map(|&p| p + v2(a0, 0.0)).collect() })),
                    },
                    pc => pc.shifted(a0, 0.0),
                };
                t.coedges[c.ix()].pcurve = moved;
            }
        }
        t.surfaces[sid.ix()] = new;
    }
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
