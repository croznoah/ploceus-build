//! Parameter-space curves: where an edge runs in a face's (u, v) space.
//!
//! Each coedge carries one, mapping the edge's own parameter t to (u, v). Storing them
//! (rather than re-projecting 3D points) is what makes trimming exact and seams unambiguous:
//! the two uses of a cylinder's seam edge have pcurves at u = 0 and u = 2pi.

use crate::curve::Curve;
use crate::surface::Surface;
use crate::vec::{Vec2, v2};
use std::f64::consts::TAU;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PCurve {
    /// uv(t) = origin + dir * t
    Line { origin: Vec2, dir: Vec2 },
    /// uv(t) = center + ax cos t + ay sin t  (an ellipse in general; a circle when ax, ay are orthogonal and equal length)
    Circle { center: Vec2, ax: Vec2, ay: Vec2 },
    /// The curve's points projected onto the surface (exact for a curve lying on it). Periodic
    /// parameters are unwrapped next to (u_c + slope (t - t_c), v_c): `slope` is 1 or -1 where
    /// the curve goes round the surface's axis with t (its base), else 0.
    OnSurface { curve: Curve, surf: Surface, t_c: f64, uv_c: Vec2, slope: f64 },
}

impl PCurve {
    /// For a surface and curve moved rigidly by `p`: uv parameters are unchanged.
    pub fn placed(&self, p: &crate::Frame) -> PCurve {
        match self {
            PCurve::OnSurface { curve, surf, t_c, uv_c, slope } => PCurve::OnSurface { curve: curve.placed(p), surf: surf.placed(p), t_c: *t_c, uv_c: *uv_c, slope: *slope },
            other => other.clone(),
        }
    }

    pub fn eval(&self, t: f64) -> Vec2 {
        match *self {
            PCurve::Line { origin, dir } => origin + dir * t,
            PCurve::Circle { center, ax, ay } => center + ax * t.cos() + ay * t.sin(),
            PCurve::OnSurface { curve, surf, t_c, uv_c, slope } => {
                let mut uv = surf.project(curve.eval(t));
                if surf.u_period().is_some() {
                    let want = uv_c.x + slope * (t - t_c);
                    uv.x += ((want - uv.x) / TAU).round() * TAU;
                }
                if surf.v_period().is_some() {
                    uv.y += ((uv_c.y - uv.y) / TAU).round() * TAU;
                }
                uv
            }
        }
    }
    pub fn deriv(&self, t: f64) -> Vec2 {
        match *self {
            PCurve::Line { dir, .. } => dir,
            PCurve::Circle { ax, ay, .. } => ax * -t.sin() + ay * t.cos(),
            PCurve::OnSurface { curve, surf, .. } => {
                // Solve [S_u S_v] (du, dv) = dp/dt in the least-squares sense.
                let uv = self.eval(t);
                let (su, sv) = surf.derivs(uv.x, uv.y);
                let d = curve.deriv(t);
                let (a, b, c) = (su.dot(su), su.dot(sv), sv.dot(sv));
                let (r1, r2) = (su.dot(d), sv.dot(d));
                let det = a * c - b * b;
                if det.abs() < 1e-300 {
                    return v2(0.0, 0.0);
                }
                v2((c * r1 - b * r2) / det, (a * r2 - b * r1) / det)
            }
        }
    }
    pub fn deriv2(&self, t: f64) -> Vec2 {
        match *self {
            PCurve::Line { .. } => v2(0.0, 0.0),
            PCurve::Circle { ax, ay, .. } => ax * -t.cos() + ay * -t.sin(),
            PCurve::OnSurface { .. } => {
                let h = 1e-5;
                (self.deriv(t + h) - self.deriv(t - h)) * (0.5 / h)
            }
        }
    }
    /// dp/dt at `t` as seen from the side `toward` (+1: larger t, -1: smaller t). Equal to
    /// `deriv` for smooth curves; a section curve's ends can be singular (two branches meet
    /// at a kink or a turning point), so its derivative there is taken one-sided.
    pub fn deriv_toward(&self, t: f64, toward: f64) -> Vec2 {
        match self {
            PCurve::OnSurface { .. } => {
                let h = 1e-6 * toward;
                (self.eval(t) * -3.0 + self.eval(t + h) * 4.0 - self.eval(t + 2.0 * h)) * (0.5 / h)
            }
            _ => self.deriv(t),
        }
    }
    /// Second derivative at `t` from the side `toward` (see `deriv_toward`).
    pub fn deriv2_toward(&self, t: f64, toward: f64) -> Vec2 {
        match self {
            PCurve::OnSurface { .. } => {
                let h = 1e-4 * toward;
                (self.eval(t) - self.eval(t + h) * 2.0 + self.eval(t + 2.0 * h)) * (1.0 / (h * h))
            }
            _ => self.deriv2(t),
        }
    }
    /// Shift in u (used to place a seam copy one period over).
    pub fn shifted(&self, du: f64, dv: f64) -> PCurve {
        let d = v2(du, dv);
        match *self {
            PCurve::Line { origin, dir } => PCurve::Line { origin: origin + d, dir },
            PCurve::Circle { center, ax, ay } => PCurve::Circle { center: center + d, ax, ay },
            PCurve::OnSurface { curve, surf, t_c, uv_c, slope } => PCurve::OnSurface { curve, surf, t_c, uv_c: uv_c + d, slope },
        }
    }
}
