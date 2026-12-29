//! Full rounds of a closed band: a flat face between two loops a constant `2 r` apart (a
//! shelled box's or a pocket's rim), both loops rounded by `r` (or chamfered by `s`, half the
//! width). The two blends meet on the band's middle line, tangent to each other and to the
//! face there: the face is eaten whole and the rim becomes one half round (or a ridge).
//!
//! Built one blend per loop, the two tools only touch along that middle line, so joining them
//! (or cutting one after the other) meets a zero-thickness contact that is no defect of the
//! part. The exact answer is one tool: in every section square to the band, the region
//! between the face (run out past it by a margin, so it is not pinched where the round
//! touches the face) and the half round touching the face and both walls, the same section
//! as `fullround` makes for a strip, carried along the band's outer loop: extruded along its
//! straight sides and revolved about its arcs' axes. The loop is tangent-continuous, so the
//! pieces share their end planes exactly and join as one tool, cut from the part (outside
//! corners) or added to it (inside ones).
//!
//! It applies only where that is the exact shape: the walls stand square to the face (planes
//! along straight sides, coaxial cylinders along arcs) and reach at least the round's size past
//! it, every point of either loop is exactly `2 r` (to 1e-6 mm) from the other across the face,
//! and the loops run on smoothly. Elsewhere None: the edge-by-edge blend says why it does not
//! build.

use crate::boolean::{BoolOp, boolean_touching};
use crate::extrude::{ExtrudeNames, extrude};
use crate::profile::{Profile, ProfileLoop, Seg};
use crate::revolve::{RevolveNames, revolve};
use crate::topo::{Body, CoedgeId, EdgeId, FaceId};
use crate::uvpoly::{FacePoly, face_loops, point_on_face};
use ploceus_geom::{Curve, Frame, Surface, Vec2, Vec3, v2};
use std::f64::consts::{PI, TAU};

/// How closely the loops must keep the band's width, and the walls stand square to it (mm).
const EXACT: f64 = 1e-6;

/// The body with every flat band face whose two loops are all of `edges` (and that takes all of
/// `edges`) rounded (chamfered) across its whole width, `s` being half that width. None when
/// `edges` are not such loops, or the band's tool does not build.
pub(crate) fn band_whole(b: &Body, edges: &[EdgeId], chamfer: bool, s: f64, feature: &str) -> Option<Body> {
    if !(s > EXACT) {
        return None;
    }
    let mut faces: Vec<FaceId> = Vec::new();
    for &e in edges {
        for f in b.edge_faces(e) {
            if faces.contains(&f) || !matches!(b.surface_of(f), Surface::Plane { .. }) || b.faces[f.ix()].loops.len() != 2 {
                continue;
            }
            if face_edges(b, f).iter().all(|x| edges.contains(x)) {
                faces.push(f);
            }
        }
    }
    if faces.is_empty() || edges.iter().any(|&e| !b.edge_faces(e).iter().any(|f| faces.contains(f))) {
        return None;
    }
    // Two bands sharing an edge would need their rounds to meet there too.
    for (i, &f) in faces.iter().enumerate() {
        let fe = face_edges(b, f);
        if faces[i + 1..].iter().any(|&g| face_edges(b, g).iter().any(|x| fe.contains(x))) {
            return None;
        }
    }
    // Two bands on the two ends of the same walls (a ring's top and bottom): each round takes
    // `s` of the walls' height, so they fit only where the walls are at least `2 s` high
    // (exactly `2 s`: the two rounds meet tangent and the section is a whole circle). Lower
    // walls would leave rounds crossing each other in a crease, touching neither wall: no
    // blend of size `s`. Each band's own check (`band_tool`) sees only its own round.
    let walls_of = |f: FaceId| -> Vec<FaceId> { face_edges(b, f).iter().filter_map(|&e| other_face(b, e, f)).collect() };
    for (i, &f) in faces.iter().enumerate() {
        let wf = walls_of(f);
        for &g in &faces[i + 1..] {
            if !walls_of(g).iter().any(|w| wf.contains(w)) {
                continue;
            }
            let (Surface::Plane { frame: pf }, Surface::Plane { frame: pg }) = (b.surface_of(f), b.surface_of(g)) else { return None };
            if pf.z.cross(pg.z).length() > EXACT || (pg.origin - pf.origin).dot(pf.z).abs() < 2.0 * s - EXACT {
                return None;
            }
        }
    }
    let tools: Vec<(Body, bool, Surface)> = faces.iter().map(|&f| band_tool(b, f, chamfer, s, feature)).collect::<Option<_>>()?;
    let mut out = b.clone();
    for (tool, outside, face_surface) in tools {
        // The tool's round (bevels) touch the face it eats along its middle line only, and the
        // face lies wholly inside the tool (outside it, for inside corners) but for that line:
        // the two need no intersecting.
        let touching: Vec<(Surface, Surface)> = (0..tool.faces.len() as u32)
            .map(FaceId)
            .filter(|&g| tool.faces[g.ix()].tag.role == "face")
            .map(|g| (tool.surface_of(g).clone(), face_surface.clone()))
            .collect();
        let op = if outside { BoolOp::Subtract } else { BoolOp::Union };
        out = match boolean_touching(&out, &tool, op, &touching) {
            Ok(o) => o,
            Err(e) => {
                if std::env::var_os("PLOCEUS_DEBUG_ROUND").is_some() {
                    eprintln!("  band round: {}", e.message);
                }
                return None;
            }
        };
    }
    Some(out)
}

