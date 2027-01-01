//! Sweeps and lofts: a profile carried along a path, or blended between sections.
//!
//! Every side face is a tensor-product B-spline S(u, v): u runs along a profile segment (its
//! own exact NURBS: lines, rational arcs, splines), v along the path or between sections.
//! Paths of straight lines and circular arcs (a polyline with rounded corners, an arc) give
//! exact rational surfaces: the profile's frame turns with an arc exactly as a rotation.
//! Other paths (splines through points, helices) are fitted: positions and frames by cubic
//! Hermite pieces until the surface is within the path's tolerance of the true sweep.

use ploceus_geom::math::Math;
use crate::KernelError;
use crate::extrude::pcurve_on_plane;
use crate::profile::{Profile, ProfileLoop, Seg};
use crate::topo::{Body, EdgeId, Tag, VertexId};
use ploceus_geom::nurbs::{c2_derivatives, clamped_knots};
use ploceus_geom::{Curve, Frame, PCurve, SplineCurve, SplineSurface, Surface, Vec2, Vec3, arc_nurbs, v2, v3};
use std::f64::consts::{FRAC_PI_2, PI, TAU};
use std::sync::Arc;

/// How far a fitted path's surfaces may stray from the true sweep (mm).
pub const FIT_TOL: f64 = 1e-7;

/// A path with a frame: the profile's (x, y) is carried along as P(v) + x X(v) + y Y(v).
/// P, X and Y share one (rational) B-spline basis, so the swept surfaces are tensor products.
#[derive(Clone, Debug)]
pub struct Path {
    pub degree: usize,
    pub knots: Vec<f64>,
    /// Weights (all 1 for a polynomial path).
    pub w: Vec<f64>,
    pub p: Vec<Vec3>,
    pub x: Vec<Vec3>,
    pub y: Vec<Vec3>,
    /// 0 when exact.
    pub tol: f64,
}

impl Path {
    /// Where it starts and how long it is, when it runs in one line without turning on the way.
    fn straight(&self) -> Option<(Frame, f64)> {
        let (first, last) = (*self.p.first()?, *self.p.last()?);
        let length = (last - first).length();
        let z = (last - first).try_normalized()?;
        let near = |a: Vec3, b: Vec3| (a - b).length() < 1e-9;
        let (x, y) = (self.x[0], self.y[0]);
        let mut far = -1e-9;
        for (k, p) in self.p.iter().enumerate() {
            let t = (*p - first).dot(z);
            if t < far - 1e-9 || !near(first + z * t, *p) || !near(self.x[k], x) || !near(self.y[k], y) {
                return None;
            }
            far = t;
        }
        (near(x.cross(y), z)).then_some((Frame { origin: first, x, y, z }, length))
    }
}

fn rot(v: Vec3, n: Vec3, a: f64) -> Vec3 {
    let (s, c) = a.dsin_cos();
    v * c + n.cross(v) * s + n * (n.dot(v) * (1.0 - c))
}

enum Piece {
    Line(Vec3, Vec3),
    /// Turning about the axis through `c` along `n` by `angle`, from the point `from`.
    Arc { c: Vec3, n: Vec3, from: Vec3, angle: f64 },
}

impl Path {
    pub fn domain(&self) -> (f64, f64) {
        (self.knots[self.degree], self.knots[self.p.len()])
    }
    fn curve(&self, pts: &[Vec3]) -> SplineCurve {
        SplineCurve::new(self.degree, self.knots.clone(), pts.to_vec(), self.w.clone(), false, self.tol)
    }
    /// The path itself, as a curve.
    pub fn spine(&self) -> SplineCurve {
        self.curve(&self.p)
    }
    pub fn length(&self) -> f64 {
        let (a, b) = self.domain();
        self.spine().length(a, b)
    }
    /// The profile's frame at `v`: origin on the path, x and y the profile's axes, z along
    /// the path.
    pub fn frame_at(&self, v: f64) -> Frame {
        let (o, x, y) = (self.curve(&self.p).eval(v), self.curve(&self.x).eval(v), self.curve(&self.y).eval(v));
        let x = x.normalized();
        let z = x.cross(y).normalized();
        Frame { origin: o, x, y: z.cross(x), z }
    }
    /// The tightest bend along the path (smallest radius of curvature).
    pub fn min_radius(&self) -> f64 {
        self.tightest().0
    }

    /// The radius of its tightest bend, and where on the path that is.
    pub fn tightest(&self) -> (f64, Vec3) {
        let c = self.spine();
        let (a, b) = self.domain();
        let mut ts = vec![a];
        ts.extend(c.breaks(a, b));
        ts.push(b);
        let mut r = (f64::INFINITY, c.eval(a));
        for w in ts.windows(2) {
            for k in 0..=16 {
                let t = w[0] + (w[1] - w[0]) * k as f64 / 16.0;
                let d = c.derivs(t);
                let s = d[1].length();
                if s > 1e-12 {
                    let kappa = d[1].cross(d[2]).length() / (s * s * s);
                    if kappa > 1e-12 && 1.0 / kappa < r.0 {
                        r = (1.0 / kappa, d[0]);
                    }
                }
            }
        }
        r
    }

    /// Where a swept outline would fold over on the inside of a bend: the bend's radius, how far
    /// the outline reaches towards its middle there, and where. (How wide it is the other way
    /// is all the same: a flat bar bends round a small corner on its flat.)
    pub(crate) fn folds(&self, outlines: &[&Profile]) -> Option<(f64, f64, Vec3)> {
        let far = outlines.iter().map(|p| reach(p)).fold(0.0, f64::max);
        if far < self.tightest().0 * (1.0 - 1e-9) {
            return None;
        }
        let pts: Vec<Vec2> = outlines.iter().flat_map(|p| std::iter::once(&p.outer).chain(&p.holes)).flat_map(|l| &l.segs).flat_map(|s| s.sample(64)).collect();
        let (c, xs, ys) = (self.spine(), self.curve(&self.x), self.curve(&self.y));
        let (a, b) = self.domain();
        let mut ts = vec![a];
        ts.extend(c.breaks(a, b));
        ts.push(b);
        let mut worst: Option<(f64, f64, Vec3)> = None;
        for w in ts.windows(2) {
            // (Beside the ends of a piece, not at them: a line and an arc share the point.)
            for k in 0..=16 {
                let t = w[0] + (w[1] - w[0]) * (k as f64 / 16.0).clamp(1e-6, 1.0 - 1e-6);
                let d = c.derivs(t);
                let s = d[1].length();
                if s < 1e-12 {
                    continue;
                }
                let along = d[1] / s;
                let bend = (d[2] - along * d[2].dot(along)) / (s * s);
                let kappa = bend.length();
                if kappa < 1e-12 || far * kappa < 1.0 - 1e-9 {
                    continue;
                }
                let (n, x, y) = (bend / kappa, xs.eval(t), ys.eval(t));
                let (nx, ny) = (n.dot(x), n.dot(y));
                let r = pts.iter().map(|q| q.x * nx + q.y * ny).fold(0.0, f64::max);
                if r * kappa >= 1.0 - 1e-9 && worst.is_none_or(|(bend, had, _)| r * kappa > had / bend + 1e-9) {
                    worst = Some((1.0 / kappa, r, d[0]));
                }
            }
        }
        worst
    }

    fn from_pieces(pieces: &[Piece], x0: Vec3, y0: Vec3) -> Path {
        let (mut p, mut x, mut y, mut w) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
        let mut knots = vec![0.0; 3];
        let (mut fx, mut fy) = (x0, y0);
        let mut v = 0.0;
        let push = |pp: Vec3, xx: Vec3, yy: Vec3, ww: f64, first: bool, p: &mut Vec<Vec3>, x: &mut Vec<Vec3>, y: &mut Vec<Vec3>, w: &mut Vec<f64>| {
            if first && !p.is_empty() {
                return;
            }
            p.push(pp);
            x.push(xx);
            y.push(yy);
            w.push(ww);
        };
        for pc in pieces {
            match *pc {
                Piece::Line(a, b) => {
                    push(a, fx, fy, 1.0, true, &mut p, &mut x, &mut y, &mut w);
                    push((a + b) * 0.5, fx, fy, 1.0, false, &mut p, &mut x, &mut y, &mut w);
                    push(b, fx, fy, 1.0, false, &mut p, &mut x, &mut y, &mut w);
                    v += a.distance(b);
                    knots.push(v);
                    knots.push(v);
                }
                Piece::Arc { c, n, from, angle } => {
                    let m = ((angle.abs() / (FRAC_PI_2 + 1e-9)).ceil() as usize).max(1);
                    let d = angle / m as f64;
                    let cw = (d / 2.0).dcos();
                    let r = (from - c - n * n.dot(from - c)).length();
                    // Points and vectors turned about the axis; the middle control point of each
                    // quarter is pushed out by 1 / cos(d / 2) from the axis.
                    let pt = |q: Vec3, a: f64| {
                        let rel = q - c;
                        let along = n * n.dot(rel);
                        c + along + rot(rel - along, n, a)
                    };
                    let mid_pt = |q: Vec3, a: f64| {
                        let rel = q - c;
                        let along = n * n.dot(rel);
                        c + along + rot(rel - along, n, a) * (1.0 / cw)
                    };
                    let vec = |q: Vec3, a: f64| rot(q, n, a);
                    let mid_vec = |q: Vec3, a: f64| {
                        let along = n * n.dot(q);
                        along + rot(q - along, n, a) * (1.0 / cw)
                    };
                    push(from, fx, fy, 1.0, true, &mut p, &mut x, &mut y, &mut w);
                    for k in 0..m {
                        let (am, a1) = (d * (k as f64 + 0.5), d * (k + 1) as f64);
                        push(mid_pt(from, am), mid_vec(fx, am), mid_vec(fy, am), cw, false, &mut p, &mut x, &mut y, &mut w);
                        push(pt(from, a1), vec(fx, a1), vec(fy, a1), 1.0, false, &mut p, &mut x, &mut y, &mut w);
                        v += r * d.abs();
                        knots.push(v);
                        knots.push(v);
                    }
                    fx = rot(fx, n, angle);
                    fy = rot(fy, n, angle);
                }
            }
        }
        // The last knot pair becomes the clamped end (three copies).
        knots.push(v);
        Path { degree: 2, knots, w, p, x, y, tol: 0.0 }
    }

