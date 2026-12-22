//! Parameter-space curves: where an edge runs in a face's (u, v) space.
//!
//! Each coedge carries one, mapping the edge's own parameter t to (u, v). Storing them
//! (rather than re-projecting 3D points) is what makes trimming exact and seams unambiguous:
//! the two uses of a cylinder's seam edge have pcurves at u = 0 and u = 2pi.

use crate::curve::Curve;
use crate::surface::Surface;
use crate::vec::{Vec2, v2};
use std::f64::consts::TAU;

#[derive(Clone, Debug, PartialEq)]
pub enum PCurve {
    /// uv(t) = origin + dir * t
    Line { origin: Vec2, dir: Vec2 },
    /// uv(t) = center + ax cos t + ay sin t  (an ellipse in general; a circle when ax, ay are orthogonal and equal length)
    Circle { center: Vec2, ax: Vec2, ay: Vec2 },
    /// The curve's points projected onto the surface (exact for a curve lying on it). Periodic
    /// parameters are unwrapped next to (u_c + slope (t - t_c), v_c): `slope` is 1 or -1 where
    /// the curve goes round the surface's axis with t (its base), else 0. (A closed spline
    /// curve winding round a torus's tube sets `vslope` the same way for v.)
    /// `track`, when present, replaces the straight model: the curve's (u, v) sampled evenly
    /// over a parameter range and unwrapped, for a long piece of a curve that wanders.
    OnSurface { curve: Curve, surf: Surface, t_c: f64, uv_c: Vec2, slope: f64, vslope: f64, track: Option<std::sync::Arc<Track>> },
}

/// Unwrapped (u, v) of a curve at even parameters over [t0, t1].
#[derive(Clone, Debug, PartialEq)]
pub struct Track {
    pub t0: f64,
    pub t1: f64,
    pub uv: Vec<Vec2>,
}

impl Track {
    /// The track's (u, v) at t (straight on past its ends).
    pub fn at(&self, t: f64) -> Vec2 {
        let n = self.uv.len() - 1;
        if n == 0 || self.t1 == self.t0 {
            return self.uv[0];
        }
        let x = (t - self.t0) / (self.t1 - self.t0) * n as f64;
        let k = (x.floor().max(0.0) as usize).min(n - 1);
        let f = x - k as f64;
        self.uv[k] + (self.uv[k + 1] - self.uv[k]) * f
    }
}

impl PCurve {
    /// For a surface and curve moved rigidly by `p`: uv parameters are unchanged.
    pub fn placed(&self, p: &crate::Frame) -> PCurve {
        self.placed_with(&mut crate::Moving::new(*p))
    }

    /// `placed` as part of moving a whole body (`Moving`).
    pub fn placed_with(&self, m: &mut crate::Moving) -> PCurve {
        match self {
            PCurve::OnSurface { curve, surf, t_c, uv_c, slope, vslope, track } => PCurve::OnSurface { curve: curve.placed_with(m), surf: surf.placed_with(m), t_c: *t_c, uv_c: *uv_c, slope: *slope, vslope: *vslope, track: track.clone() },
            other => other.clone(),
        }
    }