fn face_edges(b: &Body, f: FaceId) -> Vec<EdgeId> {
    b.faces[f.ix()].loops.iter().flat_map(|&l| b.loops[l.ix()].coedges.iter().map(|&c| b.coedges[c.ix()].edge)).collect()
}

fn other_face(b: &Body, e: EdgeId, f: FaceId) -> Option<FaceId> {
    let fs = b.edge_faces(e);
    (fs.len() == 2 && fs[0] != fs[1]).then(|| if fs[0] == f { fs[1] } else { fs[0] })
}

fn outward(b: &Body, g: FaceId, p: Vec3) -> Vec3 {
    let s = b.surface_of(g);
    let uv = s.project(p);
    s.normal(uv.x, uv.y) * if b.faces[g.ix()].sense { 1.0 } else { -1.0 }
}

/// Distance from `p` to the edge's span (its curve between t0 and t1).
fn edge_distance(b: &Body, e: EdgeId, p: Vec3) -> f64 {
    let ed = &b.edges[e.ix()];
    let ends = ed.curve.eval(ed.t0).distance(p).min(ed.curve.eval(ed.t1).distance(p));
    let t = ed.curve.project(p);
    let t = match ed.curve {
        Curve::Circle { .. } => ed.t0 + (t - ed.t0).rem_euclid(TAU),
        _ => t,
    };
    if t >= ed.t0 && t <= ed.t1 { ed.curve.eval(t).distance(p).min(ends) } else { ends }
}

/// One loop's edge on the band: where it runs, which way across the band is (`m`, in the
/// face's plane, square to the edge), and the wall beside it.
struct Side {
    edge: EdgeId,
    /// Unit direction across the band at the edge's middle.
    m: Vec3,
}

