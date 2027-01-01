//! A chamfer round the whole outline of a flat face whose side walls stand square to it (the
//! bottom of a gear or any prism on the bed), built as one ruled loft instead of one tool per
//! edge.
//!
//! The setback line on the flat face is the outline offset into the face by the size (lines
//! stay lines, arcs stay arcs about the same centre; neighbours are run on or cut back to where
//! they meet, at outside and inside corners alike). The setback line on the walls is where the
//! walls cross the plane the size in from the face (imprinted, so it is the walls' own curve
//! even on a helical gear's twisted flanks). Each pair of setback lines bounds one ruled face
//! (a plane between straight sides, a cone between round ones of the same angle); the faces of
//! neighbouring edges meet in the straight line from the inner corner to the outline's corner.
//!
//! This is what the edge-by-edge blend cannot build where an outline turns a sharp corner
//! between curved walls (a gear's flank meeting its tip or root): there the two edges' cones
//! meet in a crease that is no plane. It is used only there; elsewhere the edge-by-edge blend
//! gives the same faces.

use ploceus_geom::math::Math;
use crate::KernelError;
use crate::boolean::{BoolOp, boolean_strict as boolean};
use crate::profile::{Profile, ProfileLoop, Seg};
use crate::sweep::{SweepNames, loft};
use crate::topo::{Body, Coedge, CoedgeId, EdgeId, FaceId, LoopId};
use ploceus_geom::{Curve, Frame, SplineCurve, Surface, Vec2, Vec3, v2, v3};
use std::f64::consts::{PI, TAU};
use std::sync::Arc;

/// The loops of one flat face that `edges` take whole, if every edge is in one of them.
fn whole_loops(b: &Body, edges: &[EdgeId]) -> Option<(FaceId, Vec<LoopId>)> {
    let e0 = *edges.first()?;
    for f in b.edge_faces(e0) {
        if !matches!(b.surface_of(f), Surface::Plane { .. }) {
            continue;
        }
        let mut loops = Vec::new();
        let mut covered = 0;
        let mut whole = true;
        for &l in &b.faces[f.ix()].loops {
            let es: Vec<EdgeId> = b.loops[l.ix()].coedges.iter().map(|&c| b.coedges[c.ix()].edge).collect();
            let picked = es.iter().filter(|e| edges.contains(e)).count();
            if picked == 0 {
                continue;
            }
            whole &= picked == es.len();
            covered += picked;
            loops.push(l);
        }
        if !whole {
            continue;
        }
        if covered == edges.len() && !loops.is_empty() {
            return Some((f, loops));
        }
    }
    None
}

/// The face across `e` from `f`.
fn other_face(b: &Body, e: EdgeId, f: FaceId) -> Option<FaceId> {
    let fs = b.edge_faces(e);
    (fs.len() == 2).then(|| if fs[0] == f { fs[1] } else { fs[0] })
}

/// The loop's coedges `cs` (their segments `segs`) with each run that meets at vertices of no
/// other edge, on one wall and one line or circle (a side split where a boolean met a curved
/// wall's seam), joined into one segment: the first coedge of each run, and the joined
/// segments. Unchanged where nothing joins (or a whole loop would).
fn join_split_sides(b: &Body, f: FaceId, cs: &[CoedgeId], segs: Vec<Seg>) -> (Vec<CoedgeId>, Vec<Seg>) {
    let n = cs.len();
    // Does coedge k run on smoothly into coedge k + 1?
    let joins = |k: usize| -> bool {
        let (a, c) = (cs[k], cs[(k + 1) % n]);
        let v = b.coedge_start(c);
        let (ea, ec) = (b.coedges[a.ix()].edge, b.coedges[c.ix()].edge);
        let only_two = b.edges_at(v).iter().all(|&o| o == ea || o == ec);
        let same_wall = matches!((other_face(b, ea, f), other_face(b, ec, f)), (Some(x), Some(y)) if x == y);
        let same_curve = match (&segs[k], &segs[(k + 1) % n]) {
            (Seg::Line { a: a0, b: b0, .. }, Seg::Line { a: a1, b: b1, .. }) => (*b0 - *a0).normalized().cross((*b1 - *a1).normalized()).abs() < 1e-9 && (*b0 - *a1).length() < 1e-7,
            (Seg::Arc { c: c0, r: r0, sweep: s0, .. }, Seg::Arc { c: c1, r: r1, sweep: s1, .. }) => (*c0 - *c1).length() < 1e-7 && (r0 - r1).abs() < 1e-7 && s0 * s1 > 0.0,
            _ => false,
        };
        only_two && same_wall && same_curve
    };
    if n < 2 || (0..n).all(joins) || !(0..n).any(joins) {
        return (cs.to_vec(), segs);
    }
    // Start at a true corner, so no run wraps past the end.
    let first = (0..n).find(|&k| !joins((k + n - 1) % n)).unwrap_or(0);
    let mut out_cs: Vec<CoedgeId> = Vec::new();
    let mut out_segs: Vec<Seg> = Vec::new();
    for i in 0..n {
        let k = (first + i) % n;
        let starts_run = !joins((k + n - 1) % n);
        if starts_run {
            out_cs.push(cs[k]);
            out_segs.push(segs[k].clone());
            continue;
        }
        let last = out_segs.pop().expect("a run has a start");
        out_segs.push(match (last, &segs[k]) {
            (Seg::Line { a, role, .. }, Seg::Line { b: e, .. }) => Seg::Line { a, b: *e, role },
            (Seg::Arc { c, r, a0, sweep, role }, Seg::Arc { sweep: s1, .. }) => Seg::Arc { c, r, a0, sweep: sweep + s1, role },
            (other, _) => other,
        });
    }
    (out_cs, out_segs)
}

/// One coedge as a segment in `fr`'s (x, y), in its traversal direction.
fn seg_of(b: &Body, c: CoedgeId, fr: &Frame) -> Option<Seg> {
    let ce = &b.coedges[c.ix()];
    let e = &b.edges[ce.edge.ix()];
    if (0..=16).any(|k| fr.to_local(e.curve.eval(e.t0 + (e.t1 - e.t0) * k as f64 / 16.0)).z.abs() > 1e-7) {
        return None;
    }
    edge_seg(&e.curve, e.t0, e.t1, ce.forward, fr).map(recognised)
}

/// A spline segment that is exactly a line or a circular arc (a swept outline's cap carries
/// its lines and arcs as rational splines) as that line or arc; anything else as it is.
pub(crate) fn recognised(s: Seg) -> Seg {
    let Seg::Spline { role, curve, t0, t1 } = &s else { return s };
    let pts = s.sample(24);
    // (Within every span too: the samples may all lie on the crests of a waved outline.)
    let between: Vec<Vec2> = crate::splines::within_spans(*t0, *t1, &{
        let mut b = curve.breaks(*t0, *t1);
        if t0 > t1 {
            b.reverse();
        }
        b
    })
    .into_iter()
    .map(|t| { let p = curve.eval(t); v2(p.x, p.y) })
    .collect();
    let (a, b) = (pts[0], pts[24]);
    let chord = a.distance(b);
    if chord < 1e-9 {
        return s;
    }
    let ab = (b - a) * (1.0 / chord);
    if pts.iter().chain(&between).all(|p| (*p - a).cross(ab).abs() < 1e-9) {
        return Seg::Line { a, b, role: role.clone() };
    }
    // The circle through the ends and the middle.
    let m = pts[12];
    let (d1, d2) = (m - a, b - a);
    let den = 2.0 * d1.cross(d2);
    if den.abs() < 1e-12 {
        return s;
    }
    let (l1, l2) = (d1.dot(d1), d2.dot(d2));
    let c = a + v2(d2.y * l1 - d1.y * l2, d1.x * l2 - d2.x * l1) * (1.0 / den);
    let r = c.distance(a);
    if pts.iter().chain(&between).any(|p| (p.distance(c) - r).abs() > 1e-9) {
        return s;
    }
    let ang = |p: Vec2| (p - c).y.datan2((p - c).x);
    // Turning the way the samples go: sum the small turns.
    let sweep: f64 = pts.windows(2).map(|w| (ang(w[1]) - ang(w[0]) + PI).rem_euclid(TAU) - PI).sum();
    Seg::Arc { c, r, a0: ang(a), sweep, role: role.clone() }
}

/// Unit direction of travel at the start (`end` false) or end of a segment.
fn heading(s: &Seg, end: bool) -> Vec2 {
    match s {
        Seg::Line { a, b, .. } => (*b - *a) * (1.0 / a.distance(*b).max(1e-300)),
        Seg::Arc { a0, sweep, .. } => {
            let t = if end { a0 + sweep } else { *a0 };
            v2(-t.dsin(), t.dcos()) * sweep.signum()
        }
        Seg::Spline { curve, t0, t1, .. } => {
            let t = if end { *t1 } else { *t0 };
            let d = curve.deriv(t) * (t1 - t0).signum();
            let l = (d.x * d.x + d.y * d.y).sqrt().max(1e-300);
            v2(d.x / l, d.y / l)
        }
    }
}

