//! Exact NURBS forms of analytic bodies: every plane, cylinder, cone, sphere and torus face
//! re-expressed as a rational B-spline surface (and, optionally, lines and circles as
//! spline curves), with the same topology, names and shape. Used to check the spline paths
//! of the kernel (intersection, classification, tessellation, mass properties) against the
//! analytic ones, and to hand a body to code that wants one representation throughout.

use ploceus_geom::math::Math;
use crate::topo::Body;
use ploceus_geom::{Curve, Frame, PCurve, SplineCurve, SplineSurface, Surface, Vec2, Vec3, arc_nurbs, circle_nurbs, v2, v3};
use std::f64::consts::{FRAC_PI_2, PI, TAU};
use std::sync::Arc;

/// The NURBS form of an analytic surface, covering the (u, v) window `lo..hi` of the
/// analytic parameters in its open directions (with room to spare).
pub fn spline_surface(s: &Surface, lo: Vec2, hi: Vec2) -> Surface {
    let room = |a: f64, b: f64| {
        let m = 0.1 * (b - a).abs() + 1.0;
        (a - m, b + m)
    };
    let sp = match *s {
        Surface::Spline(_) => return s.clone(),
        Surface::Plane { frame } => SplineSurface::flat(&frame, room(lo.x, hi.x), room(lo.y, hi.y)),
        Surface::Cylinder { frame, radius } => {
            let (v0, v1) = room(lo.y, hi.y);
            SplineSurface::revolution(&frame, 1, vec![0.0, 0.0, 1.0, 1.0], &[(radius, v0), (radius, v1)], &[], false)
        }
        Surface::Cone { frame, radius, half_angle } => {
            let t = half_angle.dtan();
            let (mut v0, mut v1) = room(lo.y, hi.y);
            // Not past the apex.
            if t.abs() > 1e-12 {
                let apex = -radius / t;
                if t > 0.0 { v0 = v0.max(apex) } else { v1 = v1.min(apex) }
            }
            SplineSurface::revolution(&frame, 1, vec![0.0, 0.0, 1.0, 1.0], &[(radius + v0 * t, v0), (radius + v1 * t, v1)], &[], false)
        }
        Surface::Sphere { frame, radius } => {
            let (k, c, w) = arc_nurbs(&Frame::WORLD, radius, -FRAC_PI_2, PI);
            let rz: Vec<(f64, f64)> = c.iter().map(|p| (p.x.max(0.0), p.y)).collect();
            SplineSurface::revolution(&frame, 2, k, &rz, &w, false)
        }
        Surface::Torus { frame, major, minor } => {
            let (k, c, w) = arc_nurbs(&Frame::WORLD.offset(v3(major, 0.0, 0.0)), minor, 0.0, TAU);
            let rz: Vec<(f64, f64)> = c.iter().map(|p| (p.x, p.y)).collect();
            SplineSurface::revolution(&frame, 2, k.iter().map(|x| x * TAU).collect(), &rz, &w, true)
        }
    };
    Surface::Spline(Arc::new(sp))
}

/// A line or circle as a spline curve, and the parameters on it of an edge's ends.
fn spline_curve(c: &Curve, t0: f64, t1: f64) -> Option<(Curve, f64, f64)> {
    match *c {
        Curve::Line { .. } => {
            let k = vec![t0, t0, t1, t1];
            let sc = SplineCurve::new(1, k, vec![c.eval(t0), c.eval(t1)], Vec::new(), false, 0.0);
            Some((Curve::Spline(Arc::new(sc)), t0, t1))
        }
        Curve::Circle { frame, radius } => {
            let sc = circle_nurbs(&frame, radius);
            let a = sc.project(c.eval(t0));
            let b = if (t1 - t0 - TAU).abs() < 1e-9 {
                a + TAU
            } else {
                let mut b = sc.project(c.eval(t1));
                while b <= a + 1e-12 {
                    b += TAU;
                }
                b
            };
            Some((Curve::Spline(Arc::new(sc)), a, b))
        }
        _ => None,
    }
}

