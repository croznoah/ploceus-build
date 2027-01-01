//! Closed-form intersections: surface/surface, curve/curve, ray/surface,
//! and exact pcurves of curves lying on surfaces.
//!
//! Only the analytic cases are here. A pair with no closed form returns `Unsupported`
//! with a reason; it is never approximated silently.

use ploceus_geom::math::Math;
use crate::extrude::pcurve_on_plane;
use ploceus_geom::{Curve, Frame, PCurve, Section, Surface, Vec2, Vec3, tol, v2, v3};
use std::f64::consts::TAU;

const PAR: f64 = 1e-10; // |sin| below which directions count as parallel
/// Surfaces that would touch tangentially but stand apart by more than this (mm) do not
/// meet: exact separation. A gap of 1e-6 mm is far below what the kernel resolves for a
/// crossing, but a gap is a gap, and treating it as a touch gave a line contact (a result
/// of zero thickness along it) between shapes that are apart. Below it, round-off.
pub(crate) const SEPARATE: f64 = 1e-8;

#[derive(Debug, Clone)]
pub enum Ssi {
    None,
    SameDomain,
    Curves(Vec<Curve>),
    Unsupported(String),
}

pub fn surfaces(a: &Surface, b: &Surface) -> Ssi {
    // One spline surface shared by two faces (a blend's tool face on the face it rounds, on
    // the surface itself or carried on past its edges).
    if let (Surface::Spline(x), Surface::Spline(y)) = (a, b)
        && ploceus_geom::SplineSurface::same_surface(x, y)
    {
        return Ssi::SameDomain;
    }
    match closed_form(a, b) {
        Ssi::Unsupported(why) => section(a, b).unwrap_or(Ssi::Unsupported(why)),
        r => r,
    }
}

fn closed_form(a: &Surface, b: &Surface) -> Ssi {
    use Surface::*;
    match (a, b) {
        (Plane { frame: fa }, Plane { frame: fb }) => plane_plane(fa, fb),
        (Plane { frame: fp }, Cylinder { frame: fc, radius })
        | (Cylinder { frame: fc, radius }, Plane { frame: fp }) => plane_cylinder(fp, fc, *radius),
        (
            Cylinder {
                frame: f1,
                radius: r1,
            },
            Cylinder {
                frame: f2,
                radius: r2,
            },
        ) => cyl_cyl(f1, *r1, f2, *r2),
        _ => {
            if let Some(r) = coaxial(a, b) {
                return r;
            }
            match (a, b) {
                (Plane { frame }, s) | (s, Plane { frame }) => {
                    if let Some(r) = plane_revolution(frame, s) {
                        return r;
                    }
                    if let Spline(sp) = s
                        && let Some(c) = plane_translational(frame, sp)
                    {
                        return Ssi::Curves(vec![c]);
                    }
                }
                _ => {}
            }
            Ssi::Unsupported(format!("a {} meets a {} off their common axis", a.kind(), b.kind()))
        }
    }
}

/// A plane across a spline surface that is one cross-section carried straight along a line
/// (every row of control points along u the first row moved by a multiple of one vector,
/// with the same weights): S(u, v) = R(v) + d(u) D. The plane meets it where
/// n . (R(v) + d D) = c, so the curve is R mapped by the affine map p + D (c - n.p) / (n.D),
/// exact on the same knots and weights. A G2 fillet along a straight edge between flat faces
/// is such a surface; a corner's halving plane cuts it this way, and the two rounds meeting
/// there are cut alike (their crease made twice agrees to round-off, not to a march's fit).
/// The rows may stray from a pure translation by round-off in the fit (1e-9 of the size);
/// the curve is then that close to the surface. None unless the curve lies within the
/// surface's own u range all along.
pub fn plane_translational(pf: &Frame, sp: &ploceus_geom::SplineSurface) -> Option<Curve> {
    if sp.closed_u || sp.closed_v || sp.nu < 2 {
        return None;
    }
    let (nu, nv) = (sp.nu, sp.nv);
    let at = |i: usize, j: usize| sp.ctrl[i * nv + j];
    let wt = |i: usize, j: usize| if sp.weights.is_empty() { 1.0 } else { sp.weights[i * nv + j] };
    let scale = sp.ctrl.iter().fold(1.0f64, |m, p| m.max(p.length()));
    let far = at(nu - 1, 0) - at(0, 0);
    let dl = far.length();
    if dl < 1e-6 * scale {
        return None;
    }
    let d = far / dl;
    let mut shift = Vec::with_capacity(nu);
    for i in 0..nu {
        let di = at(i, 0) - at(0, 0);
        if di.cross(d).length() > 1e-9 * scale {
            return None;
        }
        for j in 0..nv {
            if (at(i, j) - at(0, j) - di).length() > 1e-9 * scale || (wt(i, j) - wt(0, j)).abs() > 1e-12 * wt(0, j).abs().max(1.0) {
                return None;
            }
        }
        shift.push(di.dot(d));
    }
    let n = pf.z;
    let nd = n.dot(d);
    if nd.abs() < 1e-6 {
        return None;
    }
    let c = n.dot(pf.origin);
    // d(u) is a convex combination of the shifts: the surface spans these along D.
    let (lo, hi) = shift.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), &x| (a.min(x), b.max(x)));
    let row: Vec<Vec3> = (0..nv).map(|j| at(0, j)).collect();
    let ws: Vec<f64> = if sp.weights.is_empty() { Vec::new() } else { (0..nv).map(|j| wt(0, j)).collect() };
    let map = |p: Vec3| p + d * ((c - n.dot(p)) / nd);
    let ctrl: Vec<Vec3> = row.iter().map(|&p| map(p)).collect();
    let curve = ploceus_geom::SplineCurve::new(sp.dv, sp.kv.clone(), ctrl, ws, false, sp.tol);
    // Along the whole section the plane must cross inside the surface (with a margin off
    // its ends, where the march's trimming is the safer judge).
    let base = ploceus_geom::SplineCurve::new(sp.dv, sp.kv.clone(), row, if sp.weights.is_empty() { Vec::new() } else { (0..nv).map(|j| wt(0, j)).collect() }, false, sp.tol);
    let (v0, v1) = base.domain();
    let margin = 1e-6 * (hi - lo);
    for k in 0..=32 {
        let v = v0 + (v1 - v0) * k as f64 / 32.0;
        let q = base.eval(v);
        let du = (c - n.dot(q)) / nd;
        if du < lo + margin || du > hi - margin {
            return None;
        }
    }
    Some(Curve::Spline(std::sync::Arc::new(curve)))
}

// ---------------------------------------------------------------------------------------
// Surfaces of revolution: cylinder, cone, sphere and torus are each a meridian curve in the
// (rho, h) half-plane swept about an axis. Two of them on one axis (or one and a plane
// across that axis) meet in circles, one per point where their meridians cross.

/// A meridian in (rho, h): a line or a circle. Rho may go negative on a line (a cone's
/// other nappe); points are mapped back with |rho|.
#[derive(Clone, Copy, Debug)]
enum Meridian {
    Line { p: Vec2, d: Vec2 },
    Circle { c: Vec2, r: f64 },
}

impl Meridian {
    fn mirrored(self) -> Meridian {
        match self {
            Meridian::Line { p, d } => Meridian::Line { p: v2(-p.x, p.y), d: v2(-d.x, d.y) },
            Meridian::Circle { c, r } => Meridian::Circle { c: v2(-c.x, c.y), r },
        }
    }
    /// The same meridian seen from a frame whose height is h' = shift + sign * h.
    fn moved(self, shift: f64, sign: f64) -> Meridian {
        match self {
            Meridian::Line { p, d } => Meridian::Line { p: v2(p.x, shift + sign * p.y), d: v2(d.x, sign * d.y) },
            Meridian::Circle { c, r } => Meridian::Circle { c: v2(c.x, shift + sign * c.y), r },
        }
    }
    fn same(&self, o: &Meridian) -> bool {
        let t = tol::LINEAR;
        match (*self, *o) {
            (Meridian::Line { p: p1, d: d1 }, Meridian::Line { p: p2, d: d2 }) => {
                d1.cross(d2).abs() < 1e-9 && (p2 - p1).cross(d1.normalized()).abs() < t
            }
            (Meridian::Circle { c: c1, r: r1 }, Meridian::Circle { c: c2, r: r2 }) => c1.distance(c2) < t && (r1 - r2).abs() < t,
            _ => false,
        }
    }
}

fn revolution_meridian(s: &Surface) -> Option<(Frame, Meridian)> {
    Some(match *s {
        Surface::Spline(_) => return None,
        Surface::Cylinder { frame, radius } => (frame, Meridian::Line { p: v2(radius, 0.0), d: v2(0.0, 1.0) }),
        Surface::Cone { frame, radius, half_angle } => {
            (frame, Meridian::Line { p: v2(radius, 0.0), d: v2(half_angle.dsin(), half_angle.dcos()) })
        }
        Surface::Sphere { frame, radius } => (frame, Meridian::Circle { c: v2(0.0, 0.0), r: radius }),
        Surface::Torus { frame, major, minor } => (frame, Meridian::Circle { c: v2(major, 0.0), r: minor }),
        Surface::Plane { .. } => return None,
    })
}

/// Points where two meridians meet (tangent contacts give one point).
fn meridian_points(a: &Meridian, b: &Meridian) -> Vec<Vec2> {
    let t = tol::LINEAR;
    match (*a, *b) {
        (Meridian::Line { p: p1, d: d1 }, Meridian::Line { p: p2, d: d2 }) => {
            let den = d1.cross(d2);
            if den.abs() < 1e-12 {
                return vec![];
            }
            let s = (p2 - p1).cross(d2) / den;
            vec![p1 + d1 * s]
        }
        (Meridian::Line { p, d }, Meridian::Circle { c, r }) | (Meridian::Circle { c, r }, Meridian::Line { p, d }) => {
            let d = d.normalized();
            let foot = p + d * (c - p).dot(d);
            let dist = foot.distance(c);
            if dist > r + t {
                return vec![];
            }
            let h = (r * r - dist * dist).max(0.0).sqrt();
            if h < t { vec![foot] } else { vec![foot - d * h, foot + d * h] }
        }
        (Meridian::Circle { c: c1, r: r1 }, Meridian::Circle { c: c2, r: r2 }) => {
            let dv = c2 - c1;
            let dist = dv.length();
            if dist < 1e-12 || dist > r1 + r2 + t || dist < (r1 - r2).abs() - t {
                return vec![];
            }
            let x = (dist * dist + r1 * r1 - r2 * r2) / (2.0 * dist);
            let h = (r1 * r1 - x * x).max(0.0).sqrt();
            let ex = dv / dist;
            let ey = v2(-ex.y, ex.x);
            let base = c1 + ex * x;
            if h < t { vec![base] } else { vec![base + ey * h, base - ey * h] }
        }
    }
}

