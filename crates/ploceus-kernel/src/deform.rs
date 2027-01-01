//! Deformations of a solid: a smooth map of space applied to a body, keeping its topology and
//! its names. The map comes as a `Warp`: one smooth formula per zone (a bend's straight run,
//! its curved run and the straight run after it), with the planes between zones.
//!
//! How each face is carried over, best first:
//! - **rigid**: where the map only moves a face (the part of a bent bar past the bend), the
//!   face's surface is moved exactly and stays a plane, cylinder, cone, sphere or torus;
//! - **analytic**: where the map takes a surface onto a known one (a flat face wrapped round a
//!   cylinder becomes a coaxial cylinder; a face bent square to its plane stays a plane), that
//!   surface, checked point by point, with the face's curves projected onto it;
//! - **fitted**: otherwise a bicubic spline surface in the face's own (u, v) parameters,
//!   refined until it is within `tol` of the exact image everywhere it was tested. Keeping the
//!   parameters keeps every straight and round pcurve as it was.
//!
//! Edges the same way: moved exactly, recognised as lines and circles, or fitted. Before the
//! map is applied the body is split along the planes between zones, so each face lies in one
//! zone and every fit is of one smooth formula.

use ploceus_geom::math::Math;
use crate::KernelError;
use crate::topo::{Body, FaceId};
use crate::uvpoly::{contain_cache, face_loops, loops_contain_cached, sample_loop};
use ploceus_geom::{Curve, Frame, PCurve, SplineCurve, SplineSurface, Surface, Track, Vec2, Vec3, v2, v3};
use std::collections::HashMap;
use std::f64::consts::{FRAC_PI_2, PI, TAU};
use std::sync::Arc;

/// A map of space, smooth inside each zone.
pub trait Warp: Sync {
    /// The zone a point is in (0 for a map that is one formula everywhere).
    fn zone(&self, _p: Vec3) -> usize {
        0
    }
    /// Planes between zones, as (a point on the plane, its normal).
    fn cuts(&self) -> Vec<(Vec3, Vec3)> {
        Vec::new()
    }
    /// The image of `p` under the zone's formula (defined a little past the zone too).
    fn map(&self, zone: usize, p: Vec3) -> Vec3;
    /// A surface the image of `s` may lie on exactly (it is checked before it is used).
    fn image_hint(&self, _zone: usize, _s: &Surface) -> Option<Surface> {
        None
    }
}

/// What a deformation did, for the digest.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DeformReport {
    /// Faces carried over exactly (moved, or onto a known surface).
    pub exact_faces: usize,
    /// Faces given a fitted spline surface.
    pub fitted_faces: usize,
    /// The largest distance found between a fitted surface or edge and the exact image (mm).
    pub max_error: f64,
    /// The smallest stretch of volume (det of the map's Jacobian) at the points tested.
    pub min_stretch: f64,
}

/// How far fitted surfaces and edges may be from the exact image (mm).
pub const FIT_TOL: f64 = 2e-7;
/// A fit that cannot get closer than this is refused (mm).
const FIT_LIMIT: f64 = 1e-4;

enum Kind {
    /// p -> t.to_world(p): parameters and pcurves kept.
    Rigid(Frame),
    /// A new surface with its own parameters: pcurves are projected onto it.
    Analytic,
    /// A fitted surface in the old parameters (quintic).
    Fitted,
}

struct Group {
    surf: usize,
    zone: usize,
    lo: Vec2,
    hi: Vec2,
    kind: Kind,
    new: Surface,
}

/// The body under the map. Fails with a reason when the map folds the body over (somewhere
/// it turns inside out) or a face cannot be followed within tolerance.
pub fn deform(b: &Body, w: &dyn Warp, tol: f64) -> Result<(Body, DeformReport), KernelError> {
    deform_inner(b, w, tol).map_err(|e| e.within(crate::FaultOp::Deform))
}