    /// Straight lines through `pts` with each inner corner rounded to radius `radii[i]` (an
    /// arc tangent to both lines). Exact. The profile's x starts along `x_hint` (made square
    /// to the first line).
    pub fn polyline(pts: &[Vec3], radii: &[f64], x_hint: Vec3) -> Result<Path, String> {
        let n = pts.len();
        if n < 2 {
            return Err("a path needs at least 2 points".into());
        }
        for i in 0..n - 1 {
            if pts[i].distance(pts[i + 1]) < 1e-6 {
                return Err(format!("path points {} and {} are the same", i + 1, i + 2));
            }
        }
        let dir = |i: usize| (pts[i + 1] - pts[i]).normalized();
        // Trimmed ends of each line and the arcs between.
        let mut trims = vec![(0.0, 0.0); n - 1];
        let mut arcs: Vec<Option<Piece>> = Vec::new();
        for i in 1..n - 1 {
            let (d1, d2) = (dir(i - 1), dir(i));
            let cosang = d1.dot(d2).clamp(-1.0, 1.0);
            let theta = cosang.dacos();
            if theta < 1e-9 {
                arcs.push(None);
                continue;
            }
            if theta > PI - 1e-6 {
                return Err(format!("the path turns straight back at point {}", i + 1));
            }
            let r = radii.get(i).copied().unwrap_or(0.0);
            if r <= 0.0 {
                return Err(format!("the path has a sharp corner at point {}: give it a radius ([x, y, z, r] or `r:` for all corners)", i + 1));
            }
            let l = r * (theta / 2.0).dtan();
            trims[i - 1].1 = l;
            trims[i].0 = l;
            let s = pts[i] - d1 * l;
            let axis = d1.cross(d2).normalized();
            let c = s + axis.cross(d1) * r;
            arcs.push(Some(Piece::Arc { c, n: axis, from: s, angle: theta }));
        }
        let mut pieces = Vec::new();
        for i in 0..n - 1 {
            let len = pts[i].distance(pts[i + 1]);
            let (a, b) = trims[i];
            if a + b > len + 1e-9 {
                // (Bends past a right angle eat the most: the path most likely turns back by mistake.)
                let back = |k: usize| (k > 0 && k < n - 1).then(|| dir(k - 1).dot(dir(k)).clamp(-1.0, 1.0).dacos().to_degrees()).filter(|t| *t > 100.0);
                if let Some((k, t)) = [i, i + 1].into_iter().find_map(|k| Some((k, back(k)?))) {
                    let q = |p: Vec3| [p.x, p.y, p.z].map(|v| ((v * 100.0).round() / 100.0 + 0.0).to_string()).join(", ");
                    return Err(format!("the path turns back on itself: at point {} ([{}]) it bends by {:.0} degrees toward point {} ([{}]), and the corner radii at the ends of the line between points {} and {} need {:.3} mm where it is {:.3} mm long", k + 1, q(pts[k]), t, k + 2, q(pts[k + 1]), i + 1, i + 2, a + b, len));
                }
                return Err(format!("the corner radii at the ends of the line from point {} to {} need {:.3} mm, the line is {:.3} mm", i + 1, i + 2, a + b, len));
            }
            if len - a - b > 1e-9 {
                pieces.push(Piece::Line(pts[i] + dir(i) * a, pts[i + 1] - dir(i) * b));
            }
            if i + 1 < n - 1
                && let Some(arc) = arcs[i].take()
            {
                pieces.push(arc);
            }
        }
        let t0 = dir(0);
        let (x0, y0) = start_axes(t0, x_hint);
        Ok(Path::from_pieces(&pieces, x0, y0))
    }

    /// A circular arc: centre `c`, turning about `n` by `angle` (radians, either sign) from
    /// `from`. Exact.
    pub fn arc(c: Vec3, n: Vec3, from: Vec3, angle: f64, x_hint: Vec3) -> Result<Path, String> {
        let n = n.normalized();
        let rel = from - c;
        let radial = rel - n * n.dot(rel);
        if radial.length() < 1e-6 {
            return Err("the arc's start is on its axis".into());
        }
        if !(angle.abs() > 1e-9 && angle.abs() < TAU - 1e-9) {
            return Err("an arc path turns more than 0 and less than 360 degrees".into());
        }
        let (n, angle) = if angle < 0.0 { (-n, -angle) } else { (n, angle) };
        let t0 = n.cross(radial).normalized();
        let (x0, y0) = start_axes(t0, x_hint);
        Ok(Path::from_pieces(&[Piece::Arc { c, n, from, angle }], x0, y0))
    }

    /// A fitted path from `f(t)` = (P, P', P'') over [t0, t1], the profile carried without
    /// twist (a rotation-minimizing frame). `reach` is how far the profile reaches from the
    /// path: the fit holds the surface, not just the path, within `tol`.
    pub fn fitted(f: &dyn Fn(f64) -> (Vec3, Vec3, Vec3), t0: f64, t1: f64, x_hint: Vec3, reach: f64, tol: f64) -> Result<Path, String> {
        Path::fitted_at(f, &[t0, t1], x_hint, reach, tol)
    }

    /// As `fitted`, with nodes at `breaks` (the knots of a spline path).
    pub fn fitted_at(f: &dyn Fn(f64) -> (Vec3, Vec3, Vec3), breaks: &[f64], x_hint: Vec3, reach: f64, tol: f64) -> Result<Path, String> {
        let (t0, t1) = (breaks[0], breaks[breaks.len() - 1]);
        let breaks_in = |_: f64, _: f64| breaks.to_vec();
        // Rotation-minimizing frame by double reflection on a fine grid.
        let tan = |t: f64| f(t).1.normalized();
        let mut turning = 0.0;
        let m0 = 256;
        for k in 0..m0 {
            let (a, b) = (t0 + (t1 - t0) * k as f64 / m0 as f64, t0 + (t1 - t0) * (k + 1) as f64 / m0 as f64);
            turning += tan(a).dot(tan(b)).clamp(-1.0, 1.0).dacos();
        }
        let m = ((turning * 4000.0).ceil() as usize).clamp(4096, 400_000);
        let dt = (t1 - t0) / m as f64;
        let (x0, _) = start_axes(tan(t0), x_hint);
        let mut grid: Vec<Vec3> = Vec::with_capacity(m + 1);
        grid.push(x0);
        let step = |xa: Vec3, ta: f64, tb: f64| {
            let (pa, pb) = (f(ta).0, f(tb).0);
            let (da, db) = (tan(ta), tan(tb));
            let v1 = pb - pa;
            let c1 = v1.dot(v1);
            if c1 < 1e-300 {
                return xa;
            }
            let rl = xa - v1 * (2.0 / c1 * v1.dot(xa));
            let tl = da - v1 * (2.0 / c1 * v1.dot(da));
            let v2 = db - tl;
            let c2 = v2.dot(v2);
            if c2 < 1e-300 {
                return rl;
            }
            rl - v2 * (2.0 / c2 * v2.dot(rl))
        };
        for k in 0..m {
            let (a, b) = (t0 + dt * k as f64, t0 + dt * (k + 1) as f64);
            let x = step(grid[k], a, b);
            let t = tan(b);
            grid.push((x - t * t.dot(x)).normalized());
        }
        let frame = |t: f64| -> (Vec3, Vec3, Vec3, Vec3, Vec3, Vec3) {
            let k = (((t - t0) / dt).floor() as isize).clamp(0, m as isize - 1) as usize;
            let tk = t0 + dt * k as f64;
            // Between grid points: the cubic with the frame's own turn rate at both ends (C1,
            // so the fit's spans see no kinks from the grid).
            let turn = |x: Vec3, t: f64| {
                let (_, d1, d2) = f(t);
                let s = d1.length();
                let tt = d1 * (1.0 / s);
                let dtan = (d2 - tt * d2.dot(tt)) * (1.0 / s);
                tt * -x.dot(dtan)
            };
            let x = if (t - tk).abs() < 1e-15 {
                grid[k]
            } else {
                let (xa, xb) = (grid[k], grid[k + 1]);
                herm((tk, xa, turn(xa, tk)), (tk + dt, xb, turn(xb, tk + dt)), t)
            };
            let (p, d1, d2) = f(t);
            let s = d1.length();
            let tt = d1 * (1.0 / s);
            let x = (x - tt * tt.dot(x)).normalized();
            let y = tt.cross(x);
            // dT/dt, and the frame's turn: X' = -(X . T') T.
            let dtan = (d2 - tt * d2.dot(tt)) * (1.0 / s);
            let dx = tt * -x.dot(dtan);
            let dy = tt * -y.dot(dtan);
            (p, d1, x, dx, y, dy)
        };
        Path::hermite_fit_at(&frame, &breaks_in(t0, t1), reach, tol)
    }

    /// A fitted path whose frame is given: `f(t)` = (P, P', X, X', Y, Y'). Cubic and C2:
    /// equal spans, halved until the surface it carries is within `tol`, with derivatives at
    /// the joints from the smooth spline through them (ends clamped to the true ones).
    pub fn hermite_fit(f: &dyn Fn(f64) -> (Vec3, Vec3, Vec3, Vec3, Vec3, Vec3), t0: f64, t1: f64, reach: f64, tol: f64) -> Result<Path, String> {
        Path::hermite_fit_at(f, &[t0, t1], reach, tol)
    }