fn circles_on_axis(frame: &Frame, pts: Vec<Vec2>) -> Ssi {
    let mut out: Vec<Vec2> = Vec::new();
    for p in pts {
        let q = v2(p.x.abs(), p.y);
        if q.x > tol::LINEAR && !out.iter().any(|o| o.distance(q) < tol::LINEAR) {
            out.push(q);
        }
    }
    if out.is_empty() {
        return Ssi::None;
    }
    Ssi::Curves(out.into_iter().map(|q| Curve::Circle { frame: Frame { origin: frame.origin + frame.z * q.y, ..*frame }, radius: q.x }).collect())
}

/// A sphere is a surface of revolution about any line through its centre: turn its frame to
/// share `other`'s axis direction (or, for two spheres, the line between the centres).
fn sphere_on_axis(a: &Surface, b: &Surface) -> (Surface, Surface) {
    let turn = |s: &Surface, z: Vec3| match *s {
        Surface::Sphere { frame, radius } => Surface::Sphere { frame: Frame::from_normal(frame.origin, z), radius },
        ref other => other.clone(),
    };
    match (a, b) {
        (Surface::Sphere { frame: fa, .. }, Surface::Sphere { frame: fb, .. }) => {
            let d = fb.origin - fa.origin;
            let z = if d.length() > 1e-9 { d.normalized() } else { fa.z };
            (turn(a, z), turn(b, z))
        }
        (Surface::Sphere { .. }, Surface::Plane { .. }) | (Surface::Plane { .. }, Surface::Sphere { .. }) => {
            let pz = if matches!(a, Surface::Plane { .. }) { a.frame().z } else { b.frame().z };
            (turn(a, pz), turn(b, pz))
        }
        (Surface::Sphere { .. }, o) => (turn(a, o.frame().z), b.clone()),
        (o, Surface::Sphere { .. }) => (a.clone(), turn(b, o.frame().z)),
        _ => (a.clone(), b.clone()),
    }
}

/// Two surfaces of revolution on one axis, or a plane across the axis of one.
fn coaxial(a: &Surface, b: &Surface) -> Option<Ssi> {
    let (a, b) = sphere_on_axis(a, b);
    let (a, b) = (&a, &b);
    let (fa, ma, mb) = match (revolution_meridian(a), revolution_meridian(b)) {
        (Some((fa, ma)), Some((fb, mb))) => {
            if fa.z.cross(fb.z).length() > PAR {
                return None;
            }
            let off = fb.origin - fa.origin;
            if (off - fa.z * off.dot(fa.z)).length() > tol::LINEAR {
                return None;
            }
            let sign = if fa.z.dot(fb.z) > 0.0 { 1.0 } else { -1.0 };
            (fa, ma, mb.moved(off.dot(fa.z), sign))
        }
        (Some((f, m)), None) | (None, Some((f, m))) => {
            let plane = if matches!(a, Surface::Plane { .. }) { a } else { b };
            let Surface::Plane { frame: pf } = *plane else { return None };
            if pf.z.cross(f.z).length() > PAR {
                return None;
            }
            let h = (pf.origin - f.origin).dot(f.z);
            (f, m, Meridian::Line { p: v2(0.0, h), d: v2(1.0, 0.0) })
        }
        (None, None) => return None,
    };
    if ma.same(&mb) || ma.same(&mb.mirrored()) {
        return Some(Ssi::SameDomain);
    }
    let mut pts = meridian_points(&ma, &mb);
    pts.extend(meridian_points(&ma, &mb.mirrored()));
    Some(circles_on_axis(&fa, pts))
}

/// A plane along the axis of a surface of revolution: through it (meridian sections), or
/// beside it (a sphere gives a circle, a torus can only touch).
fn plane_revolution(pf: &Frame, s: &Surface) -> Option<Ssi> {
    let n = pf.z;
    if let Surface::Sphere { frame, radius } = *s {
        let dist = (frame.origin - pf.origin).dot(n);
        if dist.abs() > radius - tol::LINEAR {
            return Some(Ssi::None);
        }
        let c = frame.origin - n * dist;
        let fr = Frame::from_normal(c, n);
        return Some(Ssi::Curves(vec![Curve::Circle { frame: fr, radius: (radius * radius - dist * dist).sqrt() }]));
    }
    let (f, _) = revolution_meridian(s)?;
    if n.dot(f.z).abs() > PAR {
        return cone_rulings(pf, s); // slanted: no other closed form here
    }
    let dist = (f.origin - pf.origin).dot(n);
    if dist.abs() > tol::LINEAR {
        // Beside the axis.
        return match *s {
            Surface::Torus { major, minor, .. } if dist.abs() >= major + minor - tol::LINEAR => Some(Ssi::None),
            _ => None,
        };
    }
    // Through the axis: the meridian on both sides, e = the in-plane radial direction.
    let e = n.cross(f.z).normalized();
    let o = f.origin;
    match *s {
        Surface::Cone { radius, half_angle, .. } => {
            let (sa, ca) = half_angle.dsin_cos();
            let mut out = Vec::new();
            for side in [e, -e] {
                out.push(Curve::Line { origin: o + side * radius, dir: (side * sa + f.z * ca).normalized() });
            }
            Some(Ssi::Curves(out))
        }
        Surface::Torus { major, minor, .. } => {
            let mut out = Vec::new();
            for side in [e, -e] {
                // t is the torus v: center + r (cos v side + sin v z).
                let fr = Frame { origin: o + side * major, x: side, y: f.z, z: side.cross(f.z) };
                out.push(Curve::Circle { frame: fr, radius: minor });
            }
            Some(Ssi::Curves(out))
        }
        _ => None,
    }
}

/// A slanted plane through a cone's point: the two straight lines it cuts, or the one it
/// touches the cone along (the side of a drafted box against its rounded corner). As a `Section`
/// that touch is round-off over round-off: its angle hardly moves while its height runs anywhere.
fn cone_rulings(pf: &Frame, s: &Surface) -> Option<Ssi> {
    let Surface::Cone { frame: f, radius, half_angle } = *s else { return None };
    let (sa, ca) = half_angle.dsin_cos();
    if sa.abs() < 1e-9 {
        return None;
    }
    let tip = f.origin - f.z * (radius * ca / sa);
    if (tip - pf.origin).dot(pf.z).abs() > SEPARATE {
        return None;
    }
    // The line at angle `t` from the normal's own direction round the axis lies in the plane
    // where cos t is this.
    let k = pf.z.dot(f.z);
    let e = pf.z - f.z * k;
    let across = e.length();
    if across < PAR {
        return None;
    }
    let (e, w) = (e / across, f.z.cross(e / across));
    let c = -k * ca / (sa * across);
    let line = |c: f64, s: f64| {
        let out = e * c + w * s;
        Curve::Line { origin: f.origin + out * radius, dir: (out * sa + f.z * ca).normalized() }
    };
    // (Closer to a touch than the first, the two lines are one: under 1e-6 of the radius apart.)
    if (c.abs() - 1.0).abs() < 5e-13 {
        return Some(Ssi::Curves(vec![line(c.signum(), 0.0)]));
    }
    // (Too near to one for the point's own round-off to be told from the angle between them.)
    if c.abs() > 1.0 - 1e-6 {
        return None;
    }
    let s = (1.0 - c * c).sqrt();
    Some(Ssi::Curves(vec![line(c, s), line(c, -s)]))
}

fn plane_plane(a: &Frame, b: &Frame) -> Ssi {
    let (n1, n2) = (a.z, b.z);
    let dir = n1.cross(n2);
    if dir.length() < PAR {
        return if ((b.origin - a.origin).dot(n1)).abs() < tol::LINEAR {
            Ssi::SameDomain
        } else {
            Ssi::None
        };
    }
    let (d1, d2) = (n1.dot(a.origin), n2.dot(b.origin));
    let (n11, n22, n12) = (n1.dot(n1), n2.dot(n2), n1.dot(n2));
    let det = n11 * n22 - n12 * n12;
    let p = (n1 * (d1 * n22 - d2 * n12) + n2 * (d2 * n11 - d1 * n12)) / det;
    Ssi::Curves(vec![Curve::Line {
        origin: p,
        dir: dir.normalized(),
    }])
}

fn plane_cylinder(p: &Frame, c: &Frame, r: f64) -> Ssi {
    let (n, a) = (p.z, c.z);
    if n.cross(a).length() < PAR {
        // Perpendicular: a circle, parameterised like the cylinder (t = u).
        let h = (p.origin - c.origin).dot(a);
        let frame = Frame {
            origin: c.origin + a * h,
            ..*c
        };
        return Ssi::Curves(vec![Curve::Circle { frame, radius: r }]);
    }
    if n.dot(a).abs() < PAR {
        // Parallel to the axis: 0, 1 or 2 lines.
        let delta = (c.origin - p.origin).dot(n);
        if delta.abs() > r + SEPARATE {
            return Ssi::None;
        }
        let foot = c.origin - n * delta;
        let w = (r * r - delta * delta).max(0.0).sqrt();
        let lat = a.cross(n).normalized();
        // (In by no more than round-off is touching: see `cyl_cyl`.)
        if delta.abs() > r - SEPARATE || w < tol::LINEAR {
            return Ssi::Curves(vec![Curve::Line {
                origin: foot,
                dir: a,
            }]);
        }
        return Ssi::Curves(vec![
            Curve::Line {
                origin: foot + lat * w,
                dir: a,
            },
            Curve::Line {
                origin: foot - lat * w,
                dir: a,
            },
        ]);
    }
    Ssi::Unsupported("a flat face cuts a round feature at a slant".into())
}

