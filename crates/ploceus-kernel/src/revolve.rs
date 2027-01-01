//! Revolve a profile about an axis into an exact B-rep solid.
//!
//! The profile lives in the (rho, h) half-plane: x is the distance from the axis, y the height
//! along it. Each segment sweeps an exact surface:
//!
//! | segment                    | surface  |
//! |----------------------------|----------|
//! | line across the axis       | plane    |
//! | line along the axis        | cylinder |
//! | slanted line               | cone     |
//! | arc                        | torus    |
//!
//! Segments lying on the axis sweep nothing. A segment may reach the axis at a right angle
//! (a flat end) or as an arc centred on the axis (a dome: a sphere, set up so its poles stay
//! off the face; a full turn is built as three sectors; one that stops short of the axis is a
//! band of a sphere standing on the axis, seamed as a torus is), or as a slanted line (a pointed
//! tip: the cone's apex is a vertex of the face, whose loop is then open in (u, v) along the
//! apex's row, a segment that maps to that single point).
//! A full turn gives seamed faces; a partial turn adds flat caps named `start` and `end`.

use ploceus_geom::math::Math;
use crate::KernelError;
use crate::intersect::pcurve_for;
use crate::profile::{Profile, Seg};
use crate::topo::{Body, EdgeId, ShellId, Tag, VertexId};
use ploceus_geom::{Curve, Frame, PCurve, SplineCurve, SplineSurface, Surface, Vec2, arc_nurbs, tol, v2, v3};
use std::f64::consts::{PI, TAU};

pub struct RevolveNames<'a> {
    pub feature: &'a str,
    pub start: &'a str,
    pub end: &'a str,
}

impl<'a> RevolveNames<'a> {
    pub fn new(feature: &'a str) -> Self {
        RevolveNames { feature, start: "start", end: "end" }
    }
}

const T: f64 = tol::LINEAR;
/// The largest turn a dome (sphere) face can sweep in one piece.
const DOME_MAX: f64 = 170.0 * PI / 180.0;

/// Revolve `profile` (x = distance from the axis, y = height) about `frame.z`, starting in
/// the half-plane of `frame.x` and turning counter-clockwise by `angle` in (0, 2pi].
pub fn revolve(frame: &Frame, profile: &Profile, angle: f64, names: &RevolveNames) -> Result<Body, KernelError> {
    revolve_inner(frame, profile, angle, names).map_err(|e| e.within(crate::FaultOp::Revolve))
}

/// The name a level side at the very top or bottom of a turned outline has beside its own:
/// `top` or `bottom`. (The outline runs anticlockwise, so its lower sides run outward.)
fn flat_end(segs: &[Seg], s: &Seg) -> Option<&'static str> {
    let (a, b) = (s.start(), s.end());
    if !matches!(s, Seg::Line { .. }) || (a.y - b.y).abs() >= T {
        return None;
    }
    let (lo, hi) = segs.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), q| (lo.min(q.start().y), hi.max(q.start().y)));
    if b.x > a.x { ((a.y - lo).abs() < T).then_some("bottom") } else { ((a.y - hi).abs() < T).then_some("top") }
}

