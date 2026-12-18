//! Drafted extrusions: sides leaning in (or out) by a draft angle, as moulds and printed
//! bosses want. Straight sides stay planes, round ones become cones, so the result is exact
//! and later features can stand on its faces as on any other.

use crate::KernelError;
use crate::extrude::{ExtrudeNames, pcurve_on_plane};
use crate::profile::{Profile, ProfileLoop, Seg};
use crate::topo::{Body, EdgeId, ShellId, Tag, VertexId};
use panda_geom::{Curve, Frame, PCurve, Surface, Vec2, Vec3, v2, v3};

fn left(d: Vec2) -> Vec2 {
    v2(-d.y, d.x)
}

fn tangent_out(s: &Seg) -> Vec2 {
    match s {
        Seg::Line { a, b, .. } => (*b - *a).normalized(),
        Seg::Arc { a0, sweep, .. } => {
            let t = a0 + sweep;
            v2(-t.sin(), t.cos()) * sweep.signum()
        }
        Seg::Spline { .. } => v2(0.0, 0.0),
    }
}

fn tangent_in(s: &Seg) -> Vec2 {
    match s {
        Seg::Line { a, b, .. } => (*b - *a).normalized(),
        Seg::Arc { a0, sweep, .. } => v2(-a0.sin(), a0.cos()) * sweep.signum(),
        Seg::Spline { .. } => v2(0.0, 0.0),
    }
}

/// `lp` with every side moved `d` to its left (inward for a counter-clockwise outline and
/// for a clockwise hole: into the material). Corners must be tangent, or between two
/// straight sides.
pub fn offset_loop(lp: &ProfileLoop, d: f64) -> Result<ProfileLoop, KernelError> {
    let n = lp.segs.len();
    if lp.segs.iter().any(|s| matches!(s, Seg::Spline { .. })) {
        return Err(KernelError::new("a draft on a spline outline is not built yet"));
    }
    // New start point of each segment.
    let mut starts = Vec::with_capacity(n);
    for i in 0..n {
        let prev = &lp.segs[(i + n - 1) % n];
        let cur = &lp.segs[i];
        let (t_in, t_out) = (tangent_out(prev), tangent_in(cur));
        let p = cur.start();
        if t_in.cross(t_out).abs() < 1e-9 && t_in.dot(t_out) > 0.0 {
            starts.push(p + left(t_out) * d);
            continue;
        }
        match (prev, cur) {
            (Seg::Line { .. }, Seg::Line { .. }) => {
                // Meet of the two moved lines.
                let (o1, o2) = (p + left(t_in) * d, p + left(t_out) * d);
                let den = t_in.cross(t_out);
                let s = (o2 - o1).cross(t_out) / den;
                starts.push(o1 + t_in * s);
            }
            _ => {
                return Err(KernelError::new("a draft needs each corner of the outline either rounded or between two straight sides")
                    .hint("round the corners where a straight side meets a curved one"));
            }
        }
    }
    let mut segs = Vec::with_capacity(n);
    for i in 0..n {
        let (a, b) = (starts[i], starts[(i + 1) % n]);
        segs.push(match &lp.segs[i] {
            Seg::Line { a: a0, b: b0, role } => {
                if (b - a).dot(*b0 - *a0) <= 1e-9 {
                    return Err(KernelError::new("the draft is too steep for this outline: a side shrinks away to nothing").hint("use a smaller draft angle or a shorter feature"));
                }
                Seg::Line { a, b, role: role.clone() }
            }
            Seg::Arc { c, r, a0, sweep, role } => {
                let r1 = if *sweep > 0.0 { r - d } else { r + d };
                if r1 <= 1e-6 {
                    return Err(KernelError::new(format!("the draft is too steep for this outline: a round of radius {r:.3} shrinks away to nothing")).hint("use a smaller draft angle or a shorter feature"));
                }
                Seg::Arc { c: *c, r: r1, a0: *a0, sweep: *sweep, role: role.clone() }
            }
            Seg::Spline { .. } => unreachable!(),
        });
    }
    Ok(ProfileLoop { segs })
}

/// Extrude `profile` along `frame.z` by `h`, its outline moved inward by `taper` per unit of
/// height, measured from height `at_zero` (where the outline is as given). `taper` = tan of
/// the draft angle shrinks the shape going up; a negative one widens it.
pub fn extrude_drafted(frame: &Frame, profile: &Profile, h: f64, taper: f64, at_zero: f64, names: &ExtrudeNames) -> Result<Body, KernelError> {
    if !(h > panda_geom::tol::LINEAR) {
        return Err(KernelError::new(format!("extrude height must be positive (got {h} mm)")));
    }
    if taper.abs() < 1e-12 {
        return crate::extrude::extrude(frame, profile, h, names);
    }
    let profile = profile.clone().normalized();
    for (i, l) in std::iter::once(&profile.outer).chain(&profile.holes).enumerate() {
        l.check_closed(panda_geom::tol::LINEAR).map_err(|m| KernelError::new(if i == 0 { m } else { format!("hole {i}: {m}") }))?;
    }
    let (d0, d1) = (-at_zero * taper, (h - at_zero) * taper);
    let mut b = Body::default();
    let shell = b.add_shell();
    let bottom_surf = b.add_surface(Surface::Plane { frame: *frame });
    let top_frame = frame.offset(v3(0.0, 0.0, h));
    let top_surf = b.add_surface(Surface::Plane { frame: top_frame });
    let mut bottom_loops = Vec::new();
    let mut top_loops = Vec::new();
    for lp in std::iter::once(&profile.outer).chain(&profile.holes) {
        let (lb, lt) = (offset_loop(lp, d0)?, offset_loop(lp, d1)?);
        let ring = ring(&mut b, shell, frame, &lb.segs, &lt.segs, h, names);
        bottom_loops.push(ring.iter().rev().map(|r| (r.0, !r.2, pcurve_on_plane(&b.edges[r.0.ix()].curve, frame))).collect::<Vec<_>>());
        top_loops.push(ring.iter().map(|r| (r.1, r.2, pcurve_on_plane(&b.edges[r.1.ix()].curve, &top_frame))).collect());
    }
    b.add_face(shell, bottom_surf, false, Tag::new(names.feature, names.bottom), bottom_loops);
    b.add_face(shell, top_surf, true, Tag::new(names.feature, names.top), top_loops);
    Ok(b)
}