fn cyl_cyl(f1: &Frame, r1: f64, f2: &Frame, r2: f64) -> Ssi {
    if f1.z.cross(f2.z).length() > PAR {
        if let Some((o, _)) = equal_crossing(f1, r1, f2, r2) {
            let cut = |n: Vec3| {
                let plane = Surface::Plane { frame: Frame::from_normal(o, n.normalized()) };
                Curve::Section(Section::new(*f1, r1, 0.0, plane, 0, 0.0))
            };
            return Ssi::Curves(vec![cut(f1.z - f2.z), cut(f1.z + f2.z)]);
        }
        return Ssi::Unsupported(
            "two round features cross each other, like cross-drilled holes".into(),
        );
    }
    let d = f2.origin - f1.origin;
    let off = d - f1.z * d.dot(f1.z); // axis-to-axis offset
    let dist = off.length();
    if dist < tol::LINEAR {
        return if (r1 - r2).abs() < tol::LINEAR {
            Ssi::SameDomain
        } else {
            Ssi::None
        };
    }
    if dist > r1 + r2 + SEPARATE || dist < (r1 - r2).abs() - SEPARATE {
        return Ssi::None;
    }
    // Circle–circle in the cross-section.
    let ex = off / dist;
    let ey = f1.z.cross(ex);
    let x = (dist * dist + r1 * r1 - r2 * r2) / (2.0 * dist);
    let h = (r1 * r1 - x * x).max(0.0).sqrt();
    let base = f1.origin + ex * x;
    // (Into each other by no more than round-off is touching, as apart by that is: the half chord is
    // the square root of it, 2e-5 mm for 1e-11, and two lines that close leave a strip nothing can place.)
    let touch = dist > r1 + r2 - SEPARATE || dist < (r1 - r2).abs() + SEPARATE;
    if touch || h < tol::LINEAR {
        return Ssi::Curves(vec![Curve::Line {
            origin: base,
            dir: f1.z,
        }]);
    }
    Ssi::Curves(vec![
        Curve::Line {
            origin: base + ey * h,
            dir: f1.z,
        },
        Curve::Line {
            origin: base - ey * h,
            dir: f1.z,
        },
    ])
}

/// Two cylinders of one radius whose axes cross (cross-drilled holes of one size, radial
/// holes through a tube): every point at distance r from both axes has (p.a1)^2 = (p.a2)^2
/// about the crossing point o, so the intersection is two ellipses, each the first cylinder
/// cut by a plane through o (normals a1 - a2 and a1 + a2). A plane section has one height
/// per angle round the cylinder, so the curves are exact and well placed through the two
/// points where the cylinders touch (o +- r (a1 x a2)), where the ellipses cross; the general
/// section's two branches meet there with a square-root turn, placed only to 1e-7 mm.
/// Returns o and those two points.
fn equal_crossing(f1: &Frame, r1: f64, f2: &Frame, r2: f64) -> Option<(Vec3, [Vec3; 2])> {
    if (r1 - r2).abs() > 1e-12 * r1.max(r2) {
        return None;
    }
    // Closest points of the two axes; they must meet.
    let (a1, a2) = (f1.z, f2.z);
    let w = f1.origin - f2.origin;
    let (b, d, e) = (a1.dot(a2), a1.dot(w), a2.dot(w));
    let den = 1.0 - b * b;
    if den < 1e-12 {
        return None;
    }
    let (s, t) = ((b * e - d) / den, (e - b * d) / den);
    let (p1, p2) = (f1.origin + a1 * s, f2.origin + a2 * t);
    if p1.distance(p2) > 1e-9 {
        return None;
    }
    let o = (p1 + p2) * 0.5;
    let n = a1.cross(a2).normalized() * r1;
    Some((o, [o + n, o - n]))
}

/// Points where the curves of one surface pair cross each other, which the pieces of those
/// curves must be split at (they are vertices of the result): the touching points of two
/// crossing cylinders of one radius (`equal_crossing`).
pub fn self_crossings(a: &Surface, b: &Surface) -> Vec<Vec3> {
    if let (Surface::Cylinder { frame: f1, radius: r1 }, Surface::Cylinder { frame: f2, radius: r2 }) = (a, b)
        && f1.z.cross(f2.z).length() > PAR
        && let Some((_, pts)) = equal_crossing(f1, *r1, f2, *r2)
    {
        return pts.to_vec();
    }
    Vec::new()
}

/// Points where two curves meet, as (t on a, t on b). Overlapping curves return no points:
/// overlaps are found by splitting at shared vertices and merging equal edges.
pub static PROF_NS: [std::sync::atomic::AtomicU64; 4] = [const { std::sync::atomic::AtomicU64::new(0) }; 4];
pub fn prof_add(i: usize, t: std::time::Instant) {
    PROF_NS[i].fetch_add(t.elapsed().as_nanos() as u64, std::sync::atomic::Ordering::Relaxed);
}

pub fn curves(a: &Curve, b: &Curve) -> Vec<(f64, f64)> {
    curves_timed(a, b, None)
}

/// `curves`, for a caller that keeps only the meetings inside the box `near` (each lo..hi):
/// meetings elsewhere may be left out, and searching for them is skipped where that is
/// what costs (along a section or a spline). The meetings inside are the same.
pub fn curves_near(a: &Curve, b: &Curve, near: &(Vec3, Vec3)) -> Vec<(f64, f64)> {
    curves_timed(a, b, Some(near))
}

fn curves_timed(a: &Curve, b: &Curve, near: Option<&(Vec3, Vec3)>) -> Vec<(f64, f64)> {
    let t0 = std::time::Instant::now();
    let r = curves_inner(a, b, near);
    prof_add(if matches!(a, Curve::Spline(_)) || matches!(b, Curve::Spline(_)) { 1 } else { 0 }, t0);
    r
}

fn curves_inner(a: &Curve, b: &Curve, near: Option<&(Vec3, Vec3)>) -> Vec<(f64, f64)> {
    let mut out = Vec::new();
    // A curve with itself (an edge two bodies share, as a blend's tool does its edge with the
    // part): searched for by its values, it would seem to meet itself all along, wherever
    // round-off puts one copy on the other side.
    if matches!(a, Curve::Spline(_) | Curve::Section(_)) && a == b {
        return out;
    }
    match (a, b) {
        (Curve::Spline(_), _) | (_, Curve::Spline(_)) => return crate::march::curve_meets_near(a, b, near),
        (Curve::Section(sa), _) => return section_meets(sa, b, near),
        (_, Curve::Section(sb)) => return section_meets(sb, a, near).into_iter().map(|(s, t)| (t, s)).collect(),
        (
            &Curve::Line {
                origin: o1,
                dir: d1,
            },
            &Curve::Line {
                origin: o2,
                dir: d2,
            },
        ) => {
            let n = d1.cross(d2);
            let nn = n.dot(n);
            if nn < PAR * PAR {
                return out;
            }
            let w = o2 - o1;
            let t1 = w.cross(d2).dot(n) / nn;
            let t2 = w.cross(d1).dot(n) / nn;
            if (o1 + d1 * t1).distance(o2 + d2 * t2) < tol::LINEAR {
                out.push((t1, t2));
            }
        }
        (Curve::Line { .. }, Curve::Circle { .. }) => {
            for (s, t) in line_circle(a, b) {
                out.push((s, t));
            }
        }
        (Curve::Circle { .. }, Curve::Line { .. }) => {
            for (s, t) in line_circle(b, a) {
                out.push((t, s));
            }
        }
        (
            &Curve::Circle {
                frame: f1,
                radius: r1,
            },
            &Curve::Circle {
                frame: f2,
                radius: r2,
            },
        ) => {
            let coplanar = f1.z.cross(f2.z).length() < PAR
                && (f2.origin - f1.origin).dot(f1.z).abs() < tol::LINEAR;
            if coplanar {
                let c2 = f1.to_local(f2.origin);
                let d = (c2.x * c2.x + c2.y * c2.y).sqrt();
                if d < tol::LINEAR || d > r1 + r2 + tol::LINEAR || d < (r1 - r2).abs() - tol::LINEAR
                {
                    return out;
                }
                let x = (d * d + r1 * r1 - r2 * r2) / (2.0 * d);
                let h = (r1 * r1 - x * x).max(0.0).sqrt();
                let (ex, ey) = (v2(c2.x / d, c2.y / d), v2(-c2.y / d, c2.x / d));
                // (Into each other by no more than round-off is touching: see `cyl_cyl`.)
                let touch = d > r1 + r2 - SEPARATE || d < (r1 - r2).abs() + SEPARATE;
                let hs: &[f64] = if touch || h < tol::LINEAR { &[0.0] } else { &[h, -h] };
                for &hh in hs {
                    let pl = ex * x + ey * hh;
                    let p = f1.to_world(v3(pl.x, pl.y, 0.0));
                    out.push((a.project(p), b.project(p)));
                }
            } else {
                // Points of circle a on b's plane: A cos t + B sin t + C = 0.
                let (aa, bb, cc) = (
                    r1 * f1.x.dot(f2.z),
                    r1 * f1.y.dot(f2.z),
                    (f1.origin - f2.origin).dot(f2.z),
                );
                for t in trig_roots(aa, bb, cc) {
                    let p = a.eval(t);
                    if (p.distance(f2.origin) - r2).abs() < tol::LINEAR {
                        out.push((t, b.project(p)));
                    }
                }
            }
        }
    }
    out
}

fn line_circle(l: &Curve, c: &Curve) -> Vec<(f64, f64)> {
    let (&Curve::Line { origin: o, dir: d }, &Curve::Circle { frame, radius: r }) = (l, c) else {
        unreachable!()
    };
    let mut out = Vec::new();
    let dn = d.dot(frame.z);
    if dn.abs() > PAR {
        let s = (frame.origin - o).dot(frame.z) / dn;
        let p = o + d * s;
        if (p.distance(frame.origin) - r).abs() < tol::LINEAR {
            out.push((s, c.project(p)));
        }
        return out;
    }
    if (o - frame.origin).dot(frame.z).abs() > tol::LINEAR {
        return out;
    }
    // In the circle's plane: the foot of the centre on the line, then the half chord. A line
    // within tolerance of tangent meets the circle once, at the foot: the half chord there is
    // the square root of round-off, far larger than the tolerance.
    let ol = frame.to_local(o);
    let dl = frame.dir_to_local(d);
    let a = dl.x * dl.x + dl.y * dl.y;
    let foot = -(ol.x * dl.x + ol.y * dl.y) / a;
    let (fx, fy) = (ol.x + dl.x * foot, ol.y + dl.y * foot);
    let h = (fx * fx + fy * fy).sqrt();
    if h > r + tol::LINEAR {
        return out;
    }
    let roots: Vec<f64> = if (h - r).abs() <= tol::LINEAR {
        vec![foot]
    } else {
        let w = (r * r - h * h).sqrt() / a.sqrt();
        vec![foot - w, foot + w]
    };
    for s in roots {
        let p = o + d * s;
        out.push((s, c.project(p)));
    }
    out
}

/// Roots of A cos t + B sin t + C = 0 in [0, 2pi).
pub(crate) fn trig_roots(a: f64, b: f64, c: f64) -> Vec<f64> {
    let m = (a * a + b * b).sqrt();
    if m < 1e-15 || c.abs() > m * (1.0 + 1e-12) {
        return vec![];
    }
    let phi = b.datan2(a);
    let x = (-c / m).clamp(-1.0, 1.0).dacos();
    let mut r = vec![(phi + x).rem_euclid(TAU)];
    if x > 1e-12 {
        r.push((phi - x).rem_euclid(TAU));
    }
    r
}