    /// As `hermite_fit`, with nodes at `breaks` (where the path is less smooth) and equal
    /// spans between them.
    pub fn hermite_fit_at(f: &dyn Fn(f64) -> (Vec3, Vec3, Vec3, Vec3, Vec3, Vec3), breaks: &[f64], reach: f64, tol: f64) -> Result<Path, String> {
        let (t0, t1) = (breaks[0], breaks[breaks.len() - 1]);
        let mut per = (8 / (breaks.len() - 1)).max(1);
        let (ts, vals) = loop {
            if per * (breaks.len() - 1) > 1 << 15 {
                return Err("the path is too long or too tightly curved to fit".into());
            }
            let mut ts: Vec<f64> = vec![t0];
            for w in breaks.windows(2) {
                for k in 1..=per {
                    ts.push(w[0] + (w[1] - w[0]) * k as f64 / per as f64);
                }
            }
            let n = ts.len() - 1;
            let mut vals: Vec<_> = ts.iter().map(|&t| f(t)).collect();
            // C2 between breaks; at a break (a knot of the source, where the frame may be
            // only C1) the true derivatives.
            for w in 0..breaks.len() - 1 {
                let r = w * per..=(w + 1) * per;
                let sl = &vals[r.clone()];
                let tsl = &ts[r.clone()];
                let (dp, dx, dy) = (
                    c2_clamped(&sl.iter().map(|v| v.0).collect::<Vec<_>>(), sl[0].1, sl[per].1, tsl),
                    c2_clamped(&sl.iter().map(|v| v.2).collect::<Vec<_>>(), sl[0].3, sl[per].3, tsl),
                    c2_clamped(&sl.iter().map(|v| v.4).collect::<Vec<_>>(), sl[0].5, sl[per].5, tsl),
                );
                for (i, k) in r.enumerate() {
                    vals[k].1 = dp[i];
                    vals[k].3 = dx[i];
                    vals[k].5 = dy[i];
                }
            }
            let mut e: f64 = 0.0;
            for k in 0..n {
                let (a, b) = (ts[k], ts[k + 1]);
                let (fa, fb) = (&vals[k], &vals[k + 1]);
                for s in [0.25, 0.5, 0.75] {
                    let t = a + (b - a) * s;
                    let ft = f(t);
                    let ep = herm((a, fa.0, fa.1), (b, fb.0, fb.1), t).distance(ft.0);
                    let ex = herm((a, fa.2, fa.3), (b, fb.2, fb.3), t).distance(ft.2);
                    let ey = herm((a, fa.4, fa.5), (b, fb.4, fb.5), t).distance(ft.4);
                    e = e.max(ep + reach * (ex + ey));
                }
                if e > tol {
                    break;
                }
            }
            if e <= tol {
                break (ts, vals);
            }
            per *= 2;
        };
        let n = ts.len();
        let (mut p, mut x, mut y) = (Vec::new(), Vec::new(), Vec::new());
        let mut interior = Vec::new();
        p.push(vals[0].0);
        x.push(vals[0].2);
        y.push(vals[0].4);
        for i in 0..n - 1 {
            let h = ts[i + 1] - ts[i];
            let (a, b) = (&vals[i], &vals[i + 1]);
            // Cubic pieces joined at double knots: the joint points are implied (C1).
            p.push(a.0 + a.1 * (h / 3.0));
            p.push(b.0 - b.1 * (h / 3.0));
            x.push(a.2 + a.3 * (h / 3.0));
            x.push(b.2 - b.3 * (h / 3.0));
            y.push(a.4 + a.5 * (h / 3.0));
            y.push(b.4 - b.5 * (h / 3.0));
            if i + 1 == n - 1 {
                p.push(b.0);
                x.push(b.2);
                y.push(b.4);
            }
            if i + 1 < n - 1 {
                interior.push(ts[i + 1]);
                interior.push(ts[i + 1]);
            }
        }
        let knots = clamped_knots(3, t0, t1, &interior);
        let w = vec![1.0; p.len()];
        Ok(Path { degree: 3, knots, w, p, x, y, tol })
    }

    /// A helix about `axis` (through its origin, along its z): radius `r`, rising `pitch` per
    /// turn, `turns` turns, starting on the axis frame's +x. Fitted; the profile's x points away
    /// from the axis all the way (a frame carried without twist would roll over as it climbs).
    pub fn helix(axis: &Frame, r: f64, pitch: f64, turns: f64, reach: f64) -> Result<Path, String> {
        if !(r > 0.0 && turns > 0.0) {
            return Err("a helix needs a positive diameter and number of turns".into());
        }
        let c = pitch / TAU;
        let l = (r * r + c * c).sqrt();
        let f = move |t: f64| {
            let (s, co) = t.dsin_cos();
            (
                axis.to_world(v3(r * co, r * s, c * t)),
                axis.dir_to_world(v3(-r * s, r * co, c)),
                axis.dir_to_world(v3(co, s, 0.0)),
                axis.dir_to_world(v3(-s, co, 0.0)),
                axis.dir_to_world(v3(-c * s / l, c * co / l, -r / l)),
                axis.dir_to_world(v3(-c * co / l, -c * s / l, 0.0)),
            )
        };
        Path::hermite_fit(&f, 0.0, TAU * turns, reach, FIT_TOL)
    }

    /// The smooth cubic through `pts` as a path (open).
    pub fn spline(pts: &[Vec3], x_hint: Vec3, reach: f64) -> Result<Path, String> {
        if pts.len() < 2 {
            return Err("a spline path needs at least 2 points".into());
        }
        for i in 0..pts.len() - 1 {
            if pts[i].distance(pts[i + 1]) < 1e-6 {
                return Err(format!("path points {} and {} are the same", i + 1, i + 2));
            }
        }
        let c = SplineCurve::interpolate(pts, false);
        let (a, b) = c.domain();
        let f = |t: f64| {
            let d = c.derivs(t);
            (d[0], d[1], d[2])
        };
        let mut br = vec![a];
        br.extend(c.breaks(a, b));
        br.push(b);
        Path::fitted_at(&f, &br, x_hint, reach, FIT_TOL)
    }
}

/// Derivatives at the nodes `ts` of the C2 cubic through `pts` with the end derivatives
/// given (a tridiagonal solve).
fn c2_clamped(pts: &[Vec3], d0: Vec3, d1: Vec3, ts: &[f64]) -> Vec<Vec3> {
    let n = pts.len();
    let mut d = vec![Vec3::ZERO; n];
    d[0] = d0;
    d[n - 1] = d1;
    if n <= 2 {
        return d;
    }
    // h[i] D[i-1] + 2 (h[i-1] + h[i]) D[i] + h[i-1] D[i+1]
    //   = 3 (h[i] (P[i] - P[i-1]) / h[i-1] + h[i-1] (P[i+1] - P[i]) / h[i]), with h[i] = t[i+1] - t[i].
    let m = n - 2;
    let h = |i: usize| ts[i + 1] - ts[i];
    let (mut a, mut b, mut c, mut r) = (vec![0.0; m], vec![0.0; m], vec![0.0; m], vec![Vec3::ZERO; m]);
    for k in 0..m {
        let i = k + 1;
        let (hp, hn) = (h(i - 1), h(i));
        a[k] = hn;
        b[k] = 2.0 * (hp + hn);
        c[k] = hp;
        r[k] = ((pts[i] - pts[i - 1]) * (hn / hp) + (pts[i + 1] - pts[i]) * (hp / hn)) * 3.0;
    }
    r[0] = r[0] - d0 * a[0];
    r[m - 1] = r[m - 1] - d1 * c[m - 1];
    // Thomas.
    for k in 1..m {
        let w = a[k] / b[k - 1];
        b[k] -= w * c[k - 1];
        r[k] = r[k] - r[k - 1] * w;
    }
    r[m - 1] = r[m - 1] * (1.0 / b[m - 1]);
    for k in (0..m - 1).rev() {
        r[k] = (r[k] - r[k + 1] * c[k]) * (1.0 / b[k]);
    }
    for k in 0..m {
        d[k + 1] = r[k];
    }
    d
}

/// The profile's axes at the start of a path: x from the hint, square to the tangent.
fn start_axes(t: Vec3, hint: Vec3) -> (Vec3, Vec3) {
    let mut x = hint - t * t.dot(hint);
    if x.length() < 1e-6 {
        let alt = if t.x.abs() < 0.9 { Vec3::X } else { Vec3::Y };
        x = alt - t * t.dot(alt);
    }
    let x = x.normalized();
    (x, t.cross(x))
}

// ---------------------------------------------------------------------------------------

/// A profile segment as a plane B-spline: control points in the profile's (x, y).
#[derive(Clone, Debug)]
pub(crate) struct Planar {
    pub(crate) degree: usize,
    pub(crate) knots: Vec<f64>,
    pub(crate) ctrl: Vec<Vec2>,
    pub(crate) w: Vec<f64>,
    pub(crate) closed: bool,
}

fn planar(s: &Seg) -> Result<Planar, KernelError> {
    match s {
        Seg::Line { a, b, .. } => {
            let l = a.distance(*b);
            Ok(Planar { degree: 1, knots: vec![0.0, 0.0, l, l], ctrl: vec![*a, *b], w: vec![1.0, 1.0], closed: false })
        }
        Seg::Arc { c, r, a0, sweep, .. } => {
            let full = s.is_full_circle();
            let (k, cp, w) = arc_nurbs(&Frame::WORLD.offset(v3(c.x, c.y, 0.0)), *r, *a0, *sweep);
            let scale = if full { TAU } else { r * sweep.abs() };
            Ok(Planar { degree: 2, knots: k.iter().map(|x| x * scale).collect(), ctrl: cp.iter().map(|p| v2(p.x, p.y)).collect(), w, closed: full })
        }
        Seg::Spline { curve, t0, t1, .. } => {
            let (a, b) = curve.domain();
            if (a - t0).abs() > 1e-12 || (b - t1).abs() > 1e-12 {
                // A piece (a loft split it to match another outline): the same curve, cut.
                let (degree, knots, ctrl, w) = crate::loftfit::piece(curve, *t0, *t1).ok_or_else(|| KernelError::new("a piece of a spline outline cannot be swept yet"))?;
                return Ok(Planar { degree, knots, ctrl, w, closed: false });
            }
            let w = if curve.weights.is_empty() { vec![1.0; curve.ctrl.len()] } else { curve.weights.clone() };
            Ok(Planar { degree: curve.degree, knots: curve.knots.clone(), ctrl: curve.ctrl.iter().map(|p| v2(p.x, p.y)).collect(), w, closed: curve.closed })
        }
    }
}

/// How far a profile reaches from its origin.
pub fn reach(p: &Profile) -> f64 {
    std::iter::once(&p.outer).chain(&p.holes).flat_map(|l| l.segs.iter()).flat_map(|s| s.sample(32)).map(|q| q.length()).fold(0.0, f64::max)
}

pub struct SweepNames<'a> {
    pub feature: &'a str,
    /// The cap at the start of the path (or the first section).
    pub start: &'a str,
    pub end: &'a str,
}

impl<'a> SweepNames<'a> {
    pub fn new(feature: &'a str) -> Self {
        SweepNames { feature, start: "bottom", end: "top" }
    }
}

pub(crate) fn check_loops(profile: &Profile) -> Result<Profile, KernelError> {
    let profile = profile.clone().normalized();
    for (i, l) in std::iter::once(&profile.outer).chain(&profile.holes).enumerate() {
        l.check_closed(ploceus_geom::tol::LINEAR).map_err(|m| KernelError::new(if i == 0 { m } else { format!("hole {i}: {m}") }))?;
    }
    Ok(profile)
}