/// The tool for one band face `f` (see the module notes), whether it is cut (outside
/// corners), and the face's surface.
fn band_tool(b: &Body, f: FaceId, chamfer: bool, s: f64, feature: &str) -> Option<(Body, bool, Surface)> {
    let Surface::Plane { frame: pf } = b.surface_of(f) else { return None };
    let n = pf.z * if b.faces[f.ix()].sense { 1.0 } else { -1.0 };
    let w = 2.0 * s;
    let loops = b.faces[f.ix()].loops.clone();
    let loop_edges: Vec<Vec<EdgeId>> = loops.iter().map(|&l| b.loops[l.ix()].coedges.iter().map(|&c| b.coedges[c.ix()].edge).collect()).collect();
    let mut outside: Option<bool> = None;
    let mut outer_sides: Vec<Side> = Vec::new();
    for (li, &l) in loops.iter().enumerate() {
        let across = &loop_edges[1 - li];
        let cs: Vec<CoedgeId> = b.loops[l.ix()].coedges.clone();
        for (k, &c) in cs.iter().enumerate() {
            let e = b.coedges[c.ix()].edge;
            let ed = &b.edges[e.ix()];
            let wall = other_face(b, e, f)?;
            let tm = 0.5 * (ed.t0 + ed.t1);
            let pm = ed.curve.eval(tm);
            // The wall stands square to the face along the edge.
            match (&ed.curve, b.surface_of(wall)) {
                (Curve::Line { dir, .. }, Surface::Plane { frame }) => {
                    if frame.z.dot(n).abs() > EXACT || frame.z.dot(*dir).abs() > EXACT {
                        return None;
                    }
                }
                (Curve::Circle { frame: cf, radius }, Surface::Cylinder { frame, radius: rc }) => {
                    let off = cf.origin - frame.origin;
                    if cf.z.cross(n).length() > EXACT || frame.z.cross(n).length() > EXACT || (radius - rc).abs() > EXACT || (off - frame.z * off.dot(frame.z)).length() > EXACT {
                        return None;
                    }
                }
                _ => return None,
            }
            // Across the band: the side of the edge where the other loop lies 2 s away, at
            // several points along it (so the loops keep the width all along).
            let d = ed.curve.deriv(tm).normalized();
            let m0 = n.cross(d).normalized();
            let lands = |t: f64, m: Vec3| {
                let p = ed.curve.eval(t);
                let mt = m0_at(ed, n, t, m);
                across.iter().map(|&x| edge_distance(b, x, p + mt * w)).fold(f64::INFINITY, f64::min) <= EXACT
            };
            let ts = [0.1, 0.3, 0.5, 0.7, 0.9].map(|k| ed.t0 + (ed.t1 - ed.t0) * k);
            let m = if ts.iter().all(|&t| lands(t, m0)) {
                m0
            } else if ts.iter().all(|&t| lands(t, -m0)) {
                -m0
            } else {
                return None;
            };
            // Is the face to that side (the band lies between the loops)?
            let fp = FacePoly::new(&face_loops(b, f), b.surface_of(f));
            if !point_on_face(b.surface_of(f), &fp, pm + m * s, EXACT) {
                return None;
            }
            // Outside corners: the wall falls away behind the face and faces away from the
            // band; inside ones: it rises before it and faces the band.
            let wn = outward(b, wall, pm);
            let out = wn.dot(m) < 0.0;
            if outside.is_some_and(|o| o != out) {
                return None;
            }
            outside = Some(out);
            // The wall reaches the round's size past the face, all along.
            let down = if out { -n } else { n };
            let wp = FacePoly::new(&face_loops(b, wall), b.surface_of(wall));
            if ts.iter().any(|&t| !point_on_face(b.surface_of(wall), &wp, ed.curve.eval(t) + down * s, EXACT)) {
                return None;
            }
            // The loop runs on smoothly into the next edge.
            let nc = cs[(k + 1) % cs.len()];
            let (end_d, next_d) = (coedge_dir(b, c, true), coedge_dir(b, nc, false));
            if end_d.cross(next_d).length() > EXACT || end_d.dot(next_d) < 0.0 {
                return None;
            }
            if li == 0 {
                outer_sides.push(Side { edge: e, m });
            }
        }
    }
    let outside = outside?;
    let profile = section(chamfer, s, outside);
    let mut pieces: Vec<crate::blend_join::Piece> = Vec::new();
    for sd in &outer_sides {
        let ed = &b.edges[sd.edge.ix()];
        let names_e = ExtrudeNames { feature, top: "end", bottom: "start" };
        let body = match &ed.curve {
            Curve::Line { dir, .. } => {
                let (x, y) = (sd.m, n);
                let z = x.cross(y);
                let origin = if z.dot(*dir) > 0.0 { ed.curve.eval(ed.t0) } else { ed.curve.eval(ed.t1) };
                extrude(&Frame { origin, x, y, z }, &profile, ed.t1 - ed.t0, &names_e).ok()?
            }
            Curve::Circle { frame: cf, radius } => {
                // Across the band towards the axis or away from it.
                let pm = ed.curve.eval(0.5 * (ed.t0 + ed.t1));
                let radial = (pm - cf.origin - n * (pm - cf.origin).dot(n)).normalized();
                let inward = sd.m.dot(radial) < 0.0;
                if inward && *radius - w <= EXACT {
                    return None;
                }
                let place = |p: Vec2| if inward { v2(radius - p.x, p.y) } else { v2(radius + p.x, p.y) };
                let segs: Vec<Seg> = profile
                    .outer
                    .segs
                    .iter()
                    .map(|sg| match sg {
                        Seg::Line { a, b: bb, role } => Seg::Line { a: place(*a), b: place(*bb), role: role.clone() },
                        Seg::Arc { c, r, a0, sweep, role } if inward => Seg::Arc { c: place(*c), r: *r, a0: PI - a0, sweep: -sweep, role: role.clone() },
                        Seg::Arc { c, r, a0, sweep, role } => Seg::Arc { c: place(*c), r: *r, a0: *a0, sweep: *sweep, role: role.clone() },
                        other => other.clone(),
                    })
                    .collect();
                let prof = Profile { outer: ProfileLoop { segs }, holes: vec![] };
                let span = ed.t1 - ed.t0;
                let start = if cf.z.dot(n) > 0.0 { ed.curve.eval(ed.t0) } else { ed.curve.eval(ed.t1) };
                let x = (start - cf.origin - n * (start - cf.origin).dot(n)).normalized();
                let frame = Frame { origin: cf.origin, x, y: n.cross(x), z: n };
                revolve(&frame, &prof, span.min(TAU), &RevolveNames { feature, start: "start", end: "end" }).ok()?
            }
            _ => return None,
        };
        pieces.push(crate::blend_join::Piece { body, apart_ok: false });
    }
    let mut apart = Vec::new();
    let tool = crate::blend_join::join(pieces, &[], &mut apart, None, |e| e).ok()??;
    apart.is_empty().then(|| (tool, outside, b.surface_of(f).clone()))
}