/// `b` with every analytic surface replaced by its exact NURBS form; with `curves`, lines and
/// circles become spline curves too. Pcurves are projections onto the new surfaces.
pub fn as_splines(b: &Body, curves: bool) -> Body {
    let mut out = b.clone();
    // The analytic (u, v) window of each surface over the faces on it.
    let mut lo = vec![v2(f64::INFINITY, f64::INFINITY); b.surfaces.len()];
    let mut hi = vec![v2(f64::NEG_INFINITY, f64::NEG_INFINITY); b.surfaces.len()];
    for f in &b.faces {
        let s = f.surface.ix();
        for &l in &f.loops {
            for &c in &b.loops[l.ix()].coedges {
                let (t0, t1) = b.coedge_range(c);
                for k in 0..=16 {
                    let uv = b.coedges[c.ix()].pcurve.eval(t0 + (t1 - t0) * k as f64 / 16.0);
                    lo[s] = v2(lo[s].x.min(uv.x), lo[s].y.min(uv.y));
                    hi[s] = v2(hi[s].x.max(uv.x), hi[s].y.max(uv.y));
                }
            }
        }
    }
    for (i, s) in out.surfaces.iter_mut().enumerate() {
        if lo[i].x.is_finite() {
            *s = spline_surface(s, lo[i], hi[i]);
        }
    }
    // Edge parameters before and after.
    let mut remap: Vec<Option<(f64, f64)>> = vec![None; b.edges.len()];
    if curves {
        for (i, e) in out.edges.iter_mut().enumerate() {
            if let Some((c, t0, t1)) = spline_curve(&e.curve, e.t0, e.t1) {
                remap[i] = Some((t0, t1));
                e.curve = c;
                e.t0 = t0;
                e.t1 = t1;
            }
        }
    }
    for (i, co) in out.coedges.iter_mut().enumerate() {
        let face = b.loops[co.loop_.ix()].face;
        let surf = &out.surfaces[b.faces[face.ix()].surface.ix()];
        let old = &b.edges[co.edge.ix()];
        let new = &out.edges[co.edge.ix()];
        // The analytic (u, v) half way along picks the period for the projected pcurve.
        let hint = b.coedges[i].pcurve.eval((old.t0 + old.t1) / 2.0);
        let tm = match remap[co.edge.ix()] {
            Some(_) => {
                let mid = old.curve.eval((old.t0 + old.t1) / 2.0);
                let mut t = new.curve.project(mid);
                while t < new.t0 {
                    t += TAU;
                }
                t
            }
            None => (new.t0 + new.t1) / 2.0,
        };
        if let Some(pc) = crate::march::pcurve_projected_in(&new.curve, surf, tm, hint, Some((new.t0, new.t1))) {
            co.pcurve = pc;
        } else {
            co.pcurve = PCurve::OnSurface { curve: new.curve.clone(), surf: surf.clone(), t_c: tm, uv_c: hint, slope: 0.0, vslope: 0.0, track: None };
        }
    }
    out
}

// ---------------------------------------------------------------------------------------
// Back to analytic forms

/// The circle through three points: centre, unit normal (a, b, c counter-clockwise) and
/// radius. None when they are (nearly) in a line.
fn circle_through(a: Vec3, b: Vec3, c: Vec3) -> Option<(Vec3, Vec3, f64)> {
    let (ab, ac) = (b - a, c - a);
    let n = ab.cross(ac);
    let nn = n.dot(n);
    if nn < 1e-18 * ab.dot(ab) * ac.dot(ac) {
        return None;
    }
    let centre = a + (n.cross(ab) * ac.dot(ac) + ac.cross(n) * ab.dot(ab)) * (1.0 / (2.0 * nn));
    Some((centre, n.normalized(), centre.distance(a)))
}