/// Sweep `profile` (in the path's frame: x, y across the path) along `path`.
pub fn sweep(profile: &Profile, path: &Path, names: &SweepNames) -> Result<Body, KernelError> {
    sweep_inner(profile, path, names).map_err(|e| e.within(crate::FaultOp::Sweep))
}

fn sweep_inner(profile: &Profile, path: &Path, names: &SweepNames) -> Result<Body, KernelError> {
    crate::budget::guard("sweeping an outline along a path")?;
    let profile = check_loops(profile)?;
    if let Some((bend, r, at)) = path.folds(&[&profile]) {
        return Err(KernelError::new(format!(
            "the path bends tighter near ({:.1}, {:.1}, {:.1}) (radius {:.3} mm) than the outline reaches towards the inside of that bend ({:.3} mm): the sweep would run into itself",
            at.x, at.y, at.z, bend, r
        ))
        .hint("use larger corner radii (on a spline: move the points there further apart, or draw it as `path(…, r: 20)`), or an outline that is flatter that way"));
    }
    // Straight and unturned it is the outline pulled out: planes and cylinders, not splines.
    if let Some((frame, length)) = path.straight() {
        return crate::extrude(&frame, &profile, length, &crate::ExtrudeNames { feature: names.feature, top: names.end, bottom: names.start });
    }
    let nv = path.p.len();
    let mut loops = Vec::new();
    for lp in std::iter::once(&profile.outer).chain(&profile.holes) {
        let mut faces = Vec::new();
        for s in &lp.segs {
            let pl = planar(s)?;
            let nu = pl.ctrl.len();
            let mut ctrl = Vec::with_capacity(nu * nv);
            let mut w = Vec::with_capacity(nu * nv);
            for i in 0..nu {
                let c = pl.ctrl[i];
                for j in 0..nv {
                    ctrl.push(path.p[j] + path.x[j] * c.x + path.y[j] * c.y);
                    w.push(pl.w[i] * path.w[j]);
                }
            }
            let sp = SplineSurface::new(pl.degree, path.degree, pl.knots, path.knots.clone(), nu, nv, ctrl, w, pl.closed, false, path.tol);
            faces.push((sp, s.role().to_string()));
        }
        loops.push(faces);
    }
    let (v0, v1) = path.domain();
    tube(loops, (v0, v1), path.frame_at(v0), path.frame_at(v1), names)
}

/// The same solid as [`sweep`], made of straight and turned pieces joined end to end, so that its
/// sides are planes, cylinders and tori: for a boolean that has to know where a side lies flat on
/// another face, which a fitted surface does not say. `None` for a path that is not lines and
/// arcs alone, or that twists.
pub fn sweep_in_pieces(profile: &Profile, path: &Path, names: &SweepNames) -> Option<Body> {
    let profile = check_loops(profile).ok()?;
    if path.degree != 2 || path.tol != 0.0 || path.folds(&[&profile]).is_some() {
        return None;
    }
    let near = |a: Vec3, b: Vec3| (a - b).length() < 1e-9;
    let mut out: Option<Body> = None;
    for k in (0..path.p.len().checked_sub(2)?).step_by(2) {
        let (p, x, y, w) = (&path.p[k..k + 3], &path.x[k..k + 3], &path.y[k..k + 3], path.w[k + 1]);
        let t = x[0].cross(y[0]);
        let last = k + 3 == path.p.len();
        let piece = if (w - 1.0).abs() < 1e-12 {
            let l = p[2] - p[0];
            if !near(l.try_normalized()?, t) || !near(x[2], x[0]) || !near(y[2], y[0]) {
                return None;
            }
            crate::extrude(&Frame { origin: p[0], x: x[0], y: y[0], z: t }, &profile, l.length(), &crate::ExtrudeNames { feature: names.feature, top: names.end, bottom: names.start })
        } else {
            // About the axis square to both ends' directions; the middle point is where the
            // tangents cross.
            let half = w.clamp(-1.0, 1.0).dacos();
            let (a, b) = (p[1] - p[0], p[2] - p[1]);
            let n = a.cross(b).try_normalized()?;
            let inward = n.cross(t);
            let r = a.length() / half.dtan();
            let c = p[0] + inward * r;
            if !near(a.normalized(), t) || !near(rot(x[0], n, 2.0 * half), x[2]) || !near(rot(y[0], n, 2.0 * half), y[2]) {
                return None;
            }
            // The outline seen from the axis: how far from it, and how far along it.
            let at = |q: Vec2| {
                let d = x[0] * q.x + y[0] * q.y;
                v2(r - d.dot(inward), d.dot(n))
            };
            let map = |l: &ProfileLoop| ProfileLoop { segs: l.segs.iter().map(|s| s.mapped(at)).collect() };
            let turned = Profile { outer: map(&profile.outer), holes: Vec::new() };
            let mut body = None;
            for l in std::iter::once(&turned.outer).chain(&profile.holes.iter().map(map).collect::<Vec<_>>()) {
                let one = Profile { outer: l.clone(), holes: Vec::new() };
                let b = crate::revolve(&Frame { origin: c, x: -inward, y: t, z: n }, &one, 2.0 * half, &crate::RevolveNames { feature: names.feature, start: names.start, end: names.end });
                body = Some(match body {
                    None => b.ok()?,
                    Some(whole) => crate::boolean(&whole, &b.ok()?, crate::BoolOp::Subtract).ok()?,
                });
            }
            Ok(body?)
        }
        .ok()?;
        let end = |b: &Body, role: &str| b.faces.iter().position(|f| f.tag.role == role).map(|i| crate::FaceId(i as u32));
        out = Some(match out {
            None => piece,
            Some(so_far) => crate::glue::glue(&so_far, end(&so_far, names.end)?, &piece, end(&piece, names.start)?).ok()?,
        });
        if last {
            break;
        }
    }
    out
}

/// The body bounded by side surfaces S(u, v) over [u0, u1] x [v0, v1] (one list per loop of
/// the profile, in order round it) and flat caps at v0 and v1.
fn tube(loops: Vec<Vec<(SplineSurface, String)>>, (v0, v1): (f64, f64), start: Frame, end: Frame, names: &SweepNames) -> Result<Body, KernelError> {
    let loops = loops.into_iter().map(|faces| faces.into_iter().map(|(s, r)| (vec![s], r)).collect()).collect();
    tube_bands(loops, &[v0, v1], start, end, names)
}

/// A closed tube of side faces between two caps. Each side is a list of bands, band m over
/// v in `vb[m]..vb[m + 1]` (a ruled loft through several outlines has a crease at each one,
/// so each band is a face of its own); every band of a loop shares the u knots of its side.
pub(crate) fn tube_bands(loops: Vec<Vec<(Vec<SplineSurface>, String)>>, vb: &[f64], start: Frame, end: Frame, names: &SweepNames) -> Result<Body, KernelError> {
    let mut b = Body::default();
    let shell = b.add_shell();
    let s_start = b.add_surface(Surface::Plane { frame: start });
    let s_end = b.add_surface(Surface::Plane { frame: end });
    let mut start_loops = Vec::new();
    let mut end_loops = Vec::new();
    let line = |o: Vec2, d: Vec2| PCurve::Line { origin: o, dir: d };
    let nb = vb.len() - 1;
    // The band whose surface holds the ring at break m.
    let band_at = |m: usize| m.min(nb - 1);
    for faces in loops {
        let n = faces.len();
        let dom: Vec<(f64, f64)> = faces.iter().map(|(s, _)| s[0].domain_u()).collect();
        // Vertices at each side's start, on every break.
        let vx: Vec<Vec<VertexId>> = (0..n).map(|k| (0..=nb).map(|m| b.add_vertex(faces[k].0[band_at(m)].eval(dom[k].0, vb[m]))).collect()).collect();
        let along: Vec<Vec<EdgeId>> = (0..n)
            .map(|k| (0..nb).map(|m| b.add_edge(Curve::Spline(Arc::new(faces[k].0[m].iso(true, dom[k].0))), vb[m], vb[m + 1], vx[k][m], vx[k][m + 1])).collect())
            .collect();
        // Ring edges round each break.
        let ring: Vec<Vec<EdgeId>> = (0..=nb)
            .map(|m| {
                (0..n)
                    .map(|k| {
                        let j = (k + 1) % n;
                        let (u0, u1) = dom[k];
                        b.add_edge(Curve::Spline(Arc::new(faces[k].0[band_at(m)].iso(false, vb[m]))), u0, u1, vx[k][m], vx[j][m])
                    })
                    .collect()
            })
            .collect();
        for (k, (sps, role)) in faces.into_iter().enumerate() {
            let j = (k + 1) % n;
            let (u0, u1) = dom[k];
            for (m, sp) in sps.into_iter().enumerate() {
                let surf = b.add_surface(Surface::Spline(Arc::new(sp)));
                b.add_face(
                    shell,
                    surf,
                    true,
                    Tag::new(names.feature, &role),
                    vec![vec![
                        (ring[m][k], true, line(v2(0.0, vb[m]), v2(1.0, 0.0))),
                        (along[j][m], true, line(v2(u1, 0.0), v2(0.0, 1.0))),
                        (ring[m + 1][k], false, line(v2(0.0, vb[m + 1]), v2(1.0, 0.0))),
                        (along[k][m], false, line(v2(u0, 0.0), v2(0.0, 1.0))),
                    ]],
                );
            }
        }
        start_loops.push(ring[0].iter().rev().map(|&e| (e, false, pcurve_on_plane(&b.edges[e.ix()].curve, &start))).collect::<Vec<_>>());
        end_loops.push(ring[nb].iter().map(|&e| (e, true, pcurve_on_plane(&b.edges[e.ix()].curve, &end))).collect::<Vec<_>>());
    }
    b.add_face(shell, s_start, false, Tag::new(names.feature, names.start), start_loops);
    b.add_face(shell, s_end, true, Tag::new(names.feature, names.end), end_loops);
    Ok(b)
}

// ---------------------------------------------------------------------------------------
// Lofts

/// How many pieces each side of a loft without creases is made of.
const EVEN_PIECES: usize = 2;

