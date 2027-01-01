//! A round that leaves a fin: the check run on every blend `fillet outside` / `chamfer
//! outside` keeps.
//!
//! The kernel can build a round that is closed and valid but wrong: where a round on an edge
//! beside a narrow notch runs out on a curved face, its end can leave a strip a fraction of a
//! millimetre thick, or a slit, standing beside the notch. Nothing in the blend itself says
//! so; only the wall check after the build (W0530) would. Here the new faces of the round are
//! measured against the faces across from them as soon as the blend is built, and a blend
//! that leaves a wall far thinner than anything that prints is not kept: those edges are
//! rounded smaller or left sharp, and listed (W0524).

use crate::checks::walls_from;
use ploceus_geom::math::Math;
use ploceus_geom::{Fingerprint, Surface, Vec3};
use ploceus_kernel::{BlendKind, Body, EdgeId, KernelError};
use ploceus_lang::units::trim;

/// A wall thinner than this is a fin or a slit a round made, not a wall anyone meant.
pub(crate) fn fin_limit() -> f64 {
    (crate::printer::current().min_wall() * 0.5).max(0.3)
}

/// The thinnest new wall between a face of round `name` in `after` and the face across from
/// it, when under [`fin_limit`] and not already that thin in `before` (rounding the edges of
/// a fin that was there is not this): its thickness, where, and the two faces.
pub(crate) fn fin(before: &Body, after: &Body, name: &str) -> Option<Fin> {
    let under = fin_limit();
    let mine = |b: &Body, f: ploceus_kernel::FaceId| b.faces[f.ix()].tag.feature == name;
    if !after.faces.iter().any(|f| f.tag.feature == name) {
        return None;
    }
    let found: Vec<_> = walls_from(after, &[], under, &|f| mine(after, f)).into_iter().filter(|w| w.thick < under).collect();
    let w = found.first()?;
    // Already that thin before the round, near there: the round did not make it.
    // Only faces within `2.0 + under + pad` of `w.at` can produce a wall midpoint within `2.0 + under`.
    let before_boxes = before.all_face_bounds();
    let rad = 2.0 + under + 0.05;
    let rad2 = rad * rad;
    let near = |f: ploceus_kernel::FaceId| {
        before.faces[f.ix()].tag.feature != name
            && before_boxes[f.ix()].is_none_or(|(lo, hi)| crate::box_d2(w.at, &lo, &hi) <= rad2)
    };
    if walls_from(before, &[], under, &near).iter().any(|o| o.thick < under && o.at.distance(w.at) < 2.0 + under) {
        return None;
    }
    // Nor the sharp tip of a wedge: as thin as nothing before it was rounded, and no wall.
    if (0..before.edges.len() as u32).map(EdgeId).any(|e| is_tip(before, e) && near_edge(before, e, w.at) < 2.0 + under) {
        return None;
    }
    let tag = |f: ploceus_kernel::FaceId| after.faces[f.ix()].tag.to_string();
    Some(Fin { thick: w.thick, at: w.at, a: tag(w.faces.0), b: tag(w.faces.1), faces: w.faces })
}

/// The tip of a wedge: two faces that meet outside at less than about 35 degrees.
fn is_tip(b: &Body, e: EdgeId) -> bool {
    let &[f, g] = &b.edge_faces(e)[..] else { return false };
    if f == g {
        return false;
    }
    let ed = &b.edges[e.ix()];
    let p = ed.curve.eval((ed.t0 + ed.t1) / 2.0);
    let n = [f, g].map(|f| {
        let uv = b.surface_of(f).project(p);
        b.surface_of(f).normal(uv.x, uv.y) * if b.faces[f.ix()].sense { 1.0 } else { -1.0 }
    });
    n[0].dot(n[1]) < -0.82 && ploceus_kernel::edge_is_sharp_outside(b, e)
}

fn near_edge(b: &Body, e: EdgeId, p: Vec3) -> f64 {
    let c = &b.edges[e.ix()];
    c.curve.eval(c.curve.project(p).clamp(c.t0.min(c.t1), c.t0.max(c.t1))).distance(p)
}