fn deform_inner(b: &Body, w: &dyn Warp, tol: f64) -> Result<(Body, DeformReport), KernelError> {
    // Split at the planes between zones, where the body crosses them.
    let mut body = b.clone();
    for (o, n) in w.cuts() {
        let n = n.normalized();
        let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
        for p in body_samples(&body) {
            let d = n.dot(p - o);
            lo = lo.min(d);
            hi = hi.max(d);
        }
        if lo < -1e-6 && hi > 1e-6 {
            body = crate::boolean::split_by_plane(&body, o, n)?;
        }
    }
    let b = &body;
    let cuts: Vec<(Vec3, Vec3)> = w.cuts().into_iter().map(|(o, n)| (o, n.normalized())).collect();
    let scale = b.bounds().map_or(1.0, |(lo, hi)| (hi - lo).length().max(1.0));
    let exact_tol = 1e-9 * scale;

    // Each face's zone: that of its sample farthest from every cut.
    // (Each face on its own, and so are the groups, edges and pcurves below: they are worked
    // out together, and put in place in their order.)
    let all_faces: Vec<usize> = (0..b.faces.len()).collect();
    let zoned = crate::par::map(&all_faces, |&fi| {
        let f = FaceId(fi as u32);
        let s = b.surface_of(f);
        let loops = face_loops(b, f);
        let mut uvs: Vec<Vec2> = loops.iter().flat_map(sample_loop).collect();
        if let Some((lo, hi)) = uv_box(&uvs) {
            // (One set of polylines for all the tests: making them is nearly all of a test.)
            let cache = contain_cache(&loops);
            for i in 1..8 {
                for j in 1..8 {
                    let uv = v2(lo.x + (hi.x - lo.x) * i as f64 / 8.0, lo.y + (hi.y - lo.y) * j as f64 / 8.0);
                    if loops_contain_cached(&loops, &cache, uv) == Some(true) {
                        uvs.push(uv);
                    }
                }
            }
        }
        let mut best = (f64::NEG_INFINITY, 0);
        for uv in &uvs {
            let p = s.eval(uv.x, uv.y);
            let d = cuts.iter().map(|(o, n)| n.dot(p - *o).abs()).fold(f64::INFINITY, f64::min);
            if d > best.0 {
                best = (d, w.zone(p));
            }
        }
        (best.1, uvs)
    });
    let (face_zone, face_uv): (Vec<usize>, Vec<Vec<Vec2>>) = zoned.into_iter().unzip();

    // Groups of faces on one surface in one zone, with the (u, v) window they use.
    let mut groups: Vec<Group> = Vec::new();
    let mut gmap: HashMap<(usize, usize), usize> = HashMap::new();
    let mut face_group = vec![0usize; b.faces.len()];
    for fi in 0..b.faces.len() {
        let key = (b.faces[fi].surface.ix(), face_zone[fi]);
        let gi = *gmap.entry(key).or_insert_with(|| {
            groups.push(Group { surf: key.0, zone: key.1, lo: v2(f64::INFINITY, f64::INFINITY), hi: v2(f64::NEG_INFINITY, f64::NEG_INFINITY), kind: Kind::Fitted, new: b.surfaces[key.0].clone() });
            groups.len() - 1
        });
        face_group[fi] = gi;
        let g = &mut groups[gi];
        for uv in &face_uv[fi] {
            g.lo = v2(g.lo.x.min(uv.x), g.lo.y.min(uv.y));
            g.hi = v2(g.hi.x.max(uv.x), g.hi.y.max(uv.y));
        }
    }

    let mut report = DeformReport { min_stretch: f64::INFINITY, ..Default::default() };
    // Carry each group's surface over: its new surface and kind, the least stretch met and
    // the error of a fit.
    let carried = crate::par::try_map(&groups, |g| -> Result<(Surface, Kind, f64, f64), KernelError> {
        let s = &b.surfaces[g.surf];
        let zone = g.zone;
        let f = |u: f64, v: f64| w.map(zone, s.eval(u, v));
        let mut min_stretch = f64::INFINITY;
        // Samples over the window, for the exact tests and the fold test.
        let mut pts = Vec::new();
        for i in 0..=8 {
            for j in 0..=8 {
                let u = g.lo.x + (g.hi.x - g.lo.x) * i as f64 / 8.0;
                let v = g.lo.y + (g.hi.y - g.lo.y) * j as f64 / 8.0;
                let p = s.eval(u, v);
                pts.push((p, w.map(zone, p)));
            }
        }
        for (p, _) in pts.iter().step_by(3) {
            let d = stretch(w, zone, *p, scale);
            min_stretch = min_stretch.min(d);
            if d <= 1e-6 {
                return Err(fold_error(*p));
            }
        }
        if let Some(t) = rigid_fit(&pts, exact_tol) {
            return Ok((s.placed(&t), Kind::Rigid(t), min_stretch, 0.0));
        }
        if let Some(h) = w.image_hint(zone, s)
            && pts.iter().all(|(_, q)| on_surface(&h, *q, exact_tol))
        {
            return Ok((h, Kind::Analytic, min_stretch, 0.0));
        }
        if matches!(s, Surface::Plane { .. })
            && let Some(fr) = plane_through(&pts, exact_tol)
        {
            return Ok((Surface::Plane { frame: fr }, Kind::Analytic, min_stretch, 0.0));
        }
        // Fitted, over the window in open directions and all the way round in closed ones.
        let (cu, cv) = closed_dirs(s, g.lo, g.hi);
        let (u0, u1) = if cu { (0.0, TAU) } else { open_window(s, true, g.lo.x, g.hi.x) };
        let (v0, v1) = if cv { (0.0, TAU) } else { open_window(s, false, g.lo.y, g.hi.y) };
        // Where the face itself is only C1 (a spline's knots), the fit is pieced.
        let (bu, bv) = match s {
            Surface::Spline(sp) => (sp.breaks(true, u0, u1), sp.breaks(false, v0, v1)),
            _ => (Vec::new(), Vec::new()),
        };
        let (sp, err) = fit_surface(&f, (u0, u1), (v0, v1), cu, cv, (&bu, &bv), tol);
        if err > FIT_LIMIT {
            return Err(KernelError::new(format!("could not follow a {} face through the deformation closer than {:.1e} mm", s.kind(), err)).hint("make the deformation gentler (a larger radius or a smaller angle), or apply it before the small details"));
        }
        Ok((Surface::Spline(Arc::new(sp)), Kind::Fitted, min_stretch, err))
    })?;
    for (g, (new, kind, min_stretch, err)) in groups.iter_mut().zip(carried) {
        report.min_stretch = report.min_stretch.min(min_stretch);
        report.max_error = report.max_error.max(err);
        g.new = new;
        g.kind = kind;
    }

    // Edges.
    let uses = b.edge_uses();
    let mut out = b.clone();
    out.surfaces = Vec::new().into();
    for g in &groups {
        out.surfaces.push(g.new.clone());
    }
    for (fi, f) in out.faces.iter_mut().enumerate() {
        f.surface = crate::topo::SurfId(face_group[fi] as u32);
    }
    // (new curve, new t0, new t1, reparameterised), and the error of a fit.
    let all_edges: Vec<usize> = (0..b.edges.len()).collect();
    let moved = crate::par::try_map(&all_edges, |&ei| -> Result<((Curve, f64, f64, bool), f64), KernelError> {
        let e = &b.edges[ei];
        let faces: Vec<usize> = uses[ei].iter().map(|&c| b.face_of_coedge(c).ix()).collect();
        let zone = faces.first().map_or_else(|| w.zone(e.curve.eval((e.t0 + e.t1) / 2.0)), |&f| face_zone[f]);
        let map = |t: f64| w.map(zone, e.curve.eval(t));
        let start = w.map(zone, b.vertices[e.start.ix()].point);
        let end = w.map(zone, b.vertices[e.end.ix()].point);
        let ts: Vec<f64> = (0..=16).map(|k| e.t0 + (e.t1 - e.t0) * k as f64 / 16.0).collect();
        // Moved with a rigid face?
        let mut done = None;
        for &f in &faces {
            if let Kind::Rigid(t) = &groups[face_group[f]].kind
                && ts.iter().all(|&s| t.to_world(e.curve.eval(s)).distance(map(s)) <= exact_tol)
            {
                done = Some((e.curve.placed(t), e.t0, e.t1, false));
                break;
            }
        }
        if done.is_none() {
            done = match e.curve {
                Curve::Line { .. } => image_line(&ts, &map, exact_tol).map(|c| (c, e.t0, e.t1, false)),
                Curve::Circle { radius, .. } => image_circle(&ts, &map, radius, exact_tol).map(|c| (c, e.t0, e.t1, false)),
                _ => None,
            };
        }
        Ok(match done {
            Some(x) => (x, 0.0),
            None => {
                let projected_only = uses[ei].iter().all(|&c| matches!(b.coedges[c.ix()].pcurve, PCurve::OnSurface { .. }));
                let (sc, err, t0, t1, re) = if matches!(e.curve, Curve::Section(_)) && projected_only {
                    // A section curve's parameter can be singular at its ends: fitted by
                    // chord length instead (its pcurves are projections, made again below).
                    let bs = crate::fit::fit_curve(&map, e.t0, e.t1, start, end, tol);
                    let (a, z) = (bs.knots[0], *bs.knots.last().unwrap());
                    let sc = SplineCurve::new(bs.degree, bs.knots.clone(), bs.poles.clone(), Vec::new(), false, tol);
                    let err = (0..=64).map(|k| {
                        let t = e.t0 + (e.t1 - e.t0) * k as f64 / 64.0;
                        let q = map(t);
                        sc.eval(sc.project(q)).distance(q)
                    }).fold(0.0, f64::max);
                    (sc, err, a, z, true)
                } else {
                    let (sc, err) = fit_curve_in(&map, e.t0, e.t1, &e.curve.breaks(e.t0, e.t1), start, end, tol);
                    (sc, err, e.t0, e.t1, false)
                };
                if err > FIT_LIMIT {
                    return Err(KernelError::new(format!("could not follow an edge through the deformation closer than {err:.1e} mm")).hint("make the deformation gentler, or apply it before the small details"));
                }
                ((Curve::Spline(Arc::new(sc)), t0, t1, re), err)
            }
        })
    })?;
    let mut new_edges: Vec<(Curve, f64, f64, bool)> = Vec::with_capacity(b.edges.len());
    for (e, err) in moved {
        report.max_error = report.max_error.max(err);
        new_edges.push(e);
    }
    for (ei, (c, t0, t1, _)) in new_edges.iter().enumerate() {
        let e = &mut out.edges[ei];
        e.curve = c.clone();
        e.t0 = *t0;
        e.t1 = *t1;
        e.tol = e.tol.max(report.max_error * 2.0);
    }
    for (vi, v) in out.vertices.iter_mut().enumerate() {
        let p = b.vertices[vi].point;
        v.point = w.map(w.zone(p), p);
    }
    // Vertices sit where the edges using them start and end (one zone's formula, on a cut).
    for (ei, e) in out.edges.clone().iter().enumerate() {
        let _ = ei;
        let ps = e.curve.eval(e.t0);
        let pe = e.curve.eval(e.t1);
        out.vertices[e.start.ix()].point = ps;
        out.vertices[e.end.ix()].point = pe;
    }

    // Pcurves.
    let all_coedges: Vec<usize> = (0..b.coedges.len()).collect();
    let pcurves = crate::par::map(&all_coedges, |&ci| {
        let co = &b.coedges[ci];
        let f = b.face_of_coedge(crate::topo::CoedgeId(ci as u32)).ix();
        let g = &groups[face_group[f]];
        let old_e = &b.edges[co.edge.ix()];
        let (c, t0, t1, re) = &new_edges[co.edge.ix()];
        match (&g.kind, &co.pcurve) {
            (Kind::Rigid(_) | Kind::Fitted, PCurve::Line { .. } | PCurve::Circle { .. }) if !re => co.pcurve.clone(),
            (Kind::Rigid(_) | Kind::Fitted, old) => {
                // Same parameters: the old pcurve gives the start and the way round.
                let anchor = old.eval(old_e.t0);
                let seed = |t: f64| if *re { None } else { Some(old.eval(t)) };
                projected(c, *t0, *t1, &g.new, Some(anchor), &seed)
            }
            (Kind::Analytic, _) => match (&g.new, c) {
                (Surface::Plane { frame }, Curve::Line { .. } | Curve::Circle { .. }) => crate::extrude::pcurve_on_plane(c, frame),
                _ => projected(c, *t0, *t1, &g.new, None, &|_| None),
            },
        }
    });
    for (ci, pc) in pcurves.into_iter().enumerate() {
        out.coedges[ci].pcurve = pc;
    }
    // On a new periodic surface each pcurve was unwrapped on its own: put them in the periods
    // that join up round each loop, starting next to a point of the face.
    for fi in 0..b.faces.len() {
        let g = &groups[face_group[fi]];
        if !matches!(g.kind, Kind::Analytic) || (g.new.u_period().is_none() && g.new.v_period().is_none()) {
            continue;
        }
        let Some(uv0) = face_uv[fi].first() else { continue };
        let reference = g.new.project(w.map(g.zone, b.surfaces[g.surf].eval(uv0.x, uv0.y)));
        let near = |x: f64, to: f64, periodic: bool| if periodic { ((to - x) / TAU).round() * TAU } else { 0.0 };
        for &l in &b.faces[fi].loops {
            let mut prev: Option<(Vec2, Vec2)> = None;
            for &c in &b.loops[l.ix()].coedges {
                let (from, to) = out.coedge_range(c);
                // (A loop that runs up a seam to a cone's apex and down it again steps a turn
                // there, and still does on the surface it is carried to.)
                let (old_from, old_to) = b.coedge_range(c);
                let old = &b.coedges[c.ix()].pcurve;
                let pc = &out.coedges[c.ix()].pcurve;
                let start = pc.eval(from);
                let want = prev.map_or(reference, |(p, was)| if b.surfaces[g.surf].at_tip(was) && g.new.at_tip(p) { p + v2(old.eval(old_from).x - was.x, 0.0) } else { p });
                let du = near(start.x, want.x, g.new.u_period().is_some());
                let dv = near(start.y, want.y, g.new.v_period().is_some());
                let pc = if du != 0.0 || dv != 0.0 { pc.shifted(du, dv) } else { pc.clone() };
                prev = Some((pc.eval(to), old.eval(old_to)));
                out.coedges[c.ix()].pcurve = pc;
            }
        }
    }
    // Senses of faces put on new surfaces: the outward side is where the map takes it.
    for fi in 0..b.faces.len() {
        let g = &groups[face_group[fi]];
        if !matches!(g.kind, Kind::Analytic) {
            report.exact_faces += matches!(g.kind, Kind::Rigid(_)) as usize;
            report.fitted_faces += matches!(g.kind, Kind::Fitted) as usize;
            continue;
        }
        report.exact_faces += 1;
        let s = &b.surfaces[g.surf];
        let mut vote = 0i32;
        for uv in face_uv[fi].iter().step_by(3).take(12) {
            let n_old = s.normal(uv.x, uv.y);
            let p = s.eval(uv.x, uv.y);
            // Where a point a little out along the old normal goes, against the new normal.
            let h = 1e-4 * scale;
            let q0 = w.map(g.zone, p);
            let q1 = w.map(g.zone, p + n_old * h);
            let nuv = g.new.project(q0);
            let n_new = g.new.normal(nuv.x, nuv.y);
            vote += if (q1 - q0).dot(n_new) >= 0.0 { 1 } else { -1 };
        }
        if vote < 0 {
            out.faces[fi].sense = !b.faces[fi].sense;
        }
    }
    let rep = crate::check::check(&out);
    if !rep.is_valid() {
        return Err(KernelError::new(format!("the deformed body is not a valid solid: {}", rep.problems.join("; "))).hint("make the deformation gentler, or apply it before the small details"));
    }
    if report.min_stretch == f64::INFINITY {
        report.min_stretch = 1.0;
    }
    out.bend_made(b, |p| w.map(w.zone(p), p));
    Ok((out, report))
}

/// A wrapped tool (text or an outline carried onto a cylinder or sphere by a `Wrap`) joined to
/// the face it was wrapped onto without a general boolean: `tool` stands out of the face from
/// its layer on the face (or, `cut`, is sunk into it from there). The face gets a hole round
/// each piece, islands (a letter's counters) stay as faces of their own on the same surface,
/// and the tool's sides close the gap. None when that is not certain to be right (the tool
/// is not wholly inside one face, clear of its edges, or something else of `b` may be in its
/// way): then use `boolean`.
pub fn imprint_wrapped(b: &Body, tool: &Body, cut: bool) -> Option<Body> {
    imprint_wrapped_all(b, std::slice::from_ref(tool), cut)
}

