//! Full rounds: a round that takes a whole face, from one side face to the other. A rib's
//! top rounded fully becomes a half round; a slot's flat end becomes a round end.
//!
//! The face is flat and four-sided, and the side faces across two of its opposite edges
//! are flat and run along those edges (as a rib's, a slot's or a box's do, drafted or not),
//! so the round is the same in every section square to them: the circle touching the face
//! and both sides. Its tool is that section between the circle and the corners, run along
//! the face, cut away where the corners are outside ones (a rib's top) and added where they
//! are inside ones (a slot's end). The sides are those across the face's narrower width.

use crate::KernelError;
use crate::boolean::{BoolOp, boolean_touching};
use crate::extrude::{ExtrudeNames, extrude};
use crate::profile::{Profile, ProfileLoop, Seg};
use crate::topo::{Body, EdgeId, FaceId};
use panda_geom::{Curve, Frame, Surface, Vec2, Vec3, v2};
use std::f64::consts::TAU;

/// What `full_round` made of one face: the round's radius and its width across.
#[derive(Clone, Debug)]
pub struct FullRound {
    pub face: String,
    pub radius: f64,
    pub width: f64,
    /// The corners it rounds are outside ones (cut away) rather than inside ones (filled).
    pub outside: bool,
}

/// Round each of `faces` fully (see the module notes). New faces are `<feature>.face`.
pub fn full_round(b: &Body, faces: &[FaceId], feature: &str) -> Result<(Body, Vec<FullRound>), KernelError> {
    full_round_along(b, &faces.iter().map(|&f| (f, None)).collect::<Vec<_>>(), feature)
}

/// As `full_round`, each face with the direction its round should run along when the face
/// is as wide one way as the other (a square post's top, rounded from the edges picked).
pub(crate) fn full_round_along(b: &Body, faces: &[(FaceId, Option<Vec3>)], feature: &str) -> Result<(Body, Vec<FullRound>), KernelError> {
    across_whole(b, faces, false, feature)
}

/// As `full_round_along` with chamfers: both long edges of each face bevelled by half its
/// width, so the face is eaten whole and the bevels meet in a ridge along its middle (a
/// gable on a rib's top, a V at a slot's end).
pub(crate) fn full_chamfer_along(b: &Body, faces: &[(FaceId, Option<Vec3>)], feature: &str) -> Result<(Body, Vec<FullRound>), KernelError> {
    across_whole(b, faces, true, feature)
}

fn across_whole(b: &Body, faces: &[(FaceId, Option<Vec3>)], chamfer: bool, feature: &str) -> Result<(Body, Vec<FullRound>), KernelError> {
    crate::budget::guard("making a full round")?;
    if faces.is_empty() {
        return Err(KernelError::new("no faces to round"));
    }
    let mut tools = Vec::new();
    for &(f, along) in faces {
        tools.push(tool_for(b, f, along, chamfer, feature)?);
    }
    let mut out = b.clone();
    let mut done = Vec::new();
    for (tool, touching, info) in tools {
        let op = if info.outside { BoolOp::Subtract } else { BoolOp::Union };
        out = boolean_touching(&out, &tool, op, &touching).map_err(|e| {
            KernelError::new(format!("the full round of {} runs into something beside it: {}", info.face, e.message))
                .hint("round it before adding the features beside it, or round its edges with a fillet smaller than half its width")
        })?;
        done.push(info);
    }
    Ok((out, done))
}