/// Ray parameters s where o + d s meets a surface.
pub fn ray_surface(o: Vec3, d: Vec3, s: &Surface) -> Vec<f64> {
    match *s {
        Surface::Plane { frame } => {
            let dn = d.dot(frame.z);
            if dn.abs() < 1e-14 {
                vec![]
            } else {
                vec![(frame.origin - o).dot(frame.z) / dn]
            }
        }
        Surface::Cylinder { frame, radius } => {
            let ol = frame.to_local(o);
            let dl = frame.dir_to_local(d);
            let a = dl.x * dl.x + dl.y * dl.y;
            if a < 1e-14 {
                return vec![];
            }
            let b = 2.0 * (ol.x * dl.x + ol.y * dl.y);
            let c = ol.x * ol.x + ol.y * ol.y - radius * radius;
            let disc = b * b - 4.0 * a * c;
            if disc < 0.0 {
                return vec![];
            }
            let sq = disc.sqrt();
            vec![(-b - sq) / (2.0 * a), (-b + sq) / (2.0 * a)]
        }
        Surface::Cone { frame, radius, half_angle } => {
            // rho = radius + z tan a  =>  x^2 + y^2 = (radius + z tan a)^2
            let (ol, dl) = (frame.to_local(o), frame.dir_to_local(d));
            let t = half_angle.dtan();
            let (r0, r1) = (radius + ol.z * t, dl.z * t);
            let a = dl.x * dl.x + dl.y * dl.y - r1 * r1;
            let b = 2.0 * (ol.x * dl.x + ol.y * dl.y - r0 * r1);
            let c = ol.x * ol.x + ol.y * ol.y - r0 * r0;
            quadratic(a, b, c)
        }
        Surface::Sphere { frame, radius } => {
            let ol = o - frame.origin;
            quadratic(d.dot(d), 2.0 * ol.dot(d), ol.dot(ol) - radius * radius)
        }
        Surface::Torus { frame, major, minor } => torus_ray(&frame, major, minor, o, d),
        Surface::Spline(ref sp) => crate::march::ray_spline(sp, o, d),
    }
}

fn quadratic(a: f64, b: f64, c: f64) -> Vec<f64> {
    if a.abs() < 1e-14 {
        return if b.abs() < 1e-14 { vec![] } else { vec![-c / b] };
    }
    let disc = b * b - 4.0 * a * c;
    if disc < 0.0 {
        return vec![];
    }
    let sq = disc.sqrt();
    vec![(-b - sq) / (2.0 * a), (-b + sq) / (2.0 * a)]
}

/// Ray against a torus: the quartic (|q|^2 + R^2 - r^2)^2 = 4 R^2 (qx^2 + qy^2), solved one
/// sheet at a time. With w = |q|^2 + R^2 - r^2 and rho = sqrt(qx^2 + qy^2) the quartic is
/// (w - 2 R rho)(w + 2 R rho): the first factor is the torus proper ((rho - R)^2 + z^2 = r^2),
/// the second the inner lemon of a spindle torus (R < r; for a ring torus it has no roots).
/// Each factor's roots are bracketed by sign changes on a fine grid over the span where the
/// ray is near the torus, then bisected. Solved as one quartic, a crossing of the torus and one
/// of the lemon a hair apart (a spindle torus whose R is far smaller than the grid step, as a
/// round of radius r on a corner of radius R just over r makes) cancel in one grid step and
/// both are lost; apart, each is found. Tangent (double) roots are not reported, nor a ray
/// through a spindle's pole, where the two sheets meet (both factors cross there, as the
/// quartic does not): callers treat those as grazing.
fn torus_ray(frame: &Frame, big: f64, small: f64, o: Vec3, d: Vec3) -> Vec<f64> {
    let (ol, dl) = (frame.to_local(o), frame.dir_to_local(d).normalized());
    let scale = frame.dir_to_local(d).length();
    let sheet = |sign: f64| {
        move |s: f64| {
            let q = ol + dl * s;
            let w = q.dot(q) + big * big - small * small;
            w - sign * 2.0 * big * (q.x * q.x + q.y * q.y).sqrt()
        }
    };
    // The torus lies inside the sphere of radius R + r about its center.
    let bound = big + small;
    let mid = -ol.dot(dl);
    let off2 = ol.dot(ol) - mid * mid;
    if off2 > bound * bound {
        return vec![];
    }
    let half = (bound * bound - off2).max(0.0).sqrt() + 1e-9;
    let (s0, s1) = (mid - half, mid + half);
    let n = ((s1 - s0) / (small * 0.05)).ceil().clamp(64.0, 20000.0) as usize;
    let roots = |f: &dyn Fn(f64) -> f64| {
        let mut out = Vec::new();
        let mut a = s0;
        let mut fa = f(a);
        for k in 1..=n {
            let b = s0 + (s1 - s0) * k as f64 / n as f64;
            let fb = f(b);
            if fa == 0.0 {
                out.push(a);
            } else if fa.signum() != fb.signum() {
                let (mut lo, mut hi, mut flo) = (a, b, fa);
                for _ in 0..100 {
                    let m = 0.5 * (lo + hi);
                    let fm = f(m);
                    if fm.signum() == flo.signum() {
                        lo = m;
                        flo = fm;
                    } else {
                        hi = m;
                    }
                    if hi - lo < 1e-13 * (1.0 + m.abs()) {
                        break;
                    }
                }
                out.push(0.5 * (lo + hi));
            }
            a = b;
            fa = fb;
        }
        out
    };
    let outer = roots(&sheet(1.0));
    // The lemon exists only inside a spindle torus.
    let lemon = if big < small { roots(&sheet(-1.0)) } else { Vec::new() };
    let pole = |s: f64, other: &[f64]| other.iter().any(|&t| (t - s).abs() <= 1e-9 * (1.0 + s.abs()));
    let mut out: Vec<f64> = outer.iter().copied().filter(|&s| !pole(s, &lemon)).chain(lemon.iter().copied().filter(|&s| !pole(s, &outer))).collect();
    out.sort_by(f64::total_cmp);
    out.into_iter().map(|s| s / scale).collect()
}

/// Exact pcurve of a line or circle lying on a surface, choosing the periodic branches so
/// the curve at parameter `t_hint` lands nearest `hint` in (u, v).
pub fn pcurve_for(c: &Curve, s: &Surface, t_hint: f64, hint: Vec2) -> Option<PCurve> {
    const ANG: f64 = 1e-9;
    let on = |p: Vec3| {
        let uv = s.project(p);
        s.eval(uv.x, uv.y).distance(p) <= 1e-6
    };
    if matches!(c, Curve::Spline(_)) || matches!(s, Surface::Spline(_)) {
        return crate::march::pcurve_projected(c, s, t_hint, hint);
    }
    if let Curve::Section(sec) = c {
        if !on(c.eval(t_hint)) {
            return None;
        }
        // Round its axis with t on its own base; elsewhere within half a turn of the middle.
        let base = sec.base_surface();
        let slope = if s.same_domain(&base, tol::LINEAR) && s.u_period().is_some() {
            if s.frame().z.dot(sec.base.z) > 0.0 { 1.0 } else { -1.0 }
        } else {
            0.0
        };
        let mut uv = s.project(c.eval(t_hint));
        if s.u_period().is_some() {
            uv.x += ((hint.x - uv.x) / TAU).round() * TAU;
        }
        if s.v_period().is_some() {
            uv.y += ((hint.y - uv.y) / TAU).round() * TAU;
        }
        let track = if slope == 0.0 && s.u_period().is_some() { crate::section_track::winding_track(sec, s, t_hint, uv) } else { None };
        return Some(PCurve::OnSurface { curve: c.clone(), surf: s.clone(), t_c: t_hint, uv_c: uv, slope, vslope: 0.0, track });
    }
    match *s {
        Surface::Spline(_) => None,
        Surface::Plane { frame } => Some(pcurve_on_plane(c, &frame)),
        Surface::Cylinder { frame, .. } | Surface::Cone { frame, .. } => {
            let (r0, ta) = match *s {
                Surface::Cylinder { radius, .. } => (radius, 0.0),
                Surface::Cone { radius, half_angle, .. } => (radius, half_angle.dtan()),
                _ => unreachable!(),
            };
            match *c {
                Curve::Spline(_) => None,
                Curve::Line { origin, dir } => {
                    // A generator: u fixed, v (the height) linear in t.
                    let h = (origin - frame.origin).dot(frame.z);
                    let rho = r0 + h * ta; // signed: negative past a cone's apex
                    let q = origin - frame.origin - frame.z * h;
                    if (q.length() - rho.abs()).abs() > 1e-6 {
                        return None;
                    }
                    let radial = match q.try_normalized() {
                        Some(e) if q.length() > 1e-9 => {
                            if rho < 0.0 { -e } else { e }
                        }
                        _ => {
                            // From a cone's apex: the generator's own way out says which
                            // side of the axis it runs on (dir = +-(radial tan a + z)).
                            let e = (dir - frame.z * dir.dot(frame.z)).try_normalized()?;
                            if dir.dot(frame.z) * ta < 0.0 { -e } else { e }
                        }
                    };
                    let g = (radial * ta + frame.z).normalized();
                    if dir.cross(g).length() > 1e-9 {
                        return None;
                    }
                    let l = frame.dir_to_local(radial);
                    let u = l.y.datan2(l.x);
                    Some(PCurve::Line { origin: v2(nearest_branch(u, hint.x), h), dir: v2(0.0, dir.dot(frame.z)) })
                }
                Curve::Circle { frame: cf, radius: r } => {
                    if cf.z.cross(frame.z).length() > ANG {
                        return None;
                    }
                    let off = cf.origin - frame.origin;
                    let h = off.dot(frame.z);
                    if (off - frame.z * h).length() > 1e-6 || (r - (r0 + h * ta).abs()).abs() > 1e-6 {
                        return None;
                    }
                    Some(latitude(&frame, &cf, h, t_hint, hint.x))
                }
                Curve::Section(_) => None,
            }
        }
        Surface::Torus { frame, major, minor } => match *c {
            Curve::Circle { frame: cf, radius: r } => {
                // Test near the edge's own middle: on a spindle torus (minor > major) the rest
                // of a meridian circle crosses the axis, where projecting no longer inverts.
                if !on(c.eval(t_hint)) || !on(c.eval(t_hint + 0.05)) {
                    return None;
                }
                let off = cf.origin - frame.origin;
                let axial = off.dot(frame.z);
                if cf.z.cross(frame.z).length() < ANG && (off - frame.z * axial).length() < 1e-6 {
                    // A latitude: v fixed. On a spindle torus (minor > major), the circle may
                    // lie on the inner branch where major + minor cos v = -r (u shifted by pi).
                    let d_out = ((r - major).dhypot(axial) - minor).abs();
                    let d_in = ((-r - major).dhypot(axial) - minor).abs();
                    let inner = major <= minor && d_in < d_out;
                    let rho = if inner { -r } else { r };
                    let v = nearest_branch(axial.datan2(rho - major), hint.y);
                    let mut pc = latitude(&frame, &cf, 0.0, t_hint, if inner { hint.x - std::f64::consts::PI } else { hint.x });
                    if let PCurve::Line { origin, .. } = &mut pc {
                        origin.y = v;
                        if inner {
                            origin.x = nearest_branch(origin.x + std::f64::consts::PI, hint.x);
                        }
                    }
                    return Some(pc);
                }
                // A meridian: u fixed, v = phi + sigma t.
                let e = (off - frame.z * axial).try_normalized()?;
                if cf.z.dot(e).abs() > 1e-6 || ((off - frame.z * axial).length() - major).abs() > 1e-6 {
                    return None;
                }
                let u = nearest_branch(frame.dir_to_local(e).y.datan2(frame.dir_to_local(e).x), hint.x);
                let phi = cf.x.dot(frame.z).datan2(cf.x.dot(e));
                let sigma = if cf.y.dot(frame.z) * cf.x.dot(e) - cf.y.dot(e) * cf.x.dot(frame.z) > 0.0 { 1.0 } else { -1.0 };
                let v_at = phi + sigma * t_hint;
                let shift = nearest_branch(v_at, hint.y) - v_at;
                Some(PCurve::Line { origin: v2(u, phi + shift), dir: v2(0.0, sigma) })
            }
            Curve::Line { .. } | Curve::Section(_) | Curve::Spline(_) => None,
        },
        Surface::Sphere { frame, .. } => match *c {
            Curve::Circle { frame: cf, radius } => {
                let off = cf.origin - frame.origin;
                if cf.z.cross(frame.z).length() > ANG || (off - frame.z * off.dot(frame.z)).length() > 1e-6 {
                    // Any other circle on the sphere: a projected pcurve, if it lies on it.
                    if !(0..4).all(|k| on(c.eval(k as f64 * std::f64::consts::FRAC_PI_2))) {
                        return None;
                    }
                    let _ = radius;
                    let mut uv = s.project(c.eval(t_hint));
                    uv.x += ((hint.x - uv.x) / TAU).round() * TAU;
                    return Some(PCurve::OnSurface { curve: c.clone(), surf: s.clone(), t_c: t_hint, uv_c: uv, slope: 0.0, vslope: 0.0, track: None });
                }
                if !on(c.eval(0.0)) {
                    return None;
                }
                let p = c.eval(0.0);
                let v = s.project(p).y;
                let mut pc = latitude(&frame, &cf, 0.0, t_hint, hint.x);
                if let PCurve::Line { origin, .. } = &mut pc {
                    origin.y = v;
                }
                Some(pc)
            }
            Curve::Line { .. } | Curve::Section(_) | Curve::Spline(_) => None,
        },
    }
}