/// The right-hand normal of a direction (the material's side: see `bevel`).
fn right(d: Vec2) -> Vec2 {
    v2(d.y, -d.x)
}

/// A segment's offset by `s` to its right, as the full line or circle it lies on.
#[derive(Clone, Copy, Debug)]
enum Carrier {
    Line { p: Vec2, d: Vec2 },
    Circle { c: Vec2, r: f64 },
}

fn carrier(seg: &Seg, s: f64) -> Option<Carrier> {
    match seg {
        Seg::Line { a, .. } => {
            let d = heading(seg, false);
            Some(Carrier::Line { p: *a + right(d) * s, d })
        }
        Seg::Arc { c, r, sweep, .. } => {
            // Counter-clockwise, the right is away from the centre.
            let r2 = if *sweep > 0.0 { r + s } else { r - s };
            (r2 > 1e-6).then_some(Carrier::Circle { c: *c, r: r2 })
        }
        Seg::Spline { .. } => None,
    }
}

/// Where two carriers meet, nearest to `near`.
fn meet(a: Carrier, b: Carrier, near: Vec2) -> Option<Vec2> {
    let line_circle = |p: Vec2, d: Vec2, c: Vec2, r: f64| -> Vec<Vec2> {
        let f = p - c;
        let bq = f.dot(d);
        let disc = bq * bq - (f.dot(f) - r * r);
        if disc < -1e-12 {
            return Vec::new();
        }
        let h = disc.max(0.0).sqrt();
        vec![p + d * (-bq - h), p + d * (-bq + h)]
    };
    let pts: Vec<Vec2> = match (a, b) {
        (Carrier::Line { p: p1, d: d1 }, Carrier::Line { p: p2, d: d2 }) => {
            let den = d1.cross(d2);
            if den.abs() < 1e-12 {
                return None;
            }
            let t = (p2 - p1).cross(d2) / den;
            vec![p1 + d1 * t]
        }
        (Carrier::Line { p, d }, Carrier::Circle { c, r }) | (Carrier::Circle { c, r }, Carrier::Line { p, d }) => line_circle(p, d, c, r),
        (Carrier::Circle { c: c1, r: r1 }, Carrier::Circle { c: c2, r: r2 }) => {
            let dc = c2 - c1;
            let l = dc.length();
            if l < 1e-12 {
                return None;
            }
            let x = (l * l + r1 * r1 - r2 * r2) / (2.0 * l);
            let h2 = r1 * r1 - x * x;
            if h2 < -1e-12 {
                return Vec::new().into_iter().next();
            }
            let h = h2.max(0.0).sqrt();
            let u = dc * (1.0 / l);
            let m = c1 + u * x;
            vec![m + v2(-u.y, u.x) * h, m - v2(-u.y, u.x) * h]
        }
    };
    pts.into_iter().min_by(|p, q| p.distance(near).total_cmp(&q.distance(near)))
}

/// A segment cut to run from `p0` to `p1` on its carrier, turning the same way it did. None if
/// it would turn back or vanish.
fn trimmed(seg: &Seg, car: Carrier, p0: Vec2, p1: Vec2) -> Option<Seg> {
    let role = seg.role().to_string();
    match (seg, car) {
        (Seg::Line { a, b, .. }, Carrier::Line { .. }) => ((p1 - p0).dot(*b - *a) > 1e-9).then(|| Seg::Line { a: p0, b: p1, role }),
        (Seg::Arc { sweep, .. }, Carrier::Circle { c, r }) => {
            let a0 = (p0 - c).y.datan2((p0 - c).x);
            let a1 = (p1 - c).y.datan2((p1 - c).x);
            let mut sw = (a1 - a0).rem_euclid(TAU);
            if *sweep < 0.0 {
                sw -= TAU;
            }
            if sw.abs() < 1e-9 || sw.abs() > TAU - 1e-9 || (sw - sweep).abs() > PI / 2.0 {
                return None;
            }
            Some(Seg::Arc { c, r, a0, sweep: sw, role })
        }
        _ => None,
    }
}

/// The loop offset by `s` to the right of travel, neighbours meeting where their offsets
/// cross. A loop of one full circle is a circle. None where a segment would vanish or turn
/// back, or the offset loop crosses itself.
pub(crate) fn offset_loop(segs: &[Seg], s: f64) -> Option<Vec<Seg>> {
    let n = segs.len();
    if n == 1 {
        let Seg::Arc { c, r, a0, sweep, role } = &segs[0] else { return None };
        let r2 = if *sweep > 0.0 { r + s } else { r - s };
        return (r2 > 1e-6).then(|| vec![Seg::Arc { c: *c, r: r2, a0: *a0, sweep: *sweep, role: role.clone() }]);
    }
    let cars: Vec<Carrier> = segs.iter().map(|g| carrier(g, s)).collect::<Option<_>>()?;
    // Corner k: between segment k-1's end and segment k's start.
    let mut joins = Vec::with_capacity(n);
    for k in 0..n {
        let (pa, pb) = (&segs[(k + n - 1) % n], &segs[k]);
        let v = pb.start();
        let (ha, hb) = (heading(pa, true), heading(pb, false));
        let j = if ha.cross(hb).abs() < 1e-9 && ha.dot(hb) > 0.0 {
            // Running on smoothly: both offsets pass through the same point.
            v + right(hb) * s
        } else {
            let j = meet(cars[(k + n - 1) % n], cars[k], v)?;
            // An offset corner further off than the outline's own turning allows is a miss.
            if j.distance(v) > 50.0 * s {
                return None;
            }
            j
        };
        joins.push(j);
    }
    let out: Vec<Seg> = (0..n).map(|k| trimmed(&segs[k], cars[k], joins[k], joins[(k + 1) % n])).collect::<Option<_>>()?;
    // No two segments that are not neighbours may cross.
    let pts: Vec<Vec<Vec2>> = out.iter().map(|g| g.sample(8)).collect();
    let boxes: Vec<(Vec2, Vec2)> = pts
        .iter()
        .map(|p| p.iter().fold((v2(f64::INFINITY, f64::INFINITY), v2(f64::NEG_INFINITY, f64::NEG_INFINITY)), |(lo, hi), q| (v2(lo.x.min(q.x), lo.y.min(q.y)), v2(hi.x.max(q.x), hi.y.max(q.y)))))
        .collect();
    let cross = |a0: Vec2, a1: Vec2, b0: Vec2, b1: Vec2| {
        let d1 = (a1 - a0).cross(b0 - a0) * (a1 - a0).cross(b1 - a0);
        let d2 = (b1 - b0).cross(a0 - b0) * (b1 - b0).cross(a1 - b0);
        d1 < 0.0 && d2 < 0.0
    };
    for i in 0..n {
        for j in i + 2..n {
            if i == 0 && j == n - 1 {
                continue;
            }
            let (a, b) = (boxes[i], boxes[j]);
            if a.1.x < b.0.x || b.1.x < a.0.x || a.1.y < b.0.y || b.1.y < a.0.y {
                continue;
            }
            for w in pts[i].windows(2) {
                for x in pts[j].windows(2) {
                    if cross(w[0], w[1], x[0], x[1]) {
                        return None;
                    }
                }
            }
        }
    }
    Some(out)
}

/// Is the outline worth this path: does it turn a sharp corner next to a curved wall?
fn sharp_by_curved(b: &Body, f: FaceId, l: LoopId) -> bool {
    let cs = &b.loops[l.ix()].coedges;
    let n = cs.len();
    (0..n).any(|k| sharp_by_curved_at(b, f, cs[(k + n - 1) % n], cs[k]))
}

/// Whether two walls meet at more than the angle edges run on through as one (`rollball::chains`): a
/// line that all but touches an arc is a corner too, if a flat one.
fn turns(b: &Body, e: EdgeId) -> bool {
    let ed = &b.edges[e.ix()];
    let p = ed.curve.eval((ed.t0 + ed.t1) / 2.0);
    let n: Vec<Vec3> = b.edge_faces(e).iter().map(|&f| {
        let uv = b.surface_of(f).project(p);
        b.face_normal(f, uv.x, uv.y)
    }).collect();
    n.len() == 2 && n[0].cross(n[1]).length() > 1e-7
}

/// Is the corner between coedges `ca` and `cb` of `f`'s outline sharp, beside a curved wall?
fn sharp_by_curved_at(b: &Body, f: FaceId, ca: CoedgeId, cb: CoedgeId) -> bool {
    {
        let (ea, eb) = (b.coedges[ca.ix()].edge, b.coedges[cb.ix()].edge);
        let (Some(wa), Some(wb)) = (other_face(b, ea, f), other_face(b, eb, f)) else { return false };
        let curved = !matches!(b.surface_of(wa), Surface::Plane { .. }) || !matches!(b.surface_of(wb), Surface::Plane { .. });
        if !curved {
            return false;
        }
        let v = b.coedge_start(cb);
        // The edge between the two walls at the corner, if sharp.
        b.edges_at(v).iter().any(|&o| {
            o != ea && o != eb && {
                let fs = b.edge_faces(o);
                fs.contains(&wa) && fs.contains(&wb) && wa != wb && turns(b, o)
            }
        })
    }
}

