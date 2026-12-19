//! Closed-form intersections: surface/surface, curve/curve, ray/surface,
//! and exact pcurves of curves lying on surfaces.
//!
//! Only the analytic cases are here. A pair with no closed form returns `Unsupported`
//! with a reason; it is never approximated silently.

use crate::extrude::pcurve_on_plane;
use panda_geom::{Curve, Frame, PCurve, Section, Surface, Vec2, Vec3, tol, v2, v3};
use std::f64::consts::TAU;

const PAR: f64 = 1e-10; // |sin| below which directions count as parallel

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
        && panda_geom::SplineSurface::same_surface(x, y)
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
                }
                _ => {}
            }
            Ssi::Unsupported(format!("a {} meets a {} off their common axis", a.kind(), b.kind()))
        }
    }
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
            (frame, Meridian::Line { p: v2(radius, 0.0), d: v2(half_angle.sin(), half_angle.cos()) })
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
        return None; // slanted: no closed form here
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
            let (sa, ca) = half_angle.sin_cos();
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
        if delta.abs() > r + tol::LINEAR {
            return Ssi::None;
        }
        let foot = c.origin - n * delta;
        let w = (r * r - delta * delta).max(0.0).sqrt();
        let lat = a.cross(n).normalized();
        if w < tol::LINEAR {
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
    if dist > r1 + r2 + tol::LINEAR || dist < (r1 - r2).abs() - tol::LINEAR {
        return Ssi::None;
    }
    // Circle–circle in the cross-section.
    let ex = off / dist;
    let ey = f1.z.cross(ex);
    let x = (dist * dist + r1 * r1 - r2 * r2) / (2.0 * dist);
    let h = (r1 * r1 - x * x).max(0.0).sqrt();
    let base = f1.origin + ex * x;
    if h < tol::LINEAR {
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

/// Points where two curves meet, as (t on a, t on b). Overlapping curves return no points:
/// overlaps are found by splitting at shared vertices and merging equal edges.
pub static PROF_NS: [std::sync::atomic::AtomicU64; 4] = [const { std::sync::atomic::AtomicU64::new(0) }; 4];
pub fn prof_add(i: usize, t: std::time::Instant) {
    PROF_NS[i].fetch_add(t.elapsed().as_nanos() as u64, std::sync::atomic::Ordering::Relaxed);
}

pub fn curves(a: &Curve, b: &Curve) -> Vec<(f64, f64)> {
    let t0 = std::time::Instant::now();
    let r = curves_inner(a, b);
    prof_add(if matches!(a, Curve::Spline(_)) || matches!(b, Curve::Spline(_)) { 1 } else { 0 }, t0);
    r
}

fn curves_inner(a: &Curve, b: &Curve) -> Vec<(f64, f64)> {
    let mut out = Vec::new();
    match (a, b) {
        (Curve::Spline(_), _) | (_, Curve::Spline(_)) => return crate::march::curve_meets(a, b),
        (Curve::Section(sa), _) => return section_meets(sa, b),
        (_, Curve::Section(sb)) => return section_meets(sb, a).into_iter().map(|(s, t)| (t, s)).collect(),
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
                let hs: &[f64] = if h < tol::LINEAR { &[0.0] } else { &[h, -h] };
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
    let phi = b.atan2(a);
    let x = (-c / m).clamp(-1.0, 1.0).acos();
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
            let t = half_angle.tan();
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

/// Ray against a torus: the quartic (|q|^2 + R^2 - r^2)^2 = 4 R^2 (qx^2 + qy^2), solved by
/// bracketing sign changes on a fine grid over the span where the ray is near the torus,
/// then bisection. Tangent (double) roots are not reported; callers treat those as grazing.
fn torus_ray(frame: &Frame, big: f64, small: f64, o: Vec3, d: Vec3) -> Vec<f64> {
    let (ol, dl) = (frame.to_local(o), frame.dir_to_local(d).normalized());
    let scale = frame.dir_to_local(d).length();
    let f = |s: f64| {
        let q = ol + dl * s;
        let w = q.dot(q) + big * big - small * small;
        w * w - 4.0 * big * big * (q.x * q.x + q.y * q.y)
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
        return Some(PCurve::OnSurface { curve: c.clone(), surf: s.clone(), t_c: t_hint, uv_c: uv, slope, vslope: 0.0, track: None });
    }
    match *s {
        Surface::Spline(_) => None,
        Surface::Plane { frame } => Some(pcurve_on_plane(c, &frame)),
        Surface::Cylinder { frame, .. } | Surface::Cone { frame, .. } => {
            let (r0, ta) = match *s {
                Surface::Cylinder { radius, .. } => (radius, 0.0),
                Surface::Cone { radius, half_angle, .. } => (radius, half_angle.tan()),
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
                    let e = match q.try_normalized() {
                        Some(e) if q.length() > 1e-9 => e,
                        _ => (dir - frame.z * dir.dot(frame.z)).try_normalized()?,
                    };
                    let radial = if rho < 0.0 { -e } else { e };
                    let g = (radial * ta + frame.z).normalized();
                    if dir.cross(g).length() > 1e-9 {
                        return None;
                    }
                    let l = frame.dir_to_local(radial);
                    let u = l.y.atan2(l.x);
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
        Surface::Torus { frame, major, .. } => match *c {
            Curve::Circle { frame: cf, radius: r } => {
                // Test near the edge's own middle: on a spindle torus (minor > major) the rest
                // of a meridian circle crosses the axis, where projecting no longer inverts.
                if !on(c.eval(t_hint)) || !on(c.eval(t_hint + 0.05)) {
                    return None;
                }
                let off = cf.origin - frame.origin;
                let axial = off.dot(frame.z);
                if cf.z.cross(frame.z).length() < ANG && (off - frame.z * axial).length() < 1e-6 {
                    // A latitude: v fixed.
                    let rho = r;
                    let v = nearest_branch(axial.atan2(rho - major), hint.y);
                    let mut pc = latitude(&frame, &cf, 0.0, t_hint, hint.x);
                    if let PCurve::Line { origin, .. } = &mut pc {
                        origin.y = v;
                    }
                    return Some(pc);
                }
                // A meridian: u fixed, v = phi + sigma t.
                let e = (off - frame.z * axial).try_normalized()?;
                if cf.z.dot(e).abs() > 1e-6 || ((off - frame.z * axial).length() - major).abs() > 1e-6 {
                    return None;
                }
                let u = nearest_branch(frame.dir_to_local(e).y.atan2(frame.dir_to_local(e).x), hint.x);
                let phi = cf.x.dot(frame.z).atan2(cf.x.dot(e));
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
    let phase = xl.y.atan2(xl.x);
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
        let mk = |branch: i8| Section::new(*frame, *major, 0.0, other.clone(), branch, *minor);
        const N: usize = 1440;
        let up = mk(1);
        if (0..N).all(|k| up.disc(TAU * k as f64 / N as f64) < 0.0) {
            return Some(Ssi::None);
        }
        return Some(Ssi::Curves(vec![Curve::Section(mk(1)), Curve::Section(mk(-1))]));
    }
    let as_base = |s: &Surface| match *s {
        Surface::Cylinder { frame, radius } => Some((frame, radius, 0.0, 0)),
        Surface::Cone { frame, radius, half_angle } => Some((frame, radius, half_angle.tan(), 1)),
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

impl SectionExt for Section {
    fn base_surface(&self) -> Surface {
        if self.tube > 0.0 {
            Surface::Torus { frame: self.base, major: self.radius, minor: self.tube }
        } else if self.slope == 0.0 {
            Surface::Cylinder { frame: self.base, radius: self.radius }
        } else {
            Surface::Cone { frame: self.base, radius: self.radius, half_angle: self.slope.atan() }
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
        panda_geom::real_roots(&d1, -b, b).len()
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

thread_local! {
    static SAMPLES: std::cell::RefCell<Vec<(Section, usize, std::rc::Rc<Vec<Option<Vec3>>>)>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Points of a section at n even steps of its angle (None where the branch is undefined).
fn section_samples(sec: &Section, n: usize) -> std::rc::Rc<Vec<Option<Vec3>>> {
    if let Some(hit) = SAMPLES.with(|c| c.borrow().iter().find(|(s, k, _)| s == sec && *k == n).map(|(_, _, v)| v.clone())) {
        return hit;
    }
    let v: Vec<Option<Vec3>> = (0..n)
        .map(|k| {
            let t = TAU * k as f64 / n as f64;
            sec.eval_defined(t)
        })
        .collect();
    let v = std::rc::Rc::new(v);
    SAMPLES.with(|c| {
        let mut c = c.borrow_mut();
        if c.len() >= 32 {
            c.remove(0);
        }
        c.push((sec.clone(), n, v.clone()));
    });
    v
}

/// The samples round `k` where the distances stay below `close`, as (first, last) sample
/// indices offset by one period (so the range never wraps), when the run ends on both sides
/// at samples where the curves are apart; `None` when it reaches where the section is
/// undefined or goes on for an eighth of the period (the curves coincide).
fn touch_run(ds: &[f64], k: usize, close: f64) -> Option<(usize, usize)> {
    let n = ds.len();
    let end = |dir: isize| -> Option<usize> {
        for step in 1..n / 8 {
            let j = (k as isize + n as isize + dir * step as isize) as usize % n;
            if !ds[j].is_finite() {
                return None;
            }
            if ds[j] >= close {
                return Some(step);
            }
        }
        None
    };
    let (a, b) = (end(-1)?, end(1)?);
    Some((k + n - a, k + n + b))
}

fn section_meets(sec: &Section, other: &Curve) -> Vec<(f64, f64)> {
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
                other.eval(other.project(p)).distance(p) < 1e-6 * (1.0 + sec.radius)
            }
            _ => true,
        }
    };
    let dist = |t: f64| dist_at(sec.eval(t));
    let defined = |t: f64| sec.branch == 0 || sec.disc(t) >= 0.0;
    const N: usize = 2048;
    let t = |k: usize| TAU * k as f64 / N as f64;
    // The section's sample points (each a root solve) are the same whichever curve it is
    // tested against, and one section meets many edges: keep the last few.
    let pts = section_samples(sec, N);
    let ds: Vec<f64> = pts.iter().map(|p| match p { Some(p) => dist_at(*p), None => f64::INFINITY }).collect();
    let mut out: Vec<(f64, f64)> = Vec::new();
    // Around each sampled minimum of the distance, the sample intervals on either side are
    // searched for their own closest points: two meeting points less than a sample apart
    // (where the curves cross at a small angle) make one dip in the sampled distances.
    let close = 1e-6 * (1.0 + sec.radius);
    let at = |j: usize| pts[j % N].unwrap_or_else(|| sec.eval(t(j)));
    let mut todo: Vec<(f64, f64)> = Vec::new();
    let mut ends: Vec<f64> = Vec::new();
    for k in 0..N {
        let (p, cur, n) = (ds[(k + N - 1) % N], ds[k], ds[(k + 1) % N]);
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
                && let Some(run) = touch_run(&ds, k, close)
                && !todo.contains(&(t(run.0), t(run.1)))
            {
                todo.push((t(run.0), t(run.1)));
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
            let (a, b) = (ds[j], ds[(j + 1) % N]);
            // A meeting point inside an interval is within a chord of both its ends.
            if a.is_finite() && b.is_finite() && a.max(b) <= 1.5 * at(j).distance(at(j + 1)) + 1e-6 && !todo.contains(&(t(j), t(j + 1))) {
                todo.push((t(j), t(j + 1)));
            }
        }
    }
    // Where a branch ends between two samples (the curve turns back there, moving fast in
    // t), search from the last sample to the end itself.
    for k in 0..N {
        for step in [1usize, N - 1] {
            let k2 = (k + step) % N;
            if !(ds[k].is_finite() && ds[k2] == f64::INFINITY) {
                continue;
            }
            let (mut a, mut b) = (t(k), if step == 1 { t(k + 1) } else { t(k) - TAU / N as f64 });
            for _ in 0..60 {
                let m = (a + b) / 2.0;
                if defined(m) { a = m } else { b = m }
            }
            if ds[k] <= 1.5 * at(k).distance(sec.eval(a)) + 1e-6 {
                todo.push(if step == 1 { (t(k), a) } else { (a, t(k)) });
            }
            ends.push(a);
        }
    }
    // A meeting point at a branch end (where the other curve passes through the point at
    // which the two branches join, as where a face is tangent to a third): the distance
    // there falls off quadratically on the defined side only, so the search fixes it only
    // to the root of round-off, and the branches, moving as the square root of t, end up
    // far apart. The end itself, found by bisection, is exact.
    let thr = 1e-7 * (1.0 + sec.radius);
    let end_near = |m: f64| -> Option<f64> {
        ends.iter().copied().find(|&e| {
            let d = (e - m).rem_euclid(TAU);
            d.min(TAU - d) < 1e-5 && dist(e) < thr
        })
    };
    for (x0, x1) in todo {
        let (mut x0, mut x1) = (x0, x1);
        for _ in 0..60 {
            let m1 = x0 + (x1 - x0) * 0.382;
            let m2 = x0 + (x1 - x0) * 0.618;
            if dist(m1) < dist(m2) { x1 = m2 } else { x0 = m1 }
        }
        let mut m = (x0 + x1) / 2.0;
        if !sec.eval_defined(m).is_some_and(|p| dist_at(p) < thr) || !exact(m) {
            continue;
        }
        let near = |t: f64| sec.eval_defined(t).is_some_and(|p| dist_at(p) < thr);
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
    out
}
