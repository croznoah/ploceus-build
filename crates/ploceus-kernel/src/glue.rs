//! Two solids that share one flat face exactly (the same outline, built from the same
//! curves, facing opposite ways) joined without a boolean: both faces go, and the edges round
//! them become one. A chamfered gear is its bevelled band and the gear above it, each built
//! whole; the boolean that would join them spends its time finding again the outline they
//! were both built on.

use crate::KernelError;
use crate::topo::{Body, EdgeId, FaceId, VertexId};
use ploceus_geom::PCurve;
use std::f64::consts::TAU;

const MATCH: f64 = 1e-7;

/// `a` and `b` joined along `fa` (of `a`) and `fb` (of `b`), which must be the same flat
/// face facing opposite ways with matching edges (each edge of `fb` lying on one of `fa`'s,
/// end to end). The result's other faces are those of `a`, then those of `b`.
pub fn glue(a: &Body, fa: FaceId, b: &Body, fb: FaceId) -> Result<Body, KernelError> {
    let fail = |why: &str| KernelError::new(format!("could not join the two pieces on their common face: {why}"));
    let edges_of = |body: &Body, f: FaceId| -> Vec<EdgeId> { body.faces[f.ix()].loops.iter().flat_map(|&l| body.loops[l.ix()].coedges.iter().map(|&c| body.coedges[c.ix()].edge)).collect() };
    let (ea, eb) = (edges_of(a, fa), edges_of(b, fb));
    if ea.len() != eb.len() {
        return Err(fail("the faces have different numbers of edges"));
    }
    let mid = |body: &Body, e: EdgeId| {
        let ed = &body.edges[e.ix()];
        ed.curve.eval(0.5 * (ed.t0 + ed.t1))
    };
    // The point of an edge nearest `q`. (An arc's own range may lie a turn past where
    // `project` counts from.)
    let nearest = |ed: &crate::topo::Edge, q: ploceus_geom::Vec3| -> f64 {
        let mut t = ed.curve.project(q);
        if ed.curve.is_periodic() {
            t += ((0.5 * (ed.t0 + ed.t1) - t) / TAU).round() * TAU;
        }
        t.clamp(ed.t0.min(ed.t1), ed.t0.max(ed.t1))
    };
    let pt = |body: &Body, v: VertexId| body.vertices[v.ix()].point;
    // Each edge of b's face: the edge of a's it lies on, and whether it runs the same way.
    let mut edge_map: Vec<Option<(EdgeId, bool)>> = vec![None; b.edges.len()];
    let mut vert_map: Vec<Option<VertexId>> = vec![None; b.vertices.len()];
    for &e in &eb {
        let ed = &b.edges[e.ix()];
        let (s, z, m) = (pt(b, ed.start), pt(b, ed.end), mid(b, e));
        let found = ea.iter().find_map(|&o| {
            let od = &a.edges[o.ix()];
            let (os, oz) = (pt(a, od.start), pt(a, od.end));
            // (A whole circle starts where it ends: which way it runs says whether it is the same.)
            let round = ed.start == ed.end && od.start == od.end && os.distance(s) < MATCH * (1.0 + s.length());
            let same = if round {
                ed.curve.deriv(ed.t0).dot(od.curve.deriv(od.t0)) > 0.0
            } else if os.distance(s) < MATCH * (1.0 + s.length()) && oz.distance(z) < MATCH * (1.0 + z.length()) {
                true
            } else if os.distance(z) < MATCH * (1.0 + z.length()) && oz.distance(s) < MATCH * (1.0 + s.length()) {
                false
            } else {
                return None;
            };
            // The middle on the other edge: at its own middle, or (the same curve made another
            // way, as a fitted section of an exact side) elsewhere along it.
            let on = mid(a, o).distance(m) <= MATCH * (1.0 + m.length()) || od.curve.eval(nearest(od, m)).distance(m) <= MATCH * (1.0 + m.length());
            on.then_some((o, same))
        });
        let Some((o, same)) = found else { return Err(fail("an edge of one face is not on the other")) };
        // Along the whole edge, not only its ends and middle.
        for k in 1..8 {
            let q = ed.curve.eval(ed.t0 + (ed.t1 - ed.t0) * k as f64 / 8.0);
            let od = &a.edges[o.ix()];
            if od.curve.eval(nearest(od, q)).distance(q) > MATCH * (1.0 + q.length()) {
                return Err(fail("an edge of one face leaves the other's"));
            }
        }
        edge_map[e.ix()] = Some((o, same));
        let od = &a.edges[o.ix()];
        let (vs, vz) = if same { (od.start, od.end) } else { (od.end, od.start) };
        vert_map[ed.start.ix()] = Some(vs);
        vert_map[ed.end.ix()] = Some(vz);
    }
    let mut out = Body::default();
    out.surfaces = a.surfaces.clone();
    let sb0 = out.surfaces.len() as u32;
    out.surfaces.extend(b.surfaces.iter().cloned());
    out.vertices = a.vertices.clone();
    let mut bv: Vec<VertexId> = Vec::with_capacity(b.vertices.len());
    for (i, v) in b.vertices.iter().enumerate() {
        bv.push(match vert_map[i] {
            Some(x) => x,
            None => {
                out.vertices.push(v.clone());
                VertexId(out.vertices.len() as u32 - 1)
            }
        });
    }
    out.edges = a.edges.clone();
    let mut be: Vec<Option<EdgeId>> = vec![None; b.edges.len()];
    for (i, e) in b.edges.iter().enumerate() {
        if edge_map[i].is_none() {
            let mut e2 = e.clone();
            e2.start = bv[e.start.ix()];
            e2.end = bv[e.end.ix()];
            out.edges.push(e2);
            be[i] = Some(EdgeId(out.edges.len() as u32 - 1));
        }
    }
    let shell = out.add_shell();
    // a's faces as they are, but `fa`.
    for (i, face) in a.faces.iter().enumerate() {
        if i == fa.ix() {
            continue;
        }
        let loops: Vec<Vec<(EdgeId, bool, PCurve)>> = face
            .loops
            .iter()
            .map(|&l| {
                a.loops[l.ix()]
                    .coedges
                    .iter()
                    .map(|&c| {
                        let ce = &a.coedges[c.ix()];
                        (ce.edge, ce.forward, ce.pcurve.clone())
                    })
                    .collect()
            })
            .collect();
        let f = out.add_face(shell, face.surface, face.sense, face.tag.clone(), loops);
        out.faces[f.ix()].merged = face.merged.clone();
    }
    // b's faces but `fb`; uses of a shared edge go onto a's edge, with a pcurve for its curve.
    for (i, face) in b.faces.iter().enumerate() {
        if i == fb.ix() {
            continue;
        }
        let surf = &b.surfaces[face.surface.ix()];
        let mut loops: Vec<Vec<(EdgeId, bool, PCurve)>> = Vec::new();
        for &l in &face.loops {
            let mut uses = Vec::new();
            for &c in &b.loops[l.ix()].coedges {
                let ce = &b.coedges[c.ix()];
                match edge_map[ce.edge.ix()] {
                    None => uses.push((be[ce.edge.ix()].expect("kept edge"), ce.forward, ce.pcurve.clone())),
                    Some((o, same)) => {
                        let od = &a.edges[o.ix()];
                        let tm = 0.5 * (od.t0 + od.t1);
                        let ed = &b.edges[ce.edge.ix()];
                        let hint = ce.pcurve.eval(nearest(ed, od.curve.eval(tm)));
                        let pc = crate::intersect::pcurve_for(&od.curve, surf, tm, hint).ok_or_else(|| fail("no pcurve for a shared edge"))?;
                        uses.push((o, ce.forward == same, pc));
                    }
                }
            }
            loops.push(uses);
        }
        let f = out.add_face(shell, ploceus_geom_surf(sb0, face.surface), face.sense, face.tag.clone(), loops);
        out.faces[f.ix()].merged = face.merged.clone();
    }
    out.made = a.made.iter().chain(&b.made).cloned().collect();
    // Every shared edge is used twice again: once by a's face beside it, once by b's.
    let uses = out.edge_uses();
    if let Some(e) = (0..a.edges.len()).find(|&e| !uses[e].is_empty() && uses[e].len() != 2) {
        return Err(fail(&format!("edge {e} is used {} times", uses[e].len())));
    }
    Ok(compact(out))
}