/// `imprint_wrapped` for several shapes side by side (copies round a face), one after
/// another; a seam in the way is turned to where it is farthest from all of them.
pub fn imprint_wrapped_all(b: &Body, tools: &[Body], cut: bool) -> Option<Body> {
    let mut cur = b.clone();
    for t in tools {
        cur = imprint_wrapped_in(&cur, t, cut, Some(tools))?;
    }
    Some(cur)
}

/// The angle round `axis` farthest from every point of the tools (where a seam goes).
fn clear_angle(axis: &Frame, tools: &[Body]) -> f64 {
    let mut angles = Vec::new();
    for t in tools {
        let mut pts: Vec<Vec3> = t.vertices.iter().map(|v| v.point).collect();
        for e in &t.edges {
            for k in 1..8 {
                pts.push(e.curve.eval(e.t0 + (e.t1 - e.t0) * k as f64 / 8.0));
            }
        }
        angles.extend(pts.iter().map(|p| {
            let d = *p - axis.origin;
            d.dot(axis.y).datan2(d.dot(axis.x))
        }));
    }
    let gap = |a: f64| angles.iter().map(|&b| { let d = (a - b).rem_euclid(TAU); d.min(TAU - d) }).fold(f64::INFINITY, f64::min);
    (0..720).map(|k| k as f64 * TAU / 720.0).max_by(|a, b| gap(*a).total_cmp(&gap(*b))).unwrap_or(0.0)
}

/// A whole cylinder face (two full circles joined by its seam line) with its seam turned to
/// `phi` round the axis, out of a shape's way. None if the face is not that simple.
fn move_seam(b: &Body, face: FaceId, phi: f64) -> Option<Body> {
    let Surface::Cylinder { frame: axis, .. } = *b.surface_of(face) else { return None };
    let fc = &b.faces[face.ix()];
    if fc.loops.len() != 1 {
        return None;
    }
    let cos = &b.loops[fc.loops[0].ix()].coedges;
    if cos.len() != 4 {
        return None;
    }
    let mut circles = Vec::new();
    let mut seam = None;
    for &c in cos {
        let ei = b.coedges[c.ix()].edge;
        let e = &b.edges[ei.ix()];
        match e.curve {
            Curve::Circle { frame, .. } if (e.t1 - e.t0 - TAU).abs() < 1e-12 && e.start == e.end && frame.z.cross(axis.z).length() < 1e-12 && frame.x.distance(axis.x) < 1e-12 => circles.push(ei),
            Curve::Line { dir, .. } if dir.cross(axis.z).length() < 1e-12 => {
                if seam.is_some_and(|s| s != ei) {
                    return None;
                }
                seam = Some(ei);
            }
            _ => return None,
        }
    }
    let seam = seam?;
    if circles.len() != 2 || circles[0] == circles[1] {
        return None;
    }
    let rot = |v: Vec3| v * phi.dcos() + axis.z.cross(v) * phi.dsin() + axis.z * (axis.z.dot(v) * (1.0 - phi.dcos()));
    let turn = Frame { origin: axis.origin - rot(axis.origin), x: rot(Vec3::X), y: rot(Vec3::Y), z: rot(Vec3::Z) };
    let mut out = b.clone();
    for &ei in &circles {
        let e = &mut out.edges[ei.ix()];
        e.t0 += phi;
        e.t1 += phi;
        let p = e.curve.eval(e.t0);
        out.vertices[e.start.ix()].point = p;
    }
    let e = &mut out.edges[seam.ix()];
    e.curve = e.curve.placed(&turn);
    for &c in cos {
        if out.coedges[c.ix()].edge == seam {
            out.coedges[c.ix()].pcurve = out.coedges[c.ix()].pcurve.shifted(phi, 0.0);
        }
    }
    crate::check::check(&out).is_valid().then_some(out)
}

fn imprint_wrapped_in(b: &Body, tool: &Body, cut: bool, may_move_seam: Option<&[Body]>) -> Option<Body> {
    use crate::text::{append, drop_faces, face_box, reversed};
    use crate::uvpoly::{FacePoly, point_on_face};
    let tb = if cut { reversed(tool) } else { tool.clone() };
    let (tlo, thi) = tb.bounds()?;
    // The same cylinder or sphere (any parameterisation).
    let same = |a: &Surface, c: &Surface| match (a, c) {
        (Surface::Cylinder { frame: f, radius: r }, Surface::Cylinder { frame: g, radius: q }) => {
            let d = g.origin - f.origin;
            (r - q).abs() < 1e-9 && f.z.cross(g.z).length() < 1e-12 && (d - f.z * d.dot(f.z)).length() < 1e-9
        }
        (Surface::Sphere { frame: f, radius: r }, Surface::Sphere { frame: g, radius: q }) => (r - q).abs() < 1e-9 && f.origin.distance(g.origin) < 1e-9,
        (Surface::Spline(x), Surface::Spline(y)) => ploceus_geom::SplineSurface::same_surface(x, y),
        _ => false,
    };
    let outward = |body: &Body, f: FaceId, p: Vec3| {
        let s = body.surface_of(f);
        let uv = s.project(p);
        let n = s.normal(uv.x, uv.y);
        if body.faces[f.ix()].sense { n } else { -n }
    };
    // The tool's faces on the face's surface, facing against it, and that face of `b`.
    let mut target: Option<FaceId> = None;
    let mut contact: Vec<usize> = Vec::new();
    for (ti, tf) in tb.faces.iter().enumerate() {
        let ts = &tb.surfaces[tf.surface.ix()];
        if !matches!(ts, Surface::Cylinder { .. } | Surface::Sphere { .. } | Surface::Spline(_)) {
            continue;
        }
        // A point of the tool's face, and the face of `b` it lies on (of those on the same
        // surface: an earlier shape's islands lie there too).
        let p = tb.vertices[tb.edges[tb.coedges[tb.loops[tf.loops[0].ix()].coedges[0].ix()].edge.ix()].start.ix()].point;
        let on = |k: usize| {
            let s = &b.surfaces[b.faces[k].surface.ix()];
            same(s, ts) && point_on_face(s, &FacePoly::new(&crate::uvpoly::face_loops(b, FaceId(k as u32)), s), p, 1e-7)
        };
        let Some(fi) = (0..b.faces.len()).find(|&k| on(k)) else { continue };
        let f = FaceId(fi as u32);
        if target.is_some_and(|t| t != f) {
            return None;
        }
        // Facing against the face.
        if outward(&tb, FaceId(ti as u32), p).dot(outward(b, f, p)) > -1.0 + 1e-6 {
            continue;
        }
        target = Some(f);
        contact.push(ti);
    }
    let face = target?;
    let fc = b.faces[face.ix()].clone();
    let fs = b.surface_of(face).clone();
    // Where the tool reaches: radially (from the axis, or the centre) and along the axis.
    let mut pts: Vec<Vec3> = tb.vertices.iter().map(|v| v.point).collect();
    for e in &tb.edges {
        for k in 1..8 {
            pts.push(e.curve.eval(e.t0 + (e.t1 - e.t0) * k as f64 / 8.0));
        }
    }
    // (A free-form face: only faces on its own surface, or boxed clear of the tool, are
    // out of the way; `free` keeps the round-face tests below from applying.)
    let free = matches!(fs, Surface::Spline(_));
    let (axis, centre_only) = match &fs {
        Surface::Cylinder { frame, .. } => (*frame, false),
        Surface::Sphere { frame, .. } => (*frame, true),
        Surface::Spline(_) => (Frame::WORLD, false),
        _ => return None,
    };
    let radial = |p: Vec3| {
        let d = p - axis.origin;
        if centre_only { d.length() } else { (d - axis.z * d.dot(axis.z)).length() }
    };
    let (rlo, rhi) = pts.iter().map(|p| radial(*p)).fold((f64::INFINITY, f64::NEG_INFINITY), |(a, c), x| (a.min(x), c.max(x)));
    let (alo, ahi) = pts.iter().map(|p| (*p - axis.origin).dot(axis.z)).fold((f64::INFINITY, f64::NEG_INFINITY), |(a, c), x| (a.min(x), c.max(x)));
    const EPS: f64 = 1e-6;
    let boxes_meet = |lo: Vec3, hi: Vec3| lo.x < thi.x + EPS && hi.x > tlo.x - EPS && lo.y < thi.y + EPS && hi.y > tlo.y - EPS && lo.z < thi.z + EPS && hi.z > tlo.z - EPS;
    // Nothing else of `b` in the tool's way.
    for (gi, g) in b.faces.iter().enumerate() {
        if gi == face.ix() {
            continue;
        }
        // On the face's own surface (another piece of the ball, an earlier shape's islands): the
        // tool lies on this face only, whose edges are checked clear of it below.
        let clear = same(&b.surfaces[g.surface.ix()], &fs)
            || match &b.surfaces[g.surface.ix()] {
            _ if free => false,
            Surface::Cylinder { frame, radius } if !centre_only => {
                let d = frame.origin - axis.origin;
                frame.z.cross(axis.z).length() < 1e-12 && (d - axis.z * d.dot(axis.z)).length() < 1e-9 && (*radius < rlo - EPS || *radius > rhi + EPS)
            }
            Surface::Plane { frame } if !centre_only => frame.z.cross(axis.z).length() < 1e-12 && {
                let a = (frame.origin - axis.origin).dot(axis.z);
                a < alo - EPS || a > ahi + EPS
            },
            Surface::Sphere { frame, radius } if centre_only => frame.origin.distance(axis.origin) < 1e-9 && (*radius < rlo - EPS || *radius > rhi + EPS),
            _ => false,
        };
        if clear {
            continue;
        }
        match face_box(b, FaceId(gi as u32)) {
            Some((lo, hi)) if !boxes_meet(lo, hi) => {}
            _ => return None,
        }
    }
    // The face's own edges well clear of the tool.
    const CLEAR: f64 = 0.01;
    for &l in &fc.loops {
        for &c in &b.loops[l.ix()].coedges {
            let e = &b.edges[b.coedges[c.ix()].edge.ix()];
            for k in 0..=64 {
                let p = e.curve.eval(e.t0 + (e.t1 - e.t0) * k as f64 / 64.0);
                if p.x > tlo.x - CLEAR && p.x < thi.x + CLEAR && p.y > tlo.y - CLEAR && p.y < thi.y + CLEAR && p.z > tlo.z - CLEAR && p.z < thi.z + CLEAR {
                    // A whole cylinder's seam in the way: turned to the far side and tried again.
                    if let Some(all) = may_move_seam
                        && !centre_only
                        && !free
                    {
                        let moved = move_seam(b, face, clear_angle(&axis, all))?;
                        return imprint_wrapped_in(&moved, tool, cut, None);
                    }
                    return None;
                }
            }
        }
    }
    // And the tool on the face, not off it.
    let fp = FacePoly::new(&crate::uvpoly::face_loops(b, face), &fs);
    for &ti in &contact {
        let tf = &tb.faces[ti];
        for &l in &tf.loops {
            let c = tb.loops[l.ix()].coedges[0];
            let p = tb.vertices[tb.edges[tb.coedges[c.ix()].edge.ix()].start.ix()].point;
            if !point_on_face(&fs, &fp, p, 1e-7) {
                return None;
            }
        }
    }
    // Where the face's parameters run (u from here round), so new loops sit in that period.
    let u0 = crate::uvpoly::face_loops(b, face).iter().flat_map(crate::uvpoly::sample_loop).map(|uv| uv.x).fold(f64::INFINITY, f64::min);
    let u0 = if u0.is_finite() { u0 } else { 0.0 };

    let mut out = b.clone();
    let mut tb = tb;
    for f in &mut tb.faces {
        f.merged.clear();
    }
    let (nshells, nf0) = (out.shells.len(), out.faces.len());
    append(&mut out, &tb);
    let mut dead = Vec::new();
    for ti in 0..tb.faces.len() {
        let fi = nf0 + ti;
        let id = FaceId(fi as u32);
        out.faces[fi].shell = fc.shell;
        if !contact.contains(&ti) {
            out.shells[fc.shell.ix()].faces.push(id);
            continue;
        }
        let loops = std::mem::take(&mut out.faces[fi].loops);
        for (k, l) in loops.into_iter().enumerate() {
            let owner = if k == 0 {
                out.faces[face.ix()].loops.push(l);
                face
            } else {
                let mut island = fc.clone();
                island.loops = vec![l];
                out.faces.push(island);
                let nid = FaceId(out.faces.len() as u32 - 1);
                out.shells[fc.shell.ix()].faces.push(nid);
                nid
            };
            out.loops[l.ix()].face = owner;
            // Pcurves on the face's surface, joined up round the loop in one period.
            let mut prev: Option<Vec2> = None;
            for c in out.loops[l.ix()].coedges.clone() {
                let e = &out.edges[out.coedges[c.ix()].edge.ix()];
                let pc = projected(&e.curve, e.t0, e.t1, &fs, None, &|_| None);
                out.coedges[c.ix()].pcurve = pc;
                let (from, to) = out.coedge_range(c);
                let pc = &out.coedges[c.ix()].pcurve;
                let start = pc.eval(from);
                let du = match prev {
                    Some(pv) => ((pv.x - start.x) / TAU).round() * TAU,
                    None => {
                        let shift = ((start.x - u0) / TAU).floor() * TAU;
                        -shift
                    }
                };
                let pc = if fs.u_period().is_some() && du != 0.0 { pc.shifted(du, 0.0) } else { pc.clone() };
                prev = Some(pc.eval(to));
                out.coedges[c.ix()].pcurve = pc;
            }
        }
        dead.push(id);
    }
    out.shells.truncate(nshells);
    drop_faces(&mut out, &dead);
    crate::check::check(&out).is_valid().then_some(out)
}

