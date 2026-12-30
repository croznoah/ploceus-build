//! Snapping nearly coincident surfaces together, where a boolean between them failed.
//!
//! Two coaxial cylinders whose radii differ by less than the kernel can resolve (a boss
//! 5.000003 mm round standing on a 5 mm post) have sides that coincide as far as the
//! tolerance can tell, but not exactly: the boolean sees their edges on the other face at
//! one place and off it at the next, and fails. The shapes as meant have one radius, so
//! the second shape's side is snapped to the first's (moving at most the tolerance)
//! before the boolean runs, on surfaces that then coincide exactly. Every operation on the
//! pair snaps the same way, so union, intersection and difference stay consistent.
//!
//! Only bodies whose snapped faces are bounded by circles and straight lines along the axis
//! (pcurves that move with the radius in known ways) are snapped; anything else is left to
//! the near-touch refusal.

use crate::topo::Body;
use ploceus_geom::{Curve, Frame, PCurve, Surface, Vec3, tol};

/// The largest radius difference snapped (mm): the kernel's resolution, at which it already
/// takes two points for one (Parasolid's session precision; `boolean` merges vertices this
/// close). Surfaces this close are one surface as far as the kernel can tell. The result is
/// exactly the boolean with the snapped operand (`boolean::boolean_operand`), which checks
/// of the result compare against.
const MAX: f64 = tol::LINEAR * (1.0 + 1e-9);

/// Distance from `p` to the line through `f.origin` along `f.z`.
fn off_axis(f: &Frame, p: Vec3) -> f64 {
    let d = p - f.origin;
    (d - f.z * d.dot(f.z)).length()
}

fn same_axis(f: &Frame, g: &Frame) -> bool {
    f.z.cross(g.z).length() <= 1e-12 && off_axis(f, g.origin) <= 1e-9
}

/// The radii of cylinders in `b` coaxial with `axis`.
fn radii(b: &Body, axis: &Frame) -> Vec<f64> {
    b.surfaces
        .iter()
        .filter_map(|s| match s {
            Surface::Cylinder { frame, radius } if same_axis(frame, axis) => Some(*radius),
            _ => None,
        })
        .collect()
}

/// `b` with its cylinders of radius `from` about `axis` given radius `to`: their circles
/// and lines along the axis moved with them, and the vertices on those. None when some
/// edge on such a cylinder is another kind, or a pcurve of a moved edge on another face is
/// one this cannot move.
fn with_radius(b: &Body, axis: &Frame, from: f64, to: f64) -> Option<Body> {
    let mut out = b.clone();
    let on = |r: f64| (r - from).abs() <= 1e-12 * (1.0 + from);
    let snapped: Vec<bool> = b.surfaces.iter().map(|s| matches!(s, Surface::Cylinder { frame, radius } if same_axis(frame, axis) && on(*radius))).collect();
    if !snapped.iter().any(|&x| x) {
        return None;
    }
    for (s, &yes) in out.surfaces.iter_mut().zip(&snapped) {
        if yes && let Surface::Cylinder { radius, .. } = s {
            *radius = to;
        }
    }
    let k = to / from;
    // The edges on a snapped face.
    let mut moved = vec![false; b.edges.len()];
    for (fi, f) in b.faces.iter().enumerate() {
        if !snapped[b.faces[fi].surface.ix()] {
            continue;
        }
        for &l in &f.loops {
            for &c in &b.loops[l.ix()].coedges {
                moved[b.coedges[c.ix()].edge.ix()] = true;
            }
        }
    }
    for (ei, e) in b.edges.iter().enumerate() {
        if !moved[ei] {
            continue;
        }
        match &e.curve {
            Curve::Circle { frame, radius } if same_axis(frame, axis) && on(*radius) => {
                out.edges[ei].curve = Curve::Circle { frame: *frame, radius: to };
            }
            Curve::Line { origin, dir } if dir.cross(axis.z).length() <= 1e-12 && on(off_axis(axis, *origin)) => {
                let d = *origin - axis.origin;
                let foot = axis.origin + axis.z * d.dot(axis.z);
                out.edges[ei].curve = Curve::Line { origin: foot + (*origin - foot) * k, dir: *dir };
            }
            _ => return None,
        }
    }
    // Pcurves: on the snapped cylinders (u angle, v height) they stay; on planes square to
    // the axis a circle scales about its centre; anything else is not handled.
    for (ci, c) in b.coedges.iter().enumerate() {
        if !moved[c.edge.ix()] {
            continue;
        }
        let face = b.loops[c.loop_.ix()].face;
        let si = b.faces[face.ix()].surface.ix();
        if snapped[si] {
            continue;
        }
        match (&b.surfaces[si], &c.pcurve) {
            (Surface::Plane { frame }, PCurve::Circle { center, ax, ay }) if frame.z.cross(axis.z).length() <= 1e-12 => {
                out.coedges[ci].pcurve = PCurve::Circle { center: *center, ax: *ax * k, ay: *ay * k };
            }
            _ => return None,
        }
    }
    // Vertices on moved edges.
    for (ei, e) in b.edges.iter().enumerate() {
        if !moved[ei] {
            continue;
        }
        for v in [e.start, e.end] {
            let p = b.vertices[v.ix()].point;
            if !on(off_axis(axis, p)) && (off_axis(axis, p) - from).abs() > 1e-9 {
                return None;
            }
            let d = p - axis.origin;
            let foot = axis.origin + axis.z * d.dot(axis.z);
            out.vertices[v.ix()].point = foot + (p - foot) * k;
        }
    }
    Some(out)
}