fn revolve_inner(frame: &Frame, profile: &Profile, angle: f64, names: &RevolveNames) -> Result<Body, KernelError> {
    crate::budget::guard("revolving an outline")?;
    if !(angle > 1e-9 && angle <= TAU + 1e-12) {
        return Err(KernelError::new(format!("revolve angle must be in (0, 360] degrees (got {:.3})", angle.to_degrees())));
    }
    let full = (angle - TAU).abs() < 1e-9;
    let angle = if full { TAU } else { angle };
    if !profile.holes.is_empty() {
        return Err(KernelError::new("a revolved profile cannot have holes").hint("revolve the outline, then cut the hole as its own feature"));
    }
    let mut profile = profile.clone().normalized();
    // A smooth side that runs straight (or round) turns a plane, cone, cylinder or torus: a
    // fitted flat one would hold curves its own points cannot be told apart by.
    for s in &mut profile.outer.segs {
        *s = crate::outline_bevel::recognised(s.clone());
        if let Some(c) = past_the_axis(s) {
            *s = c;
        }
    }
    let profile = profile;
    profile.outer.check_closed(T).map_err(KernelError::new)?;
    let segs = &profile.outer.segs;
    for s in segs {
        let lo = match s {
            Seg::Line { a, b, .. } => a.x.min(b.x),
            Seg::Arc { c, r, a0, sweep, .. } => arc_min_x(*c, *r, *a0, *sweep),
            Seg::Spline { .. } => {
                // A smooth side sweeps a spline surface of revolution; where it reached the
                // axis that surface would pinch to a point.
                let lo = s.sample(256).iter().map(|p| p.x).fold(f64::INFINITY, f64::min);
                if lo < 1e-3 {
                    return Err(KernelError::new(if lo < -T { "the profile crosses the axis" } else { "a smooth (spline) side that touches the axis is not built yet" }).at_stage(crate::FaultOp::Revolve, crate::Stage::Profile, if lo < -T { crate::FaultKind::BadArgument } else { crate::FaultKind::NotBuilt })
                        .hint("keep the smooth part of the outline off the axis (x > 0); close the outline on the axis with straight lines"));
                }
                lo
            }
        };
        if lo < -T {
            return Err(KernelError::new("the profile crosses the axis").hint("keep the whole profile on one side of the axis (x >= 0)"));
        }
        if let Seg::Arc { c, r, a0, sweep, .. } = s
            && arc_min_x(*c, *r, *a0, *sweep) < T
        {
            // A dome (an arc centred on the axis) sweeps a sphere. Its pole is singular in a
            // sphere's own (u, v), so the sphere is set up with its axis across the swept
            // sector, which keeps both poles off the face: that needs a turn under 180 degrees.
            if c.x.abs() > T {
                return Err(KernelError::new("an arc that reaches the axis (a dome) is not built yet").kind(crate::FaultKind::NotBuilt)
                    .hint("end the profile on the axis with a straight line square to it"));
            }
        }
    }

    // A dome turned further than DOME_MAX: equal sectors of at most 120 degrees, joined.
    let dome = segs.iter().any(reaches_axis);
    if dome && angle > DOME_MAX {
        let n = (angle / (TAU / 3.0) - 1e-9).ceil().max(2.0) as usize;
        let step = angle / n as f64;
        let mut acc: Option<Body> = None;
        for k in 0..n {
            let a = k as f64 * step;
            let x = frame.x * a.dcos() + frame.y * a.dsin();
            let f = Frame { origin: frame.origin, x, y: frame.z.cross(x), z: frame.z };
            let part = revolve(&f, &profile, step, names)?;
            acc = Some(match acc {
                None => part,
                Some(b) => crate::boolean::boolean_strict(&b, &part, crate::boolean::BoolOp::Union)?,
            });
        }
        let mut whole = acc.expect("two or more sectors");
        for s in segs {
            let Some(end) = flat_end(segs, s).filter(|_| full) else { continue };
            for f in whole.faces.iter_mut().filter(|f| f.tag.feature == names.feature && f.tag.role == s.role()) {
                f.merged.push(Tag::new(names.feature, end));
            }
        }
        return Ok(whole);
    }

    let n = segs.len();
    let on_axis = |p: Vec2| p.x.abs() < T;
    let axis_seg = |s: &Seg| matches!(s, Seg::Line { a, b, .. } if on_axis(*a) && on_axis(*b));
    // A cone's apex on the axis between two sides that leave it pinches the solid to a point.
    let slanted_line = |s: &Seg| matches!(s, Seg::Line { a, b, .. } if (a.y - b.y).abs() >= T && (a.x - b.x).abs() >= T);
    for k in 0..n {
        let p = segs[k].start();
        let (here, before) = (&segs[k], &segs[(k + n - 1) % n]);
        if on_axis(p) && !axis_seg(here) && !axis_seg(before) && (slanted_line(here) || slanted_line(before)) {
            return Err(KernelError::new(format!(
                "the outline touches the axis at a single point (height {:.3}): the solid would pinch to a point there",
                p.y
            ))
            .hint("run the outline along the axis between the two sides that meet it, or keep that corner off the axis (x > 0)"));
        }
    }
    let world = |p: Vec2, phi: f64| frame.origin + (frame.x * phi.dcos() + frame.y * phi.dsin()) * p.x + frame.z * p.y;

    let mut b = Body::default();
    let shell: ShellId = b.add_shell();

    // Vertices: one per profile vertex and end angle (a single one on the axis or for a full turn).
    let starts: Vec<Vec2> = segs.iter().map(|s| s.start()).collect();
    let mut v0: Vec<VertexId> = Vec::new();
    let mut v1: Vec<VertexId> = Vec::new();
    // A slanted line reaching the axis (a cone's apex) keeps its vertex there in a full turn:
    // the seam meridian ends at it.
    let slanted = |s: &Seg| matches!(s, Seg::Line { a, b, .. } if (a.y - b.y).abs() >= T && (a.x - b.x).abs() >= T);
    for (k, &p) in starts.iter().enumerate() {
        let apex = slanted(&segs[k]) || slanted(&segs[(k + n - 1) % n]);
        // On the axis in a full turn nothing else uses the vertex: no circle, no meridian.
        if full && on_axis(p) && !apex {
            v0.push(VertexId(u32::MAX));
            v1.push(VertexId(u32::MAX));
            continue;
        }
        let a = b.add_vertex(world(p, 0.0));
        v0.push(a);
        v1.push(if full || on_axis(p) { a } else { b.add_vertex(world(p, angle)) });
    }
    // Circles swept by vertices off the axis, phi from 0 to angle.
    let mut circ: Vec<Option<EdgeId>> = Vec::new();
    for (k, &p) in starts.iter().enumerate() {
        circ.push(if on_axis(p) {
            None
        } else {
            let c = Curve::Circle { frame: Frame { origin: frame.origin + frame.z * p.y, ..*frame }, radius: p.x };
            Some(b.add_edge(c, 0.0, angle, v0[k], v1[k]))
        });
    }
    // Meridian copies of each segment at phi = 0 and phi = angle (one shared copy for a full turn).
    let meridian = |b: &mut Body, s: &Seg, k: usize, phi: f64, va: &[VertexId]| -> (EdgeId, bool) {
        let j = (k + 1) % n;
        match s {
            Seg::Line { a, b: bb, .. } => {
                let (pa, pb) = (world(*a, phi), world(*bb, phi));
                (b.add_edge(Curve::line_through(pa, pb), 0.0, pa.distance(pb), va[k], va[j]), true)
            }
            Seg::Arc { c, r, a0, sweep, .. } => {
                let radial = frame.x * phi.dcos() + frame.y * phi.dsin();
                let cf = Frame { origin: frame.origin + radial * c.x + frame.z * c.y, x: radial, y: frame.z, z: radial.cross(frame.z) };
                let curve = Curve::Circle { frame: cf, radius: *r };
                let (t0, t1) = if *sweep > 0.0 { (*a0, a0 + sweep) } else { (a0 + sweep, *a0) };
                let fwd = *sweep > 0.0;
                let (s0, s1) = if fwd { (va[k], va[j]) } else { (va[j], va[k]) };
                (b.add_edge(curve, t0, t1, s0, s1), fwd)
            }
            Seg::Spline { curve, t0, t1, .. } => {
                // The profile curve itself, stood up in the half-plane at phi.
                let radial = frame.x * phi.dcos() + frame.y * phi.dsin();
                let pf = Frame { origin: frame.origin, x: radial, y: frame.z, z: radial.cross(frame.z) };
                (b.add_edge(Curve::Spline(std::sync::Arc::new(curve.placed(&pf))), *t0, *t1, va[k], va[j]), true)
            }
        }
    };
    let mut mer0: Vec<Option<(EdgeId, bool)>> = Vec::new();
    let mut mer1: Vec<Option<(EdgeId, bool)>> = Vec::new();
    for (k, s) in segs.iter().enumerate() {
        let horizontal_full = full && matches!(s, Seg::Line { a, b, .. } if (a.y - b.y).abs() < T);
        if (full && axis_seg(s)) || horizontal_full {
            // Swept by nothing (on the axis), or a flat ring that needs no seam.
            mer0.push(None);
            mer1.push(None);
            continue;
        }
        let m0 = meridian(&mut b, s, k, 0.0, &v0);
        mer0.push(Some(m0));
        // On the axis both caps share one edge.
        mer1.push(Some(if full || axis_seg(s) { m0 } else { meridian(&mut b, s, k, angle, &v1) }));
    }

    // Swept faces.
    for (k, s) in segs.iter().enumerate() {
        if axis_seg(s) {
            continue;
        }
        let j = (k + 1) % n;
        if let Seg::Spline { curve, t0, t1, .. } = s {
            // u turns about the axis over [0, angle], v runs along the profile curve, so the
            // meridians are the lines u = 0 and u = angle; the loop runs as for the analytic
            // faces below (and so does the outward normal: Su x Sv points out of a CCW profile).
            let sp = spline_revolution(frame, curve, angle, full);
            let surf = Surface::Spline(std::sync::Arc::new(sp));
            let tm = 0.5 * (t0 + t1);
            let d = curve.derivs(tm);
            let (mid, tan) = (v2(d[0].x, d[0].y), v2(d[1].x, d[1].y).normalized());
            let phi_m = angle / 2.0;
            let radial = frame.x * phi_m.dcos() + frame.y * phi_m.dsin();
            let out = radial * tan.y - frame.z * tan.x;
            let pm = world(mid, phi_m);
            let uv = surf.project(pm);
            let sense = surf.normal(uv.x, uv.y).dot(out) > 0.0;
            let sid = b.add_surface(surf.clone());
            let mut lp = Vec::new();
            let line = |o: Vec2| PCurve::Line { origin: o, dir: v2(0.0, 1.0) };
            if let Some((e, f)) = mer0[k] {
                lp.push((e, !f, line(v2(0.0, 0.0))));
            }
            if let Some(e) = circ[k] {
                lp.push((e, true, pcurve(&b, e, &surf, v2(angle / 2.0, *t0))?));
            }
            if let Some((e, f)) = mer1[k] {
                lp.push((e, f, line(v2(angle, 0.0))));
            }
            if let Some(e) = circ[j] {
                lp.push((e, false, pcurve(&b, e, &surf, v2(angle / 2.0, *t1))?));
            }
            b.add_face(shell, sid, sense, Tag::new(names.feature, s.role()), vec![lp]);
            continue;
        }
        let (pa, pb) = (s.start(), s.end());
        let surf = surface_for(frame, s, angle)?;
        let dome = matches!(surf, Surface::Sphere { .. }) && reaches_axis(s);
        // Outward normal at the segment's middle (material is left of a CCW profile).
        let (mid, tan) = mid_and_tangent(s);
        let phi_m = angle / 2.0;
        let radial = frame.x * phi_m.dcos() + frame.y * phi_m.dsin();
        let out = radial * tan.y - frame.z * tan.x;
        let pm = world(mid, phi_m);
        let uv = surf.project(pm);
        let sense = surf.normal(uv.x, uv.y).dot(out) > 0.0;
        let sid = b.add_surface(surf.clone());

        // Loop: meridian at 0 backwards, circle at the start vertex, meridian at `angle`
        // forwards, circle at the end vertex backwards. Missing pieces are skipped.
        let horizontal = matches!(s, Seg::Line { .. }) && (pa.y - pb.y).abs() < T;
        if full && horizontal {
            // Flat ring or disc: circles only, one loop each, outer first.
            let mut loops = Vec::new();
            let mut rings: Vec<(f64, EdgeId, bool)> = Vec::new();
            if let Some(e) = circ[k] {
                rings.push((pa.x, e, true));
            }
            if let Some(e) = circ[j] {
                rings.push((pb.x, e, false));
            }
            rings.sort_by(|x, y| y.0.total_cmp(&x.0));
            for (_, e, fwd) in rings {
                let pc = pcurve(&b, e, &surf, v2(angle / 2.0, 0.0))?;
                loops.push(vec![(e, fwd, pc)]);
            }
            let end = flat_end(segs, s);
            let f = b.add_face(shell, sid, sense, Tag::new(names.feature, s.role()), loops);
            if let Some(end) = end {
                let face = &mut b.faces[f.ix()];
                face.merged.push(face.tag.clone());
                face.tag = Tag::new(names.feature, end);
            }
            continue;
        }
        // Hints place each use on its branch: meridians at u = 0 and u = angle, circles at
        // the v of the segment's start and end (a torus wraps in v too).
        let (va, vm, vb) = (seg_v(s, 0.0), seg_v(s, 0.5), seg_v(s, 1.0));
        let mut uses: Vec<(EdgeId, bool, Vec2)> = Vec::new();
        if let Some((e, f)) = mer0[k] {
            uses.push((e, !f, v2(0.0, vm)));
        }
        if let Some(e) = circ[k] {
            uses.push((e, true, v2(angle / 2.0, va)));
        }
        if let Some((e, f)) = mer1[k] {
            uses.push((e, f, v2(angle, vm)));
        }
        if let Some(e) = circ[j] {
            uses.push((e, false, v2(angle / 2.0, vb)));
        }
        let mut lp = Vec::new();
        for (e, fwd, hint) in uses {
            // A dome's sphere has its own (u, v): hint with the edge's middle.
            let hint = if dome {
                let ed = &b.edges[e.ix()];
                surf.project(ed.curve.eval((ed.t0 + ed.t1) / 2.0))
            } else {
                hint
            };
            let pc = pcurve(&b, e, &surf, hint)?;
            lp.push((e, fwd, pc));
        }
        b.add_face(shell, sid, sense, Tag::new(names.feature, s.role()), vec![lp]);
    }

    // Caps for a partial turn: the profile itself at phi = 0 and phi = angle.
    if !full {
        let mut axis_edges: Vec<Option<(EdgeId, bool)>> = vec![None; n];
        for (k, s) in segs.iter().enumerate() {
            if axis_seg(s) {
                // One edge on the axis, shared by both caps.
                axis_edges[k] = mer0[k];
            }
        }
        for (cap, phi, mers, rev) in [(names.start, 0.0, &mer0, false), (names.end, angle, &mer1, true)] {
            let radial = frame.x * phi.dcos() + frame.y * phi.dsin();
            // Plane of the meridian: x radial, y along the axis; normal radial x z = -tangential.
            let pf = Frame { origin: frame.origin, x: radial, y: frame.z, z: radial.cross(frame.z) };
            let surf = Surface::Plane { frame: pf };
            let sid = b.add_surface(surf.clone());
            // The start cap faces -phi (its natural normal); the end cap +phi.
            let mut lp = Vec::new();
            for k in 0..n {
                let (e, f) = mers[k].ok_or_else(|| KernelError::new("revolve: missing meridian edge"))?;
                lp.push((e, f, pcurve(&b, e, &surf, v2(0.0, 0.0))?));
            }
            if rev {
                lp.reverse();
                for x in &mut lp {
                    x.1 = !x.1;
                }
            }
            b.add_face(shell, sid, !rev, Tag::new(names.feature, cap), vec![lp]);
        }
    }
    Ok(b)
}

