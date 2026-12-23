//! Drafted extrusions: sides leaning in (or out) by a draft angle, as moulds and printed
//! bosses want. Straight sides stay planes, round ones become cones, so the result is exact
//! and later features can stand on its faces as on any other.
//!
//! Each side is moved square to itself by d(z) = (z - z0) tan(draft) at height z. Where two
//! sides meet at an angle the corner moves with the meeting point of the moved sides: along
//! a line between two straight sides, along a conic (exactly, a rational quadratic) where a
//! straight side meets a round one or two round ones meet, along a fitted curve where a
//! spline side is involved. Spline sides (closed spline outlines, smooth runs of a polygon)
//! are ruled surfaces between the moved curve at the bottom and at the top, fitted to
//! `FIT_TOL`.

use ploceus_geom::math::Math;
use crate::KernelError;
use crate::extrude::{ExtrudeNames, pcurve_on_plane};
use crate::intersect::pcurve_for;
use crate::profile::{Profile, ProfileLoop, Seg};
use crate::sweep::FIT_TOL;
use crate::topo::{Body, EdgeId, ShellId, Tag, VertexId};
use ploceus_geom::{Curve, Frame, PCurve, SplineCurve, SplineSurface, Surface, Vec2, Vec3, v2, v3};
use std::f64::consts::{PI, TAU};
use std::sync::Arc;

fn left(d: Vec2) -> Vec2 {
    v2(-d.y, d.x)
}

fn too_steep() -> KernelError {
    KernelError::new("the draft is too steep for this outline: a side shrinks away to nothing").hint("use a smaller draft angle or a shorter feature")
}

/// `c1 x + c2 y = r`.
fn solve2(c1: Vec2, c2: Vec2, r: Vec2) -> Option<(f64, f64)> {
    let det = c1.cross(c2);
    if det.abs() < 1e-300 {
        return None;
    }
    Some((r.cross(c2) / det, c1.cross(r) / det))
}

/// A side moved `d` to its left, at `s` along it (0 to 1 as drawn; beyond, its extension: a
/// line runs on, an arc on round its circle, a spline along its end tangent). Returns the
/// point, its derivative in s, the unit left normal (the derivative in d) and that normal's
/// derivative in s.
pub(crate) fn off(seg: &Seg, s: f64, d: f64) -> (Vec2, Vec2, Vec2, Vec2) {
    match seg {
        Seg::Line { a, b, .. } => {
            let t = *b - *a;
            let n = left(t.normalized());
            (*a + t * s + n * d, t, n, v2(0.0, 0.0))
        }
        Seg::Arc { c, r, a0, sweep, .. } => {
            let th = a0 + sweep * s;
            let sg = sweep.signum();
            let (e, de) = (v2(th.dcos(), th.dsin()), v2(-th.dsin(), th.dcos()) * *sweep);
            let rr = r - sg * d;
            (*c + e * rr, de * rr, e * -sg, de * -sg)
        }
        Seg::Spline { curve, t0, t1, .. } => {
            let span = t1 - t0;
            let u = s.clamp(0.0, 1.0);
            let dv = curve.derivs(t0 + span * u);
            let (c0, c1, c2) = (v2(dv[0].x, dv[0].y), v2(dv[1].x, dv[1].y) * span, v2(dv[2].x, dv[2].y) * (span * span));
            let l = c1.length();
            let tan = c1 * (1.0 / l);
            let n = left(tan);
            if s != u {
                // Straight on along the end tangent (a natural spline ends without bending,
                // so this joins it smoothly).
                return (c0 + c1 * (s - u) + n * d, c1, n, v2(0.0, 0.0));
            }
            let dn = left((c2 - tan * tan.dot(c2)) * (1.0 / l));
            (c0 + n * d, c1 + dn * d, n, dn)
        }
    }
}

