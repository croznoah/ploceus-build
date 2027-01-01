//! Exact analytic surfaces. NURBS joins this enum in K3.
//!
//! Every surface has a natural parameterisation S(u, v) and a natural normal S_u x S_v
//! (normalised). Faces say whether their outward normal agrees with it (`sense`).

use crate::math::Math;
use crate::frame::Frame;
use crate::vec::{Vec2, Vec3, v2};
use crate::curve::Section;
use crate::nurbs::{SplineCurve, SplineSurface};
use std::f64::consts::{PI, TAU};
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq)]
pub enum Surface {
    /// S(u, v) = o + u x + v y. Normal +z.
    Plane { frame: Frame },
    /// S(u, v) = o + r (cos u x + sin u y) + v z. Normal points away from the axis.
    Cylinder { frame: Frame, radius: f64 },
    /// S(u, v) = o + (r + v tan a)(cos u x + sin u y) + v z. `half_angle` a in (-pi/2, pi/2), radius r at v = 0.
    /// Normal points away from the axis.
    Cone { frame: Frame, radius: f64, half_angle: f64 },
    /// S(u, v) = o + r (cos v (cos u x + sin u y) + sin v z), v in [-pi/2, pi/2]. Normal outward.
    Sphere { frame: Frame, radius: f64 },
    /// S(u, v) = o + (R + r cos v)(cos u x + sin u y) + r sin v z. Normal outward from the tube.
    Torus { frame: Frame, major: f64, minor: f64 },
    /// A B-spline or NURBS surface (sweeps, lofts, spline extrusions). Closed directions run
    /// over [0, 2pi] and wrap. Normal: S_u x S_v.
    Spline(Arc<SplineSurface>),
}

impl Surface {
    /// The same surface moved rigidly: `p` (right-handed) takes local coordinates to world.
    pub fn placed(&self, p: &Frame) -> Surface {
        self.placed_with(&mut Moving::new(*p))
    }

    /// `placed` as part of moving a whole body: a spline surface met before (every curve on
    /// it names it too) is moved once and shared, with its projections found so far.
    pub fn placed_with(&self, m: &mut Moving) -> Surface {
        let p = &m.to.clone();
        let mut s = self.clone();
        match &mut s {
            Surface::Plane { frame }
            | Surface::Cylinder { frame, .. }
            | Surface::Cone { frame, .. }
            | Surface::Sphere { frame, .. }
            | Surface::Torus { frame, .. } => *frame = p.compose(frame),
            Surface::Spline(sp) => *sp = m.surface(sp),
        }
        s
    }

    /// The mirror image, and the constant c of its parameters: the image of the point at
    /// (u, v) is at (c - u, v). The natural normal stays the mirror of the natural normal.
    pub fn mirrored(&self, m: &crate::frame::Mirror) -> (Surface, f64) {
        let mut s = self.clone();
        let c = match &mut s {
            Surface::Spline(sp) => {
                let (a, b) = sp.domain_u();
                *sp = Arc::new(sp.reversed_u().transformed(|q| m.point(q)));
                a + b
            }
            Surface::Plane { frame } => {
                *frame = m.frame(frame);
                0.0
            }
            Surface::Cylinder { frame, .. } | Surface::Cone { frame, .. } | Surface::Sphere { frame, .. } | Surface::Torus { frame, .. } => {
                *frame = m.frame(frame);
                std::f64::consts::PI
            }
        };
        (s, c)
    }

    pub fn frame(&self) -> &Frame {
        match self {
            Surface::Plane { frame }
            | Surface::Cylinder { frame, .. }
            | Surface::Cone { frame, .. }
            | Surface::Sphere { frame, .. }
            | Surface::Torus { frame, .. } => frame,
            Surface::Spline(_) => &Frame::WORLD,
        }
    }