/// Do `edges` take whole loops of a flat face, one of which turns a sharp corner between two
/// curved walls (a gear's flank and tip)?
pub fn curved_corner(b: &Body, edges: &[EdgeId]) -> bool {
    let Some((f, loops)) = whole_loops(b, edges) else { return false };
    loops.iter().any(|&l| {
        let cs = &b.loops[l.ix()].coedges;
        let n = cs.len();
        (0..n).any(|k| {
            let (ea, eb) = (b.coedges[cs[(k + n - 1) % n].ix()].edge, b.coedges[cs[k].ix()].edge);
            let (Some(wa), Some(wb)) = (other_face(b, ea, f), other_face(b, eb, f)) else { return false };
            let curved = |w: FaceId| !matches!(b.surface_of(w), Surface::Plane { .. });
            wa != wb && curved(wa) && curved(wb) && sharp_by_curved_at(b, f, cs[(k + n - 1) % n], cs[k])
        })
    })
}

/// The chamfer of `size` round every loop of one flat face that `edges` take whole, where an
/// outline turns a sharp corner beside a curved wall (else None: the edge-by-edge blend builds
/// it). Some(Err) where this way does not build (the caller then tries the edge-by-edge blend).
/// `keep`: the face's other holes may stay as they are, and a picked one whose walls lean (a
/// countersink) is blended by itself.
pub fn bevel(b: &Body, edges: &[EdgeId], size: f64, feature: &str, keep: bool) -> Option<Result<Body, KernelError>> {
    let (f, loops) = whole_loops(b, edges)?;
    if !loops.iter().any(|&l| sharp_by_curved(b, f, l)) {
        return None;
    }
    // Outlines nearer each other than twice the size, their bevels meeting in a ridge: one band
    // round both would run through itself. The band takes those that turn sharp corners, no two
    // of them that near; the others are bevelled edge by edge on what it leaves.
    let lines: Vec<Vec<Vec3>> = loops.iter().map(|&l| outline(b, l)).collect();
    let clear = |i: usize, k: usize| apart(&lines[i], &lines[k]) >= 2.0 * size - 1e-9;
    if (0..loops.len()).all(|i| (0..i).all(|k| clear(i, k))) {
        return Some(build(b, f, &loops, size, feature, false, keep));
    }
    let mut first: Vec<usize> = Vec::new();
    for i in (0..loops.len()).filter(|&i| sharp_by_curved(b, f, loops[i])) {
        if first.iter().all(|&k| clear(i, k)) {
            first.push(i);
        }
    }
    let (one, rest): (Vec<usize>, Vec<usize>) = (0..loops.len()).partition(|i| first.contains(i));
    let of = |is: &[usize]| -> Vec<LoopId> { is.iter().map(|&i| loops[i]).collect() };
    let edges_of = |ls: &[LoopId]| -> Vec<EdgeId> { ls.iter().flat_map(|&l| &b.loops[l.ix()].coedges).map(|&c| b.coedges[c.ix()].edge).collect() };
    Some(build(b, f, &of(&one), size, feature, false, true).and_then(|mid| {
        let next = crate::blend::follow(b, &edges_of(&of(&rest)), &mid, feature);
        bevel(&mid, &next, size, feature, true).unwrap_or_else(|| crate::blend::blend_edges(&mid, &next, crate::BlendKind::Chamfer, size, feature))
    }))
}

/// The points of a loop, close together, back to the first.
fn outline(b: &Body, l: LoopId) -> Vec<Vec3> {
    let mut out: Vec<Vec3> = b.loops[l.ix()].coedges.iter().flat_map(|&c| {
        let ce = &b.coedges[c.ix()];
        let e = &b.edges[ce.edge.ix()];
        let n = if matches!(e.curve, ploceus_geom::Curve::Line { .. }) { 1 } else { 24 };
        (0..n).map(move |k| {
            let s = k as f64 / n as f64;
            e.curve.eval(e.t0 + (e.t1 - e.t0) * if ce.forward { s } else { 1.0 - s })
        })
    }).collect();
    out.extend(out.first().copied());
    out
}

/// The least distance between two outlines of one flat face.
fn apart(a: &[Vec3], b: &[Vec3]) -> f64 {
    let one = |p: &[Vec3], q: &[Vec3]| {
        p.iter().flat_map(|&x| q.windows(2).map(move |w| {
            let d = w[1] - w[0];
            x.distance(w[0] + d * ((x - w[0]).dot(d) / d.dot(d).max(1e-300)).clamp(0.0, 1.0))
        })).fold(f64::INFINITY, f64::min)
    };
    one(a, b).min(one(b, a))
}

/// The fillet of radius `r` round every loop that `edges` take whole of flat faces whose walls
/// stand square to them (`outline_round`), one face after another: where an outline turns a
/// sharp corner beside a curved wall, or (`any`) whatever it does; else None. Some(Err) where
/// this way does not build.
pub fn round(b: &Body, edges: &[EdgeId], r: f64, feature: &str, any: bool) -> Option<Result<Body, KernelError>> {
    if let Some((f, loops)) = whole_loops(b, edges) {
        if !any && !loops.iter().any(|&l| sharp_by_curved(b, f, l)) {
            return None;
        }
        return Some(build(b, f, &loops, r, feature, true, any));
    }
    if !any {
        return None;
    }
    // The edges of a flat face they take whole, then the rest on the result.
    let (first, rest) = (0..b.faces.len() as u32).map(FaceId).find_map(|f| {
        let on: Vec<EdgeId> = b.faces[f.ix()].loops.iter().flat_map(|&l| &b.loops[l.ix()].coedges).map(|&c| b.coedges[c.ix()].edge).collect();
        let (first, rest): (Vec<EdgeId>, Vec<EdgeId>) = edges.iter().partition(|e| on.contains(e));
        (!first.is_empty() && !rest.is_empty() && whole_loops(b, &first).is_some()).then_some((first, rest))
    })?;
    let mid = match round(b, &first, r, feature, true)? {
        Ok(m) => m,
        Err(e) => return Some(Err(e)),
    };
    let next = crate::blend::follow(b, &rest, &mid, feature);
    if next.is_empty() {
        return Some(Err(KernelError::new("an outline's edges could not be found again after another was rounded")));
    }
    round(&mid, &next, r, feature, true)
}

/// `seg` cut at the fractions `at` along it (in order).
fn cut_seg(seg: Seg, at: &[f64]) -> Vec<Seg> {
    let Seg::Spline { curve, t0, t1, role } = &seg else { return vec![seg] };
    let mut ts = vec![*t0];
    ts.extend(at.iter().map(|s| t0 + (t1 - t0) * s));
    ts.push(*t1);
    ts.windows(2).map(|w| Seg::Spline { curve: curve.clone(), t0: w[0], t1: w[1], role: role.clone() }).collect()
}

/// Splits edge `e` at the point `p` on it.
fn split_edge(b: &mut Body, e: EdgeId, p: Vec3) -> Result<EdgeId, KernelError> {
    let ed = b.edges[e.ix()].clone();
    let mut t = ed.curve.project(p);
    if ed.curve.is_periodic() {
        t = ed.t0 + (t - ed.t0).rem_euclid(TAU);
    }
    if !(t > ed.t0 && t < ed.t1) || ed.curve.eval(t).distance(p) > 1e-6 {
        return Err(KernelError::new("a wall's line the size in could not be split where it bends"));
    }
    let v = b.add_vertex(ed.curve.eval(t));
    let new = b.add_edge(ed.curve.clone(), t, ed.t1, v, ed.end);
    b.edges[new.ix()].tol = ed.tol;
    b.edges[e.ix()].t1 = t;
    b.edges[e.ix()].end = v;
    for i in 0..b.coedges.len() {
        if b.coedges[i].edge != e {
            continue;
        }
        let ce = Coedge { edge: new, ..b.coedges[i].clone() };
        let (l, fwd) = (ce.loop_, ce.forward);
        b.coedges.push(ce);
        let id = CoedgeId(b.coedges.len() as u32 - 1);
        let list = &mut b.loops[l.ix()].coedges;
        let at = list.iter().position(|c| c.ix() == i).expect("in its loop");
        list.insert(if fwd { at + 1 } else { at }, id);
    }
    Ok(new)
}