/// Where `prev` (near its end) and `cur` (near its start), both moved `d` left, meet: the
/// fraction along each and the point. A smooth joint stays the joint, moved along its normal.
pub(crate) fn corner(prev: &Seg, cur: &Seg, d: f64) -> Result<(f64, f64, Vec2), KernelError> {
    let (t_in, t_out) = (off(prev, 1.0, 0.0).1.normalized(), off(cur, 0.0, 0.0).1.normalized());
    if t_in.cross(t_out).abs() < 1e-9 && t_in.dot(t_out) > 0.0 {
        return Ok((1.0, 0.0, off(cur, 0.0, d).0));
    }
    // Where the sides meet almost smoothly (two arcs of a gear's flank), a small miss is a long
    // way along them: a few more steps there, down to rounding.
    let mut more = if t_in.cross(t_out).abs() < 1e-3 { 3 } else { 0 };
    let (mut a, mut b) = (1.0, 0.0);
    for _ in 0..100 {
        let (pa, da, ..) = off(prev, a, d);
        let (pb, db, ..) = off(cur, b, d);
        let f = pa - pb;
        if f.length() < 1e-13 * (1.0 + pa.length()) {
            if more == 0 || f.length() == 0.0 {
                return Ok((a, b, pb));
            }
            more -= 1;
        }
        let (x, y) = solve2(da, db * -1.0, f * -1.0).ok_or_else(too_steep)?;
        let k = (0.5 / x.abs().max(y.abs())).min(1.0);
        a += x * k;
        b += y * k;
    }
    Err(too_steep())
}

/// How the meeting point of `prev` and `cur` moves with d (its derivative).
pub(crate) fn corner_rate(prev: &Seg, cur: &Seg, sp: f64, sc: f64, d: f64) -> Vec2 {
    let (_, da, na, _) = off(prev, sp, d);
    let (_, db, nb, _) = off(cur, sc, d);
    // A smooth joint (the sides run on in one direction) moves along its normal.
    if da.normalized().cross(db.normalized()).abs() < 1e-9 && da.dot(db) > 0.0 {
        return nb;
    }
    match solve2(da, db * -1.0, nb - na) {
        Some((_, y)) => db * y + nb,
        None => nb,
    }
}

/// The sides of a loop between their corners at offset d: per side the fraction along it
/// where it starts and ends, and the corner points.
pub(crate) struct Trim {
    pub(crate) s: Vec<(f64, f64)>,
    pub(crate) pts: Vec<Vec2>,
}

pub(crate) fn trim(lp: &ProfileLoop, d: f64) -> Result<Trim, KernelError> {
    let n = lp.segs.len();
    if n == 1 && (lp.segs[0].is_full_circle() || matches!(&lp.segs[0], Seg::Spline { curve, .. } if curve.closed)) {
        if let Seg::Arc { r, sweep, .. } = &lp.segs[0]
            && r - sweep.signum() * d <= 1e-6
        {
            return Err(too_steep());
        }
        return Ok(Trim { s: vec![(0.0, 1.0)], pts: vec![off(&lp.segs[0], 0.0, d).0] });
    }
    let mut at = Vec::with_capacity(n);
    let mut pts = Vec::with_capacity(n);
    for i in 0..n {
        let (a, b, p) = corner(&lp.segs[(i + n - 1) % n], &lp.segs[i], d)?;
        at.push((a, b));
        pts.push(p);
    }
    let s: Vec<(f64, f64)> = (0..n).map(|i| (at[i].1, at[(i + 1) % n].0)).collect();
    for (i, seg) in lp.segs.iter().enumerate() {
        let (s0, s1) = s[i];
        if s1 - s0 <= 1e-9 {
            return Err(too_steep());
        }
        match seg {
            Seg::Arc { r, sweep, .. } if r - sweep.signum() * d <= 1e-6 => {
                return Err(KernelError::new(format!("the draft is too steep for this outline: a round of radius {r:.3} shrinks away to nothing")).hint("use a smaller draft angle or a shorter feature"));
            }
            _ => {}
        }
    }
    Ok(Trim { s, pts })
}

/// `lp` with every side moved `d` to its left (inward for a counter-clockwise outline and
/// for a clockwise hole: into the material), for outlines of lines and arcs.
pub fn offset_loop(lp: &ProfileLoop, d: f64) -> Result<ProfileLoop, KernelError> {
    let t = trim(lp, d)?;
    let n = lp.segs.len();
    let mut segs = Vec::with_capacity(n);
    for (i, seg) in lp.segs.iter().enumerate() {
        let (s0, s1) = t.s[i];
        segs.push(match seg {
            Seg::Line { role, .. } => Seg::Line { a: t.pts[i], b: t.pts[(i + 1) % n], role: role.clone() },
            Seg::Arc { c, r, a0, sweep, role } => Seg::Arc { c: *c, r: r - sweep.signum() * d, a0: a0 + sweep * s0, sweep: sweep * (s1 - s0), role: role.clone() },
            Seg::Spline { .. } => return Err(KernelError::new("a spline side moved square to itself is not a spline")),
        });
    }
    Ok(ProfileLoop { segs })
}