/// Pcurve of a circle about a surface's own axis: v = `v`, u = phase + sgn t on the branch
/// that puts u(t_hint) nearest `u_hint`.
fn latitude(frame: &Frame, cf: &Frame, v: f64, t_hint: f64, u_hint: f64) -> PCurve {
    let sgn = cf.z.dot(frame.z).signum();
    let xl = frame.dir_to_local(cf.x);
    let phase = xl.y.datan2(xl.x);
    let u_at = phase + sgn * t_hint;
    let shift = nearest_branch(u_at, u_hint) - u_at;
    PCurve::Line { origin: v2(phase + shift, v), dir: v2(sgn, 0.0) }
}

fn nearest_branch(u: f64, hint: f64) -> f64 {
    u + ((hint - u) / TAU).round() * TAU
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plane_plane_line_lies_on_both() {
        let a = Surface::Plane {
            frame: Frame::WORLD,
        };
        let b = Surface::Plane {
            frame: Frame::new(v3(0.0, 2.0, 0.0), v3(0.0, 1.0, 1.0), Vec3::X),
        };
        let Ssi::Curves(c) = surfaces(&a, &b) else {
            panic!()
        };
        for t in [-3.0, 0.0, 5.0] {
            let p = c[0].eval(t);
            for s in [&a, &b] {
                let uv = s.project(p);
                assert!(s.eval(uv.x, uv.y).distance(p) < 1e-12);
            }
        }
    }

    #[test]
    fn plane_cylinder_cases() {
        let cyl = Surface::Cylinder {
            frame: Frame::WORLD,
            radius: 2.0,
        };
        let perp = Surface::Plane {
            frame: Frame::WORLD.offset(v3(0.0, 0.0, 3.0)),
        };
        let Ssi::Curves(c) = surfaces(&perp, &cyl) else {
            panic!()
        };
        assert!(matches!(c[0], Curve::Circle { radius, .. } if radius == 2.0));
        let par = Surface::Plane {
            frame: Frame::new(v3(1.0, 0.0, 0.0), Vec3::X, Vec3::Y),
        };
        let Ssi::Curves(c) = surfaces(&par, &cyl) else {
            panic!()
        };
        assert_eq!(c.len(), 2);
        for l in c {
            assert!((l.eval(0.0).x - 1.0).abs() < 1e-12);
            assert!(((l.eval(0.0).y).abs() - 3f64.sqrt()).abs() < 1e-12);
        }
        let slant = Surface::Plane {
            frame: Frame::new(Vec3::ZERO, v3(0.0, 1.0, 1.0), Vec3::X),
        };
        assert!(matches!(surfaces(&slant, &cyl), Ssi::Curves(ref c) if matches!(c[..], [Curve::Section(_)])));
    }

    #[test]
    fn curve_pairs() {
        let l = Curve::Line {
            origin: v3(-5.0, 1.0, 0.0),
            dir: Vec3::X,
        };
        let c = Curve::Circle {
            frame: Frame::WORLD,
            radius: 2.0,
        };
        let hits = curves(&l, &c);
        assert_eq!(hits.len(), 2);
        for (s, t) in hits {
            assert!(l.eval(s).distance(c.eval(t)) < 1e-12);
        }
        let c2 = Curve::Circle {
            frame: Frame::WORLD.offset(v3(3.0, 0.0, 0.0)),
            radius: 2.0,
        };
        let hits = curves(&c, &c2);
        assert_eq!(hits.len(), 2);
        for (s, t) in hits {
            assert!(c.eval(s).distance(c2.eval(t)) < 1e-12);
        }
        let vertical = Curve::Circle {
            frame: Frame::new(v3(2.0, 0.0, 1.0), Vec3::Y, Vec3::X),
            radius: 1.0,
        };
        let hits = curves(&c, &vertical);
        assert_eq!(hits.len(), 1);
    }

    /// The exact window of a plane across a torus's tube circles matches the sampled
    /// discriminant of its section, slanted or along the axis.
    #[test]
    fn tube_window_matches_samples() {
        let tf = Frame::new(v3(0.0, 0.0, 7.0), Vec3::Z, Vec3::X);
        for (o, n) in [
            (v3(22.0, 0.0, 0.0), v3(0.2, 0.98, 0.0)),
            (v3(3.0, 1.0, 7.5), v3(0.6, 0.1, 0.5)),
            (v3(18.0, 0.0, 0.0), v3(1.0, 0.3, 0.2)),
        ] {
            let n = n.normalized();
            let pf = Frame::from_normal(o, n);
            let w = tube_window(&tf, 17.0, 3.0, &pf).unwrap_or_else(|| panic!("no window for {o:?} {n:?}"));
            let sec = Section::new(tf, 17.0, 0.0, Surface::Plane { frame: pf }, 1, 3.0);
            const M: usize = 400_000;
            let defined: Vec<bool> = (0..M).map(|k| sec.disc(TAU * k as f64 / M as f64) >= 0.0).collect();
            // The shortest run of defined samples, round the circle.
            let start = defined.iter().position(|d| !d).unwrap();
            let (mut run, mut best) = (0usize, usize::MAX);
            for k in 0..=M {
                if defined[(start + k) % M] { run += 1 } else if run > 0 { best = best.min(run); run = 0 }
            }
            let sampled = best as f64 * TAU / M as f64;
            assert!((sampled - w).abs() < 1e-4, "window {w} sampled {sampled}");
        }
    }

    #[test]
    fn pcurves_on_cylinder_follow_hint() {
        let f = Frame::WORLD;
        let s = Surface::Cylinder {
            frame: f,
            radius: 2.0,
        };
        let c = Curve::Circle {
            frame: f.offset(v3(0.0, 0.0, 4.0)),
            radius: 2.0,
        };
        let pc = pcurve_for(&c, &s, 0.5, v2(0.5 + TAU, 0.0)).unwrap();
        let uv = pc.eval(0.5);
        assert!((uv.x - (0.5 + TAU)).abs() < 1e-12 && (uv.y - 4.0).abs() < 1e-12);
        let l = Curve::Line {
            origin: v3(0.0, 2.0, 0.0),
            dir: -Vec3::Z,
        };
        let pc = pcurve_for(&l, &s, 0.0, v2(1.5, 0.0)).unwrap();
        assert!((pc.eval(0.0).x - std::f64::consts::FRAC_PI_2).abs() < 1e-12);
        assert!((pc.eval(1.0).y + 1.0).abs() < 1e-12);
    }
}

// ---------------------------------------------------------------------------------------
// Sections: a cylinder or cone (the base) against a quadric with no closed-form meeting.
// The curve is a graph over the base's angle t; see `Section`.