    /// For a mirrored surface (parameters (u, v) -> (cu - u, v)) and a mirrored edge curve
    /// whose parameter runs backwards (t -> pi - t) when `rev`.
    pub fn mirrored(&self, m: &crate::frame::Mirror, cu: f64, rev: bool) -> PCurve {
        use std::f64::consts::PI;
        let mu = |p: Vec2| Vec2 { x: cu - p.x, y: p.y };
        match self {
            PCurve::Line { origin, dir } => {
                if rev {
                    PCurve::Line { origin: Vec2 { x: cu - origin.x - PI * dir.x, y: origin.y + PI * dir.y }, dir: Vec2 { x: dir.x, y: -dir.y } }
                } else {
                    PCurve::Line { origin: mu(*origin), dir: Vec2 { x: -dir.x, y: dir.y } }
                }
            }
            PCurve::Circle { center, ax, ay } => {
                let l = |p: Vec2| Vec2 { x: -p.x, y: p.y };
                let ax = if rev { Vec2 { x: -ax.x, y: -ax.y } } else { *ax };
                PCurve::Circle { center: mu(*center), ax: l(ax), ay: l(*ay) }
            }
            PCurve::OnSurface { curve, surf, t_c, uv_c, slope, vslope, track } => PCurve::OnSurface {
                curve: curve.mirrored(m).0,
                surf: surf.mirrored(m).0,
                t_c: if rev { PI - t_c } else { *t_c },
                uv_c: mu(*uv_c),
                slope: if rev { *slope } else { -slope },
                vslope: if rev { -vslope } else { *vslope },
                track: track.as_ref().map(|tr| {
                    let mut uv: Vec<Vec2> = tr.uv.iter().map(|&p| mu(p)).collect();
                    let (t0, t1) = if rev {
                        uv.reverse();
                        (PI - tr.t1, PI - tr.t0)
                    } else {
                        (tr.t0, tr.t1)
                    };
                    std::sync::Arc::new(Track { t0, t1, uv })
                }),
            },
        }
    }