    pub fn kind(&self) -> &'static str {
        match self {
            Surface::Plane { .. } => "plane",
            Surface::Cylinder { .. } => "cylinder",
            Surface::Cone { .. } => "cone",
            Surface::Sphere { .. } => "sphere",
            Surface::Torus { .. } => "torus",
            Surface::Spline(_) => "spline surface",
        }
    }

    pub fn eval(&self, u: f64, v: f64) -> Vec3 {
        match *self {
            Surface::Spline(ref s) => s.eval(u, v),
            Surface::Plane { frame } => frame.origin + frame.x * u + frame.y * v,
            Surface::Cylinder { frame, radius } => frame.origin + radial(&frame, u) * radius + frame.z * v,
            Surface::Cone { frame, radius, half_angle } => {
                frame.origin + radial(&frame, u) * (radius + v * half_angle.dtan()) + frame.z * v
            }
            Surface::Sphere { frame, radius } => {
                frame.origin + (radial(&frame, u) * v.dcos() + frame.z * v.dsin()) * radius
            }
            Surface::Torus { frame, major, minor } => {
                frame.origin + radial(&frame, u) * (major + minor * v.dcos()) + frame.z * (minor * v.dsin())
            }
        }
    }

    /// Partial derivatives (S_u, S_v).
    pub fn derivs(&self, u: f64, v: f64) -> (Vec3, Vec3) {
        match *self {
            Surface::Spline(ref s) => {
                let (_, su, sv) = s.derivs1(u, v);
                (su, sv)
            }
            Surface::Plane { frame } => (frame.x, frame.y),
            Surface::Cylinder { frame, radius } => (tangential(&frame, u) * radius, frame.z),
            Surface::Cone { frame, radius, half_angle } => {
                let t = half_angle.dtan();
                (tangential(&frame, u) * (radius + v * t), radial(&frame, u) * t + frame.z)
            }
            Surface::Sphere { frame, radius } => (
                tangential(&frame, u) * (radius * v.dcos()),
                (radial(&frame, u) * -v.dsin() + frame.z * v.dcos()) * radius,
            ),
            Surface::Torus { frame, major, minor } => (
                tangential(&frame, u) * (major + minor * v.dcos()),
                radial(&frame, u) * (-minor * v.dsin()) + frame.z * (minor * v.dcos()),
            ),
        }
    }

    /// The point and its partial derivatives (S, S_u, S_v), in one evaluation on a spline.
    pub fn eval_derivs(&self, u: f64, v: f64) -> (Vec3, Vec3, Vec3) {
        match self {
            Surface::Spline(s) => s.derivs1(u, v),
            _ => {
                let (su, sv) = self.derivs(u, v);
                (self.eval(u, v), su, sv)
            }
        }
    }

    /// Is `uv` at a cone's apex or a sphere's pole, where every u is the same point?
    pub fn at_tip(&self, uv: Vec2) -> bool {
        match *self {
            Surface::Cone { radius, half_angle, .. } => (radius + uv.y * half_angle.dtan()).abs() < 1e-9,
            Surface::Sphere { radius, .. } => radius * uv.y.dcos().abs() < 1e-9,
            _ => false,
        }
    }

    /// Unit natural normal S_u x S_v / |S_u x S_v|. At poles/apex falls back to a geometric normal.
    pub fn normal(&self, u: f64, v: f64) -> Vec3 {
        match *self {
            Surface::Plane { frame } => frame.z,
            Surface::Cylinder { frame, .. } => radial(&frame, u),
            Surface::Sphere { frame, .. } => (self.eval(u, v) - frame.origin).normalized(),
            _ => {
                let (su, sv) = self.derivs(u, v);
                su.cross(sv).try_normalized().unwrap_or_else(|| self.frame().z)
            }
        }
    }

    /// Parameters (u, v) of the closest point. Periodic u is returned in [0, 2pi).
    pub fn project(&self, p: Vec3) -> Vec2 {
        match *self {
            Surface::Spline(ref s) => s.project(p),
            Surface::Plane { frame } => {
                let l = frame.to_local(p);
                v2(l.x, l.y)
            }
            Surface::Cylinder { frame, .. } => {
                let l = frame.to_local(p);
                v2(angle(l.x, l.y), l.z)
            }
            Surface::Cone { frame, radius, half_angle } => {
                let l = frame.to_local(p);
                let rho = (l.x * l.x + l.y * l.y).sqrt();
                // Closest point on the generator line through (radius, 0) with direction (sin a, cos a) in (rho, z).
                let (s, c) = half_angle.dsin_cos();
                let along = (rho - radius) * s + l.z * c; // distance along generator from v = 0
                v2(angle(l.x, l.y), along * c)
            }
            Surface::Sphere { frame, .. } => {
                let l = frame.to_local(p);
                let rho = (l.x * l.x + l.y * l.y).sqrt();
                v2(angle(l.x, l.y), l.z.datan2(rho))
            }
            Surface::Torus { frame, major, minor } => {
                let l = frame.to_local(p);
                let rho = (l.x * l.x + l.y * l.y).sqrt();
                let u = angle(l.x, l.y);
                let v = l.z.datan2(rho - major).rem_euclid(TAU);
                // On a spindle/horn torus (major <= minor), the tube wraps past the axis so
                // points can lie on the opposite meridian (u + pi) with major + minor cos v < 0.
                if major <= minor && rho < minor - major + 1e-6 {
                    let u2 = (u + PI).rem_euclid(TAU);
                    let v2 = l.z.datan2(-rho - major).rem_euclid(TAU);
                    let d1 = self.eval(u, v).distance(p);
                    let d2 = self.eval(u2, v2).distance(p);
                    // Only a point that lies on that branch, not one merely nearer to it.
                    if d2 < 1e-3 * d1 {
                        return Vec2 { x: u2, y: v2 };
                    }
                }
                v2(u, v)
            }
        }
    }

    /// Period in u, if periodic.
    pub fn u_period(&self) -> Option<f64> {
        match self {
            Surface::Plane { .. } => None,
            Surface::Spline(s) => s.closed_u.then_some(TAU),
            _ => Some(TAU),
        }
    }
    pub fn v_period(&self) -> Option<f64> {
        match self {
            Surface::Torus { .. } => Some(TAU),
            Surface::Spline(s) => s.closed_v.then_some(TAU),
            _ => None,
        }
    }

    /// Scale factors that make (su * u, sv * v) roughly isometric near the surface's
    /// typical radius. Used to triangulate in parameter space with sensible shapes.
    pub fn metric_scale(&self) -> (f64, f64) {
        match *self {
            Surface::Plane { .. } => (1.0, 1.0),
            Surface::Cylinder { radius, .. } => (radius, 1.0),
            Surface::Cone { radius, half_angle, .. } => (radius.max(1e-3), 1.0 / half_angle.dcos()),
            Surface::Sphere { radius, .. } => (radius, radius),
            Surface::Torus { major, minor, .. } => (major + minor, minor),
            Surface::Spline(ref s) => {
                let ((a, b), (c, d)) = (s.domain_u(), s.domain_v());
                let (mut su, mut sv) = (0.0f64, 0.0f64);
                for (x, y) in [(0.25, 0.25), (0.75, 0.5), (0.5, 0.75)] {
                    let dd = s.derivs(a + (b - a) * x, c + (d - c) * y);
                    su = su.max(dd[1][0].length());
                    sv = sv.max(dd[0][1].length());
                }
                (su.max(1e-6), sv.max(1e-6))
            }
        }
    }

    /// True if straight lines in (u, v) along v are straight in 3D and the surface is flat
    /// in v: such faces triangulate exactly from boundary samples alone.
    pub fn ruled_in_v(&self) -> bool {
        matches!(self, Surface::Plane { .. } | Surface::Cylinder { .. } | Surface::Cone { .. })
    }

    /// Implicit equation G(p) = 0 of the surface and its gradient, for the quadrics (plane,
    /// cylinder, cone, sphere). G is a polynomial of degree <= 2, so along a line it is a
    /// quadratic. None for the torus (degree 4).
    pub fn implicit(&self, p: Vec3) -> Option<(f64, Vec3)> {
        match *self {
            Surface::Spline(_) => None,
            Surface::Plane { frame } => Some(((p - frame.origin).dot(frame.z), frame.z)),
            Surface::Cylinder { frame, radius } => {
                let q = p - frame.origin;
                let perp = q - frame.z * q.dot(frame.z);
                Some((perp.dot(perp) - radius * radius, perp * 2.0))
            }
            Surface::Cone { frame, radius, half_angle } => {
                let q = p - frame.origin;
                let h = q.dot(frame.z);
                let perp = q - frame.z * h;
                let t = half_angle.dtan();
                let rr = radius + h * t;
                Some((perp.dot(perp) - rr * rr, perp * 2.0 - frame.z * (2.0 * rr * t)))
            }
            Surface::Sphere { frame, radius } => {
                let q = p - frame.origin;
                Some((q.dot(q) - radius * radius, q * 2.0))
            }
            Surface::Torus { frame, major, minor } => {
                // (|q|^2 + R^2 - r^2)^2 - 4 R^2 |q_perp|^2, q_perp the part across the axis.
                let q = p - frame.origin;
                let perp = q - frame.z * q.dot(frame.z);
                let k = q.dot(q) + major * major - minor * minor;
                let g = k * k - 4.0 * major * major * perp.dot(perp);
                Some((g, q * (4.0 * k) - perp * (8.0 * major * major)))
            }
        }
    }

    /// Same geometric surface (ignoring parameterisation and orientation), within tolerance.
    /// Used to merge faces that lie on one surface after a boolean ("same domain").
    pub fn same_domain(&self, other: &Surface, tol: f64) -> bool {
        const ANG: f64 = 1e-9;
        match (self, other) {
            (Surface::Spline(a), Surface::Spline(b)) => crate::SplineSurface::same_surface(a, b),
            (&Surface::Plane { frame: a }, &Surface::Plane { frame: b }) => {
                a.z.cross(b.z).length() < ANG && (b.origin - a.origin).dot(a.z).abs() < tol
            }
            (&Surface::Cylinder { frame: a, radius: ra }, &Surface::Cylinder { frame: b, radius: rb }) => {
                (ra - rb).abs() < tol && coaxial(&a, &b, tol)
            }
            (&Surface::Sphere { frame: a, radius: ra }, &Surface::Sphere { frame: b, radius: rb }) => {
                (ra - rb).abs() < tol && a.origin.distance(b.origin) < tol
            }
            (
                &Surface::Torus { frame: a, major: ma, minor: na },
                &Surface::Torus { frame: b, major: mb, minor: nb },
            ) => {
                (ma - mb).abs() < tol
                    && (na - nb).abs() < tol
                    && a.origin.distance(b.origin) < tol
                    && a.z.cross(b.z).length() < ANG
            }
            (
                &Surface::Cone { frame: a, radius: ra, half_angle: ha },
                &Surface::Cone { frame: b, radius: rb, half_angle: hb },
            ) => {
                // Compare apex and axis direction (cone axis may be flipped with the half angle negated).
                let apex = |f: &Frame, r: f64, h: f64| f.origin - f.z * (r / h.dtan());
                if ha.abs() < 1e-12 || hb.abs() < 1e-12 {
                    return false;
                }
                let same_dir = a.z.dot(b.z) > 0.0;
                let angles_match = if same_dir { (ha - hb).abs() < ANG } else { (ha + hb).abs() < ANG };
                angles_match && a.z.cross(b.z).length() < ANG && apex(&a, ra, ha).distance(apex(&b, rb, hb)) < tol
            }
            _ => false,
        }
    }
}

