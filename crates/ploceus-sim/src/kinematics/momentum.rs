//! A mechanism one joint drives, run with momentum: how long a motor takes over it, where it swings let go.
//!
//! ```text
//! let track = Track::new(&mech, &sweep, &[Load::Weight { g }])?;
//! let run = track.run(from, &Drive { motor: Some(motor), to: Some(end), ..Default::default() });
//! run.end; run.time; run.how
//! ```
//!
//! All of it moves with the one joint, so it has one equation of motion (Lagrange's, for one coordinate q):
//! `M(q) q'' + M'(q) q'^2 / 2 = P(q) + the motor's effort + the spring's - friction`. `M`: what the joint feels of the
//! mass and inertia of every part, by how fast each goes for its speed; `P`: the loads' power by the same. Both from
//! a sweep, curves between its samples. Stepped through by Rosenbrock's method of order 2 with its error held (Shampine
//! and Reichelt's `ode23s`): a strong motor on a light part is stiff.

use super::{Load, Mechanism, Sweep};
use crate::dynamics::{Motor, Quat};
use ploceus_geom::math::Math;

/// What a mechanism weighs on the joint that drives it, over its range.
#[derive(Clone, Debug)]
pub struct Track {
    /// The joint's value at each sample, rad or mm.
    at: Vec<f64>,
    /// The logarithm of `M` there, kg·mm² (a slide: kg), and its slope.
    mass: Vec<(f64, f64)>,
    /// `P`, N·mm (a slide: N), and its slope.
    push: Vec<(f64, f64)>,
    /// After its range it goes on from the start.
    pub round: bool,
}

/// What moves it.
#[derive(Clone, Copy, Debug, Default)]
pub struct Drive {
    pub motor: Option<Motor>,
    /// Stiffness (N·mm/rad, N/mm) and where it is at rest.
    pub spring: Option<(f64, f64)>,
    /// Coulomb friction at the joint, N·mm or N.
    pub friction: f64,
    /// Done as soon as it is here.
    pub to: Option<f64>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum How {
    /// It got to `Drive::to`.
    There,
    /// It ran into an end of its range.
    Stop,
    /// It came to rest, or never moved.
    Rest,
    /// It swings back and forth between these with nothing to slow it.
    Swings(f64, f64),
}

#[derive(Clone, Copy, Debug)]
pub struct Run {
    pub end: f64,
    /// s.
    pub time: f64,
    /// The joint's highest speed, rad/s or mm/s.
    pub top: f64,
    pub how: How,
}

/// A slope at each of the points `(x, y)`: of the parabola through it and those beside it.
fn slopes(x: &[f64], y: &[f64]) -> Vec<(f64, f64)> {
    let n = x.len();
    let d: Vec<f64> = (1..n).map(|i| (y[i] - y[i - 1]) / (x[i] - x[i - 1])).collect();
    let h = |i: usize| x[i + 1] - x[i];
    (0..n)
        .map(|i| {
            let s = match i {
                _ if n == 2 => d[0],
                0 => d[0] + (d[0] - d[1]) * h(0) / (h(0) + h(1)),
                _ if i == n - 1 => d[n - 2] + (d[n - 2] - d[n - 3]) * h(n - 2) / (h(n - 2) + h(n - 3)),
                _ => (d[i - 1] * h(i) + d[i] * h(i - 1)) / (h(i - 1) + h(i)),
            };
            (y[i], s)
        })
        .collect()
}

/// Between `a` and `b`, `h` apart, `t` of the way (0..1): value and slope.
fn between(a: (f64, f64), b: (f64, f64), h: f64, t: f64) -> (f64, f64) {
    let (p, q, r) = (b.0 - a.0, a.1 * h, b.1 * h);
    let (c2, c3) = (3.0 * p - 2.0 * q - r, q + r - 2.0 * p);
    (a.0 + t * (q + t * (c2 + t * c3)), (q + t * (2.0 * c2 + t * 3.0 * c3)) / h)
}

impl Track {
    /// None: nothing in it weighs anything, or it has no range.
    pub fn new(mech: &Mechanism, sweep: &Sweep, loads: &[Load]) -> Option<Track> {
        let (mut at, mut mass, mut push) = (Vec::new(), Vec::new(), Vec::new());
        for s in &sweep.samples {
            if at.last().is_some_and(|x| s.drive - x < 1e-12) {
                continue;
            }
            let m: f64 = mech
                .links
                .iter()
                .enumerate()
                .filter(|(_, l)| l.mass > 0.0)
                .map(|(i, l)| {
                    let (v, w) = s.twists[i];
                    let v = v + w.cross(s.poses[i].to_world(l.center) - s.poses[i].pos);
                    let own = Quat::conj(&s.poses[i].rot).rotate(w);
                    l.mass * v.dot(v) + own.dot(l.inertia.mul_vec(own))
                })
                .sum();
            at.push(s.drive);
            mass.push(m);
            push.push(-mech.effort_by_virtual_work(s, loads));
        }
        // (Where it stands still for a moment, next to nothing of what it weighs at most: a turn past it is no trouble.)
        let most = mass.iter().copied().fold(0.0, f64::max);
        if at.len() < 2 || !(most > 0.0) {
            return None;
        }
        let logs: Vec<f64> = mass.iter().map(|m| m.max(1e-9 * most).dln()).collect();
        Some(Track { mass: slopes(&at, &logs), push: slopes(&at, &push), at, round: sweep.full_turn && sweep.closes })
    }