/// Extrude `profile` along `frame.z` by `h`, its outline moved inward by `taper` per unit of
/// height, measured from height `at_zero` (where the outline is as given). `taper` = tan of
/// the draft angle shrinks the shape going up; a negative one widens it.
pub fn extrude_drafted(frame: &Frame, profile: &Profile, h: f64, taper: f64, at_zero: f64, names: &ExtrudeNames) -> Result<Body, KernelError> {
    extrude_drafted_inner(frame, profile, h, taper, at_zero, names).map_err(|e| e.within(crate::FaultOp::Draft))
}

fn extrude_drafted_inner(frame: &Frame, profile: &Profile, h: f64, taper: f64, at_zero: f64, names: &ExtrudeNames) -> Result<Body, KernelError> {
    crate::budget::guard("extruding with draft")?;
    if !(h > ploceus_geom::tol::LINEAR) {
        return Err(KernelError::new(format!("extrude height must be positive (got {h} mm)")).hint("the height (or depth) works out at 0 or less for these values: change the params that set it"));
    }
    if taper.abs() < 1e-12 {
        return crate::extrude::extrude(frame, profile, h, names);
    }
    let profile = profile.clone().normalized();
    for (i, l) in std::iter::once(&profile.outer).chain(&profile.holes).enumerate() {
        l.check_closed(ploceus_geom::tol::LINEAR).map_err(|m| KernelError::new(if i == 0 { m } else { format!("hole {i}: {m}") }))?;
    }
    let mut b = Body::default();
    let shell = b.add_shell();
    let bottom_surf = b.add_surface(Surface::Plane { frame: *frame });
    let top_frame = frame.offset(v3(0.0, 0.0, h));
    let top_surf = b.add_surface(Surface::Plane { frame: top_frame });
    let mut bottom_loops = Vec::new();
    let mut top_loops = Vec::new();
    let side = Side { f: frame, h, taper, at_zero };
    for lp in std::iter::once(&profile.outer).chain(&profile.holes) {
        let ring = side.ring(&mut b, shell, lp, names)?;
        bottom_loops.push(ring.iter().rev().map(|r| (r.0, !r.2, pcurve_on_plane(&b.edges[r.0.ix()].curve, frame))).collect::<Vec<_>>());
        top_loops.push(ring.iter().map(|r| (r.1, r.2, pcurve_on_plane(&b.edges[r.1.ix()].curve, &top_frame))).collect());
    }
    b.add_face(shell, bottom_surf, false, Tag::new(names.feature, names.bottom), bottom_loops);
    b.add_face(shell, top_surf, true, Tag::new(names.feature, names.top), top_loops);
    Ok(b)
}

struct Side<'a> {
    f: &'a Frame,
    h: f64,
    taper: f64,
    at_zero: f64,
}

/// An edge from a bottom corner to the top one: straight (with its direction), or a curve
/// parametrised from bottom to top.
enum Lean {
    Line(EdgeId, Vec3),
    Curve(EdgeId),
}

impl Lean {
    fn id(&self) -> EdgeId {
        match self {
            Lean::Line(e, _) | Lean::Curve(e) => *e,
        }
    }
}