fn fold_error(p: Vec3) -> KernelError {
    KernelError::new(format!("the deformation folds the part over itself near ({:.1}, {:.1}, {:.1})", p.x, p.y, p.z)).place(p).kind(crate::FaultKind::Folds).hint("make it gentler: a larger bend radius, a smaller pinch")
}

/// Points spread over a body: its vertices and a few along each edge.
fn body_samples(b: &Body) -> Vec<Vec3> {
    let mut out: Vec<Vec3> = b.vertices.iter().map(|v| v.point).collect();
    for e in &b.edges {
        for k in 1..8 {
            out.push(e.curve.eval(e.t0 + (e.t1 - e.t0) * k as f64 / 8.0));
        }
    }
    for f in 0..b.faces.len() {
        let s = b.surface_of(FaceId(f as u32));
        if !s.ruled_in_v() {
            let loops = face_loops(b, FaceId(f as u32));
            let uvs: Vec<Vec2> = loops.iter().flat_map(sample_loop).collect();
            if let Some((lo, hi)) = uv_box(&uvs) {
                let cache = contain_cache(&loops);
                for i in 0..=6 {
                    for j in 0..=6 {
                        let uv = v2(lo.x + (hi.x - lo.x) * i as f64 / 6.0, lo.y + (hi.y - lo.y) * j as f64 / 6.0);
                        if loops_contain_cached(&loops, &cache, uv) != Some(false) {
                            out.push(s.eval(uv.x, uv.y));
                        }
                    }
                }
            }
        }
    }
    out
}

fn uv_box(uvs: &[Vec2]) -> Option<(Vec2, Vec2)> {
    if uvs.is_empty() {
        return None;
    }
    let mut lo = uvs[0];
    let mut hi = uvs[0];
    for p in uvs {
        lo = v2(lo.x.min(p.x), lo.y.min(p.y));
        hi = v2(hi.x.max(p.x), hi.y.max(p.y));
    }
    Some((lo, hi))
}

/// det of the map's Jacobian at p (by central differences).
fn stretch(w: &dyn Warp, zone: usize, p: Vec3, scale: f64) -> f64 {
    let h = 1e-5 * scale;
    let d = |e: Vec3| (w.map(zone, p + e * h) - w.map(zone, p - e * h)) * (0.5 / h);
    let (a, b, c) = (d(Vec3::X), d(Vec3::Y), d(Vec3::Z));
    a.dot(b.cross(c))
}

/// The rigid motion taking every p to its q, if there is one.
fn rigid_fit(pts: &[(Vec3, Vec3)], tol: f64) -> Option<Frame> {
    let (fa, fb) = frames_of(pts)?;
    let t = Frame {
        origin: fb.to_world(fa.to_local(Vec3::ZERO)),
        x: fb.dir_to_world(fa.dir_to_local(Vec3::X)),
        y: fb.dir_to_world(fa.dir_to_local(Vec3::Y)),
        z: fb.dir_to_world(fa.dir_to_local(Vec3::Z)),
    };
    pts.iter().all(|(p, q)| t.to_world(*p).distance(*q) <= tol).then_some(t)
}

/// Frames on three well-spread points of the p's and on their q's.
fn frames_of(pts: &[(Vec3, Vec3)]) -> Option<(Frame, Frame)> {
    let a = 0;
    let b = (1..pts.len()).max_by(|&i, &j| pts[i].0.distance(pts[a].0).total_cmp(&pts[j].0.distance(pts[a].0)))?;
    let ab = pts[b].0 - pts[a].0;
    let c = (1..pts.len()).max_by(|&i, &j| ab.cross(pts[i].0 - pts[a].0).length().total_cmp(&ab.cross(pts[j].0 - pts[a].0).length()))?;
    let na = ab.cross(pts[c].0 - pts[a].0);
    let nb = (pts[b].1 - pts[a].1).cross(pts[c].1 - pts[a].1);
    if na.length() < 1e-9 * ab.length().powi(2).max(1e-30) || nb.length() < 1e-12 {
        return None;
    }
    Some((Frame::new(pts[a].0, na, ab), Frame::new(pts[a].1, nb, pts[b].1 - pts[a].1)))
}

/// The plane all the q's lie on, its normal the way the map takes the old plane's.
fn plane_through(pts: &[(Vec3, Vec3)], tol: f64) -> Option<Frame> {
    let (_, fb) = frames_of(pts)?;
    pts.iter().all(|(_, q)| (*q - fb.origin).dot(fb.z).abs() <= tol).then_some(fb)
}

fn on_surface(s: &Surface, q: Vec3, tol: f64) -> bool {
    let uv = s.project(q);
    s.eval(uv.x, uv.y).distance(q) <= tol
}

/// A straight edge's image, if it is a straight line run at unit speed.
fn image_line(ts: &[f64], map: &dyn Fn(f64) -> Vec3, tol: f64) -> Option<Curve> {
    let (ta, tb) = (ts[0], ts[ts.len() - 1]);
    let (qa, qb) = (map(ta), map(tb));
    let dir = (qb - qa) * (1.0 / (tb - ta));
    if (dir.length() - 1.0).abs() > 1e-9 {
        return None;
    }
    let origin = qa - dir * ta;
    ts.iter().all(|&t| (origin + dir * t).distance(map(t)) <= tol).then(|| Curve::Line { origin, dir: dir.normalized() })
}

/// A circle's image, if it is a circle of the same radius run at the same rate.
fn image_circle(ts: &[f64], map: &dyn Fn(f64) -> Vec3, r: f64, tol: f64) -> Option<Curve> {
    // q(t) = c + X cos t + Y sin t: linear in (c, X, Y); solved from three samples.
    let n = ts.len();
    let (t1, t2, t3) = (ts[0], ts[n / 3], ts[2 * n / 3]);
    let m = [[1.0, t1.dcos(), t1.dsin()], [1.0, t2.dcos(), t2.dsin()], [1.0, t3.dcos(), t3.dsin()]];
    let (q1, q2, q3) = (map(t1), map(t2), map(t3));
    let solve = |b: [f64; 3]| -> Option<[f64; 3]> {
        let det = |m: &[[f64; 3]; 3]| m[0][0] * (m[1][1] * m[2][2] - m[1][2] * m[2][1]) - m[0][1] * (m[1][0] * m[2][2] - m[1][2] * m[2][0]) + m[0][2] * (m[1][0] * m[2][1] - m[1][1] * m[2][0]);
        let d = det(&m);
        if d.abs() < 1e-9 {
            return None;
        }
        let mut out = [0.0; 3];
        for k in 0..3 {
            let mut mk = m;
            for r in 0..3 {
                mk[r][k] = b[r];
            }
            out[k] = det(&mk) / d;
        }
        Some(out)
    };
    let sx = solve([q1.x, q2.x, q3.x])?;
    let sy = solve([q1.y, q2.y, q3.y])?;
    let sz = solve([q1.z, q2.z, q3.z])?;
    let c = v3(sx[0], sy[0], sz[0]);
    let x = v3(sx[1], sy[1], sz[1]);
    let y = v3(sx[2], sy[2], sz[2]);
    if (x.length() - r).abs() > 1e-9 * r.max(1.0) || (y.length() - r).abs() > 1e-9 * r.max(1.0) || x.dot(y).abs() > 1e-9 * r * r {
        return None;
    }
    let frame = Frame { origin: c, x: x.normalized(), y: y.normalized(), z: x.cross(y).normalized() };
    let curve = Curve::Circle { frame, radius: r };
    ts.iter().all(|&t| curve.eval(t).distance(map(t)) <= tol).then_some(curve)
}