/// A fin a round left: how thick, where, and the two faces (their tags, and their ids in the
/// body after the round).
pub(crate) struct Fin {
    pub thick: f64,
    pub at: Vec3,
    pub a: String,
    pub b: String,
    pub faces: (ploceus_kernel::FaceId, ploceus_kernel::FaceId),
}

/// The wall a fin leaves, in words: "a wall 0.12 mm thick between A and B near (x, y, z)".
pub(crate) fn fin_wall(f: &Fin) -> String {
    let r = |x: f64| trim((x * 10.0).round() / 10.0);
    format!("a wall {} mm thick between {} and {} near ({}, {}, {})", trim((f.thick * 100.0).round() / 100.0), f.a, f.b, r(f.at.x), r(f.at.y), r(f.at.z))
}

/// A ridge that turns less than this (rad) is as good as smooth.
const RIDGE: f64 = 0.26;
/// A horn less high than this (mm) is not seen.
const HORN: f64 = 0.1;

/// A round of `name` on `edges` that spoils one `name` made before, or `None`; the error is as
/// `fin_error` gives it. Either
/// - it runs into the earlier one beside an edge and meets it in a sharp ridge: the strip between
///   the two is narrower than they are, and the later cuts the earlier away (where they meet past
///   the ends of an edge is a corner, and may be sharp); or
/// - it stops short where its edge goes on smoothly round the earlier one, which leaves a horn
///   between its flat end and that one.
///
/// Either only where it shows: a ridge over `RIDGE`, a horn over `HORN` high.
pub(crate) fn spoils(before: &Body, after: &Body, edges: &[EdgeId], size: f64, k: BlendKind, name: &str) -> Option<KernelError> {
    let print = |s: &Surface| {
        let mut h = std::hash::DefaultHasher::new();
        s.fingerprint(&mut h);
        std::hash::Hasher::finish(&h)
    };
    let was: std::collections::HashSet<u64> = before.faces.iter().filter(|f| f.tag.feature == name).map(|f| print(&before.surfaces[f.surface.ix()])).collect();
    if was.is_empty() {
        return None;
    }
    // Of each face now: made by an earlier round (`true`) or by this one; `None`: by neither.
    let old: Vec<Option<bool>> = after.faces.iter().map(|f| (f.tag.feature == name).then(|| was.contains(&print(&after.surfaces[f.surface.ix()])))).collect();
    let beside = |p: Vec3| {
        edges.iter().any(|x| {
            let c = &before.edges[x.ix()];
            let (a, z) = (c.t0.min(c.t1), c.t0.max(c.t1));
            let t = c.curve.project(p);
            let end = 0.02 * (z - a);
            t > a + end && t < z - end && c.curve.eval(t).distance(p) < 3.0 * size
        })
    };
    // How far the outside of `b` turns from one of these faces to the other at `p`.
    let turn = |b: &Body, fs: [ploceus_kernel::FaceId; 2], p: Vec3| {
        let n = fs.map(|f| {
            let s = b.surface_of(f);
            let uv = s.project(p);
            s.normal(uv.x, uv.y) * if b.faces[f.ix()].sense { 1.0 } else { -1.0 }
        });
        n[0].dot(n[1]).clamp(-1.0, 1.0).dacos()
    };
    let r = |x: f64| trim((x * 10.0).round() / 10.0);
    let err = |what: String, b: &Body, fs: [ploceus_kernel::FaceId; 2], at: Vec3| {
        KernelError::new(format!("a round of {} {what}", trim(size)))
            .at_stage(ploceus_kernel::FaultOp::of_blend(k), ploceus_kernel::Stage::JunctionCheck, ploceus_kernel::FaultKind::LeavesFin)
            .face(b, fs[0], "a")
            .face(b, fs[1], "b")
            .num("size", size)
            .place(at)
            .consequence(what.trim_start_matches("leaves ").to_string())
    };
    // The way out of the body's edge `e` at vertex `v`.
    let out_of = |e: EdgeId, v| {
        let c = &before.edges[e.ix()];
        let (t, s) = if c.start == v { (c.t0, -1.0) } else { (c.t1, 1.0) };
        c.curve.deriv(t).normalized() * s * if c.t0 < c.t1 { 1.0 } else { -1.0 }
    };
    for on in (0..before.edges.len() as u32).map(EdgeId) {
        let fs = before.edge_faces(on);
        let &[a, b] = &fs[..] else { continue };
        if edges.contains(&on) || ![a, b].iter().any(|f| before.faces[f.ix()].tag.feature == name) || !ploceus_kernel::edge_is_sharp_outside(before, on) {
            continue;
        }
        let c = &before.edges[on.ix()];
        // (What a round takes off the edge at its height, less what it leaves.)
        let half = turn(before, [a, b], c.curve.eval((c.t0 + c.t1) / 2.0)) / 2.0;
        if size * (1.0 / half.dcos().max(1e-3) - 1.0) < HORN {
            continue;
        }
        for v in [c.start, c.end] {
            let goes_on = |&&x: &&EdgeId| {
                let d = &before.edges[x.ix()];
                (d.start == v || d.end == v) && out_of(x, v).dot(out_of(on, v)) < -0.9999
            };
            // (Still sharp a little further on: not when this one runs on over the earlier.)
            let still = || {
                let from = if c.start == v { c.t0 } else { c.t1 };
                let on_by = (0.25 * size / c.curve.length(c.t0.min(c.t1), c.t0.max(c.t1)).max(1e-9)).min(0.5);
                let p = c.curve.eval(from + (c.t0 + c.t1 - 2.0 * from) * on_by);
                (0..after.edges.len() as u32).map(EdgeId).any(|e| {
                    let d = &after.edges[e.ix()];
                    let q = d.curve.eval(d.curve.project(p).clamp(d.t0.min(d.t1), d.t0.max(d.t1)));
                    q.distance(p) < 1e-3 && ploceus_kernel::edge_is_sharp_outside(after, e)
                })
            };
            if edges.iter().any(|x| goes_on(&x)) && still() {
                let at = before.vertices[v.ix()].point;
                return Some(err(format!("leaves a horn where it stops and the edge goes on round the corner near ({}, {}, {})", r(at.x), r(at.y), r(at.z)), before, [a, b], at));
            }
        }
    }
    for e in (0..after.edges.len() as u32).map(EdgeId) {
        let fs = after.edge_faces(e);
        let &[a, b] = &fs[..] else { continue };
        let (Some(was_a), Some(was_b)) = (old[a.ix()], old[b.ix()]) else { continue };
        if was_a == was_b || !ploceus_kernel::edge_is_sharp_outside(after, e) {
            continue;
        }
        let ed = &after.edges[e.ix()];
        let at = ed.curve.eval((ed.t0 + ed.t1) / 2.0);
        if turn(after, [a, b], at) < RIDGE || !beside(at) {
            continue;
        }
        return Some(err(format!("leaves a sharp ridge where it cuts into the round beside it near ({}, {}, {})", r(at.x), r(at.y), r(at.z)), after, [a, b], at));
    }
    None
}

/// A round that left a fin, as the kernel's refusals are given: the sentence and its record
/// (kind `leaves-fin`, the two faces, the thickness and the place), so callers decide on the
/// record and find the edges by its faces and place.
pub(crate) fn fin_error(size: f64, k: ploceus_kernel::BlendKind, after: &Body, f: &Fin) -> ploceus_kernel::KernelError {
    ploceus_kernel::KernelError::new(fin_message(size, f))
        .at_stage(ploceus_kernel::FaultOp::of_blend(k), ploceus_kernel::Stage::JunctionCheck, ploceus_kernel::FaultKind::LeavesFin)
        .face(after, f.faces.0, "a")
        .face(after, f.faces.1, "b")
        .num("thick", f.thick)
        .num("size", size)
        .place(f.at)
        .consequence(fin_wall(f))
}

/// The reason a blend that left a fin is given (as a kernel error is), naming the point.
pub(crate) fn fin_message(size: f64, f: &Fin) -> String {
    format!("a round of {} leaves {}", trim(size), fin_wall(f))
}