fn pcurve(b: &Body, e: EdgeId, s: &Surface, hint: Vec2) -> Result<PCurve, KernelError> {
    let ed = &b.edges[e.ix()];
    let tm = (ed.t0 + ed.t1) / 2.0;
    pcurve_for(&ed.curve, s, tm, hint).ok_or_else(|| KernelError::new(format!("revolve: an edge does not lie on its {}", s.kind())))
}

/// The surface v of a point along a segment (0 = start, 1 = end): the height on a
/// cylinder or cone, the arc angle on a torus.
fn seg_v(s: &Seg, at: f64) -> f64 {
    match s {
        Seg::Line { a, b, .. } => a.y + (b.y - a.y) * at,
        // A latitude is within a quarter turn of level, however the outline counts its angle.
        Seg::Arc { c, a0, sweep, .. } if c.x.abs() < T => {
            let turns = ((a0 + sweep / 2.0) / TAU).round() * TAU;
            a0 + sweep * at - turns
        }
        Seg::Arc { a0, sweep, .. } => a0 + sweep * at,
        Seg::Spline { .. } => unreachable!("refused above"),
    }
}

/// Whether an arc of the profile comes to the axis.
fn reaches_axis(s: &Seg) -> bool {
    matches!(s, Seg::Arc { c, r, a0, sweep, .. } if arc_min_x(*c, *r, *a0, *sweep) < T)
}