fn build(b: &Body, f: FaceId, loops: &[LoopId], s: f64, feature: &str, round: bool, keep: bool) -> Result<Body, KernelError> {
    let what = if round { "fillet" } else { "chamfer" };
    let refuse = |why: &str| KernelError::new(format!("a {what} of {s} mm round this outline is not built: {why}"));
    let Surface::Plane { frame: pf } = b.surface_of(f) else { return Err(refuse("its face is not flat")) };
    let out_n = pf.z * if b.faces[f.ix()].sense { 1.0 } else { -1.0 };
    // The frame the bevel is built in: on the face, z into the part. The face's loops run
    // counter-clockwise about its outward normal, so clockwise here: the face (the
    // material) lies to the right of travel, for holes as for the outer loop.
    let fr = Frame::new(pf.origin, -out_n, pf.x);
    let deep = Frame { origin: fr.origin + fr.z * s, ..fr };
    let depth_of = |p: Vec3| (p - fr.origin).dot(fr.z);
    // Samples of a face's edges and the corners of its bulge's box.
    let face_depths = |g: FaceId| -> Vec<f64> {
        let mut out: Vec<f64> = b.faces[g.ix()].loops.iter().flat_map(|&l| &b.loops[l.ix()].coedges).flat_map(|&c| {
            let e = &b.edges[b.coedges[c.ix()].edge.ix()];
            (0..=8).map(move |k| e.curve.eval(e.t0 + (e.t1 - e.t0) * k as f64 / 8.0))
        }).map(depth_of).collect();
        if let Some((lo, hi)) = b.bulge_bounds(g) {
            let corners = [lo, hi, v3(lo.x, lo.y, hi.z), v3(lo.x, hi.y, lo.z), v3(hi.x, lo.y, lo.z), v3(hi.x, hi.y, lo.z), v3(hi.x, lo.y, hi.z), v3(lo.x, hi.y, hi.z)];
            out.extend(corners.iter().map(|&p| depth_of(p)));
        }
        out
    };
    // A hollow's floor, its walls all rising from it.
    let outer = b.faces[f.ix()].loops.first().copied();
    if loops.iter().any(|l| Some(*l) == outer)
        && loops.iter().flat_map(|&l| &b.loops[l.ix()].coedges).all(|&c| other_face(b, b.coedges[c.ix()].edge, f).is_some_and(|g| face_depths(g).iter().all(|&d| d <= 1e-6)))
    {
        return floor(b, f, loops, s, feature, round);
    }
    // Only outlines inside the face: rims of hollows, feet of what stands on it.
    if loops.iter().all(|l| Some(*l) != outer) {
        return inside_outlines(b, f, loops, s, feature, round);
    }
    // A face wholly out beyond the face (a hub added on a gear's top): a round leaves it be,
    // and the loop where it stands on the face (its walls rising out) is rounded after, as
    // an inside edge.
    let beyond = |g: FaceId| round && face_depths(g).iter().all(|&d| d <= 1e-6);
    let rises = |l: LoopId| {
        b.loops[l.ix()].coedges.iter().all(|&c| other_face(b, b.coedges[c.ix()].edge, f).is_some_and(beyond))
    };
    let up: Vec<LoopId> = loops.iter().copied().filter(|&l| rises(l)).collect();
    let loops: Vec<LoopId> = loops.iter().copied().filter(|l| !up.contains(l)).collect();
    // The face's other holes, and picked ones whose walls lean (a countersink): left as they are
    // in the band (`kept`, it is cut to the part), the picked ones blended by themselves after.
    let leans = |l: LoopId| {
        b.loops[l.ix()].coedges.iter().any(|&c| {
            let e = b.coedges[c.ix()].edge;
            let ed = &b.edges[e.ix()];
            let uv_n = |w: FaceId, q: Vec3| {
                let uv = b.surface_of(w).project(q);
                b.face_normal(w, uv.x, uv.y).dot(out_n).abs()
            };
            other_face(b, e, f).is_some_and(|w| uv_n(w, ed.curve.eval(0.5 * (ed.t0 + ed.t1))) > if round { 1e-9 } else { 0.5 })
        })
    };
    let (after, loops): (Vec<LoopId>, Vec<LoopId>) = loops.into_iter().partition(|&l| keep && Some(l) != outer && leans(l));
    let loops = &loops[..];
    let kept = keep && up.is_empty() && b.faces[f.ix()].loops.iter().any(|l| !loops.contains(l));
    if loops.is_empty() || !kept && b.faces[f.ix()].loops.iter().any(|l| !loops.contains(l) && !(round && rises(*l))) {
        return Err(refuse("only some of the face's outlines are picked (pick them all: `edges(<face>, <feature>)`)"));
    }
    // The walls must stand about square to the face, and nothing else of the part may reach
    // nearer the face than the size (the band the size deep is the walls alone).
    let mut walls: Vec<FaceId> = Vec::new();
    for &l in loops {
        for &c in &b.loops[l.ix()].coedges {
            let e = b.coedges[c.ix()].edge;
            let Some(w) = other_face(b, e, f) else { return Err(refuse("an edge of it is not between two faces")) };
            let ed = &b.edges[e.ix()];
            let p = ed.curve.eval(0.5 * (ed.t0 + ed.t1));
            let uv = b.surface_of(w).project(p);
            if b.face_normal(w, uv.x, uv.y).dot(out_n).abs() > 0.5 {
                return Err(refuse("a side wall leans too far from square to the face"));
            }
            // A round is built square to the face: its walls must stand exactly square over
            // the radius (a helical gear's flanks lean).
            if round {
                for k in 0..=4 {
                    let q = ed.curve.eval(ed.t0 + (ed.t1 - ed.t0) * k as f64 / 4.0);
                    for depth in [0.0, 0.5 * s, s] {
                        let uv = b.surface_of(w).project(q + fr.z * depth);
                        if b.face_normal(w, uv.x, uv.y).dot(out_n).abs() > 1e-9 {
                            return Err(refuse("a side wall leans from square to the face"));
                        }
                    }
                }
            }
            walls.push(w);
        }
    }
    // Where each loop the part beyond stands on (rising) meets the face: its outline in the
    // face's (x, y), as points close together.
    let footprints: Vec<Vec<Vec2>> = up
        .iter()
        .map(|&l| {
            b.loops[l.ix()].coedges.iter().flat_map(|&c| seg_of(b, c, &fr).map(|g| {
                let mut p = g.sample(32);
                p.pop();
                p
            }).unwrap_or_default()).collect()
        })
        .collect();
    let inside = |poly: &[Vec2], q: Vec2| {
        let n = poly.len();
        let wind: f64 = (0..n).map(|k| {
            let (a, c) = (poly[k] - q, poly[(k + 1) % n] - q);
            a.cross(c).datan2(a.dot(c))
        }).sum();
        wind.abs() > PI
    };
    let mut out_beyond = false;
    // Loops whose footprint something else passes through within the size (a bore through a
    // hub and the gear under it): the band fills it, so it is cut out again after.
    let mut under: Vec<usize> = Vec::new();
    for i in 0..b.faces.len() {
        let g = FaceId(i as u32);
        if g == f || walls.contains(&g) || kept && !beyond(g) {
            continue;
        }
        if kept {
            return Err(refuse("something stands on the face, and only some of its outlines are picked"));
        }
        if beyond(g) {
            out_beyond = true;
            continue;
        }
        if round && !footprints.is_empty() {
            let pts: Vec<Vec2> = b.faces[i].loops.iter().flat_map(|&l| &b.loops[l.ix()].coedges).flat_map(|&c| {
                let e = &b.edges[b.coedges[c.ix()].edge.ix()];
                (0..=8).map(move |k| e.curve.eval(e.t0 + (e.t1 - e.t0) * k as f64 / 8.0))
            }).chain(b.bulge_bounds(g).map(|(lo, hi)| [lo, hi, v3(lo.x, hi.y, lo.z), v3(hi.x, lo.y, lo.z)]).into_iter().flatten()).map(|p| {
                let q = fr.to_local(p);
                v2(q.x, q.y)
            }).collect();
            if let Some(k) = footprints.iter().position(|poly| pts.iter().all(|&q| inside(poly, q))) {
                if !under.contains(&k) {
                    under.push(k);
                }
                continue;
            }
        }
        let near = b.faces[i].loops.iter().flat_map(|&l| &b.loops[l.ix()].coedges).any(|&c| {
            let e = &b.edges[b.coedges[c.ix()].edge.ix()];
            (0..=8).any(|k| depth_of(e.curve.eval(e.t0 + (e.t1 - e.t0) * k as f64 / 8.0)) < s - 1e-6)
        }) || b.bulge_bounds(g).is_some_and(|(lo, hi)| {
            let corners = [lo, hi, v3(lo.x, lo.y, hi.z), v3(lo.x, hi.y, lo.z), v3(hi.x, lo.y, lo.z), v3(hi.x, hi.y, lo.z), v3(hi.x, lo.y, hi.z), v3(lo.x, hi.y, hi.z)];
            corners.iter().map(|&p| depth_of(p)).fold(f64::INFINITY, f64::min) < s - 1e-6
        });
        if near {
            return Err(refuse(&format!("{} comes within the size of the face (chamfer before adding it, or use a smaller size)", b.faces[i].tag)));
        }
    }
    // An outline a side of which vanishes on the way in, or which folds (a chamfer): the band
    // that follows such sides (`outline_round`), as every round's does.
    let follows = round || loops.iter().any(|&l| {
        let raw = &b.loops[l.ix()].coedges;
        let segs: Option<Vec<Seg>> = raw.iter().map(|&c| seg_of(b, c, &fr)).collect();
        segs.is_some_and(|segs| offset_loop(&join_split_sides(b, f, raw, segs).1, s).is_none())
    });
    // The part from the size in: cut on the plane there.
    let (lo, hi) = b.bounds().ok_or_else(|| refuse("the part is empty"))?;
    // (`span` below also sizes the half the part beyond the face is taken from.)
    let span = (hi - lo).length() + 10.0;
    let names = crate::extrude::ExtrudeNames { feature: "__bevel", top: "top", bottom: "cut" };
    let above = crate::extrude::extrude(&deep, &Profile::rect(2.0 * span, 2.0 * span), 2.0 * span, &names)?;
    let mut upper = match boolean(b, &above, BoolOp::Intersect) {
        // Nothing of the part past the size: the walls are just that high.
        Err(e) if e.fault.signature().ends_with("/empty[]") && up.is_empty() && !out_beyond => {
            let out = all_band(b, f, loops, s, feature, round, kept, &fr, &walls)?;
            return then_leaning(b, out, &after, s, feature, round);
        }
        r => r?,
    };
    let cut_face = (0..upper.faces.len()).map(|i| FaceId(i as u32)).find(|&g| upper.faces[g.ix()].tag.feature == "__bevel").ok_or_else(|| refuse("the cut the size in left no face"))?;
    let mut on_cut: Vec<EdgeId> = upper.faces[cut_face.ix()].loops.iter().flat_map(|&l| upper.loops[l.ix()].coedges.iter().map(|&c| upper.coedges[c.ix()].edge)).collect();
    let mut inner = Profile { outer: ProfileLoop { segs: vec![] }, holes: vec![] };
    let mut walls_at = Profile { outer: ProfileLoop { segs: vec![] }, holes: vec![] };
    let mut index = 0usize;
    let mut traced: Vec<EdgeId> = Vec::new();
    for (li, &l) in loops.iter().enumerate() {
        let raw = &b.loops[l.ix()].coedges;
        let raw_segs: Vec<Seg> = raw.iter().map(|&c| seg_of(b, c, &fr)).collect::<Option<_>>().ok_or_else(|| refuse("an edge of it is not a line or an arc in the face"))?;
        // A side split in two at a vertex no wall edge leaves (where a boolean met a curved
        // wall's seam) is one side: its pieces are joined, so only true corners are corners.
        let (cs, segs) = join_split_sides(b, f, raw, raw_segs);
        let cs = &cs;
        let n = cs.len();
        let tag = |k: usize| format!("bevel{}", index + k);
        // (A round's band moves the sides itself, letting a side round away where its
        // neighbours meet beyond it: `outline_round`.)
        let off = if follows { Some(Vec::new()) } else { offset_loop(&segs, s) };
        let off = off.ok_or_else(|| refuse("the setback outline would cross itself or lose a side (a detail narrower than twice the size)"))?;
        let off: Vec<Seg> = off.into_iter().enumerate().map(|(k, g)| with_role(g, tag(k))).collect();
        // Where each corner's wall edge crosses the plane.
        let mut corner_at: Vec<Vec3> = Vec::with_capacity(n);
        for &c in cs {
            let v = b.coedge_start(c);
            let p = b.vertices[v.ix()].point;
            let up = b.edges_at(v).iter().copied().find(|&o| {
                let oe = &b.edges[o.ix()];
                !b.edge_faces(o).contains(&f) && oe.start != oe.end
            });
            let q = match up {
                Some(o) => {
                    let oe = &b.edges[o.ix()];
                    let (from, to) = if oe.start == v { (oe.t0, oe.t1) } else { (oe.t1, oe.t0) };
                    let depth = |t: f64| depth_of(oe.curve.eval(t)) - s;
                    if depth(to) < 0.0 {
                        return Err(refuse("a wall is lower than the size"));
                    }
                    let (mut a, mut z) = (from, to);
                    for _ in 0..200 {
                        let m = 0.5 * (a + z);
                        if depth(m) < 0.0 {
                            a = m;
                        } else {
                            z = m;
                        }
                    }
                    oe.curve.eval(0.5 * (a + z))
                }
                None if n == 1 => p + fr.z * s,
                // Where a closed curve starts and ends, once something else has met it: a point along
                // one wall, straight over the same point the size in. The line there may run through
                // it whole.
                None => {
                    let q = p + fr.z * s;
                    let on = |g: FaceId| {
                        let w = b.surface_of(g);
                        let uv = w.project(q);
                        w.eval(uv.x, uv.y).distance(q) < 1e-7
                    };
                    let k = corner_at.len();
                    let sides = [cs[(k + n - 1) % n], c].map(|c| other_face(b, b.coedges[c.ix()].edge, f));
                    if !(sides[0] == sides[1] && sides[0].is_some_and(on)) {
                        return Err(refuse("a corner of it has no wall edge"));
                    }
                    let ends = |e: EdgeId| [upper.edges[e.ix()].start, upper.edges[e.ix()].end].map(|v| upper.vertices[v.ix()].point);
                    if !on_cut.iter().any(|&e| ends(e).iter().any(|x| x.distance(q) < 1e-5)) {
                        let through = on_cut.iter().copied().find(|&e| {
                            let ed = &upper.edges[e.ix()];
                            let t = ed.curve.project(q);
                            let t = if ed.curve.is_periodic() { ed.t0 + (t - ed.t0).rem_euclid(TAU) } else { t };
                            t > ed.t0 && t < ed.t1 && ed.curve.eval(t).distance(q) < 1e-6
                        });
                        let e = through.ok_or_else(|| refuse("the walls' line the size in could not be traced"))?;
                        let new = split_edge(&mut upper, e, q)?;
                        on_cut.push(new);
                    }
                    q
                }
            };
            corner_at.push(q);
        }
        let mut at: Vec<Seg> = Vec::with_capacity(n);
        for k in 0..n {
            let (q0, q1) = (corner_at[k], corner_at[(k + 1) % n]);
            // On this side's own wall (two sides between the same two corners, as round a D,
            // are told apart by their middles).
            let wall = other_face(b, b.coedges[cs[k].ix()].edge, f).map(|w| b.surface_of(w).clone());
            let ends: Vec<(EdgeId, bool)> = on_cut
                .iter()
                .filter_map(|&e| {
                    let ed = &upper.edges[e.ix()];
                    let (a, z) = (upper.vertices[ed.start.ix()].point, upper.vertices[ed.end.ix()].point);
                    if n == 1 {
                        (ed.start == ed.end && a.distance(q0) < 1e-5).then_some((e, true))
                    } else if a.distance(q0) < 1e-5 && z.distance(q1) < 1e-5 {
                        Some((e, true))
                    } else if z.distance(q0) < 1e-5 && a.distance(q1) < 1e-5 {
                        Some((e, false))
                    } else {
                        None
                    }
                })
                .collect();
            let found = match ends.as_slice() {
                [one] => Some(*one),
                _ => ends.iter().copied().find(|&(e, _)| {
                    let ed = &upper.edges[e.ix()];
                    let m = ed.curve.eval(0.5 * (ed.t0 + ed.t1));
                    wall.as_ref().is_none_or(|w| {
                        let uv = w.project(m);
                        w.eval(uv.x, uv.y).distance(m) <= 1e-6
                    })
                }),
            };
            let Some((e, fwd)) = found else { return Err(refuse("the walls' line the size in could not be traced")) };
            traced.push(e);
            let ed = &upper.edges[e.ix()];
            let seg = edge_seg(&ed.curve, ed.t0, ed.t1, fwd, &deep).ok_or_else(|| refuse("a wall's line the size in is not a line, arc or spline in the plane"))?;
            // A round's walls stand square to the face, so their line the size in is the face's
            // own side moved straight in: the band is built from that where it lies on the wall
            // (the cut's line is fitted, a spline side's in hundreds of pieces, each of which
            // the band's faces would carry), and the cut's edge glued onto it.
            let seg = match &wall {
                Some(w) if follows && segs[k].start().distance(seg.start()) < 1e-7 && segs[k].end().distance(seg.end()) < 1e-7 && segs[k].sample(16).iter().all(|q| {
                    let p = deep.to_world(v3(q.x, q.y, 0.0));
                    let uv = w.project(p);
                    w.eval(uv.x, uv.y).distance(p) <= 1e-9 * (1.0 + p.length())
                }) => segs[k].clone(),
                _ => seg,
            };
            // A spline side bending tighter than the round is split there, and one that closes
            // on itself in three (the band's rounds meet at the ends of sides). The face lies
            // to the right of travel.
            let mut cuts = if follows { crate::outline_round::tight_points(&seg, s, false) } else { Vec::new() };
            if follows && n == 1 && matches!(seg, Seg::Spline { .. }) {
                while cuts.len() < 2 {
                    let mut ends = vec![0.0];
                    ends.extend(&cuts);
                    ends.push(1.0);
                    let w = ends.windows(2).max_by(|x, y| (x[1] - x[0]).total_cmp(&(y[1] - y[0]))).expect("a side");
                    cuts.push(0.5 * (w[0] + w[1]));
                    cuts.sort_by(f64::total_cmp);
                }
            }
            let mut last = e;
            for (i, part) in cut_seg(seg, &cuts).into_iter().enumerate() {
                if i > 0 {
                    let q = part.start();
                    let new = split_edge(&mut upper, last, deep.to_world(v3(q.x, q.y, 0.0)))?;
                    on_cut.push(new);
                    traced.push(new);
                    if fwd {
                        last = new;
                    }
                }
                let role = format!("bevel{}", index + at.len());
                at.push(with_role(part, role));
            }
        }
        index += at.len();
        if li == 0 && b.faces[f.ix()].loops.first() == Some(&l) {
            inner.outer = ProfileLoop { segs: off };
            walls_at.outer = ProfileLoop { segs: at };
        } else {
            inner.holes.push(ProfileLoop { segs: off });
            walls_at.holes.push(ProfileLoop { segs: at });
        }
    }
    if walls_at.outer.segs.is_empty() {
        return Err(refuse("the face's outer outline is not picked"));
    }
    // The line the size in drafted out to the face at 45 degrees: planes and cones square to
    // the outline, as the chamfer's faces are (a ruled loft from the set-back outline leans
    // further where a corner's two sides set back by different spans). A loft where the
    // draft does not build, or where a curved wall leans: 45 degrees from the line the size in
    // then ends short of the size on the face, or past it.
    let dnames = crate::extrude::ExtrudeNames { feature, top: "bevel_top", bottom: "bevel_floor" };
    let taper = if follows {
        crate::outline_round::round_band(&fr, &walls_at, s, !round, &dnames)?
    } else {
        let curved = std::iter::once(&walls_at.outer).chain(&walls_at.holes).any(|l| l.segs.iter().any(|g| matches!(g, Seg::Spline { .. })));
        let area = inner.area();
        let lands = |t: &Body| !curved || (0..t.faces.len() as u32).map(FaceId).filter(|f| t.faces[f.ix()].tag.role == "bevel_floor").all(|f| (crate::mass::face_area(t, f) - area).abs() < 1e-5 * area.abs());
        match crate::draft::extrude_drafted(&fr, &walls_at, s, -1.0, s, &dnames) {
            Ok(t) if lands(&t) => t,
            short => loft(&[(inner, fr), (walls_at, deep)], false, &SweepNames { feature, start: "bevel_floor", end: "bevel_top" }).or_else(|e| short.map_err(|_| e))?,
        }
    };
    // The taper meets the part above only along the line the size in, which both have as
    // edges: its faces and the walls (and the cut) are not intersected.
    // (The walls of what is kept as it is do cross the cut.)
    if kept {
        on_cut.retain(|e| traced.contains(e));
    }
    let deep_plane = upper.surface_of(cut_face).clone();
    let mut touching: Vec<(Surface, Surface)> = Vec::new();
    let upper_walls: Vec<([Vec3; 3], Surface)> = on_cut
        .iter()
        .filter_map(|&e| {
            let g = upper.edge_faces(e).into_iter().find(|&g| g != cut_face)?;
            let ed = &upper.edges[e.ix()];
            Some(([ed.curve.eval(ed.t0), ed.curve.eval(0.5 * (ed.t0 + ed.t1)), ed.curve.eval(ed.t1)], upper.surface_of(g).clone()))
        })
        .collect();
    // The taper's top lies on the cut, which meets the walls only along that line too.
    for (_, w) in &upper_walls {
        touching.push((w.clone(), deep_plane.clone()));
    }
    for i in 0..taper.faces.len() {
        let role = &taper.faces[i].tag.role;
        if !role.starts_with("bevel") || role.starts_with("bevel_") {
            continue;
        }
        let t = taper.surface_of(FaceId(i as u32)).clone();
        touching.push((t.clone(), deep_plane.clone()));
        // The wall its top edge runs along, and those at its ends.
        let pts: Vec<Vec3> = taper.faces[i]
            .loops
            .iter()
            .flat_map(|&l| &taper.loops[l.ix()].coedges)
            .flat_map(|&c| {
                let e = &taper.edges[taper.coedges[c.ix()].edge.ix()];
                [e.curve.eval(e.t0), e.curve.eval(0.5 * (e.t0 + e.t1)), e.curve.eval(e.t1)]
            })
            .filter(|&p| (depth_of(p) - s).abs() < 1e-6)
            .collect();
        for (ends, w) in &upper_walls {
            if ends.iter().any(|q| pts.iter().any(|p| p.distance(*q) < 1e-6)) {
                touching.push((t.clone(), w.clone()));
            }
        }
    }
    let taper = if kept { crate::boolean::boolean_touching(&taper, b, BoolOp::Intersect, &touching)? } else { taper };
    // The taper's top is the cut face's outline, made from the same curves: joined on it
    // without a boolean where it matches edge for edge (far faster on a helical gear's
    // flanks), else by the boolean told what only touches.
    let top = (0..taper.faces.len()).map(|i| FaceId(i as u32)).find(|&g| taper.faces[g.ix()].tag.feature == feature && taper.faces[g.ix()].tag.role == "bevel_top");
    // (Glued, the walls of the holes kept as they are would stay in two at the cut.)
    let glued = top.filter(|_| !kept).and_then(|t| crate::glue::glue(&upper, cut_face, &taper, t).ok());
    // The band lies between the face and the cut, the part above it beyond the cut: they
    // meet only on the cut, so for a round (whose band is built from the walls' own curves)
    // the band is what is checked, not the whole part again.
    let glued = glued.filter(|g| {
        let v = if round && crate::check::check(g).is_valid() { crate::validate::validate(&taper) } else { crate::validate::validate(g) };
        v.problems.is_empty()
    });
    let mut out = match glued {
        Some(g) => g,
        None => crate::boolean::boolean_touching(&upper, &taper, BoolOp::Union, &touching)?,
    };
    // The new faces are the chamfer's; its floor is the face it was cut from.
    for face in &mut out.faces {
        if face.tag.feature == feature && face.tag.role == "bevel_floor" {
            named_as(face, &b.faces[f.ix()]);
        } else if face.tag.feature == feature && face.tag.role.starts_with("bevel") {
            face.tag.role = "face".into();
        }
    }
    remember(&mut out, b);
    if out_beyond {
        let under: Vec<LoopId> = under.iter().map(|&k| up[k]).collect();
        out = join_beyond(b, out, &fr, span, &up, &under, s, feature)?;
    }
    then_leaning(b, out, &after, s, feature, round)
}