fn tool_for(b: &Body, f: FaceId, along: Option<Vec3>, chamfer: bool, feature: &str) -> Result<(Body, Vec<(Surface, Surface)>, FullRound), KernelError> {
    let name = b.faces[f.ix()].tag.to_string();
    let outward = |g: FaceId, p: Vec3| {
        let s = b.surface_of(g);
        let uv = s.project(p);
        s.normal(uv.x, uv.y) * if b.faces[g.ix()].sense { 1.0 } else { -1.0 }
    };
    let Surface::Plane { .. } = b.surface_of(f) else {
        return Err(KernelError::new(format!("a full round takes a flat face; {name} is {}", b.surface_of(f).kind()))
            .hint("pick the flat face between the two sides to round across (a rib's `top`, a slot's `end`)"));
    };
    let edges: Vec<EdgeId> = (0..b.edges.len() as u32).map(EdgeId).filter(|&e| b.edge_faces(e).contains(&f)).collect();
    let four = || {
        KernelError::new(format!("a full round takes a face with four straight sides; {name} has {} edges", edges.len()))
            .hint("a full round runs across a strip: a rib's top, a wall's top, a slot's end")
    };
    if edges.len() != 4 {
        return Err(four());
    }
    let mut lines = Vec::new();
    for &e in &edges {
        let ed = &b.edges[e.ix()];
        let Curve::Line { dir, .. } = ed.curve else { return Err(four()) };
        lines.push((e, dir.normalized(), ed.curve.eval(ed.t0), ed.curve.eval(ed.t1)));
    }
    let pf = lines[0].2;
    let nf = outward(f, pf);
    // The two directions of opposite edges, narrower width first.
    let mut pairs: Vec<(Vec3, [usize; 2], f64)> = Vec::new();
    for i in 0..4 {
        for j in i + 1..4 {
            if lines[i].1.cross(lines[j].1).length() < 1e-9 {
                let d = lines[i].1;
                let across = nf.cross(d).normalized();
                let w = ((lines[j].2 - lines[i].2).dot(across)).abs();
                pairs.push((d, [i, j], w));
            }
        }
    }
    if pairs.len() != 2 {
        return Err(four());
    }
    pairs.sort_by(|a, c| a.2.total_cmp(&c.2));
    // As wide both ways: the round runs along the direction asked for, if any.
    if let Some(d) = along
        && (pairs[0].2 - pairs[1].2).abs() <= 1e-9
        && pairs[1].0.cross(d).length() < pairs[0].0.cross(d).length()
    {
        pairs.swap(0, 1);
    }
    let mut why: Option<KernelError> = None;
    for (d, [i, j], w) in pairs {
        match section(b, f, &name, nf, d, &lines[i], &lines[j], w, chamfer, feature, &outward) {
            Ok(t) => return Ok(t),
            Err(e) => {
                why.get_or_insert(e);
            }
        }
    }
    Err(why.unwrap())
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn section(
    b: &Body,
    f: FaceId,
    name: &str,
    nf: Vec3,
    d: Vec3,
    l1: &(EdgeId, Vec3, Vec3, Vec3),
    l2: &(EdgeId, Vec3, Vec3, Vec3),
    w: f64,
    chamfer: bool,
    feature: &str,
    outward: &dyn Fn(FaceId, Vec3) -> Vec3,
) -> Result<(Body, Vec<(Surface, Surface)>, FullRound), KernelError> {
    let side = |e: EdgeId| b.edge_faces(e).into_iter().find(|&g| g != f);
    let (Some(s1), Some(s2)) = (side(l1.0), side(l2.0)) else {
        return Err(KernelError::new(format!("{name} has an edge on no other face")));
    };
    let tag = |g: FaceId| b.faces[g.ix()].tag.to_string();
    for s in [s1, s2] {
        let ok = matches!(b.surface_of(s), Surface::Plane { .. }) && outward(s, l1.2).dot(d).abs() < 1e-9;
        if !ok || s1 == s2 {
            return Err(KernelError::new(format!("a full round of {name} needs flat sides along it; {} is not one", tag(s)))
                .hint("a full round runs across a strip between two flat sides (a rib, a wall, a slot)"));
        }
    }
    // The section: x across the face from side 1 to side 2, y out of the face.
    let o = l1.2;
    let mut x = nf.cross(d).normalized();
    if (l2.2 - o).dot(x) < 0.0 {
        x = -x;
    }
    let y = nf;
    let z = x.cross(y);
    let to2 = |p: Vec3| v2((p - o).dot(x), (p - o).dot(y));
    let dir2 = |v: Vec3| v2(v.dot(x), v.dot(y));
    let (p1, p2) = (v2(0.0, 0.0), v2(w, 0.0));
    let (n1, n2) = (dir2(outward(s1, l1.2)).normalized(), dir2(outward(s2, l2.2)).normalized());
    // Each side's direction away from the face along it (the way into the side from the
    // edge: the side lies to the left of its coedge, seen from outside), and how far the
    // side reaches that way.
    let away = |s: FaceId, e: EdgeId, p: Vec2| -> Result<(Vec2, f64), KernelError> {
        let ed = &b.edges[e.ix()];
        let tm = (ed.t0 + ed.t1) / 2.0;
        let pm = ed.curve.eval(tm);
        let d = ed.curve.deriv(tm).normalized();
        let ce = b
            .coedges
            .iter()
            .find(|c| c.edge == e && b.loops[c.loop_.ix()].face == s)
            .ok_or_else(|| KernelError::new(format!("{name} has an edge on no other face")))?;
        let inward = outward(s, pm).cross(if ce.forward { d } else { -d });
        let t = dir2(inward).normalized();
        let verts: Vec<Vec3> = (0..b.edges.len() as u32)
            .map(EdgeId)
            .filter(|&e| b.edge_faces(e).contains(&s))
            .flat_map(|e| {
                let ed = &b.edges[e.ix()];
                [ed.curve.eval(ed.t0), ed.curve.eval(ed.t1)]
            })
            .collect();
        Ok((t, verts.iter().map(|&v| (to2(v) - p).dot(t)).fold(0.0, f64::max)))
    };
    let (t1, len1) = away(s1, l1.0, p1)?;
    let (t2, len2) = away(s2, l2.0, p2)?;
    // Outside corners: the sides fall away behind the face.
    let outside = t1.y < 0.0;
    if outside != (t2.y < 0.0) {
        return Err(KernelError::new(format!("a full round of {name} needs both its sides on the same side of it; one rises and one falls"))
            .hint("round each edge with its own fillet"));
    }
    if chamfer {
        return bevel_tool(b, f, name, (p1, t1, len1, s1), (p2, t2, len2, s2), w, outside, (o, x, y, z), [l1.2, l1.3, l2.2, l2.3], feature);
    }
    // The circle touching the three lines: centre a radius behind them (outside corners)
    // or in front of them (inside ones): n . c + s r = n . p, with s = 1 behind.
    let sg = if outside { 1.0 } else { -1.0 };
    let rows = [(v2(0.0, 1.0), 0.0), (n1, n1.dot(p1)), (n2, n2.dot(p2))];
    let m = |k: usize| [rows[k].0.x, rows[k].0.y, sg];
    let det3 = |a: [f64; 3], bb: [f64; 3], c: [f64; 3]| a[0] * (bb[1] * c[2] - bb[2] * c[1]) - a[1] * (bb[0] * c[2] - bb[2] * c[0]) + a[2] * (bb[0] * c[1] - bb[1] * c[0]);
    let (a0, a1, a2) = (m(0), m(1), m(2));
    let det = det3(a0, a1, a2);
    if det.abs() < 1e-12 {
        return Err(KernelError::new(format!("the sides beside {name} do not close in a round")));
    }
    let rhs = [rows[0].1, rows[1].1, rows[2].1];
    let col = |k: usize| {
        let mut r = [a0, a1, a2];
        for (i, row) in r.iter_mut().enumerate() {
            row[k] = rhs[i];
        }
        det3(r[0], r[1], r[2]) / det
    };
    let (c, r) = (v2(col(0), col(1)), col(2));
    if r <= 1e-6 {
        return Err(KernelError::new(format!("the sides beside {name} open away from each other: no round touches the face and both")));
    }
    let touch = |n: Vec2| c + n * (sg * r);
    let (tf, q1, q2) = (touch(v2(0.0, 1.0)), touch(n1), touch(n2));
    let along = |q: Vec2, p: Vec2, t: Vec2| (q - p).dot(t);
    for (q, p, t, len, s) in [(q1, p1, t1, len1, s1), (q2, p2, t2, len2, s2)] {
        if along(q, p, t) > len + 1e-6 {
            return Err(KernelError::new(format!(
                "a full round of {name} is {} mm across (radius {}): it would run past the end of {}, which is only {} mm deep",
                short(w),
                short(r),
                tag(s),
                short(len)
            ))
            .hint("the sides must reach at least the round's radius past the face; make them deeper, or round the edges with fillets"));
        }
    }
    if tf.x <= 0.0 || tf.x >= w {
        return Err(KernelError::new(format!("the round touching both sides of {name} misses the face")));
    }
    // Run the tool out past the face by a margin, along the sides, so it is not pinched where
    // the round touches the face.
    let margin = (0.25 * r).clamp(0.05, 1.0);
    let out1 = p1 + (p1 - q1).normalized() * margin;
    let out2 = p2 + (p2 - q2).normalized() * margin;
    let ang = |q: Vec2| (q.y - c.y).atan2(q.x - c.x);
    let (from, to, mid) = (ang(q2), ang(q1), ang(tf));
    let mut sweep = (to - from).rem_euclid(TAU);
    if (mid - from).rem_euclid(TAU) > sweep {
        sweep -= TAU;
    }
    let line = |a: Vec2, bb: Vec2, role: &str| Seg::Line { a, b: bb, role: role.into() };
    let mut segs = vec![
        line(out1, out2, "cap"),
        line(out2, p2, "tool2"),
        line(p2, q2, "tool2"),
        Seg::Arc { c, r, a0: from, sweep, role: "face".into() },
        line(q1, p1, "tool1"),
        line(p1, out1, "tool1"),
    ];
    // Counter-clockwise.
    let pts: Vec<Vec2> = vec![out1, out2, p2, q2, tf, q1, p1];
    let area: f64 = (0..pts.len()).map(|i| pts[i].x * pts[(i + 1) % pts.len()].y - pts[(i + 1) % pts.len()].x * pts[i].y).sum();
    if area < 0.0 {
        segs = segs
            .into_iter()
            .rev()
            .map(|s| match s {
                Seg::Line { a, b: bb, role } => Seg::Line { a: bb, b: a, role },
                Seg::Arc { c, r, a0, sweep, role } => Seg::Arc { c, r, a0: a0 + sweep, sweep: -sweep, role },
                other => other,
            })
            .collect();
    }
    // Along the face: from its least reach along z to its most.
    let verts = [l1.2, l1.3, l2.2, l2.3];
    let lo = verts.iter().map(|&v| (v - o).dot(z)).fold(f64::INFINITY, f64::min);
    let hi = verts.iter().map(|&v| (v - o).dot(z)).fold(f64::NEG_INFINITY, f64::max);
    let frame = Frame { origin: o + z * lo, x, y, z };
    let profile = Profile { outer: ProfileLoop { segs }, holes: vec![] };
    let tool = extrude(&frame, &profile, hi - lo, &ExtrudeNames { feature, top: "end", bottom: "start" })?;
    // The round touches the face it replaces along one line, which would split it there;
    // the face lies wholly inside the tool (or outside it, for inside corners) but for that
    // line, so the two need no intersecting.
    let touching: Vec<(Surface, Surface)> = (0..tool.faces.len() as u32)
        .map(FaceId)
        .filter(|&g| tool.faces[g.ix()].tag.role == "face")
        .map(|g| (tool.surface_of(g).clone(), b.surface_of(f).clone()))
        .collect();
    Ok((tool, touching, FullRound { face: name.to_string(), radius: r, width: w, outside }))
}

/// The tool for `full_chamfer_along`: in the section, the polygon above the face down to
/// the two bevels, which meet on the face's middle line; run along the face.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn bevel_tool(
    b: &Body,
    f: FaceId,
    name: &str,
    (p1, t1, len1, s1): (Vec2, Vec2, f64, FaceId),
    (p2, t2, len2, s2): (Vec2, Vec2, f64, FaceId),
    w: f64,
    outside: bool,
    (o, x, y, z): (Vec3, Vec3, Vec3, Vec3),
    verts: [Vec3; 4],
    feature: &str,
) -> Result<(Body, Vec<(Surface, Surface)>, FullRound), KernelError> {
    let s = 0.5 * w;
    for (len, side) in [(len1, s1), (len2, s2)] {
        if len < s - 1e-6 {
            return Err(KernelError::new(format!(
                "a chamfer across all of {name} ({} mm each way) would run past the end of {}, which is only {} mm deep",
                short(s),
                b.faces[side.ix()].tag,
                short(len)
            ))
            .hint("make the sides deeper, or use a chamfer under half the face's width"));
        }
    }
    let (q1, q2) = (p1 + t1 * s, p2 + t2 * s);
    let ridge = v2(s, 0.0);
    let margin = (0.25 * s).clamp(0.05, 1.0);
    let out1 = p1 + (p1 - q1).normalized() * margin;
    let out2 = p2 + (p2 - q2).normalized() * margin;
    let pts: Vec<Vec2> = vec![out1, out2, p2, q2, ridge, q1, p1];
    let roles = ["cap", "tool2", "tool2", "face", "face", "tool1", "tool1"];
    let area: f64 = (0..pts.len()).map(|i| pts[i].x * pts[(i + 1) % pts.len()].y - pts[(i + 1) % pts.len()].x * pts[i].y).sum();
    let mut segs: Vec<Seg> = (0..pts.len()).map(|i| Seg::Line { a: pts[i], b: pts[(i + 1) % pts.len()], role: roles[i].into() }).collect();
    if area < 0.0 {
        segs = segs
            .into_iter()
            .rev()
            .map(|sg| match sg {
                Seg::Line { a, b: bb, role } => Seg::Line { a: bb, b: a, role },
                other => other,
            })
            .collect();
    }
    let lo = verts.iter().map(|&v| (v - o).dot(z)).fold(f64::INFINITY, f64::min);
    let hi = verts.iter().map(|&v| (v - o).dot(z)).fold(f64::NEG_INFINITY, f64::max);
    let frame = Frame { origin: o + z * lo, x, y, z };
    let profile = Profile { outer: ProfileLoop { segs }, holes: vec![] };
    let tool = extrude(&frame, &profile, hi - lo, &ExtrudeNames { feature, top: "end", bottom: "start" })?;
    // The bevels meet the face only along the ridge, which needs no intersecting.
    let touching: Vec<(Surface, Surface)> = (0..tool.faces.len() as u32)
        .map(FaceId)
        .filter(|&g| tool.faces[g.ix()].tag.role == "face")
        .map(|g| (tool.surface_of(g).clone(), b.surface_of(f).clone()))
        .collect();
    Ok((tool, touching, FullRound { face: name.to_string(), radius: s, width: w, outside }))
}

pub(crate) fn short(x: f64) -> String {
    let s = format!("{:.2}", x);
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}
