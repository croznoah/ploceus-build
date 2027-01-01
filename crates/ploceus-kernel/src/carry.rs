//! Blends carried on past a sharp corner along curved edges.
//!
//! An outline with a sharp corner between curved side faces (a lens, a leaf, a disc with a bite
//! out of it): the blends along the two edges have to go on past the corner, along where their
//! faces would meet were they carried on, before they end or cut each other. A line and a circle
//! carry on by themselves; a spline is followed along the two surfaces and joined on.
//!
//! At a corner that sticks out each tool runs on until it is clear of the other's side face.
//! At one that turns in, each tool stops at the other's side face, and what both would take past it is
//! taken too: their crease is then where the two blends' own surfaces meet, wherever that is.
//!
//! This runs only where the blend fails otherwise, and what comes of it is looked at
//! (`junction::guarded`).

use crate::blend::BlendKind;
use crate::rollball::{carried_on, fit_curve};
use crate::topo::{Body, EdgeId, FaceId, VertexId};
use ploceus_geom::math::Math;
use ploceus_geom::{Curve, Surface, Vec2, Vec3, v2};
use std::cell::Cell;
use std::sync::Arc;

/// How blends are carried on past corners.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum How {
    Off,
    /// Past corners two picked edges make, and out through the face an edge leaves the part by.
    Out,
    /// Past corners two picked edges make only; an edge that leaves the part ends there.
    Corners,
    /// As `Out`, with chamfers measured to meet at one height (`even`).
    OutEven,
    /// As `Corners`, with chamfers measured to meet at one height (`even`).
    CornersEven,
    /// As `Out`, each blend at a corner that turns in carried on only past where the two contacts
    /// cross, not as far as the other takes (which may run into something else).
    Near,
}

thread_local! {
    static HOW: Cell<How> = const { Cell::new(How::Off) };
}

pub(crate) fn how() -> How {
    HOW.with(Cell::get)
}

/// Are blends being carried on past such corners?
pub(crate) fn on() -> bool {
    how() != How::Off
}

/// Does an edge that leaves the part run on out through the face there?
pub(crate) fn leaves_out() -> bool {
    matches!(how(), How::Out | How::OutEven | How::Near)
}

/// Is a chamfer's size measured along each face's own direction at the edge (square to the
/// edge), not as the chord to where the face has curved away to? On a wall that curves the
/// chord comes short of the size in depth (by size³/8R²), on a flat wall not: two chamfers
/// round a flat face's outline reach the edge between their walls a hair apart, and carried on
/// past their corner they leave a neck that thin between them, which no boolean cuts cleanly.
/// Measured this way, both are the size deep wherever their walls stand square to the face.
pub(crate) fn even() -> bool {
    matches!(how(), How::OutEven | How::CornersEven)
}

pub(crate) fn set(how: How) {
    HOW.with(|c| c.set(how));
}

/// `f` with blends carried on past sharp corners along curved edges.
pub(crate) fn with<R>(how: How, f: impl FnOnce() -> R) -> R {
    let was = HOW.with(|c| c.replace(how));
    let r = f();
    HOW.with(|c| c.set(was));
    r
}

/// Does some edge here end where only `How::Out` carries it on?
pub(crate) fn any_leaves(b: &Body, edges: &[EdgeId]) -> bool {
    edges.iter().any(|&e| {
        let ed = &b.edges[e.ix()];
        ed.start != ed.end
            && [(ed.start, ed.t0, -1.0), (ed.end, ed.t1, 1.0)].iter().any(|&(v, t, s)| ed.curve.deriv(t).try_normalized().is_some_and(|d| leaves_by(b, e, v, d * s, edges).is_some()))
    })
}

/// A chain's end at a sharp corner where one other picked edge carries on round it over a face
/// the two share.
pub(crate) struct Corner {
    /// The other edge's own side face.
    pub wall: FaceId,
    /// Past the corner lies the material a tool that cuts must not take by itself (or the open
    /// space one that fills must leave).
    pub turns_in: bool,
    /// How far the outline turns there.
    pub turn: f64,
    /// How wide the other edge's two faces open there, across it.
    pub opens: Option<f64>,
}

fn normal(b: &Body, f: FaceId, p: Vec3) -> Vec3 {
    crate::blend_end::normal_at(b, f, p)
}