/// Side faces between the bottom outline (at z = 0) and the top one (at z = h). Returns per
/// segment (bottom edge, top edge, forward).
fn ring(b: &mut Body, shell: ShellId, f: &Frame, bot: &[Seg], top: &[Seg], h: f64, names: &ExtrudeNames) -> Vec<(EdgeId, EdgeId, bool)> {
    let n = bot.len();
    let at = |p: Vec2, z: f64| f.to_world(v3(p.x, p.y, z));
    let vb: Vec<VertexId> = bot.iter().map(|s| b.add_vertex(at(s.start(), 0.0))).collect();
    let vt: Vec<VertexId> = top.iter().map(|s| b.add_vertex(at(s.start(), h))).collect();
    // Leaning edges from each bottom corner to its top corner.
    let lean: Vec<(EdgeId, Vec3)> = (0..n)
        .map(|i| {
            let (p, q) = (at(bot[i].start(), 0.0), at(top[i].start(), h));
            let len = p.distance(q);
            let dir = (q - p) * (1.0 / len);
            (b.add_edge(Curve::Line { origin: p, dir }, 0.0, len, vb[i], vt[i]), dir)
        })
        .collect();
    let line = |o: Vec2, d: Vec2| PCurve::Line { origin: o, dir: d };
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let j = (i + 1) % n;
        match (&bot[i], &top[i]) {
            (Seg::Line { a, b: bb, role }, Seg::Line { a: ta, b: tb, .. }) => {
                let dir = f.dir_to_world(v3(bb.x - a.x, bb.y - a.y, 0.0)).normalized();
                let (pa, pb) = (at(*a, 0.0), at(*bb, 0.0));
                let (qa, qb) = (at(*ta, h), at(*tb, h));
                let bottom = b.add_edge(Curve::Line { origin: pa, dir }, 0.0, pa.distance(pb), vb[i], vb[j]);
                let top_e = b.add_edge(Curve::Line { origin: qa, dir }, 0.0, qa.distance(qb), vt[i], vt[j]);
                let rise = qa - pa;
                let y = (rise - dir * dir.dot(rise)).normalized();
                let plane = Frame { origin: pa, x: dir, y, z: dir.cross(y) };
                let surf = b.add_surface(Surface::Plane { frame: plane });
                let pc = |b: &Body, e: EdgeId| pcurve_on_plane(&b.edges[e.ix()].curve, &plane);
                let loops = vec![vec![
                    (bottom, true, pc(b, bottom)),
                    (lean[j].0, true, pc(b, lean[j].0)),
                    (top_e, false, pc(b, top_e)),
                    (lean[i].0, false, pc(b, lean[i].0)),
                ]];
                b.add_face(shell, surf, true, Tag::new(names.feature, role), loops);
                out.push((bottom, top_e, true));
            }
            (Seg::Arc { c, r, a0, sweep, role }, Seg::Arc { r: r1, .. }) => {
                let start_dir = f.dir_to_world(v3(a0.cos(), a0.sin(), 0.0));
                let cf = Frame { origin: at(*c, 0.0), x: start_dir, y: f.z.cross(start_dir), z: f.z };
                let half = ((r1 - r) / h).atan();
                let surf = b.add_surface(Surface::Cone { frame: cf, radius: *r, half_angle: half });
                let (t0, t1) = if *sweep > 0.0 { (0.0, *sweep) } else { (*sweep, 0.0) };
                let fwd = *sweep > 0.0;
                let (sb, eb) = if fwd { (vb[i], vb[j]) } else { (vb[j], vb[i]) };
                let (st, et) = if fwd { (vt[i], vt[j]) } else { (vt[j], vt[i]) };
                let bottom = b.add_edge(Curve::Circle { frame: cf, radius: *r }, t0, t1, sb, eb);
                let top_e = b.add_edge(Curve::Circle { frame: Frame { origin: cf.origin + f.z * h, ..cf }, radius: *r1 }, t0, t1, st, et);
                // Leaning edges run up the cone's generators: v = t (dir . z).
                let (lj, li) = (lean[j].1.dot(f.z), lean[i].1.dot(f.z));
                let loops = vec![vec![
                    (bottom, fwd, line(v2(0.0, 0.0), v2(1.0, 0.0))),
                    (lean[j].0, true, line(v2(*sweep, 0.0), v2(0.0, lj))),
                    (top_e, !fwd, line(v2(0.0, h), v2(1.0, 0.0))),
                    (lean[i].0, false, line(v2(0.0, 0.0), v2(0.0, li))),
                ]];
                b.add_face(shell, surf, fwd, Tag::new(names.feature, role), loops);
                out.push((bottom, top_e, fwd));
            }
            _ => unreachable!("offset_loop keeps segment kinds"),
        }
    }
    out
}
