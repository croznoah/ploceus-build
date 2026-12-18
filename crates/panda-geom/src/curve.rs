//! Exact 3D curves that edges lie on.

use crate::frame::Frame;
use crate::vec::Vec3;
use std::f64::consts::TAU;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Curve {
    /// p(t) = origin + dir * t, with |dir| = 1, so t is arc length.
    Line { origin: Vec3, dir: Vec3 },
    /// p(t) = c + r (cos t x + sin t y): counter-clockwise about frame.z. t is the angle in radians.
    Circle { frame: Frame, radius: f64 },
}

impl Curve {
    pub fn line_through(a: Vec3, b: Vec3) -> Curve {
        Curve::Line { origin: a, dir: (b - a).normalized() }
    }

    pub fn eval(&self, t: f64) -> Vec3 {
        match *self {
            Curve::Line { origin, dir } => origin + dir * t,
            Curve::Circle { frame, radius } => frame.origin + frame.x * (radius * t.cos()) + frame.y * (radius * t.sin()),
        }
    }

    /// First derivative dp/dt.
    pub fn deriv(&self, t: f64) -> Vec3 {
        match *self {
            Curve::Line { dir, .. } => dir,
            Curve::Circle { frame, radius } => frame.x * (-radius * t.sin()) + frame.y * (radius * t.cos()),
        }
    }

    /// Parameter of the closest point. For circles the result is in [0, 2pi).
    pub fn project(&self, p: Vec3) -> f64 {
        match *self {
            Curve::Line { origin, dir } => (p - origin).dot(dir),
            Curve::Circle { frame, .. } => {
                let l = frame.to_local(p);
                l.y.atan2(l.x).rem_euclid(TAU)
            }
        }
    }

    pub fn is_periodic(&self) -> bool {
        matches!(self, Curve::Circle { .. })
    }

    /// Number of segments so the chord deviates from the curve by at most `chord_tol`
    /// and turns by at most `max_angle` per segment, over parameter span `span`.
    pub fn segments_for(&self, span: f64, chord_tol: f64, max_angle: f64) -> usize {
        match *self {
            Curve::Line { .. } => 1,
            Curve::Circle { radius, .. } => {
                // sagitta s = r (1 - cos(a/2)) <= tol  =>  a <= 2 acos(1 - tol/r)
                let by_chord = if chord_tol >= radius { std::f64::consts::PI } else { 2.0 * (1.0 - chord_tol / radius).acos() };
                let step = by_chord.min(max_angle).max(1e-3);
                ((span.abs() / step).ceil() as usize).max(1)
            }
        }
    }

    /// Exact axis-aligned bounds of the curve over [t0, t1].
    pub fn bounds(&self, t0: f64, t1: f64) -> (Vec3, Vec3) {
        let a = self.eval(t0);
        let b = self.eval(t1);
        let (mut lo, mut hi) = (a.min(b), a.max(b));
        if let Curve::Circle { frame, radius } = *self {
            // Extremes of c + r cos t x + r sin t y along world axis k occur at tan t = y_k / x_k.
            for k in 0..3 {
                let (xk, yk) = (frame.x[k], frame.y[k]);
                if xk.abs() < 1e-300 && yk.abs() < 1e-300 {
                    continue;
                }
                let base = yk.atan2(xk);
                for cand in [base, base + std::f64::consts::PI] {
                    if let Some(t) = angle_in_range(cand, t0, t1) {
                        let p = self.eval(t);
                        lo = lo.min(p);
                        hi = hi.max(p);
                    }
                }
            }
            let _ = radius;
        }
        (lo, hi)
    }
}

/// If angle `a` (mod 2pi) lies within [t0, t1] (t0 <= t1, span <= 2pi + eps), return the representative in range.
pub fn angle_in_range(a: f64, t0: f64, t1: f64) -> Option<f64> {
    let k = ((t0 - a) / TAU).ceil();
    let t = a + k * TAU;
    (t <= t1 + 1e-15).then_some(t)
}