fn ends(b: &Body, e: EdgeId) -> [(VertexId, f64, f64); 2] {
    let ed = &b.edges[e.ix()];
    [(ed.start, ed.t0, -1.0), (ed.end, ed.t1, 1.0)]
}

/// The corner at the end `v` of `e` (at its parameter `t`, heading `out`), if it is one.
pub(crate) fn corner(b: &Body, e: EdgeId, v: VertexId, out: Vec3, picked: &[EdgeId]) -> Option<Corner> {
    let mut there = picked.iter().copied().filter(|&o| o != e && b.edges[o.ix()].start != b.edges[o.ix()].end && ends(b, o).iter().any(|x| x.0 == v));
    let (o, None) = (there.next()?, there.next()) else { return None };
    let cuts = crate::blend::edge_is_sharp_outside(b, e);
    if cuts != crate::blend::edge_is_sharp_outside(b, o) {
        return None;
    }
    let (fs, of) = (b.edge_faces(e), b.edge_faces(o));
    let common: Vec<FaceId> = fs.iter().copied().filter(|f| of.contains(f)).collect();
    if fs.len() != 2 || of.len() != 2 || common.len() != 1 {
        return None;
    }
    let wall = *of.iter().find(|f| **f != common[0])?;
    let (_, t, s) = ends(b, o).into_iter().find(|x| x.0 == v)?;
    let on = b.edges[o.ix()].curve.deriv(t).normalized() * -s;
    let facing = normal(b, wall, b.vertices[v.ix()].point).dot(out);
    if facing.abs() < 1e-6 {
        return None;
    }
    let opens = match (crate::blend::inward(b, o, t, of[0]), crate::blend::inward(b, o, t, of[1])) {
        (Some(x), Some(y)) => Some(x.dot(y).clamp(-1.0, 1.0).dacos()),
        _ => None,
    };
    Some(Corner { wall, turns_in: (facing < 0.0) == cuts, turn: on.dot(out).clamp(-1.0, 1.0).dacos(), opens })
}

/// A chain's end at a corner of three faces where no other picked edge ends, and both other
/// edges stick out as this one does: the third face, where the edge leaves the part through
/// it. A blend that cuts runs on through that face into the open.
pub(crate) fn leaves_by(b: &Body, e: EdgeId, v: VertexId, out: Vec3, picked: &[EdgeId]) -> Option<FaceId> {
    let there = b.edges_at(v);
    if there.len() != 3 || !there.contains(&e) || picked.iter().any(|o| *o != e && there.contains(o)) || !crate::blend::edge_is_sharp_outside(b, e) {
        return None;
    }
    let fs = b.edge_faces(e);
    let mut wall: Option<FaceId> = None;
    for &o in there.iter().filter(|o| **o != e) {
        let of = b.edge_faces(o);
        if fs.len() != 2 || of.len() != 2 || !crate::blend::edge_is_sharp_outside(b, o) || !of.iter().any(|f| fs.contains(f)) {
            return None;
        }
        let w = *of.iter().find(|f| !fs.contains(f))?;
        if wall.is_some_and(|x| x != w) {
            return None;
        }
        wall = Some(w);
    }
    let wall = wall?;
    (normal(b, wall, b.vertices[v.ix()].point).dot(out) > 1e-6).then_some(wall)
}

/// A chain's end at a corner of three faces where no other picked edge ends, and all three
/// edges are inside creases (the crease of two bodies running on into a third that covers it):
/// the third face, into whose material the edge goes on. A blend that fills runs on through
/// that face and ends buried behind it (`sunk`). Not a flat face square to the edge, which the
/// blend's flat end lies on; nor one the edge all but runs along.
pub(crate) fn sinks_by(b: &Body, e: EdgeId, v: VertexId, out: Vec3, picked: &[EdgeId]) -> Option<FaceId> {
    let inside = |x: EdgeId| !crate::blend::edge_is_sharp_outside(b, x) && !crate::blend::edge_is_smooth(b, x);
    let there = b.edges_at(v);
    if there.len() != 3 || !there.contains(&e) || picked.iter().any(|o| *o != e && there.contains(o)) || !inside(e) {
        return None;
    }
    let fs = b.edge_faces(e);
    let mut wall: Option<FaceId> = None;
    for &o in there.iter().filter(|o| **o != e) {
        let of = b.edge_faces(o);
        if fs.len() != 2 || of.len() != 2 || !inside(o) || !of.iter().any(|f| fs.contains(f)) {
            return None;
        }
        let w = *of.iter().find(|f| !fs.contains(f))?;
        if wall.is_some_and(|x| x != w) {
            return None;
        }
        wall = Some(w);
    }
    let wall = wall?;
    let d = normal(b, wall, b.vertices[v.ix()].point).dot(out);
    let square = matches!(b.surface_of(wall), Surface::Plane { .. }) && d < -1.0 + 1e-9;
    (d < -0.05 && !square).then_some(wall)
}