impl Side<'_> {
    fn d(&self, z: f64) -> f64 {
        (z - self.at_zero) * self.taper
    }
    fn at(&self, p: Vec2, z: f64) -> Vec3 {
        self.f.to_world(v3(p.x, p.y, z))
    }

    /// The path of the corner before side `i` from the bottom to the top.
    fn lean(&self, b: &mut Body, lp: &ProfileLoop, i: usize, vb: VertexId, vt: VertexId) -> Result<Lean, KernelError> {
        let n = lp.segs.len();
        let (prev, cur) = (&lp.segs[(i + n - 1) % n], &lp.segs[i]);
        let (p, q) = (b.vertices[vb.ix()].point, b.vertices[vt.ix()].point);
        let straight = |b: &mut Body| {
            let len = p.distance(q);
            let dir = (q - p) * (1.0 / len);
            Lean::Line(b.add_edge(Curve::Line { origin: p, dir }, 0.0, len, vb, vt), dir)
        };
        let closed = n == 1 && (cur.is_full_circle() || matches!(cur, Seg::Spline { curve, .. } if curve.closed));
        let (t_in, t_out) = (off(prev, 1.0, 0.0).1.normalized(), off(cur, 0.0, 0.0).1.normalized());
        let smooth = t_in.cross(t_out).abs() < 1e-9 && t_in.dot(t_out) > 0.0;
        if closed || smooth || (matches!(prev, Seg::Line { .. }) && matches!(cur, Seg::Line { .. })) {
            return Ok(straight(b));
        }
        // The corner at height z, and its rate up the side.
        let point = |z: f64| -> Result<(Vec3, Vec3), KernelError> {
            let d = self.d(z);
            let (sp, sc, pt) = corner(prev, cur, d)?;
            let r = corner_rate(prev, cur, sp, sc, d) * self.taper;
            Ok((self.at(pt, z), self.f.dir_to_world(v3(r.x, r.y, 1.0))))
        };
        let h = self.h;
        let scale = p.length().max(q.length()).max(1.0);
        let analytic = !matches!(prev, Seg::Spline { .. }) && !matches!(cur, Seg::Spline { .. });
        if analytic && let Some(c) = conic(&point, h, scale)? {
            return Ok(Lean::Curve(b.add_edge(Curve::Spline(Arc::new(c)), 0.0, 1.0, vb, vt)));
        }
        // Fitted: cubic pieces through the corner's path, halved until within tolerance.
        let mut m = 2;
        loop {
            let zs: Vec<f64> = (0..=m).map(|k| h * k as f64 / m as f64).collect();
            let vals: Vec<(Vec3, Vec3)> = zs.iter().map(|&z| point(z)).collect::<Result<_, _>>()?;
            let c = SplineCurve::hermite(&zs, &vals.iter().map(|v| v.0).collect::<Vec<_>>(), &vals.iter().map(|v| v.1).collect::<Vec<_>>(), false, FIT_TOL);
            let mut err: f64 = 0.0;
            for k in 0..m {
                for f in [0.25, 0.5, 0.75] {
                    let z = zs[k] + (zs[k + 1] - zs[k]) * f;
                    err = err.max(c.eval(z).distance(point(z)?.0));
                }
            }
            if err < 0.25 * FIT_TOL {
                return Ok(Lean::Curve(b.add_edge(Curve::Spline(Arc::new(c)), 0.0, h, vb, vt)));
            }
            if m >= 4096 {
                return Err(KernelError::new("the drafted corner could not be fitted"));
            }
            m *= 2;
        }
    }

    /// Side faces of one loop. Returns per side (bottom edge, top edge, forward).
    fn ring(&self, b: &mut Body, shell: ShellId, lp: &ProfileLoop, names: &ExtrudeNames) -> Result<Vec<(EdgeId, EdgeId, bool)>, KernelError> {
        let n = lp.segs.len();
        let (d0, d1) = (self.d(0.0), self.d(self.h));
        let (tb, tt) = (trim(lp, d0)?, trim(lp, d1)?);
        let h = self.h;
        let vb: Vec<VertexId> = tb.pts.iter().map(|&p| b.add_vertex(self.at(p, 0.0))).collect();
        let vt: Vec<VertexId> = tt.pts.iter().map(|&p| b.add_vertex(self.at(p, h))).collect();
        let lean: Vec<Lean> = (0..n).map(|i| self.lean(b, lp, i, vb[i], vt[i])).collect::<Result<_, _>>()?;
        let line = |o: Vec2, d: Vec2| PCurve::Line { origin: o, dir: d };
        let f = self.f;
        let mut out = Vec::with_capacity(n);
        for (i, seg) in lp.segs.iter().enumerate() {
            let j = (i + 1) % n;
            let ((sb0, sb1), (st0, st1)) = (tb.s[i], tt.s[i]);
            match seg {
                Seg::Line { a, b: bb, role } => {
                    let dir = f.dir_to_world(v3(bb.x - a.x, bb.y - a.y, 0.0)).normalized();
                    let (pa, pb) = (self.at(tb.pts[i], 0.0), self.at(tb.pts[j], 0.0));
                    let (qa, qb) = (self.at(tt.pts[i], h), self.at(tt.pts[j], h));
                    let bottom = b.add_edge(Curve::Line { origin: pa, dir }, 0.0, pa.distance(pb), vb[i], vb[j]);
                    let top_e = b.add_edge(Curve::Line { origin: qa, dir }, 0.0, qa.distance(qb), vt[i], vt[j]);
                    let rise = qa - pa;
                    let y = (rise - dir * dir.dot(rise)).normalized();
                    let plane = Frame { origin: pa, x: dir, y, z: dir.cross(y) };
                    let surf = b.add_surface(Surface::Plane { frame: plane });
                    let pc = |b: &Body, e: EdgeId| pcurve_on_plane(&b.edges[e.ix()].curve, &plane);
                    let loops = vec![vec![
                        (bottom, true, pc(b, bottom)),
                        (lean[j].id(), true, pc(b, lean[j].id())),
                        (top_e, false, pc(b, top_e)),
                        (lean[i].id(), false, pc(b, lean[i].id())),
                    ]];
                    b.add_face(shell, surf, true, Tag::new(names.feature, role), loops);
                    out.push((bottom, top_e, true));
                }
                Seg::Arc { c, r, a0, sweep, role } => {
                    let sg = sweep.signum();
                    let (rb, rt) = (r - sg * d0, r - sg * d1);
                    let full = n == 1;
                    // The cone's seam behind the arc (for a whole circle, at its start).
                    let xang = if full { *a0 } else { a0 + sweep / 2.0 + PI };
                    let start_dir = f.dir_to_world(v3(xang.dcos(), xang.dsin(), 0.0));
                    let cf = Frame { origin: self.at(*c, 0.0), x: start_dir, y: f.z.cross(start_dir), z: f.z };
                    let cone = Surface::Cone { frame: cf, radius: rb, half_angle: ((rt - rb) / h).datan() };
                    let surf = b.add_surface(cone.clone());
                    // Angle on the cone (from its seam) at a fraction along the arc.
                    let u_at = |s: f64| {
                        let t = a0 + sweep * s - xang;
                        if full { t } else { t - ((t - PI) / TAU).round() * TAU }
                    };
                    let fwd = *sweep > 0.0;
                    let range = |s0: f64, s1: f64| {
                        let (u0, u1) = (u_at(s0), u_at(s1));
                        if fwd { (u0, u1) } else { (u1, u0) }
                    };
                    let ((bu0, bu1), (tu0, tu1)) = (range(sb0, sb1), range(st0, st1));
                    let (sb, eb) = if fwd { (vb[i], vb[j]) } else { (vb[j], vb[i]) };
                    let (st, et) = if fwd { (vt[i], vt[j]) } else { (vt[j], vt[i]) };
                    let bottom = b.add_edge(Curve::Circle { frame: cf, radius: rb }, bu0, bu1, sb, eb);
                    let top_e = b.add_edge(Curve::Circle { frame: Frame { origin: cf.origin + f.z * h, ..cf }, radius: rt }, tu0, tu1, st, et);
                    // Straight leaning edges run up the cone's generators: v = t (dir . z).
                    let lean_pc = |b: &Body, l: &Lean, u: f64| -> Result<PCurve, KernelError> {
                        match l {
                            Lean::Line(_, dir) => Ok(line(v2(u, 0.0), v2(0.0, dir.dot(f.z)))),
                            Lean::Curve(e) => {
                                let ed = &b.edges[e.ix()];
                                let tm = 0.5 * (ed.t0 + ed.t1);
                                pcurve_for(&ed.curve, &cone, tm, v2(u, 0.5 * h)).ok_or_else(|| KernelError::new("draft: a corner does not lie on its cone"))
                            }
                        }
                    };
                    let (u_end, u_start) = (if full { u_at(0.0) + sweep } else { u_at(0.5 * (sb1 + st1)) }, u_at(0.5 * (sb0 + st0)));
                    let loops = vec![vec![
                        (bottom, fwd, line(v2(0.0, 0.0), v2(1.0, 0.0))),
                        (lean[j].id(), true, lean_pc(b, &lean[j], u_end)?),
                        (top_e, !fwd, line(v2(0.0, h), v2(1.0, 0.0))),
                        (lean[i].id(), false, lean_pc(b, &lean[i], u_start)?),
                    ]];
                    b.add_face(shell, surf, fwd, Tag::new(names.feature, role), loops);
                    out.push((bottom, top_e, fwd));
                }
                Seg::Spline { curve, role, .. } => {
                    let closed = n == 1 && curve.closed;
                    let (lo, hi) = (sb0.min(st0), sb1.max(st1));
                    let scale = if closed { TAU } else { 1.0 };
                    let sp = self.fit_side(seg, lo, hi, scale, closed)?;
                    let surf = Surface::Spline(Arc::new(sp.clone()));
                    let sid = b.add_surface(surf.clone());
                    let bottom = b.add_edge(Curve::Spline(Arc::new(sp.iso(false, 0.0))), sb0 * scale, sb1 * scale, vb[i], vb[j]);
                    let top_e = b.add_edge(Curve::Spline(Arc::new(sp.iso(false, h))), st0 * scale, st1 * scale, vt[i], vt[j]);
                    let lean_pc = |b: &Body, l: &Lean, u: f64| -> Result<PCurve, KernelError> {
                        match l {
                            Lean::Line(_, dir) => Ok(line(v2(u, 0.0), v2(0.0, dir.dot(f.z)))),
                            Lean::Curve(e) => {
                                let ed = &b.edges[e.ix()];
                                let tm = 0.5 * (ed.t0 + ed.t1);
                                pcurve_for(&ed.curve, &surf, tm, v2(u, 0.5 * h)).ok_or_else(|| KernelError::new("draft: a corner does not lie on its side"))
                            }
                        }
                    };
                    let (u_start, u_end) = if closed { (0.0, TAU) } else { (0.5 * (sb0 + st0), 0.5 * (sb1 + st1)) };
                    let loops = vec![vec![
                        (bottom, true, line(v2(0.0, 0.0), v2(1.0, 0.0))),
                        (lean[j].id(), true, lean_pc(b, &lean[j], u_end * if closed { 1.0 } else { scale })?),
                        (top_e, false, line(v2(0.0, h), v2(1.0, 0.0))),
                        (lean[i].id(), false, lean_pc(b, &lean[i], u_start * if closed { 1.0 } else { scale })?),
                    ]];
                    b.add_face(shell, sid, true, Tag::new(names.feature, role), loops);
                    out.push((bottom, top_e, true));
                }
            }
        }
        Ok(out)
    }

    /// A spline side moved square to itself, from the bottom (z = 0) to the top: the ruled
    /// surface between the moved curve at each end, u = `scale` s over the fractions
    /// `lo..hi` along the side, v = z. Cubic pieces in u, halved until within tolerance.
    fn fit_side(&self, seg: &Seg, lo: f64, hi: f64, scale: f64, closed: bool) -> Result<SplineSurface, KernelError> {
        let Seg::Spline { curve, t0, t1, .. } = seg else { unreachable!() };
        let (d0, d1, h) = (self.d(0.0), self.d(self.h), self.h);
        // Nodes where the curve is less smooth (its knots), and where it runs on straight.
        let mut nodes = vec![lo, hi];
        for k in curve.breaks(*t0, *t1) {
            nodes.push((k - t0) / (t1 - t0));
        }
        nodes.extend([0.0, 1.0]);
        nodes.retain(|&s| s >= lo && s <= hi);
        nodes.sort_by(f64::total_cmp);
        nodes.dedup_by(|a, b| (*a - *b).abs() < 1e-12);
        // The moved curve must stay regular (not fold back where it bends tighter than d).
        for w in nodes.windows(2) {
            for k in 0..=16 {
                let s = w[0] + (w[1] - w[0]) * k as f64 / 16.0;
                for d in [d0, d1] {
                    let (_, dp, ..) = off(seg, s, d);
                    if dp.dot(off(seg, s, 0.0).1) <= 0.0 {
                        return Err(KernelError::new("the draft is too steep for this outline: a tight bend of the spline closes up").hint("use a smaller draft angle or a shorter feature, or ease the bend"));
                    }
                }
            }
        }
        let row = |s: f64, d: f64, z: f64| {
            let (p, dp, ..) = off(seg, s, d);
            (self.at(p, z), self.f.dir_to_world(v3(dp.x, dp.y, 0.0)) * (1.0 / scale))
        };
        let mut per = 2;
        loop {
            let mut ss = vec![nodes[0]];
            for w in nodes.windows(2) {
                for k in 1..=per {
                    ss.push(w[0] + (w[1] - w[0]) * k as f64 / per as f64);
                }
            }
            let us: Vec<f64> = ss.iter().map(|s| s * scale).collect();
            let fit = |d: f64, z: f64| {
                let v: Vec<(Vec3, Vec3)> = ss.iter().map(|&s| row(s, d, z)).collect();
                let mut pts: Vec<Vec3> = v.iter().map(|x| x.0).collect();
                if closed {
                    let last = pts.len() - 1;
                    pts[last] = pts[0];
                }
                SplineCurve::hermite(&us, &pts, &v.iter().map(|x| x.1).collect::<Vec<_>>(), closed, FIT_TOL)
            };
            let (cb, ct) = (fit(d0, 0.0), fit(d1, h));
            let mut err: f64 = 0.0;
            for k in 0..ss.len() - 1 {
                for fr in [0.25, 0.5, 0.75] {
                    let s = ss[k] + (ss[k + 1] - ss[k]) * fr;
                    err = err.max(cb.eval(s * scale).distance(row(s, d0, 0.0).0)).max(ct.eval(s * scale).distance(row(s, d1, h).0));
                }
            }
            if err < 0.25 * FIT_TOL {
                let nu = cb.ctrl.len();
                let mut ctrl = Vec::with_capacity(2 * nu);
                for i in 0..nu {
                    ctrl.push(cb.ctrl[i]);
                    ctrl.push(ct.ctrl[i]);
                }
                return Ok(SplineSurface::new(3, 1, cb.knots.clone(), vec![0.0, 0.0, h, h], nu, 2, ctrl, Vec::new(), closed, false, FIT_TOL));
            }
            if per * nodes.len() > 1 << 14 {
                return Err(KernelError::new("the drafted spline side could not be fitted"));
            }
            per *= 2;
        }
    }
}

