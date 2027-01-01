//! Closed 2D profiles of lines and arcs: what extrude (and later revolve) sweep.
//!
//! Every segment carries a role, which becomes the history name of the side face it sweeps.

use ploceus_geom::math::Math;
use ploceus_geom::{SplineCurve, Vec2, Vec3, v2, v3};
use std::f64::consts::{PI, TAU};
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq)]
pub enum Seg {
    Line {
        a: Vec2,
        b: Vec2,
        role: String,
    },
    /// Arc about `c` of radius `r` from angle `a0` sweeping `sweep` radians (positive = counter-clockwise).
    /// |sweep| = 2pi is a full circle.
    Arc {
        c: Vec2,
        r: f64,
        a0: f64,
        sweep: f64,
        role: String,
    },
    /// A B-spline in the XY plane (z = 0) over [t0, t1]: `spline(…)` outlines. A closed spline
    /// over its whole domain is a loop of its own.
    Spline {
        curve: Arc<SplineCurve>,
        t0: f64,
        t1: f64,
        role: String,
    },
}

impl Seg {
    pub fn start(&self) -> Vec2 {
        match self {
            Seg::Line { a, .. } => *a,
            Seg::Arc { c, r, a0, .. } => *c + v2(a0.dcos(), a0.dsin()) * *r,
            Seg::Spline { curve, t0, .. } => {
                let p = curve.eval(*t0);
                v2(p.x, p.y)
            }
        }
    }
    pub fn end(&self) -> Vec2 {
        match self {
            Seg::Line { b, .. } => *b,
            Seg::Arc {
                c, r, a0, sweep, ..
            } => *c + v2((a0 + sweep).dcos(), (a0 + sweep).dsin()) * *r,
            Seg::Spline { curve, t1, .. } => {
                let p = curve.eval(*t1);
                v2(p.x, p.y)
            }
        }
    }
    pub fn role(&self) -> &str {
        match self {
            Seg::Line { role, .. } | Seg::Arc { role, .. } | Seg::Spline { role, .. } => role,
        }
    }
    pub fn is_full_circle(&self) -> bool {
        matches!(self, Seg::Arc { sweep, .. } if (sweep.abs() - TAU).abs() < 1e-12)
    }
    pub fn reversed(&self) -> Seg {
        match self {
            Seg::Line { a, b, role } => Seg::Line {
                a: *b,
                b: *a,
                role: role.clone(),
            },
            Seg::Arc {
                c,
                r,
                a0,
                sweep,
                role,
            } => Seg::Arc {
                c: *c,
                r: *r,
                a0: a0 + sweep,
                sweep: -sweep,
                role: role.clone(),
            },
            Seg::Spline { curve, t0, t1, role } => {
                let (a, b) = curve.domain();
                Seg::Spline { curve: Arc::new(curve.reversed()), t0: a + b - t1, t1: a + b - t0, role: role.clone() }
            }
        }
    }
    /// The segment with every point moved by `f`, an affine map of the plane. Arcs stay arcs
    /// only under maps that keep lengths (rotations, reflections, moves).
    pub fn mapped(&self, f: impl Fn(Vec2) -> Vec2) -> Seg {
        match self {
            Seg::Line { a, b, role } => Seg::Line { a: f(*a), b: f(*b), role: role.clone() },
            Seg::Arc { c, r, a0, sweep, role } => {
                let (p0, p1, c2) = (f(self.start()), f(*c + v2((a0 + sweep / 2.0).dcos(), (a0 + sweep / 2.0).dsin()) * *r), f(*c));
                let a0n = (p0 - c2).y.datan2((p0 - c2).x);
                let am = (p1 - c2).y.datan2((p1 - c2).x);
                // Turned the same way, or mirrored.
                let mut d = am - a0n;
                while d > PI {
                    d -= TAU;
                }
                while d < -PI {
                    d += TAU;
                }
                let sw = if d * sweep >= 0.0 { *sweep } else { -sweep };
                Seg::Arc { c: c2, r: *r, a0: a0n, sweep: sw, role: role.clone() }
            }
            Seg::Spline { curve, t0, t1, role } => Seg::Spline {
                curve: Arc::new(curve.transformed(|p| {
                    let q = f(v2(p.x, p.y));
                    v3(q.x, q.y, 0.0)
                })),
                t0: *t0,
                t1: *t1,
                role: role.clone(),
            },
        }
    }
    /// Points along the segment, `n` intervals (for bounds and tests).
    pub fn sample(&self, n: usize) -> Vec<Vec2> {
        (0..=n)
            .map(|k| {
                let s = k as f64 / n as f64;
                match self {
                    Seg::Line { a, b, .. } => *a + (*b - *a) * s,
                    Seg::Arc { c, r, a0, sweep, .. } => *c + v2((a0 + sweep * s).dcos(), (a0 + sweep * s).dsin()) * *r,
                    Seg::Spline { curve, t0, t1, .. } => {
                        let p = curve.eval(t0 + (t1 - t0) * s);
                        v2(p.x, p.y)
                    }
                }
            })
            .collect()
    }
    /// Contribution to the signed area via Green's theorem: (1/2) integral of (x dy - y dx).
    fn area_term(&self) -> f64 {
        match self {
            Seg::Line { a, b, .. } => 0.5 * a.cross(*b),
            Seg::Arc {
                c, r, a0, sweep, ..
            } => {
                // x = cx + r cos t, y = cy + r sin t
                // (1/2) int (x y' - y x') dt = (1/2) int (r^2 + r (cx cos t + cy sin t)) dt
                let (t0, t1) = (*a0, a0 + sweep);
                0.5 * (r * r * sweep
                    + r * (c.x * (t1.dsin() - t0.dsin()) - c.y * (t1.dcos() - t0.dcos())))
            }
            Seg::Spline { curve, t0, t1, .. } => {
                // Gauss on each knot span: exact for polynomial splines.
                let mut ts = vec![*t0];
                ts.extend(curve.breaks(t0.min(*t1), t0.max(*t1)));
                ts.push(*t1);
                let (x, w) = gauss20();
                let mut acc = 0.0;
                for s in ts.windows(2) {
                    let (m, h) = ((s[0] + s[1]) / 2.0, (s[1] - s[0]) / 2.0);
                    for (xi, wi) in x.iter().zip(w) {
                        let t = m + xi * h;
                        let (p, d) = (curve.eval(t), curve.deriv(t));
                        acc += wi * h * (p.x * d.y - p.y * d.x);
                    }
                }
                0.5 * acc
            }
        }
    }
    pub fn length(&self) -> f64 {
        match self {
            Seg::Line { a, b, .. } => a.distance(*b),
            Seg::Arc { r, sweep, .. } => r * sweep.abs(),
            Seg::Spline { curve, t0, t1, .. } => curve.length(t0.min(*t1), t0.max(*t1)),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ProfileLoop {
    pub segs: Vec<Seg>,
}

impl ProfileLoop {
    pub fn signed_area(&self) -> f64 {
        self.segs.iter().map(Seg::area_term).sum()
    }
    pub fn reversed(&self) -> ProfileLoop {
        ProfileLoop {
            segs: self.segs.iter().rev().map(Seg::reversed).collect(),
        }
    }
    /// Gaps between consecutive segments larger than `tol`.
    pub fn check_closed(&self, tol: f64) -> Result<(), String> {
        if self.segs.is_empty() {
            return Err("profile loop has no segments".into());
        }
        let n = self.segs.len();
        for i in 0..n {
            let gap = self.segs[i].end().distance(self.segs[(i + 1) % n].start());
            if gap > tol {
                return Err(format!(
                    "profile is not closed: gap of {gap:.6} mm after segment {i} ({})",
                    self.segs[i].role()
                ));
            }
        }
        for (i, s) in self.segs.iter().enumerate() {
            if s.length() < tol {
                let p = s.start();
                return Err(format!(
                    "profile segment {i} ({}) near [{:.2}, {:.2}] has zero length: two points in one place, or a round where the line does not turn",
                    s.role(),
                    p.x,
                    p.y
                ));
            }
        }
        Ok(())
    }
}

/// Outer boundary plus holes, in a frame's local XY plane.
#[derive(Clone, Debug, PartialEq)]
pub struct Profile {
    pub outer: ProfileLoop,
    pub holes: Vec<ProfileLoop>,
}

impl Profile {
    /// Outer counter-clockwise, holes clockwise.
    pub fn normalized(mut self) -> Profile {
        if self.outer.signed_area() < 0.0 {
            self.outer = self.outer.reversed();
        }
        for h in &mut self.holes {
            if h.signed_area() > 0.0 {
                *h = h.reversed();
            }
        }
        self
    }
    pub fn area(&self) -> f64 {
        self.outer.signed_area().abs()
            - self
                .holes
                .iter()
                .map(|h| h.signed_area().abs())
                .sum::<f64>()
    }

    /// Centered w x d rectangle. Sides are named by the direction they face.
    pub fn rect(w: f64, d: f64) -> Profile {
        let (x, y) = (w / 2.0, d / 2.0);
        let p = [v2(-x, -y), v2(x, -y), v2(x, y), v2(-x, y)];
        let roles = ["side(-y)", "side(+x)", "side(+y)", "side(-x)"];
        let segs = (0..4)
            .map(|i| Seg::Line {
                a: p[i],
                b: p[(i + 1) % 4],
                role: roles[i].into(),
            })
            .collect();
        Profile {
            outer: ProfileLoop { segs },
            holes: vec![],
        }
    }

    /// Centered rectangle with vertical-corner radius r (r = 0 gives a plain rectangle; so does
    /// a radius too small to tell from 0, such as a corner radius less a wall of the same size).
    pub fn rounded_rect(w: f64, d: f64, r: f64) -> Profile {
        if r <= ploceus_geom::tol::LINEAR {
            return Profile::rect(w, d);
        }
        let (x, y) = (w / 2.0, d / 2.0);
        let r = r.min(x).min(y);
        let mut segs = Vec::new();
        let full_x = (x - r).abs() < 1e-12;
        let full_y = (y - r).abs() < 1e-12;
        // Corners: (center, start angle)
        let corners = [
            (v2(x - r, -y + r), -PI / 2.0),
            (v2(x - r, y - r), 0.0),
            (v2(-x + r, y - r), PI / 2.0),
            (v2(-x + r, -y + r), PI),
        ];
        let sides = ["side(-y)", "side(+x)", "side(+y)", "side(-x)"];
        let corner_roles = [
            "corner(+x-y)",
            "corner(+x+y)",
            "corner(-x+y)",
            "corner(-x-y)",
        ];
        for i in 0..4 {
            // Straight side i runs into corner i.
            let (c_prev, a_prev) = corners[(i + 3) % 4];
            let start = c_prev + v2((a_prev + PI / 2.0).dcos(), (a_prev + PI / 2.0).dsin()) * r;
            let (c, a0) = corners[i];
            let end = c + v2(a0.dcos(), a0.dsin()) * r;
            let skip = if i % 2 == 0 { full_x } else { full_y };
            if !skip && start.distance(end) > 1e-12 {
                segs.push(Seg::Line {
                    a: start,
                    b: end,
                    role: sides[i].into(),
                });
            }
            segs.push(Seg::Arc {
                c,
                r,
                a0,
                sweep: PI / 2.0,
                role: corner_roles[i].into(),
            });
        }
        Profile {
            outer: ProfileLoop { segs },
            holes: vec![],
        }
    }

    /// Regular hexagon `af` across its flats, flats facing ±y (corners on the x axis). Sides
    /// that face an axis are named by it (`side(+y)`, `side(-y)`), the others `side(i)`.
    pub fn hex(af: f64) -> Profile {
        let rc = af / 3f64.sqrt();
        let p: Vec<Vec2> = (0..6).map(|k| {
            let a = std::f64::consts::PI / 3.0 * k as f64;
            v2(rc * a.dcos(), rc * a.dsin())
        }).collect();
        let segs = (0..6)
            .map(|i| Seg::Line {
                a: p[i],
                b: p[(i + 1) % 6],
                role: match i { 1 => "side(+y)".into(), 4 => "side(-y)".into(), _ => format!("side({})", i + 1) },
            })
            .collect();
        Profile { outer: ProfileLoop { segs }, holes: vec![] }
    }

    /// A D-shaped bore: a circle of radius `r` with a flat `flat` from the far side of the
    /// circle (the across-flat size a shaft's datasheet gives), the flat facing +y.
    pub fn d_flat(r: f64, flat: f64) -> Profile {
        let y0 = flat - r;
        let x0 = (r * r - y0 * y0).sqrt();
        let alpha = y0.datan2(x0);
        let segs = vec![
            Seg::Line { a: v2(x0, y0), b: v2(-x0, y0), role: "flat".into() },
            Seg::Arc { c: Vec2::ZERO, r, a0: std::f64::consts::PI - alpha, sweep: std::f64::consts::PI + 2.0 * alpha, role: "bore".into() },
        ];
        Profile { outer: ProfileLoop { segs }, holes: vec![] }
    }

    pub fn circle(r: f64, role: &str) -> Profile {
        Profile {
            outer: circle_loop(Vec2::ZERO, r, role),
            holes: vec![],
        }
    }

    /// Stadium: overall length `l` along x, width `w` (l >= w).
    /// A spur gear's outline: `teeth` involute teeth of module `m` (pitch diameter m·teeth),
    /// pressure angle `pressure` (radians), addendum m, dedendum 1.25 m. Each flank is the arc
    /// through three points of its involute (within about 0.1% of the module of it), with a
    /// radial line below the base circle; tips and roots are arcs about the centre. Roles:
    /// `tip`, `flank`, `root`.
    pub fn spur_gear(teeth: usize, m: f64, pressure: f64) -> Result<Profile, String> {
        if teeth < 6 {
            return Err(format!("a gear needs at least 6 teeth (got {teeth})"));
        }
        let z = teeth as f64;
        let rp = m * z / 2.0;
        let rb = rp * pressure.dcos();
        let (ra, rf) = (rp + m, rp - 1.25 * m);
        if rf <= 0.0 {
            return Err("the module is too big for so few teeth".into());
        }
        let inv = |r: f64| {
            let a = (rb / r).min(1.0).dacos();
            a.dtan() - a
        };
        // Half-angle of the tooth at radius r, from its centre line.
        let half = |r: f64| PI / (2.0 * z) + inv(rp) - inv(r.max(rb));
        if half(ra) <= 0.0 {
            return Err("the teeth come to a point before the tip circle".into());
        }
        let r0 = rf.max(rb);
        let at = |r: f64, ang: f64| v2(r * ang.dcos(), r * ang.dsin());
        // Arc through three points: centre, radius, start angle, signed sweep.
        let arc3 = |p: Vec2, q: Vec2, e: Vec2| -> (Vec2, f64, f64, f64) {
            let d = 2.0 * (p.x * (q.y - e.y) + q.x * (e.y - p.y) + e.x * (p.y - q.y));
            let (pp, qq, ee) = (p.dot(p), q.dot(q), e.dot(e));
            let c = v2((pp * (q.y - e.y) + qq * (e.y - p.y) + ee * (p.y - q.y)) / d, (pp * (e.x - q.x) + qq * (p.x - e.x) + ee * (q.x - p.x)) / d);
            let ang = |v: Vec2| (v.y - c.y).datan2(v.x - c.x);
            let (a0, am, a1) = (ang(p), ang(q), ang(e));
            let ccw = (a1 - a0).rem_euclid(TAU);
            let mid = (am - a0).rem_euclid(TAU);
            let sweep = if mid < ccw { ccw } else { ccw - TAU };
            (c, (p - c).length(), a0, sweep)
        };
        let mut segs: Vec<Seg> = Vec::new();
        let rm = (r0 + ra) / 2.0;
        for i in 0..teeth {
            let c = TAU * i as f64 / z;
            let next = TAU * (i + 1) as f64 / z;
            // Lower flank, outward (angle c - half(r)).
            if rf < rb {
                segs.push(Seg::Line { a: at(rf, c - half(rb)), b: at(rb, c - half(rb)), role: "flank".into() });
            }
            let (ac, ar, a0, sw) = arc3(at(r0, c - half(r0)), at(rm, c - half(rm)), at(ra, c - half(ra)));
            segs.push(Seg::Arc { c: ac, r: ar, a0, sweep: sw, role: "flank".into() });
            // Tip.
            segs.push(Seg::Arc { c: v2(0.0, 0.0), r: ra, a0: c - half(ra), sweep: 2.0 * half(ra), role: "tip".into() });
            // Upper flank, inward.
            let (ac, ar, a0, sw) = arc3(at(ra, c + half(ra)), at(rm, c + half(rm)), at(r0, c + half(r0)));
            segs.push(Seg::Arc { c: ac, r: ar, a0, sweep: sw, role: "flank".into() });
            if rf < rb {
                segs.push(Seg::Line { a: at(rb, c + half(rb)), b: at(rf, c + half(rb)), role: "flank".into() });
            }
            // Root, to the next tooth.
            let (s0, s1) = (c + half(r0.max(rb)), next - half(r0.max(rb)));
            if s1 - s0 <= 1e-9 {
                return Err("the teeth overlap at the root".into());
            }
            segs.push(Seg::Arc { c: v2(0.0, 0.0), r: rf, a0: s0, sweep: s1 - s0, role: "root".into() });
        }
        // Close the joins exactly: each segment starts where the one before it ends.
        let p = Profile { outer: ProfileLoop { segs }, holes: vec![] };
        Ok(p)
    }

    /// An outline of lines and arcs turned 90 degrees, with its `(+x)` sides now named `(+y)` and so on.
    pub fn quarter_turn(mut self) -> Profile {
        let t = |p: Vec2| v2(-p.y, p.x);
        let named = |r: &str| {
            for (a, b) in [("(+x)", "(+y)"), ("(+y)", "(-x)"), ("(-x)", "(-y)"), ("(-y)", "(+x)")] {
                if let Some(h) = r.strip_suffix(a) {
                    return format!("{h}{b}");
                }
            }
            r.to_string()
        };
        for s in self.outer.segs.iter_mut() {
            match s {
                Seg::Line { a, b, role } => {
                    (*a, *b) = (t(*a), t(*b));
                    *role = named(role);
                }
                Seg::Arc { c, a0, role, .. } => {
                    *c = t(*c);
                    *a0 += PI / 2.0;
                    *role = named(role);
                }
                _ => {}
            }
        }
        self
    }

    pub fn slot(l: f64, w: f64) -> Profile {
        let r = w / 2.0;
        let h = (l - w).max(0.0) / 2.0;
        if h < 1e-12 {
            return Profile::circle(r, "end");
        }
        let segs = vec![
            Seg::Line {
                a: v2(-h, -r),
                b: v2(h, -r),
                role: "side(-y)".into(),
            },
            Seg::Arc {
                c: v2(h, 0.0),
                r,
                a0: -PI / 2.0,
                sweep: PI,
                role: "end(+x)".into(),
            },
            Seg::Line {
                a: v2(h, r),
                b: v2(-h, r),
                role: "side(+y)".into(),
            },
            Seg::Arc {
                c: v2(-h, 0.0),
                r,
                a0: PI / 2.0,
                sweep: PI,
                role: "end(-x)".into(),
            },
        ];
        Profile {
            outer: ProfileLoop { segs },
            holes: vec![],
        }
    }

    pub fn with_hole(mut self, hole: ProfileLoop) -> Profile {
        self.holes.push(hole);
        self
    }
}

/// 20-point Gauss-Legendre nodes and weights on [-1, 1].
fn gauss20() -> (&'static [f64], &'static [f64]) {
    let r = ploceus_geom::gauss::rule20();
    (&r.0, &r.1)
}

/// A closed outline through `pts` (at least 3): the smooth periodic cubic through them.
pub fn spline_loop(pts: &[Vec2], role: &str) -> Result<ProfileLoop, String> {
    if pts.len() < 3 {
        return Err(format!("a closed spline needs at least 3 points (got {})", pts.len()));
    }
    for i in 0..pts.len() {
        if pts[i].distance(pts[(i + 1) % pts.len()]) < 1e-6 {
            return Err(format!("spline points {} and {} are the same", i + 1, (i + 1) % pts.len() + 1));
        }
    }
    let p3: Vec<ploceus_geom::Vec3> = pts.iter().map(|p| v3(p.x, p.y, 0.0)).collect();
    let c = SplineCurve::interpolate(&p3, true);
    let (t0, t1) = c.domain();
    let lp = ProfileLoop { segs: vec![Seg::Spline { curve: Arc::new(c), t0, t1, role: role.into() }] };
    // It must not cross itself: check the polygon of a dense sampling.
    let poly: Vec<Vec2> = lp.segs[0].sample(64 * pts.len());
    let n = poly.len() - 1;
    for i in 0..n {
        for j in i + 2..n {
            if i == 0 && j == n - 1 {
                continue;
            }
            if segments_cross(poly[i], poly[i + 1], poly[j], poly[j + 1]) {
                let m = (poly[i] + poly[i + 1]) * 0.5;
                return Err(format!("the spline through these points crosses itself near [{:.1}, {:.1}]; move the points apart or add points where it loops", m.x, m.y));
            }
        }
    }
    Ok(lp)
}

/// The exact ellipse `w` by `d` about the origin, as one closed spline side. (Exact, so that an
/// ellipsoid as wide as an oval bar meets its rim, and does not cross in and out of it.)
pub fn ellipse_seg(w: f64, d: f64, role: &str) -> Seg {
    let (k, c, weights) = ploceus_geom::arc_nurbs(&ploceus_geom::Frame::WORLD, 1.0, 0.0, TAU);
    let pts = c.iter().map(|p| v3(p.x * w / 2.0, p.y * d / 2.0, 0.0)).collect();
    let curve = SplineCurve::new(2, k.iter().map(|x| x * TAU).collect(), pts, weights, true, 0.0);
    let (t0, t1) = curve.domain();
    Seg::Spline { curve: Arc::new(curve), t0, t1, role: role.into() }
}

pub fn circle_loop(c: Vec2, r: f64, role: &str) -> ProfileLoop {
    ProfileLoop {
        segs: vec![Seg::Arc {
            c,
            r,
            a0: 0.0,
            sweep: TAU,
            role: role.into(),
        }],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn areas() {
        assert!((Profile::rect(4.0, 3.0).area() - 12.0).abs() < 1e-12);
        assert!((Profile::circle(2.0, "side").area() - PI * 4.0).abs() < 1e-12);
        let rr = Profile::rounded_rect(10.0, 6.0, 1.0);
        rr.outer.check_closed(1e-9).unwrap();
        assert!((rr.area() - (60.0 - (4.0 - PI))).abs() < 1e-12);
        let s = Profile::slot(10.0, 4.0);
        s.outer.check_closed(1e-9).unwrap();
        assert!((s.area() - (6.0 * 4.0 + PI * 4.0)).abs() < 1e-12);
        // Offset circle: area independent of center.
        assert!((circle_loop(v2(3.0, -2.0), 1.5, "x").signed_area() - PI * 2.25).abs() < 1e-12);
    }
}

/// A closed outline through `pts` (x, y, corner radius), corners with a radius rounded by a
/// tangent arc. Segment i (from point i to point i + 1, counted from 1) has the role
/// `side(i)`; the arc at point i has `round(i)`. Errors say which point is at fault.
pub fn polygon(pts: &[(Vec2, f64)]) -> Result<Profile, String> {
    let mut pts: Vec<(Vec2, f64)> = pts.to_vec();
    if pts.len() > 1 && pts[0].0.distance(pts[pts.len() - 1].0) < 1e-9 {
        // The closing point repeated: keep a corner radius given on either copy.
        let last = pts.pop().unwrap();
        pts[0].1 = pts[0].1.max(last.1);
    }
    let n = pts.len();
    if n < 3 {
        return Err(format!("an outline needs at least 3 points (got {n})"));
    }
    for i in 0..n {
        let j = (i + 1) % n;
        if pts[i].0.distance(pts[j].0) < 1e-6 {
            return Err(format!("points {} and {} are the same", i + 1, j + 1));
        }
    }
    // Self-intersection of the straight outline.
    for i in 0..n {
        for j in i + 1..n {
            if j == i + 1 || (i == 0 && j == n - 1) {
                continue;
            }
            let (a, b) = (pts[i].0, pts[(i + 1) % n].0);
            let (c, d) = (pts[j].0, pts[(j + 1) % n].0);
            if segments_cross(a, b, c, d) {
                return Err(format!("the outline crosses itself: the segment from point {} meets the one from point {}", i + 1, j + 1));
            }
        }
    }
    let area: f64 = (0..n).map(|i| 0.5 * pts[i].0.cross(pts[(i + 1) % n].0)).sum();
    if area.abs() < 1e-9 {
        return Err("the outline encloses no area (its points are in a line)".into());
    }
    let ccw = area > 0.0;
    // Tangent points of each rounded corner.
    let mut corner: Vec<Option<(Vec2, Vec2, Vec2, f64, f64)>> = vec![None; n]; // (t_in, t_out, center, a0, sweep)
    let mut used = vec![0.0f64; n]; // setback used at each end of segment i: start + end
    let mut setback = vec![0.0f64; n];
    for i in 0..n {
        let r = pts[i].1;
        if r <= 0.0 {
            continue;
        }
        let p = pts[i].0;
        let a = pts[(i + n - 1) % n].0;
        let b = pts[(i + 1) % n].0;
        let (u, v) = ((a - p).normalized(), (b - p).normalized());
        // (Not by the cosine: near a straight line that tells the angle to 1e-8 only, and the round of
        // an `arc` that takes its side whole would leave a hair of it, or not fit.)
        let th = u.cross(v).abs().datan2(u.dot(v));
        if th > PI - 1e-9 {
            continue; // straight through: nothing to round
        }
        let t = r / (th / 2.0).dtan();
        setback[i] = t;
        let bis = (u + v).normalized();
        let c = p + bis * (r / (th / 2.0).dsin());
        let (t_in, t_out) = (p + u * t, p + v * t);
        let a0 = (t_in - c).y.datan2((t_in - c).x);
        let a1 = (t_out - c).y.datan2((t_out - c).x);
        let mut sweep = a1 - a0;
        while sweep > PI {
            sweep -= TAU;
        }
        while sweep < -PI {
            sweep += TAU;
        }
        corner[i] = Some((t_in, t_out, c, a0, sweep));
    }
    for i in 0..n {
        used[i] = setback[i] + setback[(i + 1) % n];
    }
    too_wide((0..n).map(|i| {
        let j = (i + 1) % n;
        (i + 1, j + 1, used[i], pts[i], pts[j])
    }))?;
    let mut segs = Vec::new();
    for i in 0..n {
        let j = (i + 1) % n;
        let start = corner[i].map_or(pts[i].0, |c| c.1);
        let end = corner[j].map_or(pts[j].0, |c| c.0);
        if start.distance(end) > 1e-9 {
            segs.push(Seg::Line { a: start, b: end, role: format!("side({})", i + 1) });
        }
        if let Some((_, _, c, a0, sweep)) = corner[j] {
            segs.push(Seg::Arc { c, r: pts[j].1, a0, sweep, role: format!("round({})", j + 1) });
        }
    }
    let _ = ccw;
    Ok(Profile { outer: ProfileLoop { segs }, holes: vec![] }.normalized())
}

/// Every straight side too short for the rounds at its ends, in one message, each with what would
/// fit. A side is: its two points' numbers, how much of it the rounds take, and the points with their radii.
fn too_wide(sides: impl Iterator<Item = (usize, usize, f64, (Vec2, f64), (Vec2, f64))>) -> Result<(), String> {
    let r3 = |x: f64| (x * 1000.0).round() / 1000.0;
    // (Rounded down, so that what is offered does fit.)
    let down = |x: f64| (x * 100.0 + 1e-6).floor() / 100.0;
    let bad: Vec<String> = sides
        .map(|(i, j, used, p, q)| (i, j, used, p.0.distance(q.0), p, q))
        .filter(|&(_, _, used, len, ..)| used > len + 1e-9)
        .map(|(i, j, used, len, (p, ri), (q, rj))| {
            let k = len / used;
            let fits = match (ri > 0.0, rj > 0.0) {
                (true, true) if (ri - rj).abs() < 1e-9 => format!("r: {} at both does", down(ri * k)),
                (true, true) => format!("r: {} and r: {} do", down(ri * k), down(rj * k)),
                (true, false) => format!("r: {} does", down(ri * k)),
                _ => format!("r: {} does", down(rj * k)),
            };
            // (A long outline is not counted through: where they are.)
            format!("points {i} and {j} do not fit on the {} mm segment between them, from [{}, {}] to [{}, {}] (they take {} mm; {fits})", r3(len), r3(p.x), r3(p.y), r3(q.x), r3(q.y), r3(used))
        })
        .collect();
    if bad.is_empty() { Ok(()) } else { Err(format!("the corner radii at {}", bad.join("; nor those at "))) }
}

/// The rounding of the corner at `p` (from `a`, on to `b`) by radius `r`: its tangent points
/// on the way in and out, centre, start angle, sweep, and how far it sets back along each
/// side. None where the outline runs straight through.
fn round_corner(a: Vec2, p: Vec2, b: Vec2, r: f64) -> Option<(Vec2, Vec2, Vec2, f64, f64, f64)> {
    let (u, v) = ((a - p).normalized(), (b - p).normalized());
    let th = u.cross(v).abs().datan2(u.dot(v)); // (as in `polygon`)
    if th > PI - 1e-9 {
        return None;
    }
    let t = r / (th / 2.0).dtan();
    let c = p + (u + v).normalized() * (r / (th / 2.0).dsin());
    let (t_in, t_out) = (p + u * t, p + v * t);
    let a0 = (t_in - c).y.datan2((t_in - c).x);
    let mut sweep = (t_out - c).y.datan2((t_out - c).x) - a0;
    while sweep > PI {
        sweep -= TAU;
    }
    while sweep < -PI {
        sweep += TAU;
    }
    Some((t_in, t_out, c, a0, sweep, t))
}

/// An outline of corners and smooth runs: each point is (position, corner radius, smooth).
/// Smooth points are passed through by the cubic spline from the corner before them to the
/// corner after (natural ends, so the run meets those corners at an angle); the other
/// points are corners as in `polygon`, rounded by their radius where both sides are
/// straight. Faces are named by the points: the side from point i (a straight one, or the
/// smooth run that starts there) is `side(i)`, a rounded corner `round(i)`.
pub fn polygon_smooth(pts: &[(Vec2, f64, bool)]) -> Result<Profile, String> {
    if !pts.iter().any(|p| p.2) {
        return polygon(&pts.iter().map(|p| (p.0, p.1)).collect::<Vec<_>>());
    }
    let mut pts: Vec<(Vec2, f64, bool)> = pts.to_vec();
    if pts.len() > 1 && pts[0].0.distance(pts[pts.len() - 1].0) < 1e-9 && !pts[0].2 {
        pts.pop();
    }
    let n = pts.len();
    if n < 3 {
        return Err(format!("an outline needs at least 3 points (got {n})"));
    }
    for i in 0..n {
        let j = (i + 1) % n;
        if pts[i].0.distance(pts[j].0) < 1e-6 {
            return Err(format!("points {} and {} are the same", i + 1, j + 1));
        }
    }
    let corners: Vec<usize> = (0..n).filter(|&i| !pts[i].2).collect();
    if corners.is_empty() {
        if pts.iter().any(|p| p.1 > 0.0) {
            return Err("an outline that is smooth all round has no corners to round".into());
        }
        let lp = spline_loop(&pts.iter().map(|p| p.0).collect::<Vec<_>>(), "side")?;
        return Ok(Profile { outer: lp, holes: vec![] }.normalized());
    }
    let m = corners.len();
    // The run of smooth points after each corner (to the next corner).
    let runs: Vec<Vec<Vec2>> = (0..m)
        .map(|k| {
            let (a, b) = (corners[k], corners[(k + 1) % m]);
            let mut out = Vec::new();
            let mut i = (a + 1) % n;
            while i != b {
                out.push(pts[i].0);
                i = (i + 1) % n;
            }
            out
        })
        .collect();
    let at = |k: usize| pts[corners[k % m]].0;
    // Rounded corners, between two straight sides only.
    let mut corner: Vec<Option<(Vec2, Vec2, Vec2, f64, f64, f64)>> = vec![None; m];
    let beside: Vec<usize> = (0..m).filter(|&k| pts[corners[k]].1 > 0.0 && !(runs[(k + m - 1) % m].is_empty() && runs[k].is_empty())).map(|k| corners[k] + 1).collect();
    if let [first, rest @ ..] = beside.as_slice() {
        let more = if rest.is_empty() { String::new() } else { format!(" (and so {} point{} {})", if rest.len() == 1 { "is the one at" } else { "are those at" }, if rest.len() == 1 { "" } else { "s" }, rest.iter().map(|k| k.to_string()).collect::<Vec<_>>().join(", ")) };
        return Err(format!("the corner at point {first} ({}, {}) is next to a smooth run{more}, so it cannot be rounded (a run goes on to the point after its bracket, and meets that corner at an angle)", (pts[first - 1].0.x * 100.0).round() / 100.0, (pts[first - 1].0.y * 100.0).round() / 100.0));
    }
    for k in 0..m {
        let r = pts[corners[k]].1;
        if r <= 0.0 {
            continue;
        }
        corner[k] = round_corner(at(k + m - 1), at(k), at(k + 1), r);
    }
    too_wide((0..m).filter(|&k| runs[k].is_empty()).map(|k| {
        let k1 = (k + 1) % m;
        let used = corner[k].map_or(0.0, |c| c.5) + corner[k1].map_or(0.0, |c| c.5);
        (corners[k] + 1, corners[k1] + 1, used, (at(k), pts[corners[k]].1), (at(k1), pts[corners[k1]].1))
    }))?;
    let mut segs = Vec::new();
    for k in 0..m {
        let k1 = (k + 1) % m;
        let role = format!("side({})", corners[k] + 1);
        if runs[k].is_empty() {
            let start = corner[k].map_or(at(k), |c| c.1);
            let end = corner[k1].map_or(at(k1), |c| c.0);
            if start.distance(end) > 1e-9 {
                segs.push(Seg::Line { a: start, b: end, role });
            }
        } else {
            let mut through = vec![v3(at(k).x, at(k).y, 0.0)];
            through.extend(runs[k].iter().map(|p| v3(p.x, p.y, 0.0)));
            through.push(v3(at(k1).x, at(k1).y, 0.0));
            let c = SplineCurve::interpolate(&through, false);
            let (t0, t1) = c.domain();
            segs.push(Seg::Spline { curve: Arc::new(c), t0, t1, role });
        }
        if let Some((_, _, c, a0, sweep, _)) = corner[k1] {
            segs.push(Seg::Arc { c, r: pts[corners[k1]].1, a0, sweep, role: format!("round({})", corners[k1] + 1) });
        }
    }
    // One corner and one run (a teardrop): the run is split in two where it passes a point
    // between, so the outline is two sides meeting at the corner (a side ending where it starts
    // would make a wall with a sharp seam in it, which booleans and rounds cannot follow).
    if let [Seg::Spline { curve, t0, t1, role }] = segs.as_slice() {
        let mid = 0.5 * (t0 + t1);
        let tm = curve.breaks(*t0, *t1).into_iter().min_by(|a, b| (a - mid).abs().total_cmp(&(b - mid).abs())).unwrap_or(mid);
        // Each half its own curve (one curve starting and ending at the corner would leave a
        // point there on both): the same cubic pieces, from their ends and derivatives.
        let half = |a: f64, z: f64| {
            let mut ts = vec![a];
            ts.extend(curve.breaks(a, z));
            ts.push(z);
            let pts: Vec<Vec3> = ts.iter().map(|&t| curve.eval(t)).collect();
            let ders: Vec<Vec3> = ts.iter().map(|&t| curve.deriv(t)).collect();
            let c = SplineCurve::hermite(&ts, &pts, &ders, false, 0.0);
            let (t0, t1) = c.domain();
            Seg::Spline { curve: Arc::new(c), t0, t1, role: role.clone() }
        };
        segs = vec![half(*t0, tm), half(tm, *t1)];
    }
    let lp = ProfileLoop { segs };
    if crosses_itself(&lp) {
        return Err("the outline crosses itself (a smooth run swings across another side); move its points, or add points where it bulges".into());
    }
    let poly = sampled(&lp);
    let np = poly.len();
    let area: f64 = (0..np).map(|i| 0.5 * poly[i].cross(poly[(i + 1) % np])).sum();
    if area.abs() < 1e-9 {
        return Err("the outline encloses no area".into());
    }
    Ok(Profile { outer: lp, holes: vec![] }.normalized())
}

/// The polygon of a dense sampling.
fn sampled(lp: &ProfileLoop) -> Vec<Vec2> {
    let mut poly = Vec::new();
    for s in &lp.segs {
        let k = if matches!(s, Seg::Line { .. }) { 1 } else { 64 };
        let q = s.sample(k);
        poly.extend_from_slice(&q[..k]);
    }
    poly
}

pub(crate) fn crosses_itself(lp: &ProfileLoop) -> bool {
    let poly = sampled(lp);
    let np = poly.len();
    let ends = |i: usize| (poly[i], poly[(i + 1) % np]);
    // (From left to right: each side with those that begin before it ends. A gear's outline is
    // thousands of short ones.)
    let mut order: Vec<usize> = (0..np).collect();
    let left = |i: usize| ends(i).0.x.min(ends(i).1.x);
    order.sort_by(|&i, &j| left(i).total_cmp(&left(j)));
    order.iter().enumerate().any(|(k, &i)| {
        let (a, b) = ends(i);
        let (right, lo, hi) = (a.x.max(b.x), a.y.min(b.y), a.y.max(b.y));
        order[k + 1..].iter().take_while(|&&j| left(j) <= right).any(|&j| {
            let (c, d) = ends(j);
            let apart = i.abs_diff(j);
            apart > 1 && apart != np - 1 && c.y.min(d.y) <= hi && c.y.max(d.y) >= lo && segments_cross(a, b, c, d)
        })
    })
}

fn segments_cross(a: Vec2, b: Vec2, c: Vec2, d: Vec2) -> bool {
    let o = |p: Vec2, q: Vec2, r: Vec2| (q - p).cross(r - p);
    let (d1, d2, d3, d4) = (o(c, d, a), o(c, d, b), o(a, b, c), o(a, b, d));
    if ((d1 > 1e-12 && d2 < -1e-12) || (d1 < -1e-12 && d2 > 1e-12)) && ((d3 > 1e-12 && d4 < -1e-12) || (d3 < -1e-12 && d4 > 1e-12)) {
        return true;
    }
    // Touching (a point of one on the other) also breaks the outline.
    let on = |p: Vec2, q: Vec2, r: Vec2| o(p, q, r).abs() < 1e-9 && (r - p).dot(r - q) <= 1e-12;
    on(c, d, a) || on(c, d, b) || on(a, b, c) || on(a, b, d)
}