/// The blend along the foot of the walls round a hollow's floor `f`: the hollow filled up by the
/// size, and what a rounded bottom leaves open of that taken out again. (What stands on the floor,
/// its foot not picked, stays as it is.)
fn floor(b: &Body, f: FaceId, loops: &[LoopId], s: f64, feature: &str, round: bool) -> Result<Body, KernelError> {
    let refuse = |why: &str| KernelError::new(format!("a blend of {s} mm round this floor is not built: {why}"));
    let Surface::Plane { frame: pf } = b.surface_of(f) else { return Err(refuse("it is not flat")) };
    let up = pf.z * if b.faces[f.ix()].sense { 1.0 } else { -1.0 };
    let fr = Frame::new(pf.origin, up, pf.x);
    let all = &b.faces[f.ix()].loops;
    let mut open = Profile { outer: ProfileLoop { segs: vec![] }, holes: vec![] };
    let mut n = 0;
    for &l in loops {
        let raw = &b.loops[l.ix()].coedges;
        for &c in raw {
            let e = b.coedges[c.ix()].edge;
            let ed = &b.edges[e.ix()];
            let Some(w) = other_face(b, e, f) else { return Err(refuse("an edge of it is not between two faces")) };
            for k in 0..=4 {
                let q = ed.curve.eval(ed.t0 + (ed.t1 - ed.t0) * k as f64 / 4.0);
                for h in [0.0, 0.5 * s, s] {
                    let uv = b.surface_of(w).project(q + up * h);
                    if b.surface_of(w).eval(uv.x, uv.y).distance(q + up * h) > 1e-6 || b.face_normal(w, uv.x, uv.y).dot(up).abs() > 1e-9 {
                        return Err(refuse("a wall leans"));
                    }
                }
            }
        }
        let segs: Vec<Seg> = raw.iter().map(|&c| seg_of(b, c, &fr)).collect::<Option<_>>().ok_or_else(|| refuse("an edge of it is not a line, arc or spline in the face"))?;
        let mut segs = join_split_sides(b, f, raw, segs).1;
        if let [one @ Seg::Spline { .. }] = &segs[..] {
            segs = cut_seg(one.clone(), &[1.0 / 3.0, 2.0 / 3.0]);
        }
        let segs = segs
            .into_iter()
            .flat_map(|seg| {
                let cuts = crate::outline_round::tight_points(&seg, s, true);
                cut_seg(seg, &cuts)
            })
            .map(|seg| {
                n += 1;
                with_role(seg, format!("bevel{n}"))
            })
            .collect();
        if all.first() == Some(&l) {
            open.outer = ProfileLoop { segs };
        } else {
            open.holes.push(ProfileLoop { segs });
        }
    }
    let names = crate::extrude::ExtrudeNames { feature, top: "bevel_top", bottom: "bevel_floor" };
    let mut band = crate::outline_round::round_band(&fr, &open, s, !round, &names)?;
    let plug = crate::extrude::extrude(&fr, &open, s, &crate::extrude::ExtrudeNames { feature: "__plug", top: "top", bottom: "bottom" })?;
    let filled = boolean(b, &plug, BoolOp::Union)?;
    if loops.len() < all.len() {
        // (Its rounds run out into the floor and into the walls, no more.)
        let mut touching: Vec<(Surface, Surface)> = Vec::new();
        let walls: Vec<Surface> = loops.iter().flat_map(|&l| &b.loops[l.ix()].coedges).filter_map(|&c| other_face(b, b.coedges[c.ix()].edge, f)).map(|w| b.surface_of(w).clone()).collect();
        for g in (0..band.faces.len() as u32).map(FaceId).filter(|&g| !band.faces[g.ix()].tag.role.starts_with("bevel_")) {
            let t = band.surface_of(g).clone();
            touching.push((t.clone(), b.surface_of(f).clone()));
            let ends: Vec<Vec3> = band.edges_of_face(g).iter().map(|&e| &band.edges[e.ix()]).flat_map(|e| [e.curve.eval(e.t0), e.curve.eval(0.5 * (e.t0 + e.t1)), e.curve.eval(e.t1)]).filter(|&p| ((p - fr.origin).dot(up) - s).abs() < 1e-6).collect();
            for w in &walls {
                if ends.iter().any(|&p| {
                    let uv = w.project(p);
                    w.eval(uv.x, uv.y).distance(p) < 1e-6
                }) {
                    touching.push((t.clone(), w.clone()));
                }
            }
        }
        band = crate::boolean::boolean_touching(&band, b, BoolOp::Subtract, &touching)?;
    }
    let find = |body: &Body, feature: &str, role: &str| (0..body.faces.len() as u32).map(FaceId).find(|&g| body.faces[g.ix()].tag.feature == feature && body.faces[g.ix()].tag.role == role);
    let glued = match (find(&filled, "__plug", "top"), find(&band, feature, "bevel_top")) {
        (Some(g), Some(t)) => crate::glue::glue(&filled, g, &crate::text::reversed(&band), t).ok().filter(|x| crate::validate::validate(x).problems.is_empty()),
        _ => None,
    };
    let mut out = match glued {
        Some(x) => x,
        None => boolean(&filled, &band, BoolOp::Subtract)?,
    };
    for face in &mut out.faces {
        if face.tag.feature == feature && face.tag.role == "bevel_floor" {
            named_as(face, &b.faces[f.ix()]);
        } else if face.tag.feature == feature && face.tag.role.starts_with("bevel") {
            face.tag.role = "face".into();
        }
    }
    if out.faces.iter().any(|x| x.tag.feature == "__plug") {
        return Err(refuse("a wall is lower than the size"));
    }
    remember(&mut out, b);
    Ok(out)
}

