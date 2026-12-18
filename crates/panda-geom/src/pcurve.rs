//! Parameter-space curves: where an edge runs in a face's (u, v) space.
//!
//! Each coedge carries one, mapping the edge's own parameter t to (u, v). Storing them
//! (rather than re-projecting 3D points) is what makes trimming exact and seams unambiguous:
//! the two uses of a cylinder's seam edge have pcurves at u = 0 and u = 2pi.

use crate::vec::{Vec2, v2};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PCurve {
    /// uv(t) = origin + dir * t
    Line { origin: Vec2, dir: Vec2 },
    /// uv(t) = center + ax cos t + ay sin t  (an ellipse in general; a circle when ax, ay are orthogonal and equal length)
    Circle { center: Vec2, ax: Vec2, ay: Vec2 },
}

impl PCurve {
    pub fn eval(&self, t: f64) -> Vec2 {
        match *self {
            PCurve::Line { origin, dir } => origin + dir * t,
            PCurve::Circle { center, ax, ay } => center + ax * t.cos() + ay * t.sin(),
        }
    }
    pub fn deriv(&self, t: f64) -> Vec2 {
        match *self {
            PCurve::Line { dir, .. } => dir,
            PCurve::Circle { ax, ay, .. } => ax * -t.sin() + ay * t.cos(),
        }
    }
    /// Shift in u (used to place a seam copy one period over).
    pub fn shifted(&self, du: f64, dv: f64) -> PCurve {
        let d = v2(du, dv);
        match *self {
            PCurve::Line { origin, dir } => PCurve::Line { origin: origin + d, dir },
            PCurve::Circle { center, ax, ay } => PCurve::Circle { center: center + d, ax, ay },
        }
    }
}