/// Whether to fit a periodic surface all the way round in u and v.
fn closed_dirs(s: &Surface, lo: Vec2, hi: Vec2) -> (bool, bool) {
    match s {
        Surface::Spline(sp) => (sp.closed_u, sp.closed_v),
        _ => (s.u_period().is_some() && hi.x - lo.x > PI, s.v_period().is_some() && hi.y - lo.y > PI),
    }
}

/// The window to fit in an open direction: the faces' range with room to spare, not past a
/// cone's apex or a sphere's poles.
fn open_window(s: &Surface, u: bool, a: f64, b: f64) -> (f64, f64) {
    let m = 0.02 * (b - a) + 1e-3;
    let (mut lo, mut hi) = (a - m, b + m);
    match *s {
        Surface::Sphere { .. } if !u => {
            lo = lo.max(-FRAC_PI_2);
            hi = hi.min(FRAC_PI_2);
        }
        Surface::Cone { radius, half_angle, .. } if !u => {
            let t = half_angle.dtan();
            if t.abs() > 1e-12 {
                let apex = -radius / t;
                if apex <= a { lo = lo.max(apex) } else if apex >= b { hi = hi.min(apex) }
            }
        }
        Surface::Spline(ref sp) => {
            let (d0, d1) = if u { sp.domain_u() } else { sp.domain_v() };
            lo = lo.max(d0.min(a));
            hi = hi.min(d1.max(b));
        }
        _ => {}
    }
    (lo, hi)
}

/// A pcurve for `c` on `s`, made by projecting points of the curve (a track of them, unwrapped
/// round periodic surfaces, starting next to `anchor` where given). `seed(t)` is a good guess
/// of (u, v) at t, if there is one.
fn projected(c: &Curve, t0: f64, t1: f64, s: &Surface, anchor: Option<Vec2>, seed: &dyn Fn(f64) -> Option<Vec2>) -> PCurve {
    let n = match c {
        Curve::Spline(sc) => (sc.spans().len() * 4).clamp(16, 400),
        _ => 64,
    };
    let mut uv: Vec<Vec2> = Vec::with_capacity(n + 1);
    let mut prev: Option<Vec2> = anchor;
    for k in 0..=n {
        let t = t0 + (t1 - t0) * k as f64 / n as f64;
        let p = c.eval(t);
        let mut q = match (s, seed(t).or(prev)) {
            (Surface::Spline(sp), Some(g)) => {
                let (u, v) = sp.newton_project(p, g.x, g.y);
                if sp.eval(u, v).distance(p) <= 1e-5 { v2(u, v) } else { s.project(p) }
            }
            _ => s.project(p),
        };
        if let Some(pv) = prev {
            if s.u_period().is_some() {
                q.x += ((pv.x - q.x) / TAU).round() * TAU;
            }
            if s.v_period().is_some() {
                q.y += ((pv.y - q.y) / TAU).round() * TAU;
            }
        }
        uv.push(q);
        prev = Some(q);
    }
    // At a cone's apex or a sphere's pole every u is the same point: where the curve comes in.
    for (k, a, z) in [(0, 1, 2), (n, n - 1, n - 2)] {
        if s.at_tip(uv[k]) {
            uv[k].x = 2.0 * uv[a].x - uv[z].x;
        }
    }
    let tm = (t0 + t1) / 2.0;
    let uv_c = uv[n / 2];
    PCurve::OnSurface { curve: c.clone(), surf: s.clone(), t_c: tm, uv_c, slope: 0.0, vslope: 0.0, track: Some(Arc::new(Track { t0, t1, uv })) }
}

// ---------------------------------------------------------------------------------------
// Fitting in given parameters: quintic B-splines through samples of the exact image, the
// samples refined where a test between them is off. Degree 5 converges as h^6, so a face
// needs few pieces even at 2e-7 mm (a cubic would need about four times as many each way).

const DEG: usize = 5;

/// Knots for interpolating at `x` (clamped, interior knots averaged over the sites, so the
/// collocation matrix is well conditioned).
fn interp_knots(x: &[f64]) -> Vec<f64> {
    let m = x.len();
    let mut k = vec![x[0]; DEG + 1];
    for j in 1..m - DEG {
        k.push(x[j..j + DEG].iter().sum::<f64>() / DEG as f64);
    }
    k.extend(std::iter::repeat_n(x[m - 1], DEG + 1));
    k
}

/// Basis values of degree `DEG` at t: (first index, values).
fn basis(knots: &[f64], n: usize, t: f64) -> (usize, [f64; DEG + 1]) {
    let span = ploceus_geom::nurbs::find_span(DEG, knots, n, t);
    let d = ploceus_geom::nurbs::ders_basis(span, t, DEG, 0, knots);
    let mut out = [0.0; DEG + 1];
    out.copy_from_slice(&d[0][..DEG + 1]);
    (span - DEG, out)
}

/// The inverse of the collocation matrix N_k(x_i).
fn collocation_inverse(x: &[f64], knots: &[f64]) -> Vec<Vec<f64>> {
    let m = x.len();
    let mut a = vec![vec![0.0; m]; m];
    for (i, &t) in x.iter().enumerate() {
        let (f, b) = basis(knots, m, t);
        for (j, v) in b.iter().enumerate() {
            a[i][f + j] = *v;
        }
    }
    // Gauss-Jordan with partial pivoting.
    let mut inv: Vec<Vec<f64>> = (0..m).map(|i| (0..m).map(|j| if i == j { 1.0 } else { 0.0 }).collect()).collect();
    for c in 0..m {
        let piv = (c..m).max_by(|&i, &j| a[i][c].abs().total_cmp(&a[j][c].abs())).unwrap();
        a.swap(c, piv);
        inv.swap(c, piv);
        let d = a[c][c];
        if d.abs() < 1e-300 {
            continue;
        }
        for j in 0..m {
            a[c][j] /= d;
            inv[c][j] /= d;
        }
        for r in 0..m {
            if r != c && a[r][c] != 0.0 {
                let f = a[r][c];
                for j in 0..m {
                    a[r][j] -= f * a[c][j];
                    inv[r][j] -= f * inv[c][j];
                }
            }
        }
    }
    inv
}

fn apply_inv(inv: &[Vec<f64>], q: &[Vec3]) -> Vec<Vec3> {
    inv.iter().map(|row| row.iter().zip(q).fold(Vec3::ZERO, |acc, (w, p)| acc + *p * *w)).collect()
}

/// Interpolation at sites, in pieces between the given breaks (where the map may be only
/// C1, as at a spline's knots): each piece clamped, joined with a knot of multiplicity
/// `DEG`, so the result is C0 there and as smooth as the map inside each piece.
struct Interp {
    knots: Vec<f64>,
    /// Per piece: its first site's index and the inverse of its collocation matrix.
    pieces: Vec<(usize, Vec<Vec<f64>>)>,
    m: usize,
}

impl Interp {
    fn new(x: &[f64], breaks: &[f64]) -> Interp {
        let mut cuts = vec![0];
        for (i, t) in x.iter().enumerate().take(x.len() - 1).skip(1) {
            if breaks.iter().any(|b| (b - t).abs() < 1e-12) {
                cuts.push(i);
            }
        }
        cuts.push(x.len() - 1);
        let mut knots: Vec<f64> = Vec::new();
        let mut pieces = Vec::new();
        for w in cuts.windows(2) {
            let seg = &x[w[0]..=w[1]];
            let k = interp_knots(seg);
            if knots.is_empty() {
                knots.extend_from_slice(&k[..k.len() - 1]);
            } else {
                knots.extend_from_slice(&k[DEG + 1..k.len() - 1]);
            }
            pieces.push((w[0], collocation_inverse(seg, &k)));
        }
        knots.push(x[x.len() - 1]);
        Interp { knots, pieces, m: x.len() }
    }

    /// Control points from values at the sites (one per site).
    fn solve(&self, q: &[Vec3]) -> Vec<Vec3> {
        let mut out = vec![Vec3::ZERO; self.m];
        for (first, inv) in &self.pieces {
            let c = apply_inv(inv, &q[*first..*first + inv.len()]);
            out[*first..*first + c.len()].copy_from_slice(&c);
        }
        out
    }
}

/// Sites to start from: `per` intervals in each piece between the breaks.
fn start_sites_with(a: f64, b: f64, breaks: &[f64], per: usize) -> Vec<f64> {
    let mut ends: Vec<f64> = vec![a];
    ends.extend(breaks.iter().copied().filter(|t| *t > a + 1e-9 && *t < b - 1e-9));
    ends.push(b);
    let mut out = vec![a];
    for w in ends.windows(2) {
        for k in 1..=per {
            out.push(w[0] + (w[1] - w[0]) * k as f64 / per as f64);
        }
    }
    out
}

/// Sites split where they were found off: mid points of the marked intervals.
fn refine(x: &[f64], bad: &[bool]) -> Vec<f64> {
    let mut out = Vec::with_capacity(2 * x.len());
    for i in 0..x.len() - 1 {
        out.push(x[i]);
        if bad[i] {
            out.push(0.5 * (x[i] + x[i + 1]));
        }
    }
    out.push(x[x.len() - 1]);
    out
}

fn start_sites(a: f64, b: f64, n: usize) -> Vec<f64> {
    (0..=n).map(|k| a + (b - a) * k as f64 / n as f64).collect()
}