/// Where a blend along `e` ends buried at `v` (`sinks_by`): how far from `v` the edge's face `f`
/// is narrower than `setback` beside the edge, cut short there by its crease with what covers
/// the end. The blend's strip on `f` runs under that cover along there, so it need not fit.
/// (None where the face is narrower all along: then the blend is too big for it.)
pub(crate) fn sinks_along(b: &Body, e: EdgeId, v: VertexId, f: FaceId, setback: f64, picked: &[EdgeId]) -> Option<f64> {
    let ed = &b.edges[e.ix()];
    let out = if ed.start == v { -ed.curve.deriv(ed.t0) } else { ed.curve.deriv(ed.t1) }.normalized();
    let wall = sinks_by(b, e, v, out, picked)?;
    let x = b.edges_at(v).iter().copied().find(|&x| {
        let fs = b.edge_faces(x);
        x != e && fs.contains(&f) && fs.contains(&wall)
    })?;
    let xe = &b.edges[x.ix()];
    let (t0, t1) = if xe.start == v { (xe.t0, xe.t1) } else { (xe.t1, xe.t0) };
    let far = (1..=256).map(|k| xe.curve.eval(t0 + (t1 - t0) * k as f64 / 256.0)).find(|&q| ed.curve.eval(ed.curve.project(q)).distance(q) >= setback - ploceus_geom::tol::LINEAR)?;
    Some(far.distance(b.vertices[v.ix()].point))
}

/// Is there a corner here that only this builds: one where a curved edge, or one beside
/// a curved face, meets another?
pub(crate) fn any(b: &Body, edges: &[EdgeId]) -> bool {
    edges.iter().any(|&e| {
        let ed = &b.edges[e.ix()];
        ed.start != ed.end
            && (matches!(ed.curve, Curve::Spline(_) | Curve::Section(_))
                || matches!(ed.curve, Curve::Line { .. }) && b.edge_faces(e).iter().any(|f| matches!(b.surface_of(*f), Surface::Spline(_)))
                || (!matches!(ed.curve, Curve::Line { .. }) || b.edge_faces(e).iter().any(|f| !matches!(b.surface_of(*f), Surface::Plane { .. }))) && ends(b, e).into_iter().any(|(v, t, s)| corner(b, e, v, ed.curve.deriv(t).normalized() * s, edges).is_some_and(|c| c.turn > 1e-4)))
    })
}

/// Is there an end of these edges, at a corner or out through a face, where the wall it meets
/// does not stand square to it? (A tool ending flat there stops short of the wall lower down.)
pub(crate) fn any_leans(b: &Body, edges: &[EdgeId]) -> bool {
    edges.iter().any(|&e| {
        let ed = &b.edges[e.ix()];
        ed.start != ed.end
            && ends(b, e).into_iter().any(|(v, t, s)| {
                let out = ed.curve.deriv(t).normalized() * s;
                let wall = corner(b, e, v, out, edges).map(|c| c.wall).or_else(|| leaves_by(b, e, v, out, edges));
                wall.is_some_and(|w| normal(b, w, b.vertices[v.ix()].point).dot(out) < 1.0 - 1e-9)
            })
    })
}

/// Is there a corner of these edges that turns in?
pub(crate) fn any_turns_in(b: &Body, edges: &[EdgeId]) -> bool {
    edges.iter().any(|&e| {
        let ed = &b.edges[e.ix()];
        ed.start != ed.end && ends(b, e).into_iter().any(|(v, t, s)| corner(b, e, v, ed.curve.deriv(t).normalized() * s, edges).is_some_and(|c| c.turns_in))
    })
}