/// How far round a circle of radius `r` each piece goes that is lofted against a side of `like`,
/// an outline of lines and arcs without a corner: so far that the loft has no crease either
/// between one side and the next. Along each side's own parameter the two outlines then run at
/// speeds in one proportion wherever two sides meet, and so does every outline between them.
fn even_turns(r: f64, like: &ProfileLoop) -> Option<Vec<f64>> {
    let n = like.segs.len();
    for k in 0..n {
        let (a, b) = (way(&like.segs[k], true)?, way(&like.segs[(k + 1) % n], false)?);
        if a.distance(b) > 1e-6 {
            return None;
        }
    }
    // The speed at a side's ends in `compatible`'s form of it, in `EVEN_PIECES` equal pieces of
    // degree 2 (always as many: a piece of one kind here and of another there runs unevenly).
    let m = EVEN_PIECES as f64;
    if like.segs.iter().any(|g| matches!(g, Seg::Arc { sweep, .. } if sweep.abs() > m * PI / 2.0 + 1e-9)) {
        return None;
    }
    let turn = |g: &Seg, by: f64| {
        let speed = match g {
            Seg::Arc { r, sweep, .. } => m * 2.0 * r * (sweep.abs() / (2.0 * m)).dsin(),
            _ => g.start().distance(g.end()),
        };
        2.0 * m * (by * speed / (2.0 * m * r)).min((PI / 4.0).dsin()).dasin()
    };
    let total = |by: f64| like.segs.iter().map(|g| turn(g, by)).sum::<f64>();
    let (mut lo, mut hi) = (0.0, TAU * r / like.segs.iter().map(|g| g.start().distance(g.end())).fold(f64::MAX, f64::min).max(1e-6));
    for _ in 0..80 {
        let mid = 0.5 * (lo + hi);
        if total(mid) < TAU { lo = mid } else { hi = mid }
    }
    let turns: Vec<f64> = like.segs.iter().map(|g| turn(g, lo)).collect();
    let all: f64 = turns.iter().sum();
    ((all - TAU).abs() < 1e-9 && turns.iter().all(|&t| t > 1e-6)).then(|| turns.iter().map(|t| t * TAU / all).collect())
}

/// A circle split into arcs at the angles (about its centre) of `like`'s vertices, so it can
/// be lofted against that loop side for side.
pub(crate) fn split_circle(circle: &Seg, like: &ProfileLoop) -> Option<Vec<Seg>> {
    split_circle_evenly(circle, like).map(|x| x.0)
}

/// As [`split_circle`], and whether the loft against `like` is without a crease between its
/// sides once each is made of `EVEN_PIECES` pieces (`even_turns`).
pub(crate) fn split_circle_evenly(circle: &Seg, like: &ProfileLoop) -> Option<(Vec<Seg>, bool)> {
    let Seg::Arc { c, r, sweep, role, .. } = circle else { return None };
    if !circle.is_full_circle() {
        return None;
    }
    let n = like.segs.len();
    let cen = like.segs.iter().map(|s| s.start()).fold(v2(0.0, 0.0), |a, p| a + p) * (1.0 / n as f64);
    let ang: Vec<f64> = like.segs.iter().map(|s| (s.start() - cen).y.datan2((s.start() - cen).x)).collect();
    let dir = sweep.signum();
    if let Some(turns) = even_turns(*r, like) {
        // Turned to where the corners would have it, on the whole.
        let mut ends = vec![0.0];
        for t in &turns[..n - 1] {
            ends.push(ends[ends.len() - 1] + t * dir);
        }
        let off = |k: usize| (ang[k] - ang[0] - ends[k] + PI).rem_euclid(TAU) - PI;
        let from = ang[0] + (0..n).map(off).sum::<f64>() / n as f64;
        return Some(((0..n).map(|k| Seg::Arc { c: *c, r: *r, a0: from + ends[k], sweep: turns[k] * dir, role: role.clone() }).collect(), true));
    }
    let mut out = Vec::new();
    for k in 0..n {
        let a0 = ang[k];
        let mut d = ang[(k + 1) % n] - a0;
        // Same way round as the circle.
        while d * dir <= 0.0 {
            d += TAU * dir;
        }
        while d.abs() > TAU {
            d -= TAU * dir;
        }
        out.push(Seg::Arc { c: *c, r: *r, a0, sweep: d, role: role.clone() });
    }
    // Once round in all: the outline's corners go round its middle in order (else the
    // pieces would overlap and the loft twist through itself).
    let total: f64 = out.iter().map(|s| if let Seg::Arc { sweep, .. } = s { *sweep } else { 0.0 }).sum();
    if (total - TAU * dir).abs() > 1e-6 {
        return None;
    }
    Some((out, false))
}

/// A loop's points by how far round its middle they are: samples along each segment with
/// the polar angle about the loop's area centroid, unwrapped and counted the way the loop
/// runs (so it rises by 2pi round any star-shaped loop, holes included).
struct Polar {
    c: Vec2,
    /// Per segment: (s, progress) samples, s in 0..1 along the segment.
    samples: Vec<Vec<(f64, f64)>>,
    sign: f64,
}

/// A point on a segment at fraction `s` of its own parameter.
fn seg_at(seg: &Seg, s: f64) -> Vec2 {
    match seg {
        Seg::Line { a, b, .. } => *a + (*b - *a) * s,
        Seg::Arc { c, r, a0, sweep, .. } => *c + v2((a0 + sweep * s).dcos(), (a0 + sweep * s).dsin()) * *r,
        Seg::Spline { curve, t0, t1, .. } => {
            let p = curve.eval(t0 + (t1 - t0) * s);
            v2(p.x, p.y)
        }
    }
}

/// The two pieces of a segment either side of fraction `s`.
fn seg_split(seg: &Seg, s: f64) -> Option<(Seg, Seg)> {
    Some(match seg {
        Seg::Line { a, b, role } => {
            let p = *a + (*b - *a) * s;
            (Seg::Line { a: *a, b: p, role: role.clone() }, Seg::Line { a: p, b: *b, role: role.clone() })
        }
        Seg::Arc { c, r, a0, sweep, role } => {
            (Seg::Arc { c: *c, r: *r, a0: *a0, sweep: sweep * s, role: role.clone() }, Seg::Arc { c: *c, r: *r, a0: a0 + sweep * s, sweep: sweep * (1.0 - s), role: role.clone() })
        }
        Seg::Spline { curve, t0, t1, role } => {
            let tm = t0 + (t1 - t0) * s;
            (Seg::Spline { curve: curve.clone(), t0: *t0, t1: tm, role: role.clone() }, Seg::Spline { curve: curve.clone(), t0: tm, t1: *t1, role: role.clone() })
        }
    })
}

impl Polar {
    fn new(lp: &ProfileLoop) -> Option<Polar> {
        const K: usize = 64;
        let dense: Vec<Vec2> = lp.segs.iter().flat_map(|s| s.sample(K).into_iter().take(K)).collect();
        let n = dense.len();
        let (mut a, mut cx, mut cy) = (0.0, 0.0, 0.0);
        for i in 0..n {
            let (p, q) = (dense[i], dense[(i + 1) % n]);
            let x = p.cross(q);
            a += x;
            cx += (p.x + q.x) * x;
            cy += (p.y + q.y) * x;
        }
        if a.abs() < 1e-12 {
            return None;
        }
        let c = v2(cx / (3.0 * a), cy / (3.0 * a));
        let sign = a.signum();
        let ang = |p: Vec2| sign * (p - c).y.datan2((p - c).x);
        let first = ang(lp.segs[0].start());
        let mut prev = first;
        let mut acc = first;
        let mut samples = Vec::new();
        for seg in &lp.segs {
            let mut v = Vec::with_capacity(K + 1);
            for k in 0..=K {
                let s = k as f64 / K as f64;
                let t = ang(seg_at(seg, s));
                let mut d = t - prev;
                d -= (d / TAU).round() * TAU;
                // Star-shaped: the angle never runs back.
                if d < -1e-12 {
                    return None;
                }
                acc += d;
                prev = t;
                v.push((s, acc));
            }
            samples.push(v);
        }
        if (acc - first - TAU).abs() > 1e-6 {
            return None;
        }
        Some(Polar { c, samples, sign })
    }
    /// Progress at the start of each segment.
    fn vertices(&self) -> Vec<f64> {
        self.samples.iter().map(|v| v[0].1).collect()
    }
    fn start(&self) -> f64 {
        self.samples[0][0].1
    }
    /// The segment and fraction along it where the progress is `t` (taken into the loop's
    /// turn from its start).
    fn locate(&self, lp: &ProfileLoop, t: f64) -> (usize, f64) {
        let t0 = self.start();
        let t = t0 + (t - t0).rem_euclid(TAU);
        for (k, v) in self.samples.iter().enumerate() {
            if t > v[v.len() - 1].1 && k + 1 < self.samples.len() {
                continue;
            }
            let i = v.iter().position(|q| q.1 >= t).unwrap_or(v.len() - 1).max(1);
            let (mut lo, mut hi) = (v[i - 1].0, v[i].0);
            let seg = &lp.segs[k];
            let ang = |s: f64| {
                let p = seg_at(seg, s) - self.c;
                let a = self.sign * p.y.datan2(p.x);
                let r = v[i - 1].1;
                r + (a - r) - ((a - r) / TAU).round() * TAU
            };
            for _ in 0..80 {
                let m = 0.5 * (lo + hi);
                if ang(m) < t {
                    lo = m;
                } else {
                    hi = m;
                }
            }
            return (k, 0.5 * (lo + hi));
        }
        (self.samples.len() - 1, 1.0)
    }
}

