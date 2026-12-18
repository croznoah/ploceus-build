//! Exact mass properties.
//!
//! Volume and first moments come from the divergence theorem,
//!   V = (1/3) surface integral of p . n dA,   integral of p dV = (1/4) surface integral of p (p . n) dA,
//! and each face integral is turned into a boundary integral in the face's own (u, v) space
//! by Green's theorem: double integral of f du dv = closed integral of Q dv, with Q = integral of f du.
//! Integrands on analytic surfaces are smooth, so Gauss–Legendre quadrature is exact to round-off.
//! Nothing is tessellated: the answer does not depend on mesh resolution.

use crate::topo::{Body, FaceId};
use panda_geom::{PCurve, Surface, Vec3, gauss};
use std::f64::consts::FRAC_PI_4;

#[derive(Clone, Copy, Debug, Default)]
pub struct MassProps {
    /// mm³
    pub volume: f64,
    /// mm²
    pub area: f64,
    /// mm
    pub centroid: Vec3,
}

pub fn mass_props(b: &Body) -> MassProps {
    let mut acc = [0.0; 5];
    for f in 0..b.faces.len() {
        let r = face_integrals(b, FaceId(f as u32));
        for k in 0..5 {
            acc[k] += r[k];
        }
    }
    let volume = acc[0];
    let centroid = if volume.abs() > 0.0 { Vec3 { x: acc[1], y: acc[2], z: acc[3] } / volume } else { Vec3::ZERO };
    MassProps { volume, area: acc[4], centroid }
}

pub fn face_area(b: &Body, f: FaceId) -> f64 {
    face_integrals(b, f)[4]
}

/// Area and area centroid of one face.
pub fn face_area_centroid(b: &Body, f: FaceId) -> (f64, Vec3) {
    let r = integrate_face(b, f, |p, n, sign| {
        let a = n.length() * sign;
        [a, p.x * a, p.y * a, p.z * a, 0.0]
    });
    let c = if r[0].abs() > 0.0 { Vec3 { x: r[1], y: r[2], z: r[3] } / r[0] } else { Vec3::ZERO };
    (r[0], c)
}

/// [volume part, x moment, y moment, z moment, area] contributed by one face.
fn face_integrals(b: &Body, f: FaceId) -> [f64; 5] {
    integrate_face(b, f, |p, n, sign| {
        let pn = p.dot(n);
        [pn / 3.0, p.x * pn / 4.0, p.y * pn / 4.0, p.z * pn / 4.0, n.length() * sign]
    })
}

/// Surface integral over a face of g(p, S_u x S_v, sense sign) du dv, via Green's theorem in (u, v).
fn integrate_face(b: &Body, f: FaceId, g: impl Fn(Vec3, Vec3, f64) -> [f64; 5]) -> [f64; 5] {
    let face = &b.faces[f.ix()];
    let s = *b.surface_of(f);
    let sign = if face.sense { 1.0 } else { -1.0 };
    let integrand = |u: f64, v: f64| -> [f64; 5] {
        let p = s.eval(u, v);
        let (su, sv) = s.derivs(u, v);
        g(p, su.cross(sv), sign)
    };
    // Integrands are polynomial along straight (u, v) directions of planes and along the
    // axis of cylinders, so one 20-point Gauss piece is exact there; angular directions are
    // split into pieces of at most pi/4.
    let periodic_u = s.u_period().is_some();
    let flat = matches!(s, Surface::Plane { .. } | Surface::Cylinder { .. });
    // Q(u, v) = integral from 0 to u of f(s, v) ds, all five quantities at once.
    let q = |u: f64, v: f64| -> [f64; 5] {
        let pieces = if periodic_u { ((u.abs() / FRAC_PI_4).ceil() as usize).clamp(1, 64) } else { 1 };
        integrate5(0.0, u, pieces, |s| integrand(s, v))
    };
    let mut acc = [0.0; 5];
    for &l in &face.loops {
        for &c in &b.loops[l.ix()].coedges {
            let pc = b.coedges[c.ix()].pcurve;
            let (t0, t1) = b.coedge_range(c);
            let pieces = match pc {
                PCurve::Line { dir, .. } if dir.y == 0.0 => continue, // dv = 0: no contribution
                PCurve::Line { .. } if flat => 1,
                _ => (((t1 - t0).abs() / FRAC_PI_4).ceil() as usize).clamp(1, 64),
            };
            let r = integrate5(t0, t1, pieces, |t| {
                let uv = pc.eval(t);
                let dv = pc.deriv(t).y;
                let mut v = q(uv.x, uv.y);
                for x in &mut v {
                    *x *= dv;
                }
                v
            });
            for k in 0..5 {
                acc[k] += r[k];
            }
        }
    }
    acc
}

/// 20-point Gauss–Legendre on `pieces` equal sub-intervals, for five integrands at once.
fn integrate5(a: f64, b: f64, pieces: usize, mut f: impl FnMut(f64) -> [f64; 5]) -> [f64; 5] {
    let (x, w) = gauss::rule20();
    let h = (b - a) / pieces as f64;
    let mut sum = [0.0; 5];
    for k in 0..pieces {
        let mid = a + h * (k as f64 + 0.5);
        for (xi, wi) in x.iter().zip(w) {
            let v = f(mid + xi * h / 2.0);
            for j in 0..5 {
                sum[j] += wi * v[j];
            }
        }
    }
    for s in &mut sum {
        *s *= h / 2.0;
    }
    sum
}