fn mid_and_tangent(s: &Seg) -> (Vec2, Vec2) {
    match s {
        Seg::Line { a, b, .. } => ((*a + *b) / 2.0, (*b - *a).normalized()),
        Seg::Arc { c, r, a0, sweep, .. } => {
            let t = a0 + sweep / 2.0;
            let p = *c + v2(t.dcos(), t.dsin()) * *r;
            let d = v2(-t.dsin(), t.dcos()) * sweep.signum();
            (p, d)
        }
        Seg::Spline { .. } => unreachable!("refused above"),
    }
}

fn surface_for(frame: &Frame, s: &Seg, angle: f64) -> Result<Surface, KernelError> {
    Ok(match s {
        Seg::Line { a, b, .. } => {
            if (a.y - b.y).abs() < T {
                Surface::Plane { frame: frame.offset(v3(0.0, 0.0, a.y)) }
            } else if (a.x - b.x).abs() < T {
                Surface::Cylinder { frame: *frame, radius: a.x }
            } else {
                // A slanted line may reach the axis: the apex is a vertex of the cone face.
                let slope = (b.x - a.x) / (b.y - a.y); // d rho / d h
                Surface::Cone { frame: *frame, radius: a.x - a.y * slope, half_angle: slope.datan() }
            }
        }
        // A band of a ball: its latitude is the arc's own angle, and neither pole is on it.
        Seg::Arc { c, r, .. } if c.x.abs() < T && !reaches_axis(s) => {
            Surface::Sphere { frame: frame.offset(v3(0.0, 0.0, c.y)), radius: *r }
        }
        Seg::Arc { c, r, .. } if c.x.abs() < T => {
            // Sphere about the middle of the sector, its axis square to the middle half-plane:
            // the face spans |v| <= angle / 2. u runs over [0, 2pi) from x, so x points away
            // from the sector to keep the seam behind the axis and the face about u = pi.
            let mid = angle / 2.0;
            let radial = frame.x * mid.dcos() + frame.y * mid.dsin();
            let z = frame.z.cross(radial);
            let x = -radial;
            Surface::Sphere { frame: Frame { origin: frame.origin + frame.z * c.y, x, y: z.cross(x), z }, radius: *r }
        }
        Seg::Arc { c, r, .. } => Surface::Torus { frame: frame.offset(v3(0.0, 0.0, c.y)), major: c.x, minor: *r },
        Seg::Spline { .. } => unreachable!("refused above"),
    })
}