/// The direction across the band at `t` along `ed`: `m` (taken at the middle) turned with the
/// edge where it is an arc.
fn m0_at(ed: &crate::topo::Edge, n: Vec3, t: f64, m: Vec3) -> Vec3 {
    let tm = 0.5 * (ed.t0 + ed.t1);
    let (dm, dt) = (ed.curve.deriv(tm).normalized(), ed.curve.deriv(t).normalized());
    let side = n.cross(dm).normalized().dot(m).signum();
    n.cross(dt).normalized() * side
}

/// A coedge's direction of travel at its end (`at_end`) or start.
fn coedge_dir(b: &Body, c: CoedgeId, at_end: bool) -> Vec3 {
    let ce = &b.coedges[c.ix()];
    let ed = &b.edges[ce.edge.ix()];
    let t = if at_end == ce.forward { ed.t1 } else { ed.t0 };
    ed.curve.deriv(t).normalized() * if ce.forward { 1.0 } else { -1.0 }
}

/// The tool's section: x across the band from the loop it runs along (0) to the other (2 s),
/// y out of the face. Outside corners: the region from a margin above the face down to the
/// half round of radius s (the bevels meeting in a ridge, for a chamfer) touching the face
/// and both walls; inside corners the same mirrored below the face.
fn section(chamfer: bool, s: f64, outside: bool) -> Profile {
    let w = 2.0 * s;
    let sg = if outside { 1.0 } else { -1.0 };
    let margin = (0.25 * s).clamp(0.05, 1.0);
    let p = |x: f64, y: f64| v2(x, sg * y);
    let (out1, out2, p1, p2, q1, q2, top) = (p(0.0, margin), p(w, margin), p(0.0, 0.0), p(w, 0.0), p(0.0, -s), p(w, -s), p(s, 0.0));
    let line = |a: Vec2, bb: Vec2, role: &str| Seg::Line { a, b: bb, role: role.into() };
    let mut segs = vec![line(out1, out2, "cap"), line(out2, p2, "tool2"), line(p2, q2, "tool2")];
    if chamfer {
        segs.push(line(q2, top, "face"));
        segs.push(line(top, q1, "face"));
    } else {
        // From q2 over the top to q1: about (s, -s) from angle 0 to pi (outside), or about
        // (s, s) from 0 to -pi (inside).
        segs.push(Seg::Arc { c: p(s, -s), r: s, a0: 0.0, sweep: sg * PI, role: "face".into() });
    }
    segs.push(line(q1, p1, "tool1"));
    segs.push(line(p1, out1, "tool1"));
    Profile { outer: ProfileLoop { segs }, holes: vec![] }
}