/// Is `p`, where a blend of `size` left a face, at the corner of an inside crease that turns there?
pub(crate) fn corner_by(b: &Body, edges: &[EdgeId], p: Vec3, size: f64) -> bool {
    edges.iter().any(|&e| {
        let ed = &b.edges[e.ix()];
        ed.start != ed.end
            && !crate::blend::edge_is_sharp_outside(b, e)
            && ends(b, e).into_iter().any(|(v, t, s)| b.vertices[v.ix()].point.distance(p) < 2.0 * size && corner(b, e, v, ed.curve.deriv(t).normalized() * s, edges).is_some_and(|c| c.turn > 1e-4))
    })
}

/// Where both of `e`'s faces are met `d` past the point `p` on the way `out`: the point, and
/// which way they meet on from there.
fn beyond(s: [&Surface; 2], sign: [f64; 2], p: Vec3, out: Vec3, d: f64) -> Option<(Vec3, Vec3)> {
    let mut x = p + out * d;
    let mut n = [Vec3::ZERO; 2];
    for _ in 0..40 {
        let mut r = [0.0; 2];
        for i in 0..2 {
            let uv = foot(s[i], x);
            n[i] = s[i].normal(uv.x, uv.y) * sign[i];
            r[i] = (s[i].eval(uv.x, uv.y) - x).dot(n[i]);
        }
        let r3 = d - (x - p).dot(out);
        let det = n[0].cross(n[1]).dot(out);
        if det.abs() < 1e-3 {
            return None;
        }
        let dx = (n[1].cross(out) * r[0] + out.cross(n[0]) * r[1] + n[0].cross(n[1]) * r3) / det;
        x = x + dx;
        if dx.length() < 1e-12 * (1.0 + d.abs()) + 1e-13 {
            break;
        }
    }
    let way = n[0].cross(n[1]).normalized();
    let way = if way.dot(out) < 0.0 { -way } else { way };
    let near = |i: usize| {
        let uv = foot(s[i], x);
        s[i].eval(uv.x, uv.y).distance(x) < 1e-8
    };
    (way.dot(out) > 0.25 && near(0) && near(1)).then_some((x, way))
}

fn foot(s: &Surface, x: Vec3) -> Vec2 {
    match s {
        Surface::Spline(sp) => {
            let g = sp.project(x);
            let (u, v) = sp.newton_project(x, g.x, g.y);
            v2(u, v)
        }
        s => s.project(x),
    }
}

/// A curve's derivative at its end `te` (`sg`: which end). Where a spline's knot span there is
/// a hair long its own derivative is mostly rounding (as in `rollball`): the span beside it
/// tells which way the curve goes.
fn end_deriv(c: &Curve, te: f64, sg: f64) -> Vec3 {
    if let Curve::Spline(sp) = c {
        let (a, b) = sp.domain();
        let hair = 1e-6 * (b - a);
        if let Some(&(h0, h1)) = sp.spans().iter().find(|w| w.1 - w.0 < hair && te > w.0 - hair && te < w.1 + hair) {
            let t = if sg > 0.0 { h0 - 1e-9 * (b - a) } else { h1 + 1e-9 * (b - a) };
            if t > a && t < b {
                return sp.deriv(t);
            }
        }
    }
    c.deriv(te)
}