    /// Its range, as far as it goes.
    pub fn range(&self) -> (f64, f64) {
        (self.at[0], self.at[self.at.len() - 1])
    }

    /// `M`, `M'` and `P` at `q`.
    fn here(&self, q: f64) -> (f64, f64, f64) {
        let (lo, hi) = self.range();
        let q = if self.round { lo + (q - lo).rem_euclid(hi - lo) } else { q.clamp(lo, hi) };
        let k = self.at.partition_point(|x| *x <= q).clamp(1, self.at.len() - 1);
        let h = self.at[k] - self.at[k - 1];
        let t = (q - self.at[k - 1]) / h;
        let (l, dl) = between(self.mass[k - 1], self.mass[k], h, t);
        let m = l.dexp();
        (m, m * dl, between(self.push[k - 1], self.push[k], h, t).0)
    }

    /// The loads' effort along the joint at `q`, N·mm or N: more than 0, they push its value up.
    pub fn push(&self, q: f64) -> f64 {
        self.here(q).2
    }

    /// Let go, or its motor switched on, at `from`.
    pub fn run(&self, from: f64, by: &Drive) -> Run {
        let (lo, hi) = self.range();
        let span = hi - lo;
        let motor = |v: f64| by.motor.map_or((0.0, 0.0), |m| if m.free_speed == 0.0 { (0.0, 0.0) } else { (m.free_speed.signum() * m.stall - m.stall * v / m.free_speed.abs(), -m.stall / m.free_speed.abs()) });
        let spring = |q: f64| by.spring.map_or(0.0, |(k, rest)| -k * (q - rest));
        // N to kg·mm/s².
        const N: f64 = 1000.0;
        let net = |q: f64| self.push(q) + motor(0.0).0 + spring(q);
        let most = self.at.iter().map(|&q| net(q).abs()).fold(by.friction, f64::max).max(1e-300);
        let light = self.at.iter().map(|&q| self.here(q).0).fold(f64::INFINITY, f64::min);
        // A speed it could have, to judge others by.
        let fast = (2.0 * N * most * span / light).sqrt();
        let pace = by.motor.map_or(fast, |m| if m.free_speed == 0.0 { fast } else { fast.min(m.free_speed.abs()) });
        let (mut q, mut v, mut t, mut top) = (from, 0.0, 0.0, 0.0f64);
        let mut turned: Vec<f64> = Vec::new();
        let mut h = 1e-3 * span / pace;
        let done = |q: f64, t: f64, top: f64, how: How| Run { end: q, time: t, top, how };
        // From standing: which way it goes, if any.
        for _ in 0..100_000 {
            let push = net(q);
            if push.abs() <= by.friction.max(1e-9 * most) {
                return done(q, t, top, How::Rest);
            }
            let way = push.signum();
            if !self.round && ((q >= hi - 1e-12 * span && way > 0.0) || (q <= lo + 1e-12 * span && way < 0.0)) {
                return done(q, t, top, How::Stop);
            }
            let bends = |q: f64, v: f64| {
                let (m, dm, p) = self.here(q);
                let (e, _) = motor(v);
                (N * (p + e + spring(q) - way * by.friction) - 0.5 * dm * v * v) / m
            };
            // (The end it is after, or the one of its range.)
            let goal = by.to.filter(|x| (x - q) * way > 0.0);
            let wall = match (goal, self.round) {
                (Some(x), _) => Some(x),
                (None, true) => None,
                (None, false) => Some(if way > 0.0 { hi } else { lo }),
            };
            loop {
                let (d, e32) = (1.0 / (2.0 + 2f64.sqrt()), 6.0 + 2f64.sqrt());
                let dq = 1e-6 * span;
                let j = ((bends(q + dq, v) - bends(q - dq, v)) / (2.0 * dq), {
                    let (m, dm, _) = self.here(q);
                    (N * motor(v).1 - dm * v) / m
                });
                // (I - h d J) x = b, J = [0 1; j0 j1].
                let solve = |h: f64, b: (f64, f64)| {
                    let g = h * d;
                    let y = (b.1 + g * j.0 * b.0) / (1.0 - g * j.1 - g * g * j.0);
                    (b.0 + g * y, y)
                };
                let f0 = (v, bends(q, v));
                let k1 = solve(h, f0);
                let mid = (q + 0.5 * h * k1.0, v + 0.5 * h * k1.1);
                let f1 = (mid.1, bends(mid.0, mid.1));
                let k = solve(h, (f1.0 - k1.0, f1.1 - k1.1));
                let k2 = (k.0 + k1.0, k.1 + k1.1);
                let new = (q + h * k2.0, v + h * k2.1);
                let f2 = (new.1, bends(new.0, new.1));
                let k3 = solve(h, (f2.0 - e32 * (k2.0 - f1.0) - 2.0 * (k1.0 - f0.0), f2.1 - e32 * (k2.1 - f1.1) - 2.0 * (k1.1 - f0.1)));
                let off = (h / 6.0 * (k1.0 - 2.0 * k2.0 + k3.0), h / 6.0 * (k1.1 - 2.0 * k2.1 + k3.1));
                let bad = (off.0 / (1e-7 * span)).abs().max((off.1 / (1e-6 * (v.abs().max(new.1.abs()) + 1e-3 * pace))).abs());
                if !(bad <= 1.0) || (new.0 - q).abs() > 0.02 * span {
                    h *= if bad.is_finite() { (0.8 * bad.max(1e-12).dpowf(-1.0 / 3.0)).clamp(0.1, 0.7) } else { 0.1 };
                    continue;
                }
                // Where in the step something happens, by the curve through its ends.
                let place = |s: f64| between((q, v), new, h, s).0;
                let speed = |s: f64| between((q, v), (new.0, new.1), h, s).1;
                let first = |hit: &dyn Fn(f64) -> bool| {
                    let (mut a, mut b) = (0.0, 1.0);
                    for _ in 0..60 {
                        let m = 0.5 * (a + b);
                        if hit(m) { b = m } else { a = m }
                    }
                    b
                };
                if let Some(x) = wall.filter(|x| (new.0 - x) * way >= 0.0) {
                    let s = first(&|s| (place(s) - x) * way >= 0.0);
                    top = top.max(speed(s).abs());
                    return done(x, t + s * h, top, if goal.is_some() { How::There } else { How::Stop });
                }
                if new.1 * way <= 0.0 {
                    let s = first(&|s| speed(s) * way <= 0.0);
                    (q, v, t) = (place(s), 0.0, t + s * h);
                    break;
                }
                (q, v, t) = (new.0, new.1, t + h);
                top = top.max(v.abs());
                h *= (0.8 * bad.max(1e-12).dpowf(-1.0 / 3.0)).clamp(0.2, 4.0);
                // It creeps up to where nothing is left to move it.
                if v.abs() < 1e-7 * pace && (net(q) - way * by.friction).abs() < 1e-6 * most {
                    return done(q, t, top, How::Rest);
                }
            }
            // It has turned back. What drove it there is spent: with a motor it never gets as far again.
            if by.motor.is_some() {
                return done(q, t, top, How::Rest);
            }
            turned.push(q);
            if by.friction == 0.0 && turned.len() == 2 {
                return done(q, t, top, How::Swings(turned[0].min(turned[1]), turned[0].max(turned[1])));
            }
        }
        done(q, t, top, How::Rest)
    }
}