fn section(a: &Surface, b: &Surface) -> Option<Ssi> {
    // A plane across a torus off its axis: on each tube circle (angle t about the axis) the
    // plane cuts at two tube angles, in closed form.
    if let (Surface::Torus { frame, major, minor }, Surface::Plane { .. }) | (Surface::Plane { .. }, Surface::Torus { frame, major, minor }) = (a, b) {
        let other = if matches!(a, Surface::Plane { .. }) { a.clone() } else { b.clone() };
        const N: usize = 1440;
        if let Surface::Plane { frame: pf } = &other
            && tube_window(frame, *major, *minor, pf).is_some_and(|w| w < 8.0 * TAU / N as f64)
        {
            // The curve runs round the tube while the angle about the axis hardly moves (a
            // plane along the axis, close to it): a graph over that angle is too steep for
            // the samplers that place its ends and meetings (`section_breaks`, `curves`,
            // steps of TAU / 1440 and finer). March it instead.
            return None;
        }
        let mk = |branch: i8| Section::new(*frame, *major, 0.0, other.clone(), branch, *minor);
        let up = mk(1);
        if (0..N).all(|k| up.disc(TAU * k as f64 / N as f64) < 0.0) {
            return Some(Ssi::None);
        }
        return Some(Ssi::Curves(vec![Curve::Section(mk(1)), Curve::Section(mk(-1))]));
    }
    let as_base = |s: &Surface| match *s {
        Surface::Cylinder { frame, radius } => Some((frame, radius, 0.0, 0)),
        Surface::Cone { frame, radius, half_angle } => Some((frame, radius, half_angle.dtan(), 1)),
        _ => None,
    };
    // Prefer a cylinder for the base, the narrower of two: its curve then goes round it once.
    let mut cands = Vec::new();
    for (x, y) in [(a, b), (b, a)] {
        if let Some(base) = as_base(x)
            && y.implicit(base.0.origin).is_some()
        {
            cands.push((base, y.clone()));
        }
    }
    let ((frame, radius, slope, _), other) = cands.into_iter().min_by(|p, q| (p.0.3, p.0.1).partial_cmp(&(q.0.3, q.0.1)).unwrap())?;
    let mk = |branch: i8| Section::new(frame, radius, slope, other.clone(), branch, 0.0);
    if matches!(other, Surface::Plane { .. }) {
        let s0 = mk(0);
        // Linear in the height: one point per angle. Where the plane runs along one of the
        // cone's generators the point goes off to infinity (a hyperbola or parabola); the
        // curve is broken there (`section_breaks`) and only its pieces in the faces kept.
        return Some(Ssi::Curves(vec![Curve::Section(s0)]));
    }
    if matches!(other, Surface::Torus { .. }) {
        return torus_section(mk);
    }
    let hi = mk(1);
    const N: usize = 720;
    let ds: Vec<f64> = (0..N).map(|k| hi.disc(TAU * k as f64 / N as f64)).collect();
    let scale = ds.iter().fold(0.0f64, |m, d| m.max(d.abs())).max(1e-300);
    if ds.iter().all(|&d| d < -1e-12 * scale) {
        // Check the samples did not miss a narrow window.
        return Some(Ssi::None);
    }
    Some(Ssi::Curves(vec![Curve::Section(hi), Curve::Section(mk(-1))]))
}

/// The narrowest window of angles about a torus's axis over which plane `pf` cuts its tube
/// circles (each window holds one loop of the section), exactly; None where it cuts none or
/// cuts every one. On the tube circle at angle t, with u = n . e(t) the plane normal's part
/// along the radial direction, the plane meets the circle where
/// (r u)^2 + (r n.z)^2 >= (K - R u)^2, K = n . (plane point - centre): a concave quadratic
/// in u, so an interval of u, and u = A cos(t - tau).
fn tube_window(frame: &Frame, major: f64, minor: f64, pf: &Frame) -> Option<f64> {
    let n = pf.z;
    let nz = n.dot(frame.z);
    let a = (n - frame.z * nz).length();
    if a < 1e-12 {
        return None;
    }
    let k = n.dot(pf.origin - frame.origin);
    // f(u) = (r^2 - R^2) u^2 + 2 K R u + r^2 nz^2 - K^2 >= 0.
    let (qa, qb, qc) = (minor * minor - major * major, 2.0 * k * major, minor * minor * nz * nz - k * k);
    let disc = qb * qb - 4.0 * qa * qc;
    if !(qa < 0.0) || disc <= 0.0 {
        return None;
    }
    let (r1, r2) = ((-qb + disc.sqrt()) / (2.0 * qa), (-qb - disc.sqrt()) / (2.0 * qa));
    let (c1, c2) = ((r1.min(r2) / a).max(-1.0), (r1.max(r2) / a).min(1.0));
    if c1 >= c2 {
        return None;
    }
    Some(match (c1 <= -1.0, c2 >= 1.0) {
        (true, true) => return None,
        (false, true) => 2.0 * c1.dacos(),
        (true, false) => 2.0 * (std::f64::consts::PI - c2.dacos()),
        (false, false) => c1.dacos() - c2.dacos(),
    })
}

impl SectionExt for Section {
    fn base_surface(&self) -> Surface {
        if self.tube > 0.0 {
            Surface::Torus { frame: self.base, major: self.radius, minor: self.tube }
        } else if self.slope == 0.0 {
            Surface::Cylinder { frame: self.base, radius: self.radius }
        } else {
            Surface::Cone { frame: self.base, radius: self.radius, half_angle: self.slope.datan() }
        }
    }
}

/// A cylinder or cone meeting a torus: up to four points on each of the base's lines, two
/// pairs on either side of the quartic's middle turning point. Refused where a pair changes
/// sides (the quartic's shape changes from two wells to one where the curve is).
fn torus_section(mk: impl Fn(i8) -> Section) -> Option<Ssi> {
    const N: usize = 1440;
    let t = |k: usize| TAU * k as f64 / N as f64;
    let mut out = Vec::new();
    for pair in [1i8, 2] {
        let s = mk(pair);
        if (0..N).any(|k| s.disc(t(k)) >= 0.0) {
            out.push(Curve::Section(mk(pair)));
            out.push(Curve::Section(mk(-pair)));
        }
    }
    // The pairs must keep their sides: count the quartic's turning points along the way and
    // refuse where it changes while a root is near.
    let up = mk(1);
    let wells = |x: f64| {
        let c = up.quartic(x);
        let d1 = [c[1], 2.0 * c[2], 3.0 * c[3], 4.0 * c[4]];
        let b = 1.0 + c[..4].iter().fold(0.0f64, |m, k| m.max((k / c[4]).abs()));
        ploceus_geom::real_roots(&d1, -b, b).len()
    };
    let mut prev = wells(t(0));
    for k in 1..=N {
        let w = wells(t(k));
        if w != prev && (up.disc(t(k)) >= 0.0 || up.disc(t(k - 1)) >= 0.0 || mk(2).disc(t(k)) >= 0.0 || mk(2).disc(t(k - 1)) >= 0.0) {
            return None;
        }
        prev = w;
    }
    Some(if out.is_empty() { Ssi::None } else { Ssi::Curves(out) })
}

/// Angles where a plane section of a cone runs off to infinity: where the plane is parallel
/// to the generator there (the height's slope c1 is zero).
fn section_poles(sec: &Section) -> Vec<f64> {
    const N: usize = 1440;
    let t = |k: usize| TAU * k as f64 / N as f64;
    let c1 = |x: f64| sec.coeffs(x).1;
    let cs: Vec<f64> = (0..=N).map(|k| c1(t(k))).collect();
    let scale = cs.iter().fold(0.0f64, |m, d| m.max(d.abs())).max(1e-300);
    let mut out: Vec<f64> = Vec::new();
    for k in 0..N {
        let (a, b) = (cs[k], cs[k + 1]);
        if (a < 0.0) != (b < 0.0) {
            let (mut lo, mut hi) = (t(k), t(k + 1));
            for _ in 0..80 {
                let m = (lo + hi) / 2.0;
                if (c1(m) < 0.0) == (a < 0.0) { lo = m } else { hi = m }
            }
            out.push(((lo + hi) / 2.0).rem_euclid(TAU));
        }
    }
    // Touching zero (a parabola): a minimum of |c1| that reaches zero.
    for k in 0..N {
        let (p, c, n) = (cs[(k + N - 1) % N].abs(), cs[k].abs(), cs[k + 1].abs());
        if c <= p && c <= n && c < 1e-3 * scale {
            let (mut x0, mut x1) = (t(k) - TAU / N as f64, t(k) + TAU / N as f64);
            for _ in 0..100 {
                let m1 = x0 + (x1 - x0) * 0.382;
                let m2 = x0 + (x1 - x0) * 0.618;
                if c1(m1).abs() < c1(m2).abs() { x1 = m2 } else { x0 = m1 }
            }
            let m = ((x0 + x1) / 2.0).rem_euclid(TAU);
            if c1(m).abs() < 1e-9 * scale && !out.iter().any(|&o| (o - m).abs() < 1e-6) {
                out.push(m);
            }
        }
    }
    out
}

pub trait SectionExt {
    fn base_surface(&self) -> Surface;
}

/// Angles in [0, 2pi) where a section's two branches meet: where the discriminant crosses
/// zero (the curve turns there) or touches it (two loops cross, as for equal cylinders).
pub fn section_breaks(sec: &Section) -> Vec<f64> {
    section_sampling(sec).breaks.get_or_init(|| breaks_of(sec)).clone()
}

/// [`crate::boolean`]'s box round the whole of a section, made by `make` once.
pub(crate) fn section_box(sec: &Section, make: impl FnOnce() -> (Vec3, Vec3)) -> (Vec3, Vec3) {
    *section_sampling(sec).whole.get_or_init(make)
}

fn breaks_of(sec: &Section) -> Vec<f64> {
    if sec.branch == 0 {
        return section_poles(sec);
    }
    const N: usize = 1440;
    let t = |k: usize| TAU * k as f64 / N as f64;
    // The last sample is the first again: at 0 and 2pi the discriminant can round to opposite
    // signs, which would hide a break right at the wrap.
    let mut ds: Vec<f64> = (0..N).map(|k| sec.disc(t(k))).collect();
    ds.push(ds[0]);
    let scale = ds.iter().fold(0.0f64, |m, d| m.max(d.abs())).max(1e-300);
    let mut out = Vec::new();
    for k in 0..N {
        let (a, b) = (ds[k], ds[k + 1]);
        if (a < 0.0) != (b < 0.0) {
            let (mut lo, mut hi) = (t(k), t(k + 1));
            for _ in 0..80 {
                let m = (lo + hi) / 2.0;
                if (sec.disc(m) < 0.0) == (a < 0.0) { lo = m } else { hi = m }
            }
            out.push((lo + hi) / 2.0);
        }
    }
    // Touching zero from above: a local minimum that reaches (nearly) zero.
    for k in 0..N {
        let (p, c, n) = (ds[(k + N - 1) % N], ds[k], ds[k + 1]);
        if c >= 0.0 && c <= p && c <= n && c < 1e-6 * scale {
            let (mut x0, mut x1) = (t(k) - TAU / N as f64, t(k) + TAU / N as f64);
            for _ in 0..100 {
                let m1 = x0 + (x1 - x0) * 0.382;
                let m2 = x0 + (x1 - x0) * 0.618;
                if sec.disc(m1) < sec.disc(m2) { x1 = m2 } else { x0 = m1 }
            }
            let m = (x0 + x1) / 2.0;
            if sec.disc(m).abs() < 1e-9 * scale && !out.iter().any(|&o: &f64| (o - m.rem_euclid(TAU)).abs() < 1e-6) {
                out.push(m.rem_euclid(TAU));
            }
        }
    }
    out
}