/// The plane, cylinder or cone a spline surface is exactly (to `tol` over a grid of samples
/// and at its control net's extent), if any. Its frame's x points at the surface's (u0, v0)
/// corner and u turns the same way, so (u, v) windows carry over without a wrap.
fn analytic_surface(sp: &SplineSurface, tol: f64) -> Option<Surface> {
    let ((u0, u1), (v0, v1)) = (sp.domain_u(), sp.domain_v());
    let (nu, nv) = (16, 8);
    let grid: Vec<Vec3> = (0..=nu).flat_map(|i| (0..=nv).map(move |j| (u0 + (u1 - u0) * i as f64 / nu as f64, v0 + (v1 - v0) * j as f64 / nv as f64))).map(|(u, v)| sp.eval(u, v)).collect();
    let on = |s: &Surface, p: Vec3| {
        let uv = s.project(p);
        s.eval(uv.x, uv.y).distance(p) < tol
    };
    // (Within every span too: the grid's points may all lie on the crests of a waved side.)
    let (us, vs) = (within_spans(u0, u1, &sp.breaks(true, u0, u1)), within_spans(v0, v1, &sp.breaks(false, v0, v1)));
    let throughout = |on: &dyn Fn(Vec3) -> bool| us.iter().all(|&u| vs.iter().all(|&v| on(sp.eval(u, v))));
    let fits = |s: &Surface| grid.iter().all(|&p| on(s, p)) && throughout(&|p| on(s, p));
    // A plane: the grid's widest triangle.
    let p0 = grid[0];
    let far = *grid.iter().max_by(|a, b| a.distance(p0).total_cmp(&b.distance(p0)))?;
    let third = *grid.iter().max_by(|a, b| (far - p0).cross(**a - p0).length().total_cmp(&(far - p0).cross(**b - p0).length()))?;
    if let Some(n) = (far - p0).cross(third - p0).try_normalized() {
        let flat = |p: Vec3| (p - p0).dot(n).abs() < tol;
        if grid.iter().all(|&p| flat(p)) && throughout(&flat) {
            return Some(Surface::Plane { frame: Frame::from_normal(p0, n) });
        }
    }
    // A surface of revolution: the u iso-curves at each end are circles on one axis.
    let ring = |v: f64| circle_through(sp.eval(u0, v), sp.eval(u0 + (u1 - u0) / 3.0, v), sp.eval(u0 + 2.0 * (u1 - u0) / 3.0, v));
    let ((c0, n0, r0), (c1, n1, r1)) = (ring(v0)?, ring(v1)?);
    if n0.dot(n1) < 1.0 - 1e-9 {
        return None;
    }
    let h = (c1 - c0).dot(n0);
    if h.abs() < tol || (c1 - c0 - n0 * h).length() > tol {
        return None;
    }
    let frame = Frame::new(c0, n0, sp.eval(u0, v0) - c0);
    let s = if (r1 - r0).abs() < tol {
        Surface::Cylinder { frame, radius: r0 }
    } else {
        Surface::Cone { frame, radius: r0, half_angle: ((r1 - r0) / h).datan() }
    };
    fits(&s).then_some(s)
}

/// Values inside each span of `a..b` (its ends at `breaks`), unevenly placed, so that no
/// repeating shape has all of them on its crests.
pub(crate) fn within_spans(a: f64, b: f64, breaks: &[f64]) -> Vec<f64> {
    let mut ends = vec![a];
    ends.extend(breaks);
    ends.push(b);
    ends.windows(2).flat_map(|w| [0.23, 0.61].map(|f| w[0] + (w[1] - w[0]) * f)).collect()
}

/// The line or circle a spline curve is exactly over `t0..t1`, with the new range.
fn analytic_curve(sc: &SplineCurve, t0: f64, t1: f64, closed: bool, tol: f64) -> Option<(Curve, f64, f64)> {
    let pts: Vec<Vec3> = (0..=12).map(|k| sc.eval(t0 + (t1 - t0) * k as f64 / 12.0)).collect();
    let (a, z) = (pts[0], pts[12]);
    let throughout = |on: &dyn Fn(Vec3) -> bool| pts.iter().all(|&p| on(p)) && within_spans(t0, t1, &sc.breaks(t0, t1)).into_iter().all(|t| on(sc.eval(t)));
    if !closed && let Some(dir) = (z - a).try_normalized() {
        if throughout(&|p| (p - a).cross(dir).length() < tol) {
            return Some((Curve::Line { origin: a, dir }, 0.0, a.distance(z)));
        }
    }
    let (c, mut n, r) = circle_through(a, pts[4], pts[8])?;
    if !throughout(&|p| (p.distance(c) - r).abs() < tol && (p - c).dot(n).abs() < tol) {
        return None;
    }
    if (a - c).cross(sc.deriv(t0)).dot(n) < 0.0 {
        n = -n;
    }
    let frame = Frame::new(c, n, a - c);
    let l = frame.to_local(z);
    let mut end = l.y.datan2(l.x).rem_euclid(TAU);
    if closed || end < 1e-9 {
        end = TAU;
    }
    Some((Curve::Circle { frame, radius: r }, 0.0, end))
}