/// The blend round outlines inside the flat face `f`, its own edge not picked: round each the solid
/// the opening widens to (`outline_round::funnel`), taken away at the rim of a hollow, added at the
/// foot of what stands on the face.
fn inside_outlines(b: &Body, f: FaceId, loops: &[LoopId], s: f64, feature: &str, round: bool) -> Result<Body, KernelError> {
    let refuse = |why: &str| KernelError::new(format!("a {} of {s} mm round this outline is not built: {why}", if round { "fillet" } else { "chamfer" }));
    let Surface::Plane { frame: pf } = b.surface_of(f) else { return Err(refuse("its face is not flat")) };
    let out_n = pf.z * if b.faces[f.ix()].sense { 1.0 } else { -1.0 };
    // (What is left of the face round each must be there for the blend to run out on.)
    for &l in &b.faces[f.ix()].loops {
        for &m in loops.iter().filter(|m| **m != l) {
            if apart(&outline(b, l), &outline(b, m)) < s * if loops.contains(&l) { 2.0 } else { 1.0 } + 1e-5 {
                return Err(refuse("another outline of the face is nearer than the size"));
            }
        }
    }
    let mut out = b.clone();
    for &l in loops {
        let raw = &b.loops[l.ix()].coedges;
        // Do its walls all run straight from the face, on along `z`?
        let square = |z: Vec3| {
            raw.iter().all(|&c| {
                let e = b.coedges[c.ix()].edge;
                let ed = &b.edges[e.ix()];
                other_face(b, e, f).is_some_and(|w| {
                    let reaches = b.edges_of_face(w).iter().map(|&x| &b.edges[x.ix()]).any(|x| (0..=4).any(|k| (x.curve.eval(x.t0 + (x.t1 - x.t0) * k as f64 / 4.0) - pf.origin).dot(z) > s - 1e-6));
                    reaches && (0..=4).all(|k| {
                        let q = ed.curve.eval(ed.t0 + (ed.t1 - ed.t0) * k as f64 / 4.0);
                        [0.0, 0.5 * s, s].iter().all(|h| {
                            let uv = b.surface_of(w).project(q + z * *h);
                            b.surface_of(w).eval(uv.x, uv.y).distance(q + z * *h) < 1e-6 && b.face_normal(w, uv.x, uv.y).dot(z).abs() < 1e-9
                        })
                    })
                })
            })
        };
        let (z, op) = if square(-out_n) {
            (-out_n, BoolOp::Subtract)
        } else if square(out_n) {
            (out_n, BoolOp::Union)
        } else {
            return Err(refuse("a side wall leans, or is lower than the size"));
        };
        let fr = Frame::new(pf.origin, z, pf.x);
        let segs: Vec<Seg> = raw.iter().map(|&c| seg_of(b, c, &fr)).collect::<Option<_>>().ok_or_else(|| refuse("an edge of it is not a line, arc or spline in the face"))?;
        let mut segs = join_split_sides(b, f, raw, segs).1;
        if let [one @ Seg::Spline { .. }] = &segs[..] {
            segs = cut_seg(one.clone(), &[1.0 / 3.0, 2.0 / 3.0]);
        }
        // (The face lies to the left of travel seen from outside.)
        let left = matches!(op, BoolOp::Union);
        let segs: Vec<Seg> = segs
            .into_iter()
            .flat_map(|seg| {
                let cuts = crate::outline_round::tight_points(&seg, s, left);
                cut_seg(seg, &cuts)
            })
            .enumerate()
            .map(|(k, seg)| with_role(seg, format!("bevel{k}")))
            .collect();
        let names = crate::extrude::ExtrudeNames { feature, top: "bevel_top", bottom: "bevel_floor" };
        let tool = crate::outline_round::funnel(&fr, ProfileLoop { segs }, s, !round, &names)?;
        if !crate::validate::validate(&tool).problems.is_empty() {
            return Err(refuse("it would run into itself"));
        }
        // Its rounds run out into the face and into the walls, no more.
        let mut touching: Vec<(Surface, Surface)> = Vec::new();
        let walls: Vec<Surface> = raw.iter().filter_map(|&c| other_face(b, b.coedges[c.ix()].edge, f)).map(|w| b.surface_of(w).clone()).collect();
        for g in (0..tool.faces.len() as u32).map(FaceId).filter(|&g| !tool.faces[g.ix()].tag.role.starts_with("bevel_")) {
            let t = tool.surface_of(g).clone();
            touching.push((t.clone(), b.surface_of(f).clone()));
            let ends: Vec<Vec3> = tool.edges_of_face(g).iter().map(|&e| &tool.edges[e.ix()]).flat_map(|e| [e.curve.eval(e.t0), e.curve.eval(0.5 * (e.t0 + e.t1)), e.curve.eval(e.t1)]).filter(|&p| ((p - fr.origin).dot(z) - s).abs() < 1e-6).collect();
            for w in &walls {
                if ends.iter().any(|&p| {
                    let uv = w.project(p);
                    w.eval(uv.x, uv.y).distance(p) < 1e-6
                }) {
                    touching.push((t.clone(), w.clone()));
                }
            }
        }
        out = crate::boolean::boolean_touching(&out, &tool, op, &touching)?;
        // (Its two ends lie in the hollow, or in what stands there, and are gone.)
        if out.faces.iter().any(|x| x.tag.feature == feature && x.tag.role.starts_with("bevel_")) {
            return Err(refuse("something else of the part is nearer than the size"));
        }
    }
    for face in out.faces.iter_mut().filter(|x| x.tag.feature == feature && x.tag.role.starts_with("bevel")) {
        face.tag.role = "face".into();
    }
    remember(&mut out, b);
    Ok(out)
}