/// Where a section meets another curve, as (t on the section, t on the other): minima of
/// the distance between them that reach zero, found on a fine sampling and refined.
pub static MEETS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// Samples per period in `section_meets`, worked out a chunk at a time as needed.
const MEET_N: usize = 2048;
const MEET_CHUNK: usize = 32;

/// What `section_meets` needs of a section whichever curve it is tested against, each a
/// chain of root solves: its points at `MEET_N` even steps of its angle (None where the
/// branch is undefined), and where the branch ends between a defined sample and its
/// undefined neighbour (forward or back), with the point there.
struct Sampled {
    chunks: Vec<std::sync::OnceLock<Vec<Option<Vec3>>>>,
    ends: std::sync::Mutex<Vec<(usize, bool, f64, Vec3)>>,
    /// Its [`section_breaks`], and a box round it.
    breaks: std::sync::OnceLock<Vec<f64>>,
    whole: std::sync::OnceLock<(Vec3, Vec3)>,
}

impl Sampled {
    fn pt(&self, sec: &Section, k: usize) -> Option<Vec3> {
        let k = k % MEET_N;
        let c = k / MEET_CHUNK;
        self.chunks[c].get_or_init(|| (c * MEET_CHUNK..(c + 1) * MEET_CHUNK).map(|j| sec.eval_defined(TAU * j as f64 / MEET_N as f64)).collect())[k % MEET_CHUNK]
    }

    fn end(&self, sec: &Section, k: usize, forward: bool) -> (f64, Vec3) {
        if let Some(hit) = self.ends.lock().ok().and_then(|e| e.iter().find(|e| e.0 == k && e.1 == forward).map(|e| (e.2, e.3))) {
            return hit;
        }
        let (a, p) = branch_end(sec, k, forward);
        if let Ok(mut e) = self.ends.lock() {
            e.push((k, forward, a, p));
        }
        (a, p)
    }
}

/// The branch end between sample k (defined) and its neighbour one step forward or back,
/// found by bisection, and the point there.
fn branch_end(sec: &Section, k: usize, forward: bool) -> (f64, Vec3) {
    let n = MEET_N;
    let t = |k: usize| TAU * k as f64 / n as f64;
    let defined = |t: f64| sec.branch == 0 || sec.disc(t) >= 0.0;
    let (mut a, mut b) = (t(k), if forward { t(k + 1) } else { t(k) - TAU / n as f64 });
    for _ in 0..60 {
        let m = (a + b) / 2.0;
        if defined(m) { a = m } else { b = m }
    }
    (a, sec.eval(a))
}

/// A section's samples, shared by all threads: one section meets many edges, in many face
/// pairs, boolean after boolean. Kept by value (equal sections share), a few hundred.
fn section_sampling(sec: &Section) -> std::sync::Arc<Sampled> {
    use std::hash::{BuildHasher, Hasher};
    use std::sync::{Arc, LazyLock, Mutex};
    type Table = Vec<(u64, Section, Arc<Sampled>)>;
    static TABLE: LazyLock<Mutex<Table>> = LazyLock::new(|| Mutex::new(Vec::new()));
    const KEEP: usize = 256;
    let key = {
        let mut h = std::hash::BuildHasherDefault::<std::collections::hash_map::DefaultHasher>::default().build_hasher();
        let f = &sec.base;
        for x in [sec.radius, sec.slope, sec.tube, f.origin.x, f.origin.y, f.origin.z, f.z.x, f.z.y, f.z.z, f.x.x, f.x.y, f.x.z] {
            h.write_u64(x.to_bits());
        }
        h.write_i8(sec.branch);
        h.finish()
    };
    let fresh = || Arc::new(Sampled { chunks: (0..MEET_N / MEET_CHUNK).map(|_| Default::default()).collect(), ends: Mutex::new(Vec::new()), breaks: Default::default(), whole: Default::default() });
    // `pair_cache::cold`: samples worked out afresh, and not kept.
    if crate::pair_cache::is_cold() {
        return fresh();
    }
    let Ok(mut t) = TABLE.lock() else {
        return fresh();
    };
    if let Some((_, _, v)) = t.iter().find(|(k, s, _)| *k == key && s == sec) {
        return v.clone();
    }
    let v = fresh();
    if t.len() >= KEEP {
        t.remove(0);
    }
    t.push((key, sec.clone(), v.clone()));
    v
}

/// Whether the section can come within `r` of `c` at an angle in [t0, t1], from where its
/// point at each angle must lie without solving for it: on the base's line there (a
/// cylinder's generator, or a cone's, through its apex), or on the tube circle there (a
/// torus base). The distance to that line or circle changes no faster than it turns.
fn section_may_reach(sec: &Section, c: Vec3, r: f64, t0: f64, t1: f64) -> bool {
    let f = &sec.base;
    let (tm, h) = (0.5 * (t0 + t1), 0.5 * (t1 - t0));
    let (sn, cs) = tm.dsin_cos();
    let e = f.x * cs + f.y * sn;
    let lower = if sec.tube > 0.0 {
        c.distance(f.origin + e * sec.radius) - sec.radius * h - sec.tube
    } else if sec.slope == 0.0 {
        let q = c - f.origin;
        (q - f.z * q.dot(f.z) - e * sec.radius).length() - sec.radius * h
    } else {
        let w = c - (f.origin - f.z * (sec.radius / sec.slope));
        let b = e * sec.slope + f.z;
        let k = (1.0 + sec.slope * sec.slope).sqrt();
        w.cross(b).length() / b.length() - w.length() * sec.slope.abs() / k * h
    };
    !(lower > r)
}

/// The samples round `k` where the distances stay below `close`, as (first, last) sample
/// indices offset by one period (so the range never wraps), when the run ends on both sides
/// at samples where the curves are apart; `None` when it reaches where the section is
/// undefined or goes on for an eighth of the period (the curves coincide).
fn touch_run(ds: &dyn Fn(usize) -> f64, n: usize, k: usize, close: f64) -> Option<(usize, usize)> {
    let end = |dir: isize| -> Option<usize> {
        for step in 1..n / 8 {
            let j = (k as isize + n as isize + dir * step as isize) as usize % n;
            if !ds(j).is_finite() {
                return None;
            }
            if ds(j) >= close {
                return Some(step);
            }
        }
        None
    };
    let (a, b) = (end(-1)?, end(1)?);
    Some((k + n - a, k + n + b))
}