/// `b` with edge `e` carried on `reach` (mm) past its end `at_end`, along where its two faces
/// meet when they are carried on. None where they do not, that far. `kept`: its other end has
/// been carried on already, and stays so.
pub(crate) fn carried(b: &Body, e: EdgeId, at_end: bool, reach: f64, kept: bool) -> Option<Body> {
    let ed = &b.edges[e.ix()];
    let (te, sg) = if at_end { (ed.t1, 1.0) } else { (ed.t0, -1.0) };
    let fs = b.edge_faces(e);
    let p = ed.curve.eval(te);
    let on: Vec<Surface> = fs.iter().map(|&f| carried_on(b.surface_of(f), p, 1.5 * reach)).collect();
    let sign = [0, 1].map(|i| if b.faces[fs[i].ix()].sense { 1.0 } else { -1.0 });
    let d = end_deriv(&ed.curve, te, sg);
    let (speed, out) = (d.length(), d.normalized() * sg);
    if !(speed > 1e-9) {
        return None;
    }
    // The curve's own way on, as far as it goes and stays on both.
    let own_way = |dt: f64| {
        let mut was = p;
        (1..=16).all(|i| {
            let t = te + sg * dt * i as f64 / 16.0;
            let (x, dx) = (ed.curve.eval(t), ed.curve.deriv(t));
            let off = on.iter().map(|s| { let uv = foot(s, x); s.eval(uv.x, uv.y).distance(x) }).fold(0.0, f64::max);
            let on_it = off < 1e-7 && (x - was).dot(out) > 0.0 && dx.normalized().dot(out) * sg > 0.25;
            was = x;
            on_it
        })
    };
    match &ed.curve {
        Curve::Line { .. } | Curve::Circle { .. } => Some(b.clone()),
        Curve::Section(_) => own_way(reach / speed).then(|| b.clone()),
        Curve::Spline(sp) => {
            if sp.closed {
                return None;
            }
            let dt = reach / speed;
            let (d0, d1) = sp.domain();
            // (An edge may be part of a longer curve.)
            if te + sg * dt >= d0 && te + sg * dt <= d1 && own_way(dt) {
                return Some(b.clone());
            }
            let (from, to) = if kept { (d0, d1) } else { (ed.t0.max(d0), ed.t1.min(d1)) };
            let sp = &if at_end { sp.part(from, te) } else { sp.part(te, to) }?;
            let at = |t: f64| -> Option<(Vec3, Vec3)> {
                if t == te {
                    return Some((p, d));
                }
                let (x, way) = beyond([&on[0], &on[1]], sign, p, out, (t - te).abs() * speed)?;
                Some((x, way * (sg * speed / way.dot(out))))
            };
            let (a, z) = if at_end { (te, te + dt) } else { (te - dt, te) };
            let piece = fit_curve(&at, a, z)?;
            let whole = if at_end { sp.joined(&piece) } else { piece.joined(sp) }?;
            let mut out = b.clone();
            out.edges[e.ix()].curve = Curve::Spline(Arc::new(whole));
            Some(out)
        }
    }
}

/// The end of an edge and its two faces, carried on `reach` past it.
struct Past<'a> {
    b: &'a Body,
    e: EdgeId,
    te: f64,
    sg: f64,
    speed: f64,
    on: Vec<Surface>,
}