/// Spline faces and edges that are exactly planes, cylinders, cones, lines or circles (a
/// loft between equal circles, a tapered side between parallel lines) given those forms,
/// so booleans, blends and offsets treat them like any other: a hole cut along a lofted
/// cylinder meets it as a cylinder, a tapered loft can be shelled.
pub fn analytic_forms(b: &mut Body) {
    let old = b.clone();
    let size = b.vertices.iter().map(|v| v.point.length()).fold(1.0, f64::max);
    let tol = 1e-9 * size;
    // Per changed surface: its spline's u domain and the angle its far end reaches.
    let mut new_surf: Vec<Option<(f64, f64, f64)>> = vec![None; b.surfaces.len()];
    for i in 0..b.surfaces.len() {
        let Surface::Spline(sp) = &old.surfaces[i] else { continue };
        let Some(s) = analytic_surface(sp, tol) else { continue };
        let ((u0, u1), (v0, v1)) = (sp.domain_u(), sp.domain_v());
        let (um, vm) = ((u0 + u1) / 2.0, (v0 + v1) / 2.0);
        let p = sp.eval(um, vm);
        let uv = s.project(p);
        let flip = old.surfaces[i].normal(um, vm).dot(s.normal(uv.x, uv.y)) < 0.0;
        let reach = if sp.closed_u { TAU } else { s.project(sp.eval(u1, v0)).x };
        for f in b.faces.iter_mut().filter(|f| f.surface.ix() == i) {
            f.sense ^= flip;
        }
        b.surfaces[i] = s;
        new_surf[i] = Some((u0, u1, if reach < 1e-9 { TAU } else { reach }));
    }
    let mut new_edge = vec![false; b.edges.len()];
    for (i, e) in b.edges.iter_mut().enumerate() {
        let Curve::Spline(sc) = &e.curve else { continue };
        if let Some((c, t0, t1)) = analytic_curve(sc, e.t0, e.t1, e.start == e.end, tol) {
            (e.curve, e.t0, e.t1) = (c, t0, t1);
            new_edge[i] = true;
        }
    }
    for i in 0..b.coedges.len() {
        let co = &old.coedges[i];
        let face = &old.faces[old.loops[co.loop_.ix()].face.ix()];
        let si = face.surface.ix();
        let (ei, sv) = (co.edge.ix(), new_surf[si]);
        if sv.is_none() && !new_edge[ei] {
            continue;
        }
        let (oe, ne, surf) = (&old.edges[ei], &b.edges[ei], &b.surfaces[si]);
        let tm_old = (oe.t0 + oe.t1) / 2.0;
        let mid = oe.curve.eval(tm_old);
        let tm = if new_edge[ei] {
            let mut t = ne.curve.project(mid);
            while matches!(ne.curve, Curve::Circle { .. }) && t < ne.t0 - 1e-9 {
                t += TAU;
            }
            t.clamp(ne.t0, ne.t1)
        } else {
            tm_old
        };
        let old_uv = co.pcurve.eval(tm_old);
        let hint = match sv {
            // The angle on the new surface, in the period the spline's u says.
            Some((u0, u1, reach)) => {
                let mut uv = surf.project(mid);
                if surf.u_period().is_some() {
                    let target = (old_uv.x - u0) / (u1 - u0) * reach;
                    uv.x += TAU * ((target - uv.x) / TAU).round();
                }
                uv
            }
            None => old_uv,
        };
        b.coedges[i].pcurve = crate::march::pcurve_projected_in(&ne.curve, surf, tm, hint, Some((ne.t0, ne.t1))).unwrap_or_else(|| PCurve::OnSurface {
            curve: ne.curve.clone(),
            surf: surf.clone(),
            t_c: tm,
            uv_c: hint,
            slope: 0.0,
            vslope: 0.0,
            track: None,
        });
    }
}