/// Fit `f` over [t0, t1] in its own parameter, through `start` and `end`. Returns the curve
/// and the largest error found between the samples.
pub fn fit_curve_in(f: &dyn Fn(f64) -> Vec3, t0: f64, t1: f64, breaks: &[f64], start: Vec3, end: Vec3, tol: f64) -> (SplineCurve, f64) {
    const MAX: usize = 1025;
    let mut ts = if breaks.is_empty() { start_sites(t0, t1, 8) } else { start_sites_with(t0, t1, breaks, DEG) };
    loop {
        let m = ts.len();
        let mut q: Vec<Vec3> = ts.iter().map(|&t| f(t)).collect();
        q[0] = start;
        q[m - 1] = end;
        let ip = Interp::new(&ts, breaks);
        let ctrl = ip.solve(&q);
        let knots = ip.knots;
        let eval = |t: f64| {
            let (f0, b) = basis(&knots, m, t);
            b.iter().enumerate().fold(Vec3::ZERO, |acc, (j, w)| acc + ctrl[f0 + j] * *w)
        };
        let mut bad = vec![false; m - 1];
        let mut err: f64 = 0.0;
        for i in 0..m - 1 {
            for s in [0.25, 0.5, 0.75] {
                let t = ts[i] + (ts[i + 1] - ts[i]) * s;
                let e = eval(t).distance(f(t));
                err = err.max(e);
                bad[i] |= e > tol;
            }
        }
        if !bad.iter().any(|&b| b) || m >= MAX {
            return (SplineCurve::new(DEG, knots, ctrl, Vec::new(), false, tol.max(err)), err);
        }
        ts = refine(&ts, &bad);
    }
}

/// Fit `f` over [u0, u1] x [v0, v1] in its own parameters by a quintic tensor-product
/// spline through samples. Returns the surface and the largest error found.
pub fn fit_surface(f: &dyn Fn(f64, f64) -> Vec3, (u0, u1): (f64, f64), (v0, v1): (f64, f64), closed_u: bool, closed_v: bool, (bu, bv): (&[f64], &[f64]), tol: f64) -> (SplineSurface, f64) {
    let mut us = if bu.is_empty() { start_sites(u0, u1, if closed_u { 12 } else { 6 }) } else { start_sites_with(u0, u1, bu, DEG) };
    let mut vs = if bv.is_empty() { start_sites(v0, v1, if closed_v { 12 } else { 6 }) } else { start_sites_with(v0, v1, bv, DEG) };
    // Sites allowed each way: room to refine every piece a few times.
    let (max_u, max_v) = (129 + 4 * us.len(), 129 + 4 * vs.len());
    loop {
        let (m, n) = (us.len(), vs.len());
        let q: Vec<Vec<Vec3>> = us.iter().map(|&u| vs.iter().map(|&v| f(u, v)).collect()).collect();
        let (iu, iv) = (Interp::new(&us, bu), Interp::new(&vs, bv));
        // Along u for each v site, then along v for each u control.
        let cols: Vec<Vec<Vec3>> = (0..n).map(|j| iu.solve(&q.iter().map(|r| r[j]).collect::<Vec<_>>())).collect();
        let ctrl: Vec<Vec<Vec3>> = (0..m).map(|i| iv.solve(&cols.iter().map(|c| c[i]).collect::<Vec<_>>())).collect();
        let (ku, kv) = (&iu.knots, &iv.knots);
        let eval = |u: f64, v: f64| {
            let (fu, wus) = basis(ku, m, u);
            let (fv, wvs) = basis(kv, n, v);
            let mut acc = Vec3::ZERO;
            for (a, wu) in wus.iter().enumerate() {
                let row = &ctrl[fu + a];
                for (c, wv) in wvs.iter().enumerate() {
                    acc += row[fv + c] * (wu * wv);
                }
            }
            acc
        };
        let mut bad_u = vec![false; m - 1];
        let mut bad_v = vec![false; n - 1];
        let mut err: f64 = 0.0;
        for i in 0..m - 1 {
            for j in 0..n - 1 {
                let du = us[i + 1] - us[i];
                let dv = vs[j + 1] - vs[j];
                // Errors along u (on the sites' lines), along v, and inside: an inside error
                // goes to the direction whose lines are off too (both if neither is).
                let e = |s: f64, t: f64| {
                    let (u, v) = (us[i] + du * s, vs[j] + dv * t);
                    eval(u, v).distance(f(u, v))
                };
                let eu = e(0.5, 0.0);
                let ev = e(0.0, 0.5);
                let ec = e(0.5, 0.5).max(e(0.25, 0.75)).max(e(0.75, 0.25));
                err = err.max(eu).max(ev).max(ec);
                bad_u[i] |= eu > tol;
                bad_v[j] |= ev > tol;
                if ec > tol {
                    let (gu, gv) = (eu > tol / 8.0, ev > tol / 8.0);
                    bad_u[i] |= gu || !gv;
                    bad_v[j] |= gv || !gu;
                }
            }
        }
        // The last row and column of sites lie on the window's far edges.
        for j in 0..n - 1 {
            let v = 0.5 * (vs[j] + vs[j + 1]);
            let e = eval(us[m - 1], v).distance(f(us[m - 1], v));
            err = err.max(e);
            bad_v[j] |= e > tol;
        }
        for i in 0..m - 1 {
            let u = 0.5 * (us[i] + us[i + 1]);
            let e = eval(u, vs[n - 1]).distance(f(u, vs[n - 1]));
            err = err.max(e);
            bad_u[i] |= e > tol;
        }
        let grow_u = bad_u.iter().any(|&b| b) && m < max_u;
        let grow_v = bad_v.iter().any(|&b| b) && n < max_v;
        if !grow_u && !grow_v {
            let flat: Vec<Vec3> = ctrl.into_iter().flatten().collect();
            let sp = SplineSurface::new(DEG, DEG, iu.knots, iv.knots, m, n, flat, Vec::new(), closed_u, closed_v, tol.max(err));
            return (sp, err);
        }
        if grow_u {
            us = refine(&us, &bad_u);
        }
        if grow_v {
            vs = refine(&vs, &bad_v);
        }
    }
}

// ---------------------------------------------------------------------------------------
// The maps the language offers.

/// Bend: material from `from` along `along` curls toward `toward` round a circle of radius
/// `radius` (measured to `neutral`, the layer that keeps its length) through `angle`; past
/// the bend it carries on straight, turned by the angle.
#[derive(Clone, Copy, Debug)]
pub struct Bend {
    pub along: Vec3,
    pub toward: Vec3,
    /// A point on the neutral layer where the bend starts.
    pub start: Vec3,
    pub radius: f64,
    pub angle: f64,
}

impl Bend {
    fn axis(&self) -> Vec3 {
        self.along.cross(self.toward).normalized()
    }
    fn len(&self) -> f64 {
        self.radius * self.angle
    }
    /// The centre of the bend's circle, on the neutral layer's side `toward`.
    fn centre(&self) -> Vec3 {
        self.start + self.toward * self.radius
    }
    fn rotate(&self, v: Vec3, a: f64) -> Vec3 {
        let k = self.axis();
        // Rotation about k = along x toward: positive angles turn `along` toward `toward`.
        v * a.dcos() + k.cross(v) * a.dsin() + k * (k.dot(v) * (1.0 - a.dcos()))
    }
}

impl Warp for Bend {
    fn zone(&self, p: Vec3) -> usize {
        let s = (p - self.start).dot(self.along);
        if s <= 0.0 { 0 } else if s < self.len() { 1 } else { 2 }
    }
    fn cuts(&self) -> Vec<(Vec3, Vec3)> {
        vec![(self.start, self.along), (self.start + self.along * self.len(), self.along)]
    }
    fn map(&self, zone: usize, p: Vec3) -> Vec3 {
        let d = p - self.start;
        let s = d.dot(self.along);
        let n = d.dot(self.toward);
        let a = d.dot(self.axis());
        let k = self.axis();
        match zone {
            0 => p,
            1 => {
                let phi = s / self.radius;
                let c = self.centre();
                // The neutral layer runs round the circle; layers toward the centre get shorter.
                let radial = self.rotate(-self.toward, phi);
                c + radial * (self.radius - n) + k * a
            }
            _ => {
                let end = self.len();
                let phi = self.angle;
                let c = self.centre();
                let radial = self.rotate(-self.toward, phi);
                let tangent = self.rotate(self.along, phi);
                c + radial * (self.radius - n) + k * a + tangent * (s - end)
            }
        }
    }
    fn image_hint(&self, zone: usize, s: &Surface) -> Option<Surface> {
        if zone != 1 {
            return None;
        }
        // A plane square to `toward` (a layer) curls into a cylinder round the bend's axis.
        if let Surface::Plane { frame } = s
            && frame.z.cross(self.toward).length() < 1e-12
        {
            let n = (frame.origin - self.start).dot(self.toward);
            let r = self.radius - n;
            if r <= 0.0 {
                return None;
            }
            let c = self.centre();
            return Some(Surface::Cylinder { frame: Frame::new(c, self.axis(), -self.toward), radius: r });
        }
        None
    }
}

/// Twist about the line through `centre` along `along`: by `angle` over [s0, s1] (measured
/// along it from `centre`), evenly; before s0 nothing turns, past s1 everything is turned by
/// the whole angle. Counter-clockwise looking back down `along`.
#[derive(Clone, Copy, Debug)]
pub struct Twist {
    pub centre: Vec3,
    pub along: Vec3,
    pub s0: f64,
    pub s1: f64,
    pub angle: f64,
}

impl Twist {
    fn turn_at(&self, zone: usize, s: f64) -> f64 {
        match zone {
            0 => 0.0,
            1 => self.angle * (s - self.s0) / (self.s1 - self.s0),
            _ => self.angle,
        }
    }
}

impl Warp for Twist {
    fn zone(&self, p: Vec3) -> usize {
        let s = (p - self.centre).dot(self.along);
        if s <= self.s0 { 0 } else if s < self.s1 { 1 } else { 2 }
    }
    fn cuts(&self) -> Vec<(Vec3, Vec3)> {
        vec![(self.centre + self.along * self.s0, self.along), (self.centre + self.along * self.s1, self.along)]
    }
    fn map(&self, zone: usize, p: Vec3) -> Vec3 {
        let d = p - self.centre;
        let s = d.dot(self.along);
        let a = self.turn_at(zone, s);
        let k = self.along;
        self.centre + d * a.dcos() + k.cross(d) * a.dsin() + k * (k.dot(d) * (1.0 - a.dcos()))
    }
    fn image_hint(&self, zone: usize, s: &Surface) -> Option<Surface> {
        // A cylinder or cone round the twist's axis turns into itself.
        if zone != 1 {
            return None;
        }
        match s {
            Surface::Cylinder { frame, .. } | Surface::Cone { frame, .. } | Surface::Sphere { frame, .. } if frame.z.cross(self.along).length() < 1e-12 && (frame.origin - self.centre).cross(self.along).length() < 1e-9 => Some(s.clone()),
            _ => None,
        }
    }
}

/// Scaled about `frame`'s origin: by `x` and `y` along its x and y axes (a ball into an
/// ellipsoid). Lengths along its z stay.
#[derive(Clone, Copy, Debug)]
pub struct Stretch {
    pub frame: Frame,
    pub x: f64,
    pub y: f64,
}