    pub fn eval(&self, t: f64) -> Vec2 {
        match self {
            &PCurve::Line { origin, dir } => origin + dir * t,
            &PCurve::Circle { center, ax, ay } => center + ax * t.cos() + ay * t.sin(),
            PCurve::OnSurface { curve, surf, t_c, uv_c, slope, vslope, track } => {
                let p = curve.eval(t);
                // On a spline, from the track's guess: a local projection, not a search of the
                // whole surface (taken when it lands on the curve's point).
                if let (Surface::Spline(sp), Some(tr)) = (surf, track) {
                    let g = tr.at(t);
                    // (Where the track is already on the point, it is the answer: at a point
                    // where the surface folds, a search could land far off along it.)
                    if let Some((u, v, _, _)) = sp.newton_project_on(p, g.x, g.y) {
                        return v2(u, v);
                    }
                    let (u, v) = sp.newton_project(p, g.x, g.y);
                    if sp.eval(u, v).distance(p) <= 1e-6 {
                        return v2(u, v);
                    }
                }
                let mut uv = surf.project(p);
                let want = match track {
                    Some(tr) => tr.at(t),
                    None => v2(uv_c.x + slope * (t - t_c), uv_c.y + vslope * (t - t_c)),
                };
                if surf.u_period().is_some() {
                    uv.x += ((want.x - uv.x) / TAU).round() * TAU;
                }
                if surf.v_period().is_some() {
                    uv.y += ((want.y - uv.y) / TAU).round() * TAU;
                }
                uv
            }
        }
    }
    /// As `eval`, where the curve is known to pass close to `near` in (u, v) (the point found
    /// for a nearby t): on a spline face, the projection starts there instead of searching the
    /// whole surface. The branch of a periodic parameter is chosen as `eval` chooses it; where
    /// the start does not lead onto the curve's point, this is `eval`.
    pub fn eval_near(&self, t: f64, near: Vec2) -> Vec2 {
        if let PCurve::OnSurface { curve, surf: Surface::Spline(sp), t_c, uv_c, slope, vslope, track } = self
            && near.x.is_finite()
            && near.y.is_finite()
        {
            let p = curve.eval(t);
            let start = match track {
                Some(tr) => tr.at(t),
                None => near,
            };
            let hit = sp.newton_project_on(p, start.x, start.y).map(|(u, v, _, _)| (u, v)).or_else(|| {
                if track.is_some() {
                    sp.newton_project_on(p, near.x, near.y).map(|(u, v, _, _)| (u, v))
                } else {
                    None
                }
            }).or_else(|| {
                let (u, v) = sp.newton_project(p, start.x, start.y);
                (sp.eval(u, v).distance(p) <= 1e-6).then_some((u, v))
            });
            if let Some((u, v)) = hit {
                let mut uv = v2(u, v);
                let want = match track {
                    Some(_) => start,
                    None => v2(uv_c.x + slope * (t - t_c), uv_c.y + vslope * (t - t_c)),
                };
                if sp.closed_u {
                    uv.x += ((want.x - uv.x) / TAU).round() * TAU;
                }
                if sp.closed_v {
                    uv.y += ((want.y - uv.y) / TAU).round() * TAU;
                }
                return uv;
            }
        }
        self.eval(t)
    }
    /// `eval_deriv` with the projection started from `near` (see `eval_near`).
    pub fn eval_deriv_near(&self, t: f64, near: Vec2) -> (Vec2, Vec2) {
        match self {
            PCurve::OnSurface { curve, surf: Surface::Spline(sp), t_c, uv_c, slope, vslope, .. } => {
                let (p, d) = match curve {
                    Curve::Spline(sc) => sc.derivs1(t),
                    _ => (curve.eval(t), curve.deriv(t)),
                };
                if let Some((u, v, su, sv)) = sp.newton_project_on(p, near.x, near.y) {
                    let mut uv = v2(u, v);
                    let want = v2(uv_c.x + slope * (t - t_c), uv_c.y + vslope * (t - t_c));
                    if sp.closed_u {
                        uv.x += ((want.x - uv.x) / TAU).round() * TAU;
                    }
                    if sp.closed_v {
                        uv.y += ((want.y - uv.y) / TAU).round() * TAU;
                    }
                    let (a, b, c) = (su.dot(su), su.dot(sv), sv.dot(sv));
                    let (r1, r2) = (su.dot(d), sv.dot(d));
                    let det = a * c - b * b;
                    let duv = if det.abs() < 1e-300 {
                        v2(0.0, 0.0)
                    } else {
                        v2((c * r1 - b * r2) / det, (a * r2 - b * r1) / det)
                    };
                    return (uv, duv);
                }
                let uv = self.eval_near(t, near);
                (uv, self.deriv_at(t, uv))
            }
            PCurve::OnSurface { .. } => {
                let uv = self.eval_near(t, near);
                (uv, self.deriv_at(t, uv))
            }
            _ => self.eval_deriv(t),
        }
    }
    pub fn deriv(&self, t: f64) -> Vec2 {
        match self {
            PCurve::OnSurface { .. } => self.deriv_at(t, self.eval(t)),
            _ => self.eval_deriv(t).1,
        }
    }
    /// `(eval(t), deriv(t))`, projecting once on a curve given by a projection.
    pub fn eval_deriv(&self, t: f64) -> (Vec2, Vec2) {
        match self {
            &PCurve::Line { origin, dir } => (origin + dir * t, dir),
            &PCurve::Circle { center, ax, ay } => (center + ax * t.cos() + ay * t.sin(), ax * -t.sin() + ay * t.cos()),
            PCurve::OnSurface { .. } => {
                let uv = self.eval(t);
                (uv, self.deriv_at(t, uv))
            }
        }
    }
    /// The derivative of a projected pcurve at t, where it is at `uv`.
    fn deriv_at(&self, t: f64, uv: Vec2) -> Vec2 {
        match self {
            PCurve::OnSurface { curve, surf, .. } => {
                // Solve [S_u S_v] (du, dv) = dp/dt in the least-squares sense.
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
            _ => self.deriv(t),
        }
    }
    pub fn deriv2(&self, t: f64) -> Vec2 {
        match self {
            PCurve::Line { .. } => v2(0.0, 0.0),
            &PCurve::Circle { ax, ay, .. } => ax * -t.cos() + ay * -t.sin(),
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
        match self {
            &PCurve::Line { origin, dir } => PCurve::Line { origin: origin + d, dir },
            &PCurve::Circle { center, ax, ay } => PCurve::Circle { center: center + d, ax, ay },
            PCurve::OnSurface { curve, surf, t_c, uv_c, slope, vslope, track } => PCurve::OnSurface {
                curve: curve.clone(),
                surf: surf.clone(),
                t_c: *t_c,
                uv_c: *uv_c + d,
                slope: *slope,
                vslope: *vslope,
                track: track.as_ref().map(|tr| std::sync::Arc::new(Track { t0: tr.t0, t1: tr.t1, uv: tr.uv.iter().map(|&p| p + d).collect() })),
            },
        }
    }
}