/// `b` with its cylinders coaxial with one of `a`'s and a hair off its radius snapped to
/// that radius: None when there are none, or they cannot be snapped.
pub fn coaxial_cylinders(a: &Body, b: &Body) -> Option<Body> {
    for s in &a.surfaces {
        let Surface::Cylinder { frame, radius: ra } = s else { continue };
        for rb in radii(b, frame) {
            let d = (rb - ra).abs();
            if d == 0.0 || d > MAX {
                continue;
            }
            return with_radius(b, frame, rb, *ra);
        }
    }
    None
}

/// `b` with its spheres concentric with one of `a`'s and a hair off its radius (within the
/// resolution, as for cylinders) snapped to that radius: `b` scaled about the centre. Only for
/// a `b` that scaling leaves exact: every face on one such sphere or on a plane through its
/// centre, every edge a circle about the centre (a ball, a hemisphere). None otherwise.
pub fn concentric_spheres(a: &Body, b: &Body) -> Option<Body> {
    for s in &a.surfaces {
        let Surface::Sphere { frame: fa, radius: ra } = s else { continue };
        let c = fa.origin;
        let Some(rb) = b.surfaces.iter().find_map(|s| match s {
            Surface::Sphere { frame, radius } if frame.origin.distance(c) <= 1e-9 && (radius - ra).abs() > 0.0 && (radius - ra).abs() <= MAX => Some(*radius),
            _ => None,
        }) else {
            continue;
        };
        return scaled_ball(b, c, rb, *ra);
    }
    None
}

fn scaled_ball(b: &Body, c: Vec3, from: f64, to: f64) -> Option<Body> {
    let k = to / from;
    let on = |r: f64| (r - from).abs() <= 1e-12 * (1.0 + from);
    let mut out = b.clone();
    for s in out.surfaces.iter_mut() {
        match s {
            Surface::Sphere { frame, radius } if frame.origin.distance(c) <= 1e-9 && on(*radius) => *radius = to,
            Surface::Plane { frame } if (c - frame.origin).dot(frame.z).abs() <= 1e-9 => {}
            _ => return None,
        }
    }
    for e in out.edges.iter_mut() {
        match &mut e.curve {
            Curve::Circle { frame, radius } if frame.origin.distance(c) <= 1e-9 && on(*radius) => *radius = to,
            _ => return None,
        }
    }
    for v in out.vertices.iter_mut() {
        v.point = c + (v.point - c) * k;
    }
    for (ci, co) in b.coedges.iter().enumerate() {
        let face = b.loops[co.loop_.ix()].face;
        let surf = &b.surfaces[b.faces[face.ix()].surface.ix()];
        out.coedges[ci].pcurve = match (surf, &co.pcurve) {
            // On a sphere (u, v are angles): only a pcurve holding the curve and surface moves.
            (Surface::Sphere { .. }, PCurve::OnSurface { t_c, uv_c, slope, vslope, track, .. }) => PCurve::OnSurface {
                curve: out.edges[co.edge.ix()].curve.clone(),
                surf: out.surfaces[b.faces[face.ix()].surface.ix()].clone(),
                t_c: *t_c,
                uv_c: *uv_c,
                slope: *slope,
                vslope: *vslope,
                track: track.clone(),
            },
            (Surface::Sphere { .. }, p @ (PCurve::Line { .. } | PCurve::Circle { .. })) => p.clone(),
            // On a plane through the centre: a circle about the centre scales about its uv.
            (Surface::Plane { frame }, PCurve::Circle { center, ax, ay }) => {
                let d = c - frame.origin;
                let uc = ploceus_geom::v2(d.dot(frame.x), d.dot(frame.y));
                PCurve::Circle { center: uc + (*center - uc) * k, ax: *ax * k, ay: *ay * k }
            }
            _ => return None,
        };
    }
    Some(out)
}

/// `b` as the boolean runs it against `a`: a coaxial cylinder or concentric sphere within the
/// resolution of one of `a`'s snapped onto it. None when nothing is snapped.
pub fn snapped(a: &Body, b: &Body) -> Option<Body> {
    coaxial_cylinders(a, b).or_else(|| concentric_spheres(a, b))
}
