//! Closed-form intersections: surface/surface, curve/curve, ray/surface,
//! and exact pcurves of curves lying on surfaces.
//!
//! Only the analytic cases are here. A pair with no closed form returns `Unsupported`
//! with a reason; it is never approximated silently.

use crate::extrude::pcurve_on_plane;
use panda_geom::{Curve, Frame, PCurve, Surface, Vec3, tol, v2, v3};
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
    use Surface::*;
    match (a, b) {
        (Plane { frame: fa }, Plane { frame: fb }) => plane_plane(fa, fb),
        (Plane { frame: fp }, Cylinder { frame: fc, radius }) | (Cylinder { frame: fc, radius }, Plane { frame: fp }) => {
            plane_cylinder(fp, fc, *radius)
        }
        (Cylinder { frame: f1, radius: r1 }, Cylinder { frame: f2, radius: r2 }) => cyl_cyl(f1, *r1, f2, *r2),
        _ => Ssi::Unsupported(format!("{} meets {}", a.kind(), b.kind())),
    }
}

fn plane_plane(a: &Frame, b: &Frame) -> Ssi {
    let (n1, n2) = (a.z, b.z);
    let dir = n1.cross(n2);
    if dir.length() < PAR {
        return if ((b.origin - a.origin).dot(n1)).abs() < tol::LINEAR { Ssi::SameDomain } else { Ssi::None };
    }
    let (d1, d2) = (n1.dot(a.origin), n2.dot(b.origin));
    let (n11, n22, n12) = (n1.dot(n1), n2.dot(n2), n1.dot(n2));
    let det = n11 * n22 - n12 * n12;
    let p = (n1 * (d1 * n22 - d2 * n12) + n2 * (d2 * n11 - d1 * n12)) / det;
    Ssi::Curves(vec![Curve::Line { origin: p, dir: dir.normalized() }])
}

fn plane_cylinder(p: &Frame, c: &Frame, r: f64) -> Ssi {
    let (n, a) = (p.z, c.z);
    if n.cross(a).length() < PAR {
        // Perpendicular: a circle, parameterised like the cylinder (t = u).
        let h = (p.origin - c.origin).dot(a);
        let frame = Frame { origin: c.origin + a * h, ..*c };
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
            return Ssi::Curves(vec![Curve::Line { origin: foot, dir: a }]);
        }
        return Ssi::Curves(vec![Curve::Line { origin: foot + lat * w, dir: a }, Curve::Line { origin: foot - lat * w, dir: a }]);
    }
    Ssi::Unsupported("a plane cuts a cylinder at a slant (the section is an ellipse)".into())
}

fn cyl_cyl(f1: &Frame, r1: f64, f2: &Frame, r2: f64) -> Ssi {
    if f1.z.cross(f2.z).length() > PAR {
        return Ssi::Unsupported("two cylinders cross at an angle (the section is a quartic curve)".into());
    }
    let d = f2.origin - f1.origin;
    let off = d - f1.z * d.dot(f1.z); // axis-to-axis offset
    let dist = off.length();
    if dist < tol::LINEAR {
        return if (r1 - r2).abs() < tol::LINEAR { Ssi::SameDomain } else { Ssi::None };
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
        return Ssi::Curves(vec![Curve::Line { origin: base, dir: f1.z }]);
    }
    Ssi::Curves(vec![Curve::Line { origin: base + ey * h, dir: f1.z }, Curve::Line { origin: base - ey * h, dir: f1.z }])
}