/// The corner's path as an exact conic (a rational quadratic through its ends, tangent to
/// it there, through its middle), when the corner runs between straight and round sides
/// (the meeting of a plane with a cone, or of two cones of equal draft, is a plane curve of
/// degree two). None when it is not within `1e-9 scale` of the path at test points.
pub(crate) fn conic(point: &dyn Fn(f64) -> Result<(Vec3, Vec3), KernelError>, h: f64, scale: f64) -> Result<Option<SplineCurve>, KernelError> {
    let ((p0, t0), (p2, t2), (q, _)) = (point(0.0)?, point(h)?, point(h / 2.0)?);
    // P1: where the end tangents meet (they lie in the conic's plane).
    let w0 = p0 - p2;
    let (a, b, c, d, e) = (t0.dot(t0), t0.dot(t2), t2.dot(t2), t0.dot(w0), t2.dot(w0));
    let den = a * c - b * b;
    if den.abs() < 1e-18 * a * c {
        return Ok(None);
    }
    let sa = (b * e - c * d) / den;
    let sb = (a * e - b * d) / den;
    let (x, y) = (p0 + t0 * sa, p2 + t2 * sb);
    if x.distance(y) > 1e-9 * scale || sa <= 0.0 || sb >= 0.0 {
        return Ok(None);
    }
    let p1 = (x + y) * 0.5;
    // Barycentric coordinates of the middle point: w = b / (2 sqrt(a c)).
    let (u, v, r) = (p0 - p1, p2 - p1, q - p1);
    let (uu, uv, vv, ru, rv) = (u.dot(u), u.dot(v), v.dot(v), r.dot(u), r.dot(v));
    let det = uu * vv - uv * uv;
    if det.abs() < 1e-18 * uu * vv {
        return Ok(None);
    }
    let (la, lc) = ((ru * vv - rv * uv) / det, (rv * uu - ru * uv) / det);
    let lb = 1.0 - la - lc;
    if !(la > 0.0 && lc > 0.0 && lb > 0.0) {
        return Ok(None);
    }
    let w = lb / (2.0 * (la * lc).sqrt());
    let cv = SplineCurve::new(2, vec![0.0, 0.0, 0.0, 1.0, 1.0, 1.0], vec![p0, p1, p2], vec![1.0, w, 1.0], false, 0.0);
    for k in 1..8 {
        let z = h * k as f64 / 8.0;
        let pz = point(z)?.0;
        if cv.eval(cv.project(pz)).distance(pz) > 1e-9 * scale {
            return Ok(None);
        }
    }
    Ok(Some(cv))
}