impl Warp for Stretch {
    fn map(&self, _zone: usize, p: Vec3) -> Vec3 {
        let q = self.frame.to_local(p);
        self.frame.to_world(v3(q.x * self.x, q.y * self.y, q.z))
    }
}

/// Swell (amount > 0) or pinch (amount < 0) the body about the line through `centre` along
/// `along`: over [s0, s1] each cross-section is scaled about that line so its points at
/// `reach` from it move out by `amount`, most at the middle and smoothly less to nothing at
/// the ends (a sine-squared bump).
#[derive(Clone, Copy, Debug)]
pub struct Bulge {
    pub centre: Vec3,
    pub along: Vec3,
    pub s0: f64,
    pub s1: f64,
    pub amount: f64,
    pub reach: f64,
}

impl Bulge {
    pub fn factor(&self, s: f64) -> f64 {
        let x = ((s - self.s0) / (self.s1 - self.s0)).clamp(0.0, 1.0);
        1.0 + self.amount / self.reach * (PI * x).dsin().powi(2)
    }
}

impl Warp for Bulge {
    fn zone(&self, p: Vec3) -> usize {
        let s = (p - self.centre).dot(self.along);
        if s <= self.s0 { 0 } else if s < self.s1 { 1 } else { 2 }
    }
    fn cuts(&self) -> Vec<(Vec3, Vec3)> {
        vec![(self.centre + self.along * self.s0, self.along), (self.centre + self.along * self.s1, self.along)]
    }
    fn map(&self, zone: usize, p: Vec3) -> Vec3 {
        if zone != 1 {
            return p;
        }
        let d = p - self.centre;
        let s = d.dot(self.along);
        let x = (s - self.s0) / (self.s1 - self.s0);
        let k = 1.0 + self.amount / self.reach * (PI * x).dsin().powi(2);
        let axial = self.along * s;
        self.centre + axial + (d - axial) * k
    }
}

/// A flat pattern wrapped onto a curved face: (x, y) along the face from the placement point
/// and z out of it, kept as lengths where the surface allows (cylinders and cones unroll
/// exactly; a sphere keeps distances from the placement point; other faces are projected).
#[derive(Clone, Debug)]
pub enum Wrap {
    /// `frame` is the placement (z out of the face); the cylinder's axis and radius.
    Cylinder { frame: Frame, axis: Frame, radius: f64 },
    /// A cone: its axis (apex at origin + z * apex_h), the slope dr/dh, the radius at h = 0.
    Cone { frame: Frame, axis: Frame, radius: f64, slope: f64 },
    Sphere { frame: Frame, centre: Vec3, radius: f64 },
    /// Straight down the placement's -z onto the surface, then out along its normal.
    Project { frame: Frame, surface: Surface, sense: bool },
    /// As `Project`, with lengths kept out from the placement point: a point `r` from it in
    /// the tangent plane is first moved out to tan(k r) / k, k the face's normal curvature
    /// that way (`ii`: the second fundamental form in the frame's x, y as [xx, xy, yy]), so
    /// it lands `r` along the face. Exact round a cylinder or ball; to second order on any
    /// smooth face (`Wrap::chart` works the curvature out).
    ///
    /// `round`: the axis of a surface of revolution (a revolved spline). Then only the part of
    /// a point's offset along the meridian is charted so; the part round the face turns it
    /// round the axis by (that length) / (the placement's radius), as text is rolled round a
    /// cylinder: the face's own symmetry carries it, however far round it goes.
    /// `scale`: the shape's offsets from the placement point in the face are scaled by this
    /// first (1 for as drawn; less to try the same shape smaller).
    Chart { frame: Frame, surface: Surface, sense: bool, ii: [f64; 3], round: Option<Frame>, scale: f64 },
}

impl Wrap {
    /// A `Chart` for placement `frame` (on the surface, z out of the face) on `surface`.
    pub fn chart(frame: Frame, surface: Surface, sense: bool) -> Wrap {
        let n_at = |p: Vec3| {
            let uv = surface.project(p);
            let n = surface.normal(uv.x, uv.y);
            if n.dot(frame.z) < 0.0 { -n } else { n }
        };
        let h = 0.05;
        // The normal's turn along x and y: dn = -S d, S the shape operator (positive bending
        // away from the normal, as on the outside of a ball).
        let dx = (n_at(frame.origin + frame.x * h) - n_at(frame.origin - frame.x * h)) * (0.5 / h);
        let dy = (n_at(frame.origin + frame.y * h) - n_at(frame.origin - frame.y * h)) * (0.5 / h);
        let ii = [dx.dot(frame.x), 0.5 * (dx.dot(frame.y) + dy.dot(frame.x)), dy.dot(frame.y)];
        Wrap::Chart { frame, surface, sense, ii, round: None, scale: 1.0 }
    }

    /// The same `Chart` on a surface of revolution about `axis` (see `Chart`'s `round`).
    pub fn round_about(self, axis: Frame) -> Wrap {
        match self {
            Wrap::Chart { frame, surface, sense, ii, scale, .. } => Wrap::Chart { frame, surface, sense, ii, round: Some(axis), scale },
            w => w,
        }
    }

    /// The same `Chart` with the shape's offsets in the face scaled by `k`.
    pub fn scaled(self, k: f64) -> Wrap {
        match self {
            Wrap::Chart { frame, surface, sense, ii, round, .. } => Wrap::Chart { frame, surface, sense, ii, round, scale: k },
            w => w,
        }
    }

    /// How far the chart carries a point with offset `d` (in the placement's tangent plane)
    /// along the face before the face's bend matters: all of it, or on a surface of
    /// revolution only its part along the meridian (the rest goes round the axis). Scaled.
    pub fn charted_reach(&self, d: Vec3) -> f64 {
        match *self {
            Wrap::Chart { frame, round: Some(axis), scale, .. } => {
                let around = around_of(&axis, frame.origin);
                let d = d - frame.z * d.dot(frame.z);
                (d - around * d.dot(around)).length() * scale
            }
            Wrap::Chart { frame, scale, .. } => (d - frame.z * d.dot(frame.z)).length() * scale,
            _ => (d - self.frame().z * d.dot(self.frame().z)).length(),
        }
    }

    /// The largest normal curvature (1/mm) of a `Chart`'s face at its placement; 0 for others.
    pub fn max_curvature(&self) -> f64 {
        match *self {
            Wrap::Chart { frame, ii: [a, b, c], round: Some(axis), .. } => {
                // Along the meridian only.
                let m = frame.z.cross(around_of(&axis, frame.origin));
                let (mx, my) = (m.dot(frame.x), m.dot(frame.y));
                (a * mx * mx + 2.0 * b * mx * my + c * my * my).abs()
            }
            Wrap::Chart { ii: [a, b, c], .. } => {
                let m = 0.5 * (a + c);
                let r = (0.25 * (a - c) * (a - c) + b * b).sqrt();
                (m + r).abs().max((m - r).abs())
            }
            _ => 0.0,
        }
    }
}

/// The unit direction round `axis` at `p` (counter-clockwise about its z).
fn around_of(axis: &Frame, p: Vec3) -> Vec3 {
    let o = p - axis.origin;
    let radial = (o - axis.z * o.dot(axis.z)).normalized();
    axis.z.cross(radial)
}

impl Wrap {
    fn frame(&self) -> &Frame {
        match self {
            Wrap::Cylinder { frame, .. } | Wrap::Cone { frame, .. } | Wrap::Sphere { frame, .. } | Wrap::Project { frame, .. } | Wrap::Chart { frame, .. } => frame,
        }
    }
}