/// Outlines with different numbers of sides, cut so they match side for side without
/// twisting: corners are matched across outlines by their angle round each outline's middle
/// (a dynamic-programming alignment, so near corners pair up), and where an outline has no
/// corner to match it is split at the angle its neighbouring matches imply. Every outline
/// then starts at the same matched point. Needs each outline star-shaped about its middle.
pub(crate) fn match_loops(lps: &[&ProfileLoop]) -> Result<Vec<Vec<Seg>>, KernelError> {
    let polar: Vec<Polar> = lps
        .iter()
        .enumerate()
        .map(|(k, l)| {
            Polar::new(l).ok_or_else(|| {
                KernelError::new(format!("loft outline {} is not star-shaped (some of it is hidden from its middle), so its sides cannot be matched to an outline with a different number of sides", k + 1))
                    .hint("draw the outlines with the same number of points (they are then joined side for side), or make each outline visible all round from its middle")
            })
        })
        .collect::<Result<_, _>>()?;
    let nmax = lps.iter().map(|l| l.segs.len()).max().unwrap_or(1).max(2);
    // An unmatched corner costs a quarter of the finest spacing; a match its angle apart.
    let penalty = TAU / (4.0 * nmax as f64);
    // Clusters of matched corners: reference angle and each loop's own angle, if it has one.
    let mut clusters: Vec<(f64, Vec<Option<f64>>)> = Vec::new();
    for (k, pl) in polar.iter().enumerate() {
        let b: Vec<f64> = if lps[k].segs.len() == 1 && lps[k].segs[0].is_full_circle() { Vec::new() } else { pl.vertices() };
        if clusters.is_empty() {
            clusters = b.iter().map(|&t| (t, { let mut m = vec![None; lps.len()]; m[k] = Some(t); m })).collect();
            continue;
        }
        // Cut the circle in the widest gap between all the angles, then align in order.
        let mut all: Vec<f64> = clusters.iter().map(|c| c.0.rem_euclid(TAU)).chain(b.iter().map(|t| t.rem_euclid(TAU))).collect();
        all.sort_by(f64::total_cmp);
        let mut cut = 0.0;
        let mut gap = -1.0;
        for i in 0..all.len() {
            let (x, y) = (all[i], if i + 1 < all.len() { all[i + 1] } else { all[0] + TAU });
            if y - x > gap {
                gap = y - x;
                cut = 0.5 * (x + y);
            }
        }
        let rel = |t: f64| (t - cut).rem_euclid(TAU);
        let mut ai: Vec<usize> = (0..clusters.len()).collect();
        ai.sort_by(|&x, &y| rel(clusters[x].0).total_cmp(&rel(clusters[y].0)));
        let mut bi: Vec<usize> = (0..b.len()).collect();
        bi.sort_by(|&x, &y| rel(b[x]).total_cmp(&rel(b[y])));
        let (na, nb) = (ai.len(), bi.len());
        let mut d = vec![vec![f64::INFINITY; nb + 1]; na + 1];
        d[0][0] = 0.0;
        for i in 0..=na {
            for j in 0..=nb {
                let cur = d[i][j];
                if i < na {
                    d[i + 1][j] = d[i + 1][j].min(cur + penalty);
                }
                if j < nb {
                    d[i][j + 1] = d[i][j + 1].min(cur + penalty);
                }
                if i < na && j < nb {
                    let c = (rel(clusters[ai[i]].0) - rel(b[bi[j]])).abs();
                    d[i + 1][j + 1] = d[i + 1][j + 1].min(cur + c);
                }
            }
        }
        // Back along the cheapest path.
        let (mut i, mut j) = (na, nb);
        let mut fresh = Vec::new();
        while i > 0 || j > 0 {
            let here = d[i][j];
            if i > 0 && j > 0 && (here - d[i - 1][j - 1] - (rel(clusters[ai[i - 1]].0) - rel(b[bi[j - 1]])).abs()).abs() < 1e-12 {
                clusters[ai[i - 1]].1[k] = Some(b[bi[j - 1]]);
                i -= 1;
                j -= 1;
            } else if i > 0 && (here - d[i - 1][j] - penalty).abs() < 1e-12 {
                i -= 1;
            } else {
                fresh.push(b[bi[j - 1]]);
                j -= 1;
            }
        }
        for t in fresh {
            let mut m = vec![None; lps.len()];
            m[k] = Some(t);
            clusters.push((t, m));
        }
    }
    if clusters.is_empty() {
        clusters.push((0.0, vec![None; lps.len()]));
    }
    // Cluster order round the circle, from the first outline's first corner (or angle 0).
    let base = clusters.iter().find_map(|c| c.1[0]).unwrap_or(clusters[0].0);
    clusters.sort_by(|x, y| (x.0 - base).rem_euclid(TAU).total_cmp(&(y.0 - base).rem_euclid(TAU)));
    if clusters.len() == 1 {
        let t = clusters[0].0 + PI;
        clusters.push((t, vec![None; lps.len()]));
    }
    let nc = clusters.len();
    let mut out = Vec::new();
    for (k, pl) in polar.iter().enumerate() {
        // This loop's angle for every cluster: its own corner, or between its neighbouring
        // matches in proportion (the reference angles' spacing), so the order holds.
        let anchors: Vec<usize> = (0..nc).filter(|&c| clusters[c].1[k].is_some()).collect();
        let refd = |a: usize, b: usize| {
            let d = (clusters[b].0 - clusters[a].0).rem_euclid(TAU);
            if d < 1e-12 { TAU } else { d }
        };
        let mut want: Vec<f64> = Vec::with_capacity(nc);
        for c in 0..nc {
            if let Some(t) = clusters[c].1[k] {
                want.push(t);
                continue;
            }
            if anchors.is_empty() {
                want.push(clusters[c].0);
                continue;
            }
            let prev = *anchors.iter().rev().find(|&&a| a < c).unwrap_or(anchors.last().unwrap());
            let next = *anchors.iter().find(|&&a| a > c).unwrap_or(&anchors[0]);
            let (tp, tn) = (clusters[prev].1[k].unwrap(), clusters[next].1[k].unwrap());
            let span_k = { let d = (tn - tp).rem_euclid(TAU); if d < 1e-12 { TAU } else { d } };
            let f = refd(prev, c) / refd(prev, next);
            want.push(tp + span_k * f);
        }
        // Cut the loop at each wanted angle that is not one of its corners.
        let lp = lps[k];
        let mut cuts: Vec<Vec<f64>> = vec![Vec::new(); lp.segs.len()];
        let mut first: Option<(usize, f64)> = None;
        for (c, &t) in want.iter().enumerate() {
            let at = if clusters[c].1[k].is_some() && !(lp.segs.len() == 1 && lp.segs[0].is_full_circle()) {
                let vi = pl.vertices().iter().position(|&v| (v - t).abs() < 1e-12).unwrap_or(0);
                (vi, 0.0)
            } else {
                pl.locate(lp, t)
            };
            let at = if at.1 >= 1.0 - 1e-12 { ((at.0 + 1) % lp.segs.len(), 0.0) } else { at };
            if c == 0 {
                first = Some(at);
            }
            if at.1 > 1e-12 || (lp.segs.len() == 1 && lp.segs[0].is_full_circle()) {
                cuts[at.0].push(at.1);
            }
        }
        let mut pieces: Vec<(usize, f64, Seg)> = Vec::new();
        for (si, seg) in lp.segs.iter().enumerate() {
            let mut cs = cuts[si].clone();
            cs.sort_by(f64::total_cmp);
            cs.dedup_by(|a, b| (*a - *b).abs() < 1e-12);
            let full = seg.is_full_circle();
            if full {
                // A whole circle starts at its first cut.
                let Seg::Arc { c, r, a0, sweep, role } = seg else { unreachable!() };
                if cs.is_empty() {
                    cs.push(0.0);
                }
                let m = cs.len();
                for i in 0..m {
                    let (s0, s1) = (cs[i], if i + 1 < m { cs[i + 1] } else { cs[0] + 1.0 });
                    pieces.push((si, s0, Seg::Arc { c: *c, r: *r, a0: a0 + sweep * s0, sweep: sweep * (s1 - s0), role: role.clone() }));
                }
                continue;
            }
            let mut rest = seg.clone();
            let mut done = 0.0;
            let mut from = 0.0;
            for &x in &cs {
                if x <= 1e-12 || x >= 1.0 - 1e-12 {
                    continue;
                }
                let local = (x - done) / (1.0 - done);
                let (a, b) = seg_split(&rest, local).ok_or_else(|| {
                    KernelError::new("a loft cannot split a spline outline to match another outline's sides yet").hint("draw the outlines with the same number of points")
                })?;
                pieces.push((si, from, a));
                rest = b;
                done = x;
                from = x;
            }
            pieces.push((si, from, rest));
        }
        // Start at the first cluster's point.
        let (fs, ff) = first.unwrap_or((0, 0.0));
        let start = pieces.iter().position(|p| p.0 == fs && (p.1 - ff).abs() < 1e-9).unwrap_or(0);
        pieces.rotate_left(start);
        if pieces.len() != nc {
            return Err(KernelError::new(format!("loft outline {} could not be matched side for side ({} pieces for {} matched corners)", k + 1, pieces.len(), nc)).hint("draw the outlines with the same number of points"));
        }
        out.push(pieces.into_iter().map(|p| p.2).collect());
    }
    Ok(out)
}

/// One segment across all sections as compatible plane B-splines (same degree and knots).
pub(crate) fn compatible(segs: &[&Seg], closed_loop: bool) -> Result<Vec<Planar>, KernelError> {
    compatible_in(segs, closed_loop, 1)
}

/// As [`compatible`], lines and arcs in at least `least` pieces.
fn compatible_in(segs: &[&Seg], closed_loop: bool, least: usize) -> Result<Vec<Planar>, KernelError> {
    if segs.iter().all(|s| matches!(s, Seg::Spline { .. })) {
        let ps: Vec<Planar> = segs.iter().map(|s| planar(s)).collect::<Result<_, _>>()?;
        if ps.iter().all(|p| p.degree == ps[0].degree && p.knots.len() == ps[0].knots.len() && p.knots.iter().zip(&ps[0].knots).all(|(a, b)| (a - b).abs() < 1e-12)) {
            return Ok(ps);
        }
    }
    if segs.iter().any(|s| matches!(s, Seg::Spline { .. })) {
        // Splines through different numbers of points, or against lines and arcs: one degree
        // and one knot vector for all (see `loftfit`).
        let scale = if closed_loop { TAU } else { 1.0 };
        let parts: Vec<crate::loftfit::Bsp> = segs.iter().map(|s| planar(s).map(|p| (p.degree, p.knots, p.ctrl, p.w))).collect::<Result<_, _>>()?;
        let cm = crate::loftfit::common(&parts, scale).ok_or_else(|| KernelError::new("a loft could not bring these outlines to a common form"))?;
        return Ok(cm.into_iter().map(|(degree, knots, ctrl, w)| Planar { degree, knots, ctrl, w, closed: closed_loop }).collect());
    }
    // Degree 2 with m equal pieces each.
    let m = segs
        .iter()
        .map(|s| match s {
            Seg::Arc { sweep, .. } => ((sweep.abs() / (FRAC_PI_2 + 1e-9)).ceil() as usize).max(1),
            _ => 1,
        })
        .max()
        .unwrap_or(1)
        .max(least);
    let scale = if closed_loop { TAU } else { 1.0 };
    let mut interior = Vec::new();
    for k in 1..m {
        let t = scale * k as f64 / m as f64;
        interior.push(t);
        interior.push(t);
    }
    let knots = clamped_knots(2, 0.0, scale, &interior);
    let mut out = Vec::new();
    for s in segs {
        let (mut ctrl, mut w) = (Vec::new(), Vec::new());
        match s {
            Seg::Line { a, b, .. } => {
                for k in 0..=2 * m {
                    ctrl.push(*a + (*b - *a) * (k as f64 / (2 * m) as f64));
                    w.push(1.0);
                }
            }
            Seg::Arc { c, r, a0, sweep, .. } => {
                let d = sweep / m as f64;
                let cw = (d / 2.0).dcos();
                let at = |a: f64, k: f64| *c + v2(a.dcos(), a.dsin()) * (*r * k);
                ctrl.push(at(*a0, 1.0));
                w.push(1.0);
                for k in 0..m {
                    let (am, a1) = (a0 + d * (k as f64 + 0.5), a0 + d * (k + 1) as f64);
                    ctrl.push(at(am, 1.0 / cw));
                    w.push(cw);
                    ctrl.push(at(a1, 1.0));
                    w.push(1.0);
                }
            }
            Seg::Spline { .. } => unreachable!(),
        }
        out.push(Planar { degree: 2, knots: knots.clone(), ctrl, w, closed: closed_loop });
    }
    Ok(out)
}