fn section_meets(sec: &Section, other: &Curve, near: Option<&(Vec3, Vec3)>) -> Vec<(f64, f64)> {
    MEETS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let c = Curve::Section(sec.clone());
    let dist_at = |p: Vec3| -> f64 {
        match *other {
            Curve::Spline(_) => other.eval(other.project(p)).distance(p),
            Curve::Line { origin, dir } => (p - origin).cross(dir).length(),
            Curve::Circle { frame, radius } => {
                let l = frame.to_local(p);
                let rho = (l.x * l.x + l.y * l.y).sqrt();
                ((rho - radius).powi(2) + l.z * l.z).sqrt()
            }
            Curve::Section(ref o) => {
                // Distance to the other section's two surfaces: cheap, and zero on all of
                // their intersection; candidates are checked against the curve itself below.
                let sd = |s: &Surface| s.implicit(p).map(|(g, gr)| g.abs() / gr.length().max(1e-12));
                match (sd(&o.base_surface()), sd(&o.other)) {
                    (Some(a), Some(b)) => a.max(b),
                    _ => other.eval(other.project(p)).distance(p),
                }
            }
        }
    };
    let exact = |t: f64| -> bool {
        match *other {
            Curve::Section(_) => {
                let p = sec.eval(t);
                other.eval(other.project(p)).distance(p) < 1e-6 * (1.0 + sec.radius.abs())
            }
            _ => true,
        }
    };
    let dist = |t: f64| dist_at(sec.eval(t));
    const N: usize = MEET_N;
    let t = |k: usize| TAU * k as f64 / N as f64;
    // The section's sample points (each a root solve) are the same whichever curve it is
    // tested against, and one section meets many edges: kept.
    let sampled = section_sampling(sec);
    // Only where the section can reach the box the caller looks in are the samples worked
    // out (each chunk's, a few samples either side included: a stretch searched round a
    // sample reaches two samples on).
    const CH: usize = MEET_CHUNK;
    let live: Vec<bool> = (0..N / CH)
        .map(|ci| match near {
            None => true,
            Some(nb) => {
                let (c, r) = ((nb.0 + nb.1) * 0.5, (nb.1 - nb.0).length() * 0.5 + 1e-6 * (1.0 + sec.radius.abs()));
                section_may_reach(sec, c, r, TAU * (ci * CH) as f64 / N as f64 - 3.0 * TAU / N as f64, TAU * ((ci + 1) * CH - 1) as f64 / N as f64 + 3.0 * TAU / N as f64)
            }
        })
        .collect();
    let pt = |k: usize| sampled.pt(sec, k);
    let dcache = std::cell::RefCell::new(vec![f64::NAN; N]);
    let ds = |k: usize| -> f64 {
        let k = k % N;
        let v = dcache.borrow()[k];
        if !v.is_nan() {
            return v;
        }
        let v = match pt(k) { Some(p) => dist_at(p), None => f64::INFINITY };
        dcache.borrow_mut()[k] = v;
        v
    };
    let mut out: Vec<(f64, f64)> = Vec::new();
    // Around each sampled minimum of the distance, the sample intervals on either side are
    // searched for their own closest points: two meeting points less than a sample apart
    // (where the curves cross at a small angle) make one dip in the sampled distances.
    let close = 1e-6 * (1.0 + sec.radius.abs());
    let at = |j: usize| pt(j).unwrap_or_else(|| sec.eval(t(j)));
    let mut todo: Vec<(f64, f64)> = Vec::new();
    let mut ends: Vec<f64> = Vec::new();
    // With a box to look in, a box round each searched stretch (from the samples on it,
    // grown by the longest chord there, twice over: the curve bows out between samples by
    // far less): a stretch whose box misses `near` has no meeting the caller keeps.
    let mut reach_boxes: Vec<(Vec3, Vec3)> = Vec::new();
    let span_box = |j0: usize, j1: usize, extra: Option<Vec3>| -> (Vec3, Vec3) {
        let mut lo = at(j0);
        let mut hi = lo;
        let mut chord: f64 = 0.0;
        let mut prev = lo;
        for j in j0 + 1..=j1 {
            let p = at(j);
            lo = lo.min(p);
            hi = hi.max(p);
            chord = chord.max(p.distance(prev));
            prev = p;
        }
        if let Some(e) = extra {
            lo = lo.min(e);
            hi = hi.max(e);
            chord = chord.max(e.distance(prev));
        }
        let g = 2.0 * chord + 1e-6;
        (lo - v3(g, g, g), hi + v3(g, g, g))
    };
    for k in (0..N).filter(|k| live[k / CH]) {
        let (p, cur, n) = (ds(k + N - 1), ds(k), ds(k + 1));
        if !(cur <= p && cur <= n) || !cur.is_finite() {
            continue;
        }
        // Inside a run where the curves coincide (two tools sharing a face) every sample is a
        // minimum; the run's ends are found from the edges' end points instead.
        if p < close && n < close {
            // Or the curves touch to high order at one point (a rim touching a section where
            // a third face is tangent to both surfaces: the distance grows with the fourth
            // power of the angle). Analytic curves that agree along a stretch agree along the
            // whole branch, so a run that ends on both sides with the curves apart is a touch:
            // its minimum is searched for over the run.
            if !matches!(other, Curve::Spline(_))
                && let Some(run) = touch_run(&ds, N, k, close)
                && !todo.contains(&(t(run.0), t(run.1)))
            {
                todo.push((t(run.0), t(run.1)));
                if near.is_some() {
                    reach_boxes.push(span_box(run.0, run.1, None));
                }
            }
            continue;
        }
        // A meeting point between samples is no farther from the nearest sample than the
        // curve's chords to its neighbours: farther minima are just where the curves pass by.
        let here = at(k);
        let reach = here.distance(at(k + N - 1)) + here.distance(at(k + 1));
        if cur > 2.0 * reach + 1e-6 {
            continue;
        }
        for j in [k + N - 2, k + N - 1, k, k + 1] {
            let j = j % N;
            let (a, b) = (ds(j), ds(j + 1));
            // A meeting point inside an interval is within a chord of both its ends.
            if a.is_finite() && b.is_finite() && a.max(b) <= 1.5 * at(j).distance(at(j + 1)) + 1e-6 && !todo.contains(&(t(j), t(j + 1))) {
                todo.push((t(j), t(j + 1)));
                if near.is_some() {
                    reach_boxes.push(span_box(j, j + 1, None));
                }
            }
        }
    }
    // Where a branch ends between two samples (the curve turns back there, moving fast in
    // t), search from the last sample to the end itself.
    for k in (0..N).filter(|k| live[k / CH]) {
        for step in [1usize, N - 1] {
            let k2 = (k + step) % N;
            if !(ds(k).is_finite() && ds(k2) == f64::INFINITY) {
                continue;
            }
            let forward = step == 1;
            let (a, pe) = if pt(k2).is_none() { sampled.end(sec, k, forward) } else { branch_end(sec, k, forward) };
            if ds(k) <= 1.5 * at(k).distance(pe) + 1e-6 {
                todo.push(if step == 1 { (t(k), a) } else { (a, t(k)) });
                if near.is_some() {
                    // The sample before as well: the curve runs fast towards its end.
                    let k0 = if step == 1 { k + N - 1 } else { k + N };
                    reach_boxes.push(span_box(k0, k0 + 1, Some(pe)));
                }
            }
            ends.push(a);
        }
    }
    // A meeting point at a branch end (where the other curve passes through the point at
    // which the two branches join, as where a face is tangent to a third): the distance
    // there falls off quadratically on the defined side only, so the search fixes it only
    // to the root of round-off, and the branches, moving as the square root of t, end up
    // far apart. The end itself, found by bisection, is exact.
    let thr = 1e-7 * (1.0 + sec.radius.abs());
    let lipschitz = matches!(other, Curve::Line { .. } | Curve::Circle { .. });
    let end_near = |m: f64| -> Option<f64> {
        ends.iter().copied().find(|&e| {
            let d = (e - m).rem_euclid(TAU);
            d.min(TAU - d) < 1e-5 && dist(e) < thr
        })
    };
    for (i, (x0, x1)) in todo.into_iter().enumerate() {
        if let (Some(nb), Some(rb)) = (near, reach_boxes.get(i))
            && !(rb.0.x <= nb.1.x && nb.0.x <= rb.1.x && rb.0.y <= nb.1.y && nb.0.y <= rb.1.y && rb.0.z <= nb.1.z && nb.0.z <= rb.1.z)
        {
            continue;
        }
        let whole = (x0, x1);
        let (mut x0, mut x1) = (x0, x1);
        let mut apart = false;
        for it in 0..60 {
            let m1 = x0 + (x1 - x0) * 0.382;
            let m2 = x0 + (x1 - x0) * 0.618;
            let (p1, p2) = (sec.eval(m1), sec.eval(m2));
            let (d1, d2) = (dist_at(p1), dist_at(p2));
            let w = x1 - x0;
            if d1 < d2 { x1 = m2 } else { x0 = m1 }
            // To a line or circle the distance is the true one, which changes no faster than
            // the point moves: over the bracket it stays above the smaller of the two found
            // less the bracket's arc length, here twice its length at the speed between the
            // two points. Above the threshold the search cannot end at a meeting: stop.
            if lipschitz && it >= 3 && d1.min(d2) - 2.0 * p1.distance(p2) / (m2 - m1) * w > 2.0 * thr {
                apart = true;
                break;
            }
        }
        let near = |t: f64| sec.eval_defined(t).is_some_and(|p| dist_at(p) < thr);
        let mut m = (x0 + x1) / 2.0;
        if apart || !near(m) || !exact(m) {
            // (The closest point may be the stretch's end, next to a meeting just outside it.)
            let Some(t) = crossed_by_sides(sec, other, None, whole).into_iter().find(|&t| near(t)) else { continue };
            m = t;
        }
        let end = end_near(m);
        if let Some(e) = end {
            m = e;
        } else if [m - 1e-4, m + 1e-4].iter().all(|&t| sec.eval_defined(t).is_some_and(|p| dist_at(p) < thr / 10.0)) {
            // A flat minimum: the curves touch, to second order or higher, and the minimum's
            // position is fixed only to a root of round-off. The middle of the run where they
            // stay within `thr` is fixed far better, so the same point reached along another
            // curve lands within tolerance.
            let edge = |dir: f64| {
                let (mut a, mut b) = (m, m + dir * TAU / N as f64);
                while near(b) {
                    if (b - m).abs() > 1.0 {
                        return b;
                    }
                    a = b;
                    b = m + (b - m) * 2.0;
                }
                for _ in 0..60 {
                    let c = (a + b) / 2.0;
                    if near(c) { a = c } else { b = c }
                }
                a
            };
            m = (edge(-1.0) + edge(1.0)) / 2.0;
        }
        // (The closest point is one: two crossings in one stretch leave the other to find.)
        let more = if end.is_none() { crossed_by_sides(sec, other, Some(m), whole) } else { Vec::new() };
        let more = more.into_iter().filter(|&t| near(t));
        for (m, end) in std::iter::once((m, end)).chain(more.map(|t| (t, None))) {
            let m = m.rem_euclid(TAU);
            // Neighbouring intervals can both end at one meeting point: keep the closer find.
            let dm = dist(m);
            match out.iter().position(|o| {
                let d = (o.0 - m).abs();
                d.min(TAU - d) < 1e-6
            }) {
                Some(i) => {
                    let old_end = end_near(out[i].0).is_some_and(|e| e == out[i].0);
                    if !old_end && (end.is_some() || dm < dist(out[i].0)) {
                        out[i] = (m, other.project(c.eval(m)));
                    }
                }
                None => out.push((m, other.project(c.eval(m)))),
            }
        }
    }
    out
}

/// How far beside a line or circle a point is, in each of the two directions across it: both
/// nothing on the curve itself.
fn beside(other: &Curve, p: Vec3) -> Option<[f64; 2]> {
    match *other {
        Curve::Line { origin, dir } => {
            let n = dir.cross(if dir.x.abs() < 0.6 * dir.length() { v3(1.0, 0.0, 0.0) } else { v3(0.0, 1.0, 0.0) }).try_normalized()?;
            let w = p - origin;
            Some([w.dot(n), w.dot(dir.cross(n).try_normalized()?)])
        }
        Curve::Circle { frame, radius } => {
            let l = frame.to_local(p);
            Some([l.z, (l.x * l.x + l.y * l.y).sqrt() - radius])
        }
        _ => None,
    }
}

/// Where `sec` may cross the line or circle `other` within the stretch `whole`, by the sides it
/// is on: between two points on opposite sides of it there is a crossing. With one known at `m`,
/// a curve that goes over there and is back on the first side at the stretch's end has crossed
/// again on the way (a dimple's rim that bows over the sphere's own edge by a hair goes over it
/// and back within 0.02 mm). The closest point of a stretch alone misses it.
fn crossed_by_sides(sec: &Section, other: &Curve, m: Option<f64>, whole: (f64, f64)) -> Vec<f64> {
    // (The end of a branch may fall a hair past where the section exists.)
    let inside = m.unwrap_or((whole.0 + whole.1) * 0.5);
    let at = |t: f64| sec.eval_defined(t).or_else(|| sec.eval_defined(t + (inside - t) * 1e-9)).and_then(|p| beside(other, p));
    let (Some(d0), Some(d1)) = (at(whole.0), at(whole.1)) else { return Vec::new() };
    let apart = |a: f64, b: f64| a * b < 0.0 && a.abs().min(b.abs()) > 1e-9;
    let mut out = Vec::new();
    for i in 0..2 {
        // Between a point and one on the other side of `other`.
        let mut between = |mut a: f64, mut b: f64, far: f64| {
            for _ in 0..60 {
                let c = (a + b) * 0.5;
                match at(c) {
                    Some(d) if d[i] * far < 0.0 => a = c,
                    Some(_) => b = c,
                    None => return,
                }
            }
            out.push((a + b) * 0.5);
        };
        match m {
            None if apart(d0[i], d1[i]) => between(whole.0, whole.1, d1[i]),
            None => {}
            Some(m) => {
                for (end, far) in [(whole.0, d0[i]), (whole.1, d1[i])] {
                    let mut t = end;
                    let turned = (0..30).find_map(|_| {
                        t = (t + m) * 0.5;
                        at(t).filter(|d| apart(d[i], far)).map(|_| t)
                    });
                    if let Some(t) = turned {
                        between(t, end, far);
                    }
                }
            }
        }
    }
    out
}