/// The picked loops `after` of `b` whose walls lean, blended by themselves on `out`.
fn then_leaning(b: &Body, out: Body, after: &[LoopId], s: f64, feature: &str, round: bool) -> Result<Body, KernelError> {
    if after.is_empty() {
        return Ok(out);
    }
    let edges: Vec<EdgeId> = after.iter().flat_map(|&l| &b.loops[l.ix()].coedges).map(|&c| b.coedges[c.ix()].edge).collect();
    let next = crate::blend::follow(b, &edges, &out, feature);
    if next.is_empty() {
        return Err(KernelError::new("a hole's rim could not be found again after the outline was done"));
    }
    crate::blend::blend_edges(&out, &next, if round { crate::BlendKind::Fillet } else { crate::BlendKind::Chamfer }, s, feature)
}

/// The blend of a plate exactly as thick as the size: the band is all there is of it, from the
/// face to the one across.
#[allow(clippy::too_many_arguments)]
fn all_band(b: &Body, f: FaceId, loops: &[LoopId], s: f64, feature: &str, round: bool, kept: bool, fr: &Frame, walls: &[FaceId]) -> Result<Body, KernelError> {
    let refuse = |why: &str| KernelError::new(format!("a blend of {s} mm as high as its walls is not built: {why}"));
    let across = (0..b.faces.len() as u32).map(FaceId).find(|&g| {
        matches!(b.surface_of(g), Surface::Plane { frame } if frame.z.cross(fr.z).length() < 1e-9 && ((frame.origin - fr.origin).dot(fr.z) - s).abs() < 1e-6)
    });
    let Some(across) = across else { return Err(refuse("no flat face lies across from it")) };
    let square = |w: &FaceId| {
        b.edges_of_face(*w).iter().all(|&e| {
            let ed = &b.edges[e.ix()];
            (0..=4).all(|k| {
                let uv = b.surface_of(*w).project(ed.curve.eval(ed.t0 + (ed.t1 - ed.t0) * k as f64 / 4.0));
                b.face_normal(*w, uv.x, uv.y).dot(fr.z).abs() < 1e-9
            })
        })
    };
    if !walls.iter().all(square) {
        return Err(refuse("a side wall leans"));
    }
    let mut at = Profile { outer: ProfileLoop { segs: vec![] }, holes: vec![] };
    let mut n = 0;
    for &l in loops {
        let raw = &b.loops[l.ix()].coedges;
        let segs: Vec<Seg> = raw.iter().map(|&c| seg_of(b, c, fr)).collect::<Option<_>>().ok_or_else(|| refuse("an edge of it is not a line, arc or spline in the face"))?;
        let segs: Vec<Seg> = join_split_sides(b, f, raw, segs)
            .1
            .into_iter()
            .flat_map(|seg| {
                let cuts = crate::outline_round::tight_points(&seg, s, false);
                cut_seg(seg, &cuts)
            })
            .map(|seg| {
                n += 1;
                with_role(seg, format!("bevel{n}"))
            })
            .collect();
        if b.faces[f.ix()].loops.first() == Some(&l) {
            at.outer = ProfileLoop { segs };
        } else {
            at.holes.push(ProfileLoop { segs });
        }
    }
    if at.outer.segs.is_empty() {
        return Err(refuse("the face's outer outline is not picked"));
    }
    let names = crate::extrude::ExtrudeNames { feature, top: "bevel_top", bottom: "bevel_floor" };
    let mut out = crate::outline_round::round_band(fr, &at, s, !round, &names)?;
    if kept {
        out = boolean(&out, b, BoolOp::Intersect)?;
    }
    for face in &mut out.faces {
        if face.tag.feature != feature {
            continue;
        }
        match face.tag.role.as_str() {
            "bevel_floor" => named_as(face, &b.faces[f.ix()]),
            "bevel_top" => named_as(face, &b.faces[across.ix()]),
            r if r.starts_with("bevel") => face.tag.role = "face".into(),
            _ => {}
        }
    }
    remember(&mut out, b);
    Ok(out)
}

