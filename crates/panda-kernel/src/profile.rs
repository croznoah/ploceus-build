//! Closed 2D profiles of lines and arcs: what extrude (and later revolve) sweep.
//!
//! Every segment carries a role, which becomes the history name of the side face it sweeps.

use panda_geom::{Vec2, v2};
use std::f64::consts::{PI, TAU};

#[derive(Clone, Debug, PartialEq)]
pub enum Seg {
    Line { a: Vec2, b: Vec2, role: String },
    /// Arc about `c` of radius `r` from angle `a0` sweeping `sweep` radians (positive = counter-clockwise).
    /// |sweep| = 2pi is a full circle.
    Arc { c: Vec2, r: f64, a0: f64, sweep: f64, role: String },
}

impl Seg {
    pub fn start(&self) -> Vec2 {
        match self {
            Seg::Line { a, .. } => *a,
            Seg::Arc { c, r, a0, .. } => *c + v2(a0.cos(), a0.sin()) * *r,
        }
    }
    pub fn end(&self) -> Vec2 {
        match self {
            Seg::Line { b, .. } => *b,
            Seg::Arc { c, r, a0, sweep, .. } => *c + v2((a0 + sweep).cos(), (a0 + sweep).sin()) * *r,
        }
    }
    pub fn role(&self) -> &str {
        match self {
            Seg::Line { role, .. } | Seg::Arc { role, .. } => role,
        }
    }
    pub fn is_full_circle(&self) -> bool {
        matches!(self, Seg::Arc { sweep, .. } if (sweep.abs() - TAU).abs() < 1e-12)
    }
    pub fn reversed(&self) -> Seg {
        match self {
            Seg::Line { a, b, role } => Seg::Line { a: *b, b: *a, role: role.clone() },
            Seg::Arc { c, r, a0, sweep, role } => Seg::Arc { c: *c, r: *r, a0: a0 + sweep, sweep: -sweep, role: role.clone() },
        }
    }
    /// Contribution to the signed area via Green's theorem: (1/2) integral of (x dy - y dx).
    fn area_term(&self) -> f64 {
        match self {
            Seg::Line { a, b, .. } => 0.5 * a.cross(*b),
            Seg::Arc { c, r, a0, sweep, .. } => {
                // x = cx + r cos t, y = cy + r sin t
                // (1/2) int (x y' - y x') dt = (1/2) int (r^2 + r (cx cos t + cy sin t)) dt
                let (t0, t1) = (*a0, a0 + sweep);
                0.5 * (r * r * sweep + r * (c.x * (t1.sin() - t0.sin()) - c.y * (t1.cos() - t0.cos())))
            }
        }
    }
    pub fn length(&self) -> f64 {
        match self {
            Seg::Line { a, b, .. } => a.distance(*b),
            Seg::Arc { r, sweep, .. } => r * sweep.abs(),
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
        ProfileLoop { segs: self.segs.iter().rev().map(Seg::reversed).collect() }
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
                return Err(format!("profile is not closed: gap of {gap:.6} mm after segment {i} ({})", self.segs[i].role()));
            }
        }
        for (i, s) in self.segs.iter().enumerate() {
            if s.length() < tol {
                return Err(format!("profile segment {i} ({}) has zero length", s.role()));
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
        self.outer.signed_area().abs() - self.holes.iter().map(|h| h.signed_area().abs()).sum::<f64>()
    }

    /// Centered w x d rectangle. Sides are named by the direction they face.
    pub fn rect(w: f64, d: f64) -> Profile {
        let (x, y) = (w / 2.0, d / 2.0);
        let p = [v2(-x, -y), v2(x, -y), v2(x, y), v2(-x, y)];
        let roles = ["side(-y)", "side(+x)", "side(+y)", "side(-x)"];
        let segs = (0..4).map(|i| Seg::Line { a: p[i], b: p[(i + 1) % 4], role: roles[i].into() }).collect();
        Profile { outer: ProfileLoop { segs }, holes: vec![] }
    }

    /// Centered rectangle with vertical-corner radius r (r = 0 gives a plain rectangle).
    pub fn rounded_rect(w: f64, d: f64, r: f64) -> Profile {
        if r <= 0.0 {
            return Profile::rect(w, d);
        }
        let (x, y) = (w / 2.0, d / 2.0);
        let r = r.min(x).min(y);
        let mut segs = Vec::new();
        let full_x = (x - r).abs() < 1e-12;
        let full_y = (y - r).abs() < 1e-12;
        // Corners: (center, start angle)
        let corners = [(v2(x - r, -y + r), -PI / 2.0), (v2(x - r, y - r), 0.0), (v2(-x + r, y - r), PI / 2.0), (v2(-x + r, -y + r), PI)];
        let sides = ["side(-y)", "side(+x)", "side(+y)", "side(-x)"];
        let corner_roles = ["corner(+x-y)", "corner(+x+y)", "corner(-x+y)", "corner(-x-y)"];
        for i in 0..4 {
            // Straight side i runs into corner i.
            let (c_prev, a_prev) = corners[(i + 3) % 4];
            let start = c_prev + v2((a_prev + PI / 2.0).cos(), (a_prev + PI / 2.0).sin()) * r;
            let (c, a0) = corners[i];
            let end = c + v2(a0.cos(), a0.sin()) * r;
            let skip = if i % 2 == 0 { full_x } else { full_y };
            if !skip && start.distance(end) > 1e-12 {
                segs.push(Seg::Line { a: start, b: end, role: sides[i].into() });
            }
            segs.push(Seg::Arc { c, r, a0, sweep: PI / 2.0, role: corner_roles[i].into() });
        }
        Profile { outer: ProfileLoop { segs }, holes: vec![] }
    }

    pub fn circle(r: f64, role: &str) -> Profile {
        Profile { outer: circle_loop(Vec2::ZERO, r, role), holes: vec![] }
    }

    /// Stadium: overall length `l` along x, width `w` (l >= w).
    pub fn slot(l: f64, w: f64) -> Profile {
        let r = w / 2.0;
        let h = (l - w).max(0.0) / 2.0;
        if h < 1e-12 {
            return Profile::circle(r, "end");
        }
        let segs = vec![
            Seg::Line { a: v2(-h, -r), b: v2(h, -r), role: "side(-y)".into() },
            Seg::Arc { c: v2(h, 0.0), r, a0: -PI / 2.0, sweep: PI, role: "end(+x)".into() },
            Seg::Line { a: v2(h, r), b: v2(-h, r), role: "side(+y)".into() },
            Seg::Arc { c: v2(-h, 0.0), r, a0: PI / 2.0, sweep: PI, role: "end(-x)".into() },
        ];
        Profile { outer: ProfileLoop { segs }, holes: vec![] }
    }

    pub fn with_hole(mut self, hole: ProfileLoop) -> Profile {
        self.holes.push(hole);
        self
    }
}

pub fn circle_loop(c: Vec2, r: f64, role: &str) -> ProfileLoop {
    ProfileLoop { segs: vec![Seg::Arc { c, r, a0: 0.0, sweep: TAU, role: role.into() }] }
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