/// The direction a line or arc runs in at its start or its end (a spline's: none).
fn way(g: &Seg, end: bool) -> Option<Vec2> {
    match g {
        Seg::Line { a, b, .. } => Some((*b - *a) * (1.0 / a.distance(*b))),
        Seg::Arc { a0, sweep, .. } => {
            let t = if end { a0 + sweep } else { *a0 };
            Some(v2(-t.dsin(), t.dcos()) * sweep.signum())
        }
        Seg::Spline { .. } => None,
    }
}

/// How each straight side is run through so that a straight loft between outlines whose lines
/// and arcs run smoothly into each other is as smooth between its sides: for each outline and
/// side, where the two inner points of a cubic along the line stand (a third and two thirds
/// would run evenly). None where nothing is to be gained; None for a side left as it is.
///
/// Both outlines may be smooth and the loft still have a crease between two sides, halfway up:
/// the way it runs there is `(1 - t) c0' + t c1'`, and turns where one side's `c1'` is to its
/// `c0'` as another number than its neighbour's (the outlines run different ways there, so the
/// sum turns with it). So a line leaves an arc at that arc's own speed, times one number for
/// all the outlines. Arcs side by side keep what crease they have.
fn even_lines(segs: &[Vec<Seg>]) -> Option<Vec<Option<Vec<[f64; 2]>>>> {
    let (n, ns) = (segs[0].len(), segs.len());
    if n < 2 || segs.iter().flatten().any(|g| matches!(g, Seg::Spline { .. })) {
        return None;
    }
    let lines: Vec<bool> = (0..n).map(|i| segs.iter().all(|s| matches!(s[i], Seg::Line { .. }))).collect();
    // Speeds over a side's parameter from 0 to 1, as `compatible` writes it.
    let speed: Vec<Vec<f64>> = (0..n)
        .map(|i| {
            let m = segs.iter().map(|s| if let Seg::Arc { sweep, .. } = s[i] { (sweep.abs() / (FRAC_PI_2 + 1e-9)).ceil().max(1.0) } else { 1.0 }).fold(1.0, f64::max);
            segs.iter()
                .map(|s| match &s[i] {
                    Seg::Arc { r, sweep, .. } => m * 2.0 * r * (sweep.abs() / (2.0 * m)).dsin(),
                    g => g.start().distance(g.end()),
                })
                .collect()
        })
        .collect();
    // At each joint that is smooth in every outline: the speeds its lines take there.
    let mut creased = false;
    let joints: Vec<Option<Vec<f64>>> = (0..n)
        .map(|i| {
            let j = (i + 1) % n;
            let ways: Vec<Vec2> = segs.iter().map(|s| way(&s[i], true).zip(way(&s[j], false)).filter(|(a, b)| a.distance(*b) < 1e-6).map(|x| x.0)).collect::<Option<_>>()?;
            if !lines[i] && !lines[j] {
                return None;
            }
            creased |= (1..ns).any(|k| ways[k].distance(ways[k - 1]) > 1e-6 && (speed[i][k] * speed[j][k - 1] / (speed[i][k - 1] * speed[j][k]) - 1.0).abs() > 1e-6);
            Some((0..ns).map(|k| if !lines[i] { speed[i][k] } else if !lines[j] { speed[j][k] } else { (speed[i][k] * speed[j][k]).sqrt() }).collect())
        })
        .collect();
    if !creased {
        return None;
    }
    let side = |i: usize| -> Option<Vec<[f64; 2]>> {
        if !lines[i] {
            return None;
        }
        let end = |joint: &Option<Vec<f64>>| -> Vec<f64> {
            let Some(t) = joint else { return vec![1.0 / 3.0; ns] };
            let by = ((0..ns).map(|k| (speed[i][k] / t[k]).dln()).sum::<f64>() / ns as f64).dexp();
            (0..ns).map(|k| by * t[k] / speed[i][k] / 3.0).collect()
        };
        let (a, b) = (end(&joints[(i + n - 1) % n]), end(&joints[i]));
        // (A side next to nothing in one outline and long in another is left as it is.)
        a.iter().chain(&b).all(|x| (0.02..=0.8).contains(x)).then(|| a.iter().zip(&b).map(|(a, b)| [*a, 1.0 - *b]).collect())
    };
    Some((0..n).map(side).collect())
}

/// Loft through `sections` (each a profile in its frame's xy, stacked along the frames' z):
/// straight between neighbours (`smooth` false, or two sections), or a smooth cubic through
/// all of them. Sections need the same number of sides each; a circle takes any count.
pub fn loft(sections: &[(Profile, Frame)], smooth: bool, names: &SweepNames) -> Result<Body, KernelError> {
    loft_inner(sections, smooth, names).map_err(|e| e.within(crate::FaultOp::Loft))
}

fn loft_inner(sections: &[(Profile, Frame)], smooth: bool, names: &SweepNames) -> Result<Body, KernelError> {
    crate::budget::guard("lofting between outlines")?;
    let ns = sections.len();
    if ns < 2 {
        return Err(KernelError::new("a loft needs at least two outlines"));
    }
    let profiles: Vec<Profile> = sections.iter().map(|(p, _)| check_loops(p)).collect::<Result<_, _>>()?;
    let nl = profiles[0].holes.len() + 1;
    if profiles.iter().any(|p| p.holes.len() + 1 != nl) {
        return Err(KernelError::new("every outline of a loft needs the same number of holes"));
    }
    // Sections in order along the first frame's z.
    let z = sections[0].1.z;
    for k in 1..ns {
        let d = (sections[k].1.origin - sections[k - 1].1.origin).dot(z);
        if d <= 1e-6 {
            return Err(KernelError::new(format!("loft outline {} is not above outline {} (each one further along)", k + 1, k)));
        }
        if sections[k].1.z.dot(z) < 1.0 - 1e-9 {
            return Err(KernelError::new("loft outlines must be parallel (tilted sections are not built yet)").kind(crate::FaultKind::NotBuilt));
        }
    }
    // Section parameters: distance along the stack.
    let mut vk = vec![0.0];
    for k in 1..ns {
        vk.push(vk[k - 1] + sections[k].1.origin.distance(sections[k - 1].1.origin));
    }
    let smooth = smooth && ns > 2;
    let mut loops = Vec::new();
    for li in 0..nl {
        let lps: Vec<&ProfileLoop> = profiles.iter().map(|p| if li == 0 { &p.outer } else { &p.holes[li - 1] }).collect();
        let nseg = lps.iter().map(|l| l.segs.len()).max().unwrap();
        let mut segs: Vec<Vec<Seg>> = Vec::new();
        let mut pieces = 1;
        for (k, l) in lps.iter().enumerate() {
            // A circle splits to match the nearest outline that has sides: the lines between
            // the sides then run on smoothly across it.
            let like = (0..ns).filter(|&j| lps[j].segs.len() == nseg).min_by_key(|&j| (j as isize - k as isize).unsigned_abs()).map(|j| lps[j]).unwrap();
            if l.segs.len() == nseg {
                segs.push(l.segs.clone());
            } else if let (1, Some((split, even))) = (l.segs.len(), split_circle_evenly(&l.segs[0], like)) {
                segs.push(split);
                if even {
                    pieces = EVEN_PIECES;
                }
            } else {
                // Different numbers of sides: match corners by angle, splitting sides.
                segs = match_loops(&lps)?;
                pieces = 1;
                break;
            }
        }
        let nseg = segs[0].len();
        let closed = nseg == 1;
        let runs = if smooth || pieces > 1 { None } else { even_lines(&segs) };
        let mut faces = Vec::new();
        for si in 0..nseg {
            let col: Vec<&Seg> = segs.iter().map(|s| &s[si]).collect();
            let pls = match runs.as_ref().and_then(|r| r[si].as_ref()) {
                Some(at) => col
                    .iter()
                    .zip(at)
                    .map(|(s, at)| {
                        let (a, b) = (s.start(), s.end());
                        let ctrl = [0.0, at[0], at[1], 1.0].map(|f| a + (b - a) * f).to_vec();
                        Planar { degree: 3, knots: clamped_knots(3, 0.0, 1.0, &[]), ctrl, w: vec![1.0; 4], closed: false }
                    })
                    .collect(),
                None => compatible_in(&col, closed, pieces)?,
            };
            let nu = pls[0].ctrl.len();
            // Homogeneous control points per section, placed in 3D.
            let hp: Vec<Vec<(Vec3, f64)>> = (0..ns)
                .map(|k| (0..nu).map(|i| (sections[k].1.to_world(v3(pls[k].ctrl[i].x, pls[k].ctrl[i].y, 0.0)), pls[k].w[i])).collect())
                .collect();
            if !smooth {
                // One ruled face per pair of outlines: the loft creases at each outline.
                let bands = (0..ns - 1)
                    .map(|m| {
                        let mut ctrl = Vec::new();
                        let mut w = Vec::new();
                        for i in 0..nu {
                            for k in [m, m + 1] {
                                ctrl.push(hp[k][i].0);
                                w.push(hp[k][i].1);
                            }
                        }
                        let kv = vec![vk[m], vk[m], vk[m + 1], vk[m + 1]];
                        SplineSurface::new(pls[0].degree, 1, pls[0].knots.clone(), kv, nu, 2, ctrl, w, closed, false, 0.0)
                    })
                    .collect();
                faces.push((bands, segs[0][si].role().to_string()));
                continue;
            }
            let (dv, kv, nv, ctrl, w) = {
                // C2 cubic through the sections in homogeneous space.
                let h: Vec<f64> = (0..ns - 1).map(|k| vk[k + 1] - vk[k]).collect();
                let mut interior = Vec::new();
                for k in 1..ns - 1 {
                    interior.push(vk[k]);
                    interior.push(vk[k]);
                }
                let kv = clamped_knots(3, vk[0], vk[ns - 1], &interior);
                let nv = 2 * ns;
                let mut ctrl = vec![Vec3::ZERO; nu * nv];
                let mut w = vec![0.0; nu * nv];
                for i in 0..nu {
                    let xyz: Vec<Vec3> = (0..ns).map(|k| hp[k][i].0 * hp[k][i].1).collect();
                    let ws: Vec<Vec3> = (0..ns).map(|k| v3(hp[k][i].1, 0.0, 0.0)).collect();
                    let (dx, dw) = (c2_derivatives(&xyz, &h, false), c2_derivatives(&ws, &h, false));
                    let mut put = |j: usize, p: Vec3, ww: f64| {
                        ctrl[i * nv + j] = p * (1.0 / ww);
                        w[i * nv + j] = ww;
                    };
                    put(0, xyz[0], ws[0].x);
                    for k in 0..ns - 1 {
                        let hk = h[k];
                        let (p1, w1) = (xyz[k] + dx[k] * (hk / 3.0), ws[k].x + dw[k].x * (hk / 3.0));
                        let (p2, w2) = (xyz[k + 1] - dx[k + 1] * (hk / 3.0), ws[k + 1].x - dw[k + 1].x * (hk / 3.0));
                        if w1 <= 1e-6 || w2 <= 1e-6 {
                            return Err(KernelError::new("the smooth loft through these outlines is degenerate; try `ruled`"));
                        }
                        // Joints at double knots are implied by their neighbours.
                        put(2 * k + 1, p1, w1);
                        put(2 * k + 2, p2, w2);
                    }
                    put(nv - 1, xyz[ns - 1], ws[ns - 1].x);
                }
                (3, kv, nv, ctrl, w)
            };
            let sp = SplineSurface::new(pls[0].degree, dv, pls[0].knots.clone(), kv, nu, nv, ctrl, w, closed, false, 0.0);
            faces.push((vec![sp], segs[0][si].role().to_string()));
        }
        loops.push(faces);
    }
    let vb: Vec<f64> = if smooth { vec![vk[0], vk[ns - 1]] } else { vk.clone() };
    let mut b = tube_bands(loops, &vb, sections[0].1, sections[ns - 1].1, names)?;
    // Sides between equal or coaxial circles, or between parallel lines, are cylinders, cones
    // and planes: give them those forms.
    crate::splines::analytic_forms(&mut b);
    Ok(b)
}