/// Points where two curves meet, as (t on a, t on b). Overlapping curves return no points:
/// overlaps are found by splitting at shared vertices and merging equal edges.
pub fn curves(a: &Curve, b: &Curve) -> Vec<(f64, f64)> {
    let mut out = Vec::new();
    match (*a, *b) {
        (Curve::Line { origin: o1, dir: d1 }, Curve::Line { origin: o2, dir: d2 }) => {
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
        (Curve::Circle { frame: f1, radius: r1 }, Curve::Circle { frame: f2, radius: r2 }) => {
            let coplanar = f1.z.cross(f2.z).length() < PAR && (f2.origin - f1.origin).dot(f1.z).abs() < tol::LINEAR;
            if coplanar {
                let c2 = f1.to_local(f2.origin);
                let d = (c2.x * c2.x + c2.y * c2.y).sqrt();
                if d < tol::LINEAR || d > r1 + r2 + tol::LINEAR || d < (r1 - r2).abs() - tol::LINEAR {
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
                let (aa, bb, cc) = (r1 * f1.x.dot(f2.z), r1 * f1.y.dot(f2.z), (f1.origin - f2.origin).dot(f2.z));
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
    let (Curve::Line { origin: o, dir: d }, Curve::Circle { frame, radius: r }) = (*l, *c) else { unreachable!() };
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
    // In the circle's plane: |ol + dl s|^2 = r^2.
    let ol = frame.to_local(o);
    let dl = frame.dir_to_local(d);
    let (a, b, cc) = (dl.x * dl.x + dl.y * dl.y, 2.0 * (ol.x * dl.x + ol.y * dl.y), ol.x * ol.x + ol.y * ol.y - r * r);
    let disc = b * b - 4.0 * a * cc;
    if disc < -1e-12 {
        return out;
    }
    let sq = disc.max(0.0).sqrt();
    let roots: Vec<f64> = if sq < 1e-9 { vec![-b / (2.0 * a)] } else { vec![(-b - sq) / (2.0 * a), (-b + sq) / (2.0 * a)] };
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
        _ => vec![],
    }
}

/// Exact pcurve of a line or circle lying on a surface, choosing the periodic branch so the
/// curve at parameter `t_hint` lands nearest `u_hint`.
pub fn pcurve_for(c: &Curve, s: &Surface, t_hint: f64, u_hint: f64) -> Option<PCurve> {
    match *s {
        Surface::Plane { frame } => Some(pcurve_on_plane(c, &frame)),
        Surface::Cylinder { frame, radius } => match *c {
            Curve::Line { origin, dir } => {
                if dir.cross(frame.z).length() > 1e-9 {
                    return None;
                }
                let uv0 = s.project(origin);
                if (s.eval(uv0.x, uv0.y).distance(origin)) > 1e-6 {
                    return None;
                }
                let u = nearest_branch(uv0.x, u_hint);
                Some(PCurve::Line { origin: v2(u, uv0.y), dir: v2(0.0, dir.dot(frame.z)) })
            }
            Curve::Circle { frame: cf, radius: r } => {
                if cf.z.cross(frame.z).length() > 1e-9 || (r - radius).abs() > 1e-6 {
                    return None;
                }
                let sgn = cf.z.dot(frame.z).signum();
                let xl = frame.dir_to_local(cf.x);
                let phase = xl.y.atan2(xl.x);
                let v = (cf.origin - frame.origin).dot(frame.z);
                // u(t) = phase + sgn t; shift phase so u(t_hint) is nearest u_hint.
                let u_at = phase + sgn * t_hint;
                let shift = nearest_branch(u_at, u_hint) - u_at;
                Some(PCurve::Line { origin: v2(phase + shift, v), dir: v2(sgn, 0.0) })
            }
        },
        _ => None,
    }
}

fn nearest_branch(u: f64, hint: f64) -> f64 {
    u + ((hint - u) / TAU).round() * TAU
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plane_plane_line_lies_on_both() {
        let a = Surface::Plane { frame: Frame::WORLD };
        let b = Surface::Plane { frame: Frame::new(v3(0.0, 2.0, 0.0), v3(0.0, 1.0, 1.0), Vec3::X) };
        let Ssi::Curves(c) = surfaces(&a, &b) else { panic!() };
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
        let cyl = Surface::Cylinder { frame: Frame::WORLD, radius: 2.0 };
        let perp = Surface::Plane { frame: Frame::WORLD.offset(v3(0.0, 0.0, 3.0)) };
        let Ssi::Curves(c) = surfaces(&perp, &cyl) else { panic!() };
        assert!(matches!(c[0], Curve::Circle { radius, .. } if radius == 2.0));
        let par = Surface::Plane { frame: Frame::new(v3(1.0, 0.0, 0.0), Vec3::X, Vec3::Y) };
        let Ssi::Curves(c) = surfaces(&par, &cyl) else { panic!() };
        assert_eq!(c.len(), 2);
        for l in c {
            assert!((l.eval(0.0).x - 1.0).abs() < 1e-12);
            assert!(((l.eval(0.0).y).abs() - 3f64.sqrt()).abs() < 1e-12);
        }
        let slant = Surface::Plane { frame: Frame::new(Vec3::ZERO, v3(0.0, 1.0, 1.0), Vec3::X) };
        assert!(matches!(surfaces(&slant, &cyl), Ssi::Unsupported(_)));
    }

    #[test]
    fn curve_pairs() {
        let l = Curve::Line { origin: v3(-5.0, 1.0, 0.0), dir: Vec3::X };
        let c = Curve::Circle { frame: Frame::WORLD, radius: 2.0 };
        let hits = curves(&l, &c);
        assert_eq!(hits.len(), 2);
        for (s, t) in hits {
            assert!(l.eval(s).distance(c.eval(t)) < 1e-12);
        }
        let c2 = Curve::Circle { frame: Frame::WORLD.offset(v3(3.0, 0.0, 0.0)), radius: 2.0 };
        let hits = curves(&c, &c2);
        assert_eq!(hits.len(), 2);
        for (s, t) in hits {
            assert!(c.eval(s).distance(c2.eval(t)) < 1e-12);
        }
        let vertical = Curve::Circle { frame: Frame::new(v3(2.0, 0.0, 1.0), Vec3::Y, Vec3::X), radius: 1.0 };
        let hits = curves(&c, &vertical);
        assert_eq!(hits.len(), 1);
    }

    #[test]
    fn pcurves_on_cylinder_follow_hint() {
        let f = Frame::WORLD;
        let s = Surface::Cylinder { frame: f, radius: 2.0 };
        let c = Curve::Circle { frame: f.offset(v3(0.0, 0.0, 4.0)), radius: 2.0 };
        let pc = pcurve_for(&c, &s, 0.5, 0.5 + TAU).unwrap();
        let uv = pc.eval(0.5);
        assert!((uv.x - (0.5 + TAU)).abs() < 1e-12 && (uv.y - 4.0).abs() < 1e-12);
        let l = Curve::Line { origin: v3(0.0, 2.0, 0.0), dir: -Vec3::Z };
        let pc = pcurve_for(&l, &s, 0.0, 1.5).unwrap();
        assert!((pc.eval(0.0).x - std::f64::consts::FRAC_PI_2).abs() < 1e-12);
        assert!((pc.eval(1.0).y + 1.0).abs() < 1e-12);
    }
}