fn ploceus_geom_surf(base: u32, s: crate::topo::SurfId) -> crate::topo::SurfId {
    crate::topo::SurfId(base + s.0)
}

/// The body without edges no face uses (a's edges round the face that went) and vertices no
/// edge uses.
fn compact(b: Body) -> Body {
    let uses = b.edge_uses();
    let keep_e: Vec<bool> = uses.iter().map(|u| !u.is_empty()).collect();
    let mut keep_v = vec![false; b.vertices.len()];
    for (i, e) in b.edges.iter().enumerate() {
        if keep_e[i] {
            keep_v[e.start.ix()] = true;
            keep_v[e.end.ix()] = true;
        }
    }
    let mut vnew = vec![u32::MAX; b.vertices.len()];
    let mut out = Body { surfaces: b.surfaces, made: b.made, ..Body::default() };
    for (i, v) in b.vertices.into_iter().enumerate() {
        if keep_v[i] {
            vnew[i] = out.vertices.len() as u32;
            out.vertices.push(v);
        }
    }
    let mut enew = vec![u32::MAX; b.edges.len()];
    for (i, mut e) in b.edges.into_iter().enumerate() {
        if keep_e[i] {
            e.start = VertexId(vnew[e.start.ix()]);
            e.end = VertexId(vnew[e.end.ix()]);
            enew[i] = out.edges.len() as u32;
            out.edges.push(e);
        }
    }
    out.coedges = b.coedges;
    for c in &mut out.coedges {
        c.edge = EdgeId(enew[c.edge.ix()]);
    }
    out.loops = b.loops;
    out.faces = b.faces;
    out.shells = b.shells;
    out
}