// ---------------------------------------------------------------------------------------
// Threads

/// ISO 261 coarse pitches.
pub const COARSE_PITCH: &[(&str, f64, f64)] = &[
    ("M2", 2.0, 0.4),
    ("M2.5", 2.5, 0.45),
    ("M3", 3.0, 0.5),
    ("M4", 4.0, 0.7),
    ("M5", 5.0, 0.8),
    ("M6", 6.0, 1.0),
    ("M8", 8.0, 1.25),
    ("M10", 10.0, 1.5),
    ("M12", 12.0, 1.75),
    ("M16", 16.0, 2.0),
    ("M20", 20.0, 2.5),
];

/// The ISO 68-1 basic profile's minor diameter (external thread root, internal crest).
pub fn thread_minor(d: f64, pitch: f64) -> f64 {
    d - 1.082532 * pitch
}

/// A helical ISO metric thread about `axis` (its z): a core cylinder at the basic minor
/// diameter over `core` (z from, to) with the 60-degree ridge wound round it, `pitch` per
/// turn (right hand), its middle running over `ridge` (the ridge reaches half a pitch
/// either side). The same solid serves an external thread (added) and the cutter of an
/// internal one (cut).
/// `tol`: how far the ridge's faces may stray from the exact screw surface.
///
/// A thread is built once per size, pitch and lengths in a process and then copied, moved
/// rigidly to where it is asked for (`thread_memo`): a pattern of studs, a design rebuilt
/// after an edit, its variants, and a sweep over its parameters do not model the same helix
/// again.
pub fn thread(axis: &Frame, d: f64, pitch: f64, core: (f64, f64), ridge: (f64, f64), tol: f64, feature: &str) -> Result<Body, KernelError> {
    crate::budget::guard("modelling a thread")?;
    crate::thread_memo::get_or_build(axis, d, pitch, core, ridge, tol, feature, || thread_uncached(axis, d, pitch, core, ridge, tol, feature))
}

fn thread_uncached(axis: &Frame, d: f64, pitch: f64, core: (f64, f64), ridge: (f64, f64), tol: f64, feature: &str) -> Result<Body, KernelError> {
    let len = core.1 - core.0;
    if !(pitch > 0.0 && d > 2.0 * pitch && len > 2.0 * pitch && ridge.1 - ridge.0 > 0.25 * pitch) {
        return Err(KernelError::new(format!("a thread of pitch {pitch} needs a diameter over {} and a length over {}", 2.0 * pitch, 2.0 * pitch)).hint(format!("use a finer pitch (under {:.2} mm) or a longer, wider thread", d.min(len) / 2.0)));
    }
    let h = 0.866_025_403_784_438_6 * pitch;
    let r_maj = d / 2.0;
    let r_min = thread_minor(d, pitch) / 2.0;
    let sink = 0.05 * pitch;
    let core = crate::extrude::extrude(&axis.offset(v3(0.0, 0.0, core.0)), &Profile::circle(r_min, "side"), len, &crate::extrude::ExtrudeNames::new(feature))?;
    // Ridge outline in (radius, height): base 3P/4 wide at the minor radius, crest P/8 at the
    // major, flanks at 30 degrees to the radial; carried on below the core's surface.
    let half = |r: f64| (3.0 * pitch / 8.0) - (r - r_min) * (5.0 * pitch / 16.0) / (5.0 * h / 8.0);
    let r0 = r_min - sink;
    let pts = [v2(r0, -half(r0)), v2(r_maj, -half(r_maj)), v2(r_maj, half(r_maj)), v2(r0, half(r0))];
    let roles = ["flank(-)", "crest", "flank(+)", "root"];
    let segs: Vec<Seg> = (0..4).map(|i| Seg::Line { a: pts[i], b: pts[(i + 1) % 4], role: roles[i].into() }).collect();
    let prof = Profile { outer: ProfileLoop { segs }, holes: vec![] }.normalized();
    let turns = (ridge.1 - ridge.0) / pitch;
    let c = pitch / TAU;
    let z0 = ridge.0;
    // Screw motion: the outline in the half-plane at angle t, raised c t (its y downward, so
    // x cross y points the way it turns).
    let f = |t: f64| {
        let (s, co) = t.dsin_cos();
        (
            axis.to_world(v3(0.0, 0.0, z0 + c * t)),
            axis.dir_to_world(v3(0.0, 0.0, c)),
            axis.dir_to_world(v3(co, s, 0.0)),
            axis.dir_to_world(v3(-s, co, 0.0)),
            -axis.z,
            Vec3::ZERO,
        )
    };
    let path = Path::hermite_fit(&f, 0.0, TAU * turns, r_maj, tol).map_err(KernelError::new)?;
    // Not a frame along the path (the outline stays in the axial half-plane), so build the
    // surfaces directly: P + x X + y Y with x the radius and y the height.
    let ridge = sweep_unchecked(&prof, &path, &SweepNames { feature, start: "runout", end: "runout" })?;
    crate::boolean::boolean_strict(&core, &ridge, crate::boolean::BoolOp::Union)
}

/// `sweep` without the bend check (a screw motion is not a frame along its path).
pub(crate) fn sweep_unchecked(profile: &Profile, path: &Path, names: &SweepNames) -> Result<Body, KernelError> {
    let nv = path.p.len();
    let mut loops = Vec::new();
    for lp in std::iter::once(&profile.outer).chain(&profile.holes) {
        let mut faces = Vec::new();
        for s in &lp.segs {
            let pl = planar(s)?;
            let nu = pl.ctrl.len();
            let mut ctrl = Vec::with_capacity(nu * nv);
            let mut w = Vec::with_capacity(nu * nv);
            for i in 0..nu {
                let c = pl.ctrl[i];
                for j in 0..nv {
                    ctrl.push(path.p[j] + path.x[j] * c.x + path.y[j] * c.y);
                    w.push(pl.w[i] * path.w[j]);
                }
            }
            faces.push((SplineSurface::new(pl.degree, path.degree, pl.knots, path.knots.clone(), nu, nv, ctrl, w, pl.closed, false, path.tol), s.role().to_string()));
        }
        loops.push(faces);
    }
    let (v0, v1) = path.domain();
    // Cap planes: the outline's plane at each end (x, y of the frame; z = x cross y).
    let cap = |v: f64| {
        let o = path.curve(&path.p).eval(v);
        let x = path.curve(&path.x).eval(v).normalized();
        let y0 = path.curve(&path.y).eval(v);
        let y = (y0 - x * x.dot(y0)).normalized();
        Frame { origin: o, x, y, z: x.cross(y) }
    };
    tube(loops, (v0, v1), cap(v0), cap(v1), names)
}

/// The cubic through (t, point, derivative) at both ends, at t.
fn herm(a: (f64, Vec3, Vec3), b: (f64, Vec3, Vec3), t: f64) -> Vec3 {
    let h = b.0 - a.0;
    let s = (t - a.0) / h;
    let (h00, h10, h01, h11) = (2.0 * s * s * s - 3.0 * s * s + 1.0, s * s * s - 2.0 * s * s + s, -2.0 * s * s * s + 3.0 * s * s, s * s * s - s * s);
    a.1 * h00 + a.2 * (h10 * h) + b.1 * h01 + b.2 * (h11 * h)
}