/// A rib with draft: `profile` (straight sides only) extruded along `frame.z`, its two caps
/// leaning toward each other going up the outline's +y. The bottom cap is the plane
/// z = y·taper, the top one z = h − y·taper, so the rib is `h` thick at y = 0 and
/// h − 2·y·taper thick at height y. The sides stay the planes of the outline's segments and
/// every edge is a line: exact, with the faces named as `extrude` names them.
pub fn extrude_tilted_caps(frame: &Frame, profile: &Profile, h: f64, taper: f64, names: &ExtrudeNames) -> Result<Body, KernelError> {
    if !(h > ploceus_geom::tol::LINEAR) {
        return Err(KernelError::new(format!("extrude height must be positive (got {h} mm)")));
    }
    if taper.abs() < 1e-12 {
        return crate::extrude::extrude(frame, profile, h, names);
    }
    let profile = profile.clone().normalized();
    let lin = ploceus_geom::tol::LINEAR;
    for (i, l) in std::iter::once(&profile.outer).chain(&profile.holes).enumerate() {
        l.check_closed(lin).map_err(|m| KernelError::new(if i == 0 { m } else { format!("hole {i}: {m}") }))?;
        if l.segs.iter().any(|s| !matches!(s, Seg::Line { .. })) {
            return Err(KernelError::new("leaning caps take a straight-sided outline only"));
        }
        if l.segs.iter().any(|s| h - 2.0 * s.start().y * taper <= lin) {
            return Err(too_steep());
        }
    }
    let at = |p: Vec2, z: f64| frame.to_world(v3(p.x, p.y, z));
    let mut b = Body::default();
    let shell = b.add_shell();
    let n = (1.0 + taper * taper).sqrt();
    let bottom_frame = Frame { origin: frame.origin, x: frame.x, y: (frame.y + frame.z * taper) * (1.0 / n), z: (frame.z - frame.y * taper) * (1.0 / n) };
    let top_frame = Frame { origin: frame.origin + frame.z * h, x: frame.x, y: (frame.y - frame.z * taper) * (1.0 / n), z: (frame.z + frame.y * taper) * (1.0 / n) };
    let bottom_surf = b.add_surface(Surface::Plane { frame: bottom_frame });
    let top_surf = b.add_surface(Surface::Plane { frame: top_frame });
    let mut bottom_loops = Vec::new();
    let mut top_loops = Vec::new();
    for lp in std::iter::once(&profile.outer).chain(&profile.holes) {
        let segs = &lp.segs;
        let k = segs.len();
        let zb = |p: Vec2| p.y * taper;
        let zt = |p: Vec2| h - p.y * taper;
        let vb: Vec<VertexId> = segs.iter().map(|s| b.add_vertex(at(s.start(), zb(s.start())))).collect();
        let vt: Vec<VertexId> = segs.iter().map(|s| b.add_vertex(at(s.start(), zt(s.start())))).collect();
        let line = |b: &mut Body, p: Vec3, q: Vec3, s: VertexId, e: VertexId| {
            let len = p.distance(q);
            b.add_edge(Curve::Line { origin: p, dir: (q - p) * (1.0 / len) }, 0.0, len, s, e)
        };
        let vert: Vec<EdgeId> = (0..k)
            .map(|i| {
                let p = segs[i].start();
                line(&mut b, at(p, zb(p)), at(p, zt(p)), vb[i], vt[i])
            })
            .collect();
        let mut ring: Vec<(EdgeId, EdgeId)> = Vec::with_capacity(k);
        for (i, s) in segs.iter().enumerate() {
            let j = (i + 1) % k;
            let Seg::Line { a, b: bb, role } = s else { unreachable!() };
            let bottom = line(&mut b, at(*a, zb(*a)), at(*bb, zb(*bb)), vb[i], vb[j]);
            let top = line(&mut b, at(*a, zt(*a)), at(*bb, zt(*bb)), vt[i], vt[j]);
            let dir = frame.dir_to_world(v3(bb.x - a.x, bb.y - a.y, 0.0)).normalized();
            let plane = Frame { origin: at(*a, 0.0), x: dir, y: frame.z, z: dir.cross(frame.z) };
            let surf = b.add_surface(Surface::Plane { frame: plane });
            let pc = |b: &Body, e: EdgeId| pcurve_on_plane(&b.edges[e.ix()].curve, &plane);
            let lp_ = vec![(bottom, true, pc(&b, bottom)), (vert[j], true, pc(&b, vert[j])), (top, false, pc(&b, top)), (vert[i], false, pc(&b, vert[i]))];
            b.add_face(shell, surf, true, Tag::new(names.feature, role), vec![lp_]);
            ring.push((bottom, top));
        }
        bottom_loops.push(ring.iter().rev().map(|r| (r.0, false, pcurve_on_plane(&b.edges[r.0.ix()].curve, &bottom_frame))).collect::<Vec<_>>());
        top_loops.push(ring.iter().map(|r| (r.1, true, pcurve_on_plane(&b.edges[r.1.ix()].curve, &top_frame))).collect());
    }
    b.add_face(shell, bottom_surf, false, Tag::new(names.feature, names.bottom), bottom_loops);
    b.add_face(shell, top_surf, true, Tag::new(names.feature, names.top), top_loops);
    Ok(b)
}