fn coaxial(a: &Frame, b: &Frame, tol: f64) -> bool {
    if a.z.cross(b.z).length() > 1e-9 {
        return false;
    }
    let d = b.origin - a.origin;
    (d - a.z * d.dot(a.z)).length() < tol
}

#[inline]
fn radial(f: &Frame, u: f64) -> Vec3 {
    f.x * u.dcos() + f.y * u.dsin()
}
#[inline]
fn tangential(f: &Frame, u: f64) -> Vec3 {
    f.x * -u.dsin() + f.y * u.dcos()
}
#[inline]
fn angle(x: f64, y: f64) -> f64 {
    if x == 0.0 && y == 0.0 { 0.0 } else { y.datan2(x).rem_euclid(TAU) }
}

const _PI: f64 = PI;

/// One rigid motion of many curves and surfaces: each shared spline is moved once.
pub struct Moving {
    pub to: Frame,
    // The originals are kept, so an address is never another spline's.
    surfaces: std::collections::HashMap<usize, (Arc<SplineSurface>, Arc<SplineSurface>)>,
    curves: std::collections::HashMap<usize, (Arc<SplineCurve>, Arc<SplineCurve>)>,
    sections: std::collections::HashMap<usize, (Section, Section)>,
}

impl Moving {
    pub fn new(to: Frame) -> Moving {
        Moving { to, surfaces: Default::default(), curves: Default::default(), sections: Default::default() }
    }
    pub(crate) fn surface(&mut self, s: &Arc<SplineSurface>) -> Arc<SplineSurface> {
        let to = self.to;
        self.surfaces.entry(Arc::as_ptr(s) as usize).or_insert_with(|| (s.clone(), Arc::new(s.placed_rigid(&to)))).1.clone()
    }
    /// A section curve moved by `make`, or as it was moved when met before (its clones then
    /// share the points found on it).
    pub(crate) fn section(&mut self, s: &Section, make: impl FnOnce(&mut Moving) -> Section) -> Section {
        if let Some((_, moved)) = self.sections.get(&s.origin_id()).filter(|(from, _)| from == s) {
            return moved.clone();
        }
        let moved = make(self);
        self.sections.insert(s.origin_id(), (s.clone(), moved.clone()));
        moved
    }
    pub(crate) fn curve(&mut self, c: &Arc<SplineCurve>) -> Arc<SplineCurve> {
        let to = self.to;
        self.curves.entry(Arc::as_ptr(c) as usize).or_insert_with(|| (c.clone(), Arc::new(c.placed(&to)))).1.clone()
    }
}