impl<'a> Past<'a> {
    fn new(b: &'a Body, e: EdgeId, at_end: bool, reach: f64) -> Past<'a> {
        let ed = &b.edges[e.ix()];
        let (te, sg) = if at_end { (ed.t1, 1.0) } else { (ed.t0, -1.0) };
        let p = ed.curve.eval(te);
        let on = b.edge_faces(e).iter().map(|&f| carried_on(b.surface_of(f), p, 1.5 * reach)).collect();
        Past { b, e, te, sg, speed: ed.curve.deriv(te).length(), on }
    }

    /// The blend's section `far` past the end: the edge's point there and where the blend leaves
    /// each face (as the faces' tangent planes have it), and how far from the edge that is.
    fn section(&self, far: f64, kind: BlendKind, size: f64) -> ([Vec3; 3], f64) {
        let (b, e, te, on) = (self.b, self.e, self.te, &self.on);
        let ed = &b.edges[e.ix()];
        let fs = b.edge_faces(e);
        let p = ed.curve.eval(te);
        let t = te + self.sg * far / self.speed;
        let (q, d) = (ed.curve.eval(t), ed.curve.deriv(t).normalized());
        // Into each face, square to the edge.
        let into: Vec<Vec3> = (0..2)
            .map(|k| {
                let uv = foot(&on[k], q);
                let x = on[k].normal(uv.x, uv.y).cross(d).normalized();
                // (The face's own side: as at the end of the edge itself.)
                let uv = foot(&on[k], p);
                let x0 = on[k].normal(uv.x, uv.y).cross(ed.curve.deriv(te).normalized());
                let inward = crate::blend::inward(b, e, te, fs[k]).unwrap_or(x0);
                if x0.dot(inward) < 0.0 { -x } else { x }
            })
            .collect();
        let opening = into[0].dot(into[1]).clamp(-1.0, 1.0).dacos();
        let back = if kind == BlendKind::Fillet { size / (opening / 2.0).dtan() } else { size };
        ([q, q + into[0] * back, q + into[1] * back], back)
    }

    /// A ball of `size` on the two faces as they bend, its centre in the plane square to the
    /// edge `far` past the end: the centre, and where it touches each face. (On faces that are
    /// round at the blend's own scale the tangent planes of `section` put these a good way off.)
    fn ball(&self, far: f64, size: f64) -> Option<(Vec3, [Vec3; 2])> {
        let ([q, a, c], back) = self.section(far, BlendKind::Fillet, size);
        if back < 1e-9 {
            return None;
        }
        let into = [(a - q) / back, (c - q) / back];
        // From where the tangent planes have it.
        let mut centre = q + (into[0] + into[1]) * (back / (1.0 + into[0].dot(into[1])));
        let side = [centre - a, centre - c];
        for _ in 0..30 {
            let feet = [0, 1].map(|k| {
                let uv = foot(&self.on[k], centre);
                self.on[k].eval(uv.x, uv.y)
            });
            let off = [centre - feet[0], centre - feet[1]];
            let gap = [off[0].length(), off[1].length()];
            // (Through a face, or on its far side: not this ball.)
            if (0..2).any(|k| gap[k] < 1e-9 || off[k].dot(side[k]) <= 0.0) {
                return None;
            }
            if (0..2).all(|k| (gap[k] - size).abs() < 1e-9 * (1.0 + size)) {
                return Some((centre, feet));
            }
            let n = [off[0] / gap[0], off[1] / gap[1]];
            let m = [[n[0].dot(into[0]), n[0].dot(into[1])], [n[1].dot(into[0]), n[1].dot(into[1])]];
            let det = m[0][0] * m[1][1] - m[0][1] * m[1][0];
            if det.abs() < 1e-12 {
                return None;
            }
            let r = [size - gap[0], size - gap[1]];
            centre = centre + into[0] * ((r[0] * m[1][1] - r[1] * m[0][1]) / det) + into[1] * ((r[1] * m[0][0] - r[0] * m[1][0]) / det);
        }
        None
    }

    /// The outline of a blend's flat end `far` past the end: the edge's point there first, and
    /// how far from it the blend reaches. A fillet's end lies in the plane of a ball's centre
    /// and its two contacts, which need not be square to the edge: of the ball whose plane
    /// passes through the edge's point (as `rollball` ends a tool). The contacts, then points
    /// of each face between the edge and its contact, and of the arc. (The three points of
    /// `section` where no such ball is found.)
    fn outline(&self, far: f64, kind: BlendKind, size: f64) -> (Vec<Vec3>, f64) {
        let ([q, a, c], back) = self.section(far, kind, size);
        let flat = (vec![q, a, c], back);
        if kind != BlendKind::Fillet {
            return flat;
        }
        // How far the edge's point is off the plane of the ball at `x`.
        let off = |x: f64| {
            let (centre, feet) = self.ball(x, size)?;
            let n = (feet[0] - centre).cross(feet[1] - centre).try_normalized()?;
            Some(((q - centre).dot(n), centre, feet))
        };
        let (Some(mut was), Some(mut now)) = (off(far).map(|o| (far, o)), off(far - 0.01 * size).map(|o| (far - 0.01 * size, o))) else { return flat };
        for _ in 0..20 {
            if now.1.0.abs() < 1e-9 * (1.0 + size) || (now.1.0 - was.1.0).abs() < 1e-300 {
                break;
            }
            let x = now.0 - now.1.0 * (now.0 - was.0) / (now.1.0 - was.1.0);
            let Some(o) = off(x) else { return flat };
            was = now;
            now = (x, o);
        }
        let (_, (_, centre, feet)) = now;
        let on = |k: usize, x: Vec3| {
            let uv = foot(&self.on[k], x);
            self.on[k].eval(uv.x, uv.y)
        };
        let mut pts = vec![q, feet[0], feet[1]];
        for i in 1..4 {
            let t = i as f64 / 4.0;
            pts.extend([on(0, q + (feet[0] - q) * t), on(1, q + (feet[1] - q) * t)]);
            pts.push(centre - ((centre - feet[0]) * (1.0 - t) + (centre - feet[1]) * t).normalized() * size);
        }
        (pts, feet[0].distance(q).max(feet[1].distance(q)))
    }
}

/// How far the blend along `e` has to run on past its end before its section there is clear
/// of `wall`, the side face of the edge it meets: on its open side (a tool that cuts) or
/// in its material (one that fills). `b`: with the edge carried on `reach`.
pub(crate) fn clear(b: &Body, e: EdgeId, at_end: bool, wall: FaceId, kind: BlendKind, size: f64, reach: f64) -> Option<f64> {
    clear_by(b, e, at_end, wall, size, reach, |past, far| past.section(far, kind, size).0.to_vec())
}

/// `clear`, of the points `section` gives so far past the end.
fn clear_by(b: &Body, e: EdgeId, at_end: bool, wall: FaceId, size: f64, reach: f64, section: impl Fn(&Past, f64) -> Vec<Vec3>) -> Option<f64> {
    let ed = &b.edges[e.ix()];
    let p = ed.curve.eval(if at_end { ed.t1 } else { ed.t0 });
    let cuts = crate::blend::edge_is_sharp_outside(b, e);
    let past = Past::new(b, e, at_end, reach);
    let w = carried_on(b.surface_of(wall), p, 2.0 * reach);
    let sw = if b.faces[wall.ix()].sense { 1.0 } else { -1.0 } * if cuts { 1.0 } else { -1.0 };
    let margin = 0.05 * size + 0.02;
    let n = 40;
    (1..=n).map(|i| reach * i as f64 / n as f64).find(|&far| {
        section(&past, far).iter().all(|&x| {
            let uv = foot(&w, x);
            (x - w.eval(uv.x, uv.y)).dot(w.normal(uv.x, uv.y)) * sw > margin
        })
    })
}

/// How far from the end of `e` a blend's section reaches on its two faces there.
pub(crate) fn wide_at(b: &Body, e: EdgeId, at_end: bool, kind: BlendKind, size: f64) -> f64 {
    Past::new(b, e, at_end, size).outline(0.0, kind, size).1
}

/// A blend's end buried in the part.
pub(crate) struct Sunk {
    /// The part, with the edge carried on.
    pub with: Body,
    /// How far the blend runs on past the edge's end.
    pub run: f64,
    /// Where it ends, on the edge carried on, and how far from there its section reaches.
    pub at: Vec3,
    pub wide: f64,
}

/// Edge `e` carried on past its end into the material behind `wall` (`sinks_by`), as far as a
/// blend that fills has to run on before its end is buried: the outline of its flat end inside
/// the part and clear of `wall`, the edge inside the part all the way there. None where it is not buried
/// within a few sizes (a body too thin, or one the edge enters at a slant), or where it comes
/// as near another open end of the picked edges (`ends`) as its own: that one's blend may run
/// on to meet it, and the two would lie on each other. `base`: the part, its other end carried
/// on already or not. `again`: another place for the end, for where the first did not join on
/// or showed (any place inside is as good). First by the faces' tangent planes; then by the
/// outline of the flat end itself, which lies deeper where the faces are round at the blend's
/// own scale; then half the blend's width further in.
#[allow(clippy::too_many_arguments)]
pub(crate) fn sunk(b: &Body, base: &Body, e: EdgeId, at_end: bool, wall: FaceId, kind: BlendKind, size: f64, kept: bool, ends: &[VertexId], again: u8) -> Option<Sunk> {
    let ed = &b.edges[e.ix()];
    let v = if at_end { ed.end } else { ed.start };
    let p = b.vertices[v.ix()].point;
    let others: Vec<Vec3> = ends.iter().filter(|w| **w != v).map(|w| b.vertices[w.ix()].point).collect();
    let end = |past: &Past, far: f64| match again {
        0 => {
            let (at, back) = past.section(far, kind, size);
            (at.to_vec(), back)
        }
        _ => past.outline(far, kind, size),
    };
    let (with, run, reach) = [0.5, 1.0, 2.0, 4.0, 8.0].into_iter().find_map(|x| {
        let reach = x * size + 0.5;
        let with = carried(base, e, at_end, reach, kept)?;
        let run = clear_by(&with, e, at_end, wall, size, reach, |past, far| end(past, far).0)?;
        let run = if again > 1 { run + 0.5 * end(&Past::new(&with, e, at_end, reach), run).1 } else { run };
        (run <= reach).then_some((with, run, reach))
    })?;
    let past = Past::new(&with, e, at_end, reach);
    let n = 8;
    let buried = (1..=n).all(|i| {
        let (at, back) = end(&past, run * i as f64 / n as f64);
        crate::blend_end::inside(b, at[0])
            && others.iter().all(|&w| at[0].distance(p) + 2.0 * back < at[0].distance(w))
            && (i < n || at.iter().all(|&x| crate::blend_end::inside(b, x)))
    });
    let (at, wide) = end(&past, run);
    buried.then_some(Sunk { with, run, at: at[0], wide })
}