/// `face` made anew goes by every name `was` had: its own, and those of the faces that became one
/// with it (`eye.top`, level with `blade.top` and joined to it, is still picked by that name).
fn named_as(face: &mut crate::topo::Face, was: &crate::topo::Face) {
    face.tag = was.tag.clone();
    for t in &was.merged {
        if *t != face.tag && !face.merged.contains(t) {
            face.merged.push(t.clone());
        }
    }
}

/// What `b`'s faces that are one with others were, where `out`, made from it, has lost it.
fn remember(out: &mut Body, b: &Body) {
    let lost: Vec<crate::topo::Made> = b.made.iter().filter(|m| {
        !out.made.iter().any(|x| x.tag == m.tag) && out.faces.iter().any(|f| !f.merged.is_empty() && (f.tag == m.tag || f.merged.contains(&m.tag)))
    }).cloned().collect();
    out.made.extend(lost);
}

/// The part out beyond the face `fr` lies on (a hub on a gear's top) joined back onto the
/// rounded part `out`, and the loops `up` where it stands on the face rounded `r` as the
/// inside edges they are.
#[allow(clippy::too_many_arguments)]
fn join_beyond(b: &Body, out: Body, fr: &Frame, span: f64, up: &[LoopId], under: &[LoopId], r: f64, feature: &str) -> Result<Body, KernelError> {
    let names = crate::extrude::ExtrudeNames { feature: "__beyond", top: "top", bottom: "cut" };
    let half = crate::extrude::extrude(&Frame { origin: fr.origin - fr.z * (2.0 * span), ..*fr }, &Profile::rect(2.0 * span, 2.0 * span), 2.0 * span, &names)?;
    let rest = boolean(b, &half, BoolOp::Intersect)?;
    let mut out = boolean(&out, &rest, BoolOp::Union)?;
    // What the band filled under a footprint that the part had not (a bore through the hub
    // and on through the gear): the footprint the size deep, less the part, cut out again.
    for &l in under {
        let segs: Vec<Seg> = b.loops[l.ix()].coedges.iter().map(|&c| seg_of(b, c, fr)).collect::<Option<_>>().ok_or_else(|| KernelError::new("a footprint on the rounded face is not a line, arc or spline in it"))?;
        let names = crate::extrude::ExtrudeNames { feature: "__under", top: "top", bottom: "cut" };
        let prism = crate::extrude::extrude(fr, &Profile { outer: ProfileLoop { segs }, holes: vec![] }.normalized(), r, &names)?;
        let void = boolean(&prism, b, BoolOp::Subtract)?;
        if !void.faces.is_empty() {
            out = boolean(&out, &void, BoolOp::Subtract)?;
        }
    }
    if up.is_empty() {
        return Ok(out);
    }
    // The edges where it stands: on the picked loops' own curves.
    let picked: Vec<&crate::topo::Edge> = up.iter().flat_map(|&l| &b.loops[l.ix()].coedges).map(|&c| &b.edges[b.coedges[c.ix()].edge.ix()]).collect();
    let on = |p: Vec3| picked.iter().any(|o| o.curve.eval(o.curve.project(p).clamp(o.t0.min(o.t1), o.t0.max(o.t1))).distance(p) <= 1e-7 * (1.0 + p.length()));
    let stands: Vec<EdgeId> = (0..out.edges.len() as u32)
        .map(EdgeId)
        .filter(|&e| {
            let ed = &out.edges[e.ix()];
            !out.edge_faces(e).is_empty() && [0.0, 0.3, 0.5, 0.7, 1.0].iter().all(|&k| on(ed.curve.eval(ed.t0 + (ed.t1 - ed.t0) * k)))
        })
        .collect();
    if stands.is_empty() {
        return Err(KernelError::new("where the part beyond the rounded face stands on it could not be found again"));
    }
    crate::blend::blend(&out, &stands, crate::blend::BlendKind::Fillet, r, feature)
}

pub(crate) fn with_role(s: Seg, role: String) -> Seg {
    match s {
        Seg::Line { a, b, .. } => Seg::Line { a, b, role },
        Seg::Arc { c, r, a0, sweep, .. } => Seg::Arc { c, r, a0, sweep, role },
        Seg::Spline { curve, t0, t1, .. } => Seg::Spline { curve, t0, t1, role },
    }
}

/// An edge's curve over (t0, t1) as a segment in `fr`'s (x, y), forward or reversed.
fn edge_seg(curve: &Curve, t0: f64, t1: f64, fwd: bool, fr: &Frame) -> Option<Seg> {
    let (ta, tb) = if fwd { (t0, t1) } else { (t1, t0) };
    let loc = |p: Vec3| {
        let q = fr.to_local(p);
        v2(q.x, q.y)
    };
    let role = "face".to_string();
    match curve {
        Curve::Line { .. } => Some(Seg::Line { a: loc(curve.eval(ta)), b: loc(curve.eval(tb)), role }),
        Curve::Circle { frame, radius } => {
            if frame.z.cross(fr.z).length() > 1e-9 {
                return None;
            }
            let c2 = loc(frame.origin);
            let p0 = loc(curve.eval(ta)) - c2;
            Some(Seg::Arc { c: c2, r: *radius, a0: p0.y.datan2(p0.x), sweep: (tb - ta) * frame.z.dot(fr.z).signum(), role })
        }
        Curve::Spline(sp) => {
            let flat: SplineCurve = sp.transformed(|p| {
                let q = fr.to_local(p);
                v3(q.x, q.y, 0.0)
            });
            let s = Seg::Spline { curve: Arc::new(flat), t0, t1, role };
            Some(if fwd { s } else { s.reversed() })
        }
        _ => None,
    }
}