impl Warp for Wrap {
    fn map(&self, _zone: usize, p: Vec3) -> Vec3 {
        let fr = self.frame();
        // The point in the placement's own coordinates.
        let l = fr.to_local(p);
        let d = fr.x * l.x + fr.y * l.y;
        match *self {
            Wrap::Cylinder { axis, radius, .. } => {
                let o = fr.origin - axis.origin;
                let h0 = o.dot(axis.z);
                let r0 = (o - axis.z * h0).normalized();
                let around = axis.z.cross(r0);
                let side = if fr.z.dot(r0) >= 0.0 { 1.0 } else { -1.0 };
                let a = d.dot(around);
                let h = d.dot(axis.z);
                let psi = a / radius;
                let radial = r0 * psi.dcos() + around * psi.dsin();
                axis.origin + axis.z * (h0 + h) + radial * (radius + side * l.z)
            }
            Wrap::Cone { axis, radius, slope, .. } => {
                let o = fr.origin - axis.origin;
                let h0 = o.dot(axis.z);
                let r0 = (o - axis.z * h0).normalized();
                let around = axis.z.cross(r0);
                let side = if fr.z.dot(r0) >= 0.0 { 1.0 } else { -1.0 };
                let k = (1.0 + slope * slope).sqrt();
                let apex_h = -radius / slope;
                let e = if h0 > apex_h { 1.0 } else { -1.0 };
                // Unit generator from the apex outward at angle psi, and the normal there.
                let gen_at = |psi_r: Vec3| (psi_r * slope + axis.z) * (e / k);
                let nrm = |psi_r: Vec3| (psi_r - axis.z * slope) * (1.0 / k);
                let rho0 = (radius + slope * h0).abs() * k / slope.abs();
                // Down the generator (toward or away from the apex) and round it.
                let g0 = gen_at(r0);
                let a = d.dot(around);
                let b = d.dot(g0);
                let rr = rho0 + b;
                let rho = (rr * rr + a * a).sqrt();
                let phi = a.datan2(rr);
                let sin_a = slope.abs() / k;
                let psi = phi / sin_a;
                let radial = r0 * psi.dcos() + around * psi.dsin();
                let apex = axis.origin + axis.z * apex_h;
                let n = nrm(radial);
                let nside = if fr.z.dot(nrm(r0)) >= 0.0 { 1.0 } else { -1.0 };
                let _ = side;
                apex + gen_at(radial) * rho + n * (nside * l.z)
            }
            Wrap::Sphere { centre, radius, .. } => {
                let n0 = (fr.origin - centre).normalized();
                let side = if fr.z.dot(n0) >= 0.0 { 1.0 } else { -1.0 };
                let rho = d.length();
                let dir = if rho > 1e-300 { d * (1.0 / rho) } else { fr.x };
                let a = rho / radius;
                centre + (n0 * a.dcos() + dir * a.dsin()) * (radius + side * l.z)
            }
            Wrap::Chart { ref surface, sense, ii: [a, b, c], round, scale, .. } => {
                let d = d * scale;
                // Round a surface of revolution: the part of the offset round the axis is left
                // for the turn at the end, the rest (along the meridian) charted.
                let (d, turn) = match round {
                    Some(axis) => {
                        let around = around_of(&axis, fr.origin);
                        let o = fr.origin - axis.origin;
                        let r0 = (o - axis.z * o.dot(axis.z)).length();
                        let c = d.dot(around);
                        (d - around * c, Some((axis, c / r0)))
                    }
                    None => (d, None),
                };
                let (lx, ly) = (d.dot(fr.x), d.dot(fr.y));
                let r = (lx * lx + ly * ly).sqrt();
                let q = if r > 1e-12 {
                    let (cx, cy) = (lx / r, ly / r);
                    let k = a * cx * cx + 2.0 * b * cx * cy + c * cy * cy;
                    let kr = (k * r).clamp(-1.4, 1.4);
                    let s = if kr.abs() < 1e-8 { r * (1.0 + kr * kr / 3.0) } else { r * kr.dtan() / kr };
                    fr.origin + d * (s / r)
                } else {
                    fr.origin + d
                };
                let uv = surface.project(q);
                let on = surface.eval(uv.x, uv.y);
                let n = surface.normal(uv.x, uv.y) * if sense { 1.0 } else { -1.0 };
                let side = if fr.z.dot(n) >= 0.0 { 1.0 } else { -1.0 };
                let p = on + n * (side * l.z);
                match turn {
                    Some((axis, psi)) => {
                        let rel = p - axis.origin;
                        let h = rel.dot(axis.z);
                        let perp = rel - axis.z * h;
                        axis.origin + axis.z * h + perp * psi.dcos() + axis.z.cross(perp) * psi.dsin()
                    }
                    None => p,
                }
            }
            Wrap::Project { ref surface, sense, .. } => {
                let q = fr.origin + d;
                let uv = surface.project(q);
                let on = surface.eval(uv.x, uv.y);
                let n = surface.normal(uv.x, uv.y) * if sense { 1.0 } else { -1.0 };
                let side = if fr.z.dot(n) >= 0.0 { 1.0 } else { -1.0 };
                on + n * (side * l.z)
            }
        }
    }
    fn image_hint(&self, _zone: usize, s: &Surface) -> Option<Surface> {
        // A layer of the flat pattern (square to its z) lands on a surface parallel to the face.
        let Surface::Plane { frame: pf } = s else { return None };
        let fr = self.frame();
        if pf.z.cross(fr.z).length() > 1e-12 {
            return None;
        }
        let z = (pf.origin - fr.origin).dot(fr.z);
        match *self {
            Wrap::Cylinder { axis, radius, .. } => {
                let o = fr.origin - axis.origin;
                let r0 = (o - axis.z * o.dot(axis.z)).normalized();
                let side = if fr.z.dot(r0) >= 0.0 { 1.0 } else { -1.0 };
                let r = radius + side * z;
                (r > 0.0).then_some(Surface::Cylinder { frame: axis, radius: r })
            }
            Wrap::Sphere { centre, radius, .. } => {
                let n0 = (fr.origin - centre).normalized();
                let side = if fr.z.dot(n0) >= 0.0 { 1.0 } else { -1.0 };
                let r = radius + side * z;
                (r > 0.0).then_some(Surface::Sphere { frame: Frame::new(centre, fr.y, fr.z), radius: r })
            }
            Wrap::Cone { axis, radius, slope, .. } => {
                // Offset along the normal by z: the same half angle, the radius at h = 0 grown by
                // z * sqrt(1 + slope^2) on the outside.
                let o = fr.origin - axis.origin;
                let h0 = o.dot(axis.z);
                let r0 = (o - axis.z * h0).normalized();
                let k = (1.0 + slope * slope).sqrt();
                let nside = if fr.z.dot((r0 - axis.z * slope) * (1.0 / k)) >= 0.0 { 1.0 } else { -1.0 };
                let r = radius + nside * z * k;
                Some(Surface::Cone { frame: axis, radius: r, half_angle: slope.datan() })
            }
            // The layer on the face is the face's own surface (the same spline, so a join
            // can tell it is); layers above or below it are fitted.
            Wrap::Project { .. } => None,
            Wrap::Chart { ref surface, .. } => (z.abs() < 1e-12).then(|| surface.clone()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::extrude::{ExtrudeNames, extrude};
    use crate::profile::Profile;

    fn bar(l: f64, w: f64, t: f64) -> Body {
        // Along x from 0 to l, centred in y, z from -t/2 to t/2.
        let fr = Frame::new(v3(l / 2.0, 0.0, -t / 2.0), Vec3::Z, Vec3::X);
        extrude(&fr, &Profile::rect(l, w), t, &ExtrudeNames::new("bar")).unwrap()
    }

    #[test]
    fn quintic_surface_fits_a_sphere_patch() {
        let s = Surface::Sphere { frame: Frame::WORLD, radius: 10.0 };
        let f = |u: f64, v: f64| s.eval(u, v);
        let (sp, err) = fit_surface(&f, (0.2, 1.4), (-0.5, 0.7), false, false, (&[], &[]), 1e-7);
        assert!(err <= 1e-7, "{err}");
        for (u, v) in [(0.3, 0.1), (1.0, -0.4), (0.77, 0.61)] {
            assert!(sp.eval(u, v).distance(s.eval(u, v)) < 2e-7);
        }
    }

    #[test]
    fn bend_keeps_volume_and_turns_the_end() {
        let (l, w, t) = (60.0, 8.0, 4.0);
        let b = bar(l, w, t);
        let r = 15.0;
        let bend = Bend { along: Vec3::X, toward: Vec3::Z, start: v3(20.0, 0.0, 0.0), radius: r, angle: FRAC_PI_2 };
        let (d, rep) = deform(&b, &bend, FIT_TOL).unwrap();
        let v0 = crate::mass_props(&b).volume;
        let v1 = crate::mass_props(&d).volume;
        // The neutral layer is the middle: the volume is kept exactly.
        assert!((v1 - v0).abs() < 1e-6 * v0, "{v0} {v1}");
        // The far end now faces +z, at x = 20 + r, from z = r to r + (60 - 20 - r*pi/2).
        let (lo, hi) = d.bounds().unwrap();
        let rest = l - 20.0 - r * FRAC_PI_2;
        assert!((hi.z - (r + rest)).abs() < 1e-6, "{hi:?}");
        assert!((hi.x - (20.0 + r + t / 2.0)).abs() < 1e-6, "{hi:?}");
        assert!((lo.x).abs() < 1e-9);
        // The layers became exact cylinders, the sides stayed planes.
        assert_eq!(rep.fitted_faces, 0, "{rep:?}");
        assert!(crate::check(&d).is_valid());
    }

    #[test]
    fn twist_keeps_volume() {
        let b = bar(40.0, 10.0, 6.0);
        let tw = Twist { centre: v3(0.0, 0.0, 0.0), along: Vec3::X, s0: 0.0, s1: 40.0, angle: FRAC_PI_2 };
        let (d, rep) = deform(&b, &tw, FIT_TOL).unwrap();
        let v0 = crate::mass_props(&b).volume;
        let v1 = crate::mass_props(&d).volume;
        assert!((v1 - v0).abs() < 1e-5 * v0, "{v0} {v1}");
        assert!(rep.fitted_faces >= 4, "{rep:?}");
        // The far end is turned a quarter: its width now runs along z.
        let end: Vec<Vec3> = d.vertices.iter().map(|v| v.point).filter(|p| (p.x - 40.0).abs() < 1e-9).collect();
        assert!(end.iter().all(|p| (p.z.abs() - 5.0).abs() < 1e-9 && (p.y.abs() - 3.0).abs() < 1e-9), "{end:?}");
    }

    #[test]
    fn bulge_matches_the_closed_form_volume() {
        // A cylinder r = 10 swollen by 2 at the middle of its height.
        let c = extrude(&Frame::WORLD, &Profile::circle(10.0, "side"), 30.0, &ExtrudeNames::new("c")).unwrap();
        let bu = Bulge { centre: Vec3::ZERO, along: Vec3::Z, s0: 0.0, s1: 30.0, amount: 2.0, reach: 10.0 };
        let (d, _) = deform(&c, &bu, FIT_TOL).unwrap();
        // V = pi r^2 int_0^H k(s)^2 ds with k = 1 + a sin^2(pi s / H), a = 0.2:
        // int k^2 = H (1 + a + 3 a^2 / 8).
        let a = 0.2;
        let exact = PI * 100.0 * 30.0 * (1.0 + a + 3.0 * a * a / 8.0);
        let v = crate::mass_props(&d).volume;
        assert!((v - exact).abs() < 1e-5 * exact, "{v} {exact}");
    }

    #[test]
    fn folding_bend_is_refused() {
        let b = bar(60.0, 8.0, 12.0);
        let bend = Bend { along: Vec3::X, toward: Vec3::Z, start: v3(20.0, 0.0, 0.0), radius: 5.0, angle: FRAC_PI_2 };
        let e = deform(&b, &bend, FIT_TOL).unwrap_err();
        assert!(e.message.contains("folds"), "{}", e.message);
    }

    #[test]
    fn wrapped_layer_lands_on_a_coaxial_cylinder() {
        // A thin plate wrapped round a cylinder of radius 20 becomes a ring segment between
        // radii 20 and 21, its length kept along the surface.
        let axis = Frame::WORLD;
        let place = Frame { origin: v3(20.0, 0.0, 10.0), x: Vec3::Y, y: Vec3::Z, z: Vec3::X };
        let plate = extrude(&place, &Profile::rect(30.0, 6.0), 1.0, &ExtrudeNames::new("p")).unwrap();
        let wr = Wrap::Cylinder { frame: place, axis, radius: 20.0 };
        let (d, rep) = deform(&plate, &wr, FIT_TOL).unwrap();
        let v = crate::mass_props(&d).volume;
        // Annular sector: angle 30/20, radii 20..21, height 6.
        let exact = 0.5 * (30.0 / 20.0) * (21.0f64.powi(2) - 20.0f64.powi(2)) * 6.0;
        assert!((v - exact).abs() < 1e-6 * exact, "{v} {exact}");
        assert_eq!(rep.fitted_faces, 0, "{rep:?}");
    }
}