/// The surface swept by a profile curve (x the distance from the axis, y the height) turning
/// about `frame.z` by `angle`: u the turn over [0, angle] (closed for a full turn), v the
/// curve's own parameter. Exact: the turn is a rational quadratic arc.
fn spline_revolution(frame: &Frame, curve: &SplineCurve, angle: f64, full: bool) -> SplineSurface {
    let (ku, cu, wu) = arc_nurbs(&Frame::WORLD, 1.0, 0.0, angle);
    let ku: Vec<f64> = ku.iter().map(|x| x * angle).collect();
    let (nu, nv) = (cu.len(), curve.ctrl.len());
    let mut ctrl = Vec::with_capacity(nu * nv);
    let mut w = Vec::with_capacity(nu * nv);
    for i in 0..nu {
        for j in 0..nv {
            let q = curve.ctrl[j];
            ctrl.push(frame.origin + (frame.x * cu[i].x + frame.y * cu[i].y) * q.x + frame.z * q.y);
            w.push(wu[i] * curve.weights.get(j).copied().unwrap_or(1.0));
        }
    }
    SplineSurface::new(2, curve.degree, ku, curve.knots.clone(), nu, nv, ctrl, w, full, curve.closed, curve.tol)
}

/// An arc whose centre lies on the other side of the axis (a barrel's side, rounder than the
/// barrel is wide), as the same curve written exactly as a spline: it turns the inner sheet of
/// a torus that runs through itself, whose own (u, v) name no such point.
fn past_the_axis(s: &Seg) -> Option<Seg> {
    let Seg::Arc { c, r, a0, sweep, role } = s else { return None };
    if c.x > -T || arc_min_x(*c, *r, *a0, *sweep) < 1e-3 {
        return None;
    }
    let len = r * sweep.abs();
    let (k, q, w) = arc_nurbs(&Frame::WORLD.offset(v3(c.x, c.y, 0.0)), *r, *a0, *sweep);
    let curve = SplineCurve::new(2, k.iter().map(|x| x * len).collect(), q, w, false, 0.0);
    Some(Seg::Spline { curve: std::sync::Arc::new(curve), t0: 0.0, t1: len, role: role.clone() })
}

/// The smallest x an arc reaches (its distance from the axis).
fn arc_min_x(c: Vec2, r: f64, a0: f64, sweep: f64) -> f64 {
    let at = |t: f64| c.x + r * t.dcos();
    let mut m = at(a0).min(at(a0 + sweep));
    // The leftmost point of the circle is at angle pi (mod 2pi): is it inside the sweep?
    let (lo, hi) = if sweep >= 0.0 { (a0, a0 + sweep) } else { (a0 + sweep, a0) };
    let k = ((lo - PI) / TAU).ceil();
    if PI + k * TAU <= hi {
        m = m.min(c.x - r);
    }
    m
}
