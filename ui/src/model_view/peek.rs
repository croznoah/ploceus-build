//! A measurement pointed at is turned to: the view goes to where its line is side on, or its
//! surface is looked at, with as little as can be in front of it, and near enough to read. Once
//! nothing is pointed at the view is back where it was.

use std::collections::HashMap;

use glam::{Quat, Vec3, vec3};

use super::PickPart;
use crate::simulation::sight::Solid;
use crate::viewer::Camera;

/// How long the view takes there, and back.
pub(super) const BRISK: f32 = 0.4;
/// The pointer rests on a card this long before the view goes: it may only be passing.
const REST: f64 = 0.5;
/// The nearest the view goes, as a share of how far off it was.
const NEAR: f32 = 0.3;

/// From where something is seen well.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum From {
    /// Across this.
    Across(Vec3),
    /// Along this, from either end.
    Along(Vec3),
    /// Along this, from the end it goes to.
    Front(Vec3),
    Any,
}

/// What there is to see of a measurement.
#[derive(Clone, Debug)]
pub(super) struct Sight {
    pub pts: Vec<Vec3>,
    pub from: From,
}

impl Sight {
    /// Of points: a line is seen from its side, and what is flat is looked at.
    pub fn of(pts: Vec<Vec3>) -> Option<Self> {
        let a = *pts.first()?;
        let far = |on: &dyn Fn(Vec3) -> f32| pts.iter().copied().max_by(|p, q| on(*p).total_cmp(&on(*q))).unwrap_or(a);
        let b = far(&|p| p.distance(a));
        let long = a.distance(b);
        let d = (b - a).normalize_or_zero();
        let from = if d == Vec3::ZERO {
            From::Any
        } else {
            let off = |p: Vec3| (p - a).cross(d).length();
            let c = far(&off);
            let n = d.cross(c - a).normalize_or_zero();
            if off(c) < 0.02 * long {
                From::Across(d)
            } else if pts.iter().all(|p| (*p - a).dot(n).abs() < 0.02 * long) {
                From::Along(n)
            } else {
                From::Any
            }
        };
        Some(Self { pts, from })
    }

    pub fn new(pts: Vec<Vec3>, from: From) -> Option<Self> {
        (!pts.is_empty()).then_some(Self { pts, from })
    }

    /// The corners of a box.
    pub fn span(lo: Vec3, hi: Vec3, from: From) -> Self {
        Self { pts: (0..8).map(|i| vec3(if i & 1 > 0 { hi.x } else { lo.x }, if i & 2 > 0 { hi.y } else { lo.y }, if i & 4 > 0 { hi.z } else { lo.z })).collect(), from }
    }

    /// How well it is seen from `d`, 0..1. (A little off the best is as good, and shows more of
    /// what is round it.)
    fn good(&self, d: Vec3) -> f32 {
        match self.from {
            From::Across(l) => (1.0 - d.dot(l).powi(2)).max(0.0).sqrt() / 0.94,
            From::Along(n) => d.dot(n).abs() / 0.9,
            From::Front(n) => d.dot(n).max(0.0) / 0.9,
            From::Any => 1.0,
        }
        .min(1.0)
    }

    /// The way to look at it from, seen from `now`, `far` off: as good as can be, with little in
    /// front of it, and not further round than that takes.
    pub fn best(&self, now: Vec3, far: f32, mut covered: impl FnMut(Vec3, Vec3) -> bool) -> Vec3 {
        let mut ways = vec![now];
        let mut round = |n: Vec3, lean: f32, up: f32, many: usize| {
            let u = n.any_orthonormal_vector();
            let v = n.cross(u);
            ways.extend((0..many).map(|i| {
                let (s, c) = (i as f32 / many as f32 * std::f32::consts::TAU).sin_cos();
                (n * up + (u * c + v * s) * lean).normalize()
            }));
        };
        match self.from {
            From::Across(l) => [0.0, 0.3, -0.3].into_iter().for_each(|up| round(l, 1.0, up, 16)),
            From::Along(n) => [n, -n].into_iter().for_each(|n| round(n, 0.35, 1.0, 10)),
            From::Front(n) => round(n, 0.35, 1.0, 12),
            From::Any => [0.25, 0.7, 1.4].into_iter().for_each(|up| round(Vec3::Z, 1.0, up, 8)),
        }
        // (A few of its points stand for all of it.)
        let step = self.pts.len().div_ceil(8).max(1);
        let some: Vec<Vec3> = self.pts.iter().copied().step_by(step).collect();
        let mid = self.pts.iter().sum::<Vec3>() / self.pts.len().max(1) as f32;
        let mut best = (f32::MIN, now);
        for d in ways {
            let open = some.iter().filter(|p| !covered(**p, mid + d * far)).count() as f32 / some.len().max(1) as f32;
            let turn = d.dot(now).clamp(-1.0, 1.0).acos();
            let score = self.good(d) + 0.9 * open - 0.3 * turn - if d.z < -0.1 && now.z >= -0.1 { 0.3 } else { 0.0 };
            if score > best.0 {
                best = (score, d);
            }
        }
        best.1
    }
}

/// The parts as they are drawn, for what is in front of what. Each is made ready the first time
/// something may be behind it.
#[derive(Default)]
pub(super) struct Solids {
    of: Option<crate::data::ModelKind>,
    parts: HashMap<&'static str, (Vec3, Vec3, Option<Solid>)>,
}

impl Solids {
    pub fn ready(&mut self, kind: crate::data::ModelKind) {
        if self.of != Some(kind) {
            (self.of, self.parts) = (Some(kind), HashMap::new());
        }
    }

    /// Whether one of `parts`, each turned and moved, is between a place and the eye.
    pub fn cover(&mut self, parts: &[(&PickPart, Quat, Vec3)], clip: Option<(Vec3, f32)>, at: Vec3, eye: Vec3) -> bool {
        let skin = 0.05 + at.distance(eye) * 1e-3;
        parts.iter().any(|(p, q, off)| {
            let back = q.inverse();
            let (a, e) = (back * (at - *off), back * (eye - *off));
            let own = self.parts.entry(p.name).or_insert_with(|| {
                let (lo, hi) = p.tris.iter().flatten().fold((Vec3::MAX, Vec3::MIN), |(lo, hi), v| (lo.min(*v), hi.max(*v)));
                (lo, hi, None)
            });
            // (Its box first: most are nowhere near.)
            let inv = (e - a).recip();
            let (s, t) = ((own.0 - a) * inv, (own.1 - a) * inv);
            if s.min(t).max_element().max(0.0) > s.max(t).min_element().min(1.0) {
                return false;
            }
            let clip = clip.map(|(n, d)| (back * n, d - n.dot(*off)));
            own.2.get_or_insert_with(|| Solid::new(p.tris.clone(), None)).covers_cut(a, e, skin, clip)
        })
    }
}

/// The view, turned to something.
struct On {
    /// Where it was, and where it went.
    home: Camera,
    to: Camera,
    at: f64,
}

#[derive(Default)]
pub(super) struct Peek {
    on: Option<On>,
    /// What it was last turned to, or let be.
    had: Option<u64>,
    /// What is pointed at now, and since when.
    next: (Option<u64>, f64),
    /// When it last set off.
    at: f64,
}

fn same(a: &Camera, b: &Camera) -> bool {
    a.dir().distance(b.dir()) < 1e-2 && a.target.distance(b.target) < 1e-2 * b.dist && (a.dist - b.dist).abs() < 1e-2 * b.dist
}

impl Peek {
    /// The glide that began at `at` is one of these.
    pub fn brisk(&self, at: f64) -> bool {
        self.at == at
    }

    /// Where the view, now `cam` and on its way as `glide` says, is to go for what is pointed at;
    /// `aim` says how that is seen, from there and as near as the view it had.
    pub fn step(&mut self, ctx: &egui::Context, now: f64, key: Option<u64>, cam: &Camera, glide: Option<(Camera, Camera, f64)>, aim: impl FnOnce(&Camera, &Camera) -> Option<Camera>) -> Option<(Camera, Camera, f64)> {
        // Turned by hand since, or by something else, it stays as that has it.
        if self.on.as_ref().is_some_and(|o| glide.map_or_else(|| !same(cam, &o.to), |g| g.2 != o.at)) {
            self.on = None;
        }
        if self.next.0 != key {
            self.next = (key, now);
        }
        if key == self.had {
            return None;
        }
        let left = self.next.1 + REST - now;
        if key.is_some() && left > 0.0 {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(left));
            return None;
        }
        self.had = key;
        let home = self.on.take().map(|o| o.home);
        let to = if key.is_some() {
            let home = home.unwrap_or_else(|| glide.map_or(*cam, |g| g.1));
            let to = aim(cam, &home)?;
            self.on = Some(On { home, to, at: now });
            to
        } else {
            home?
        };
        self.at = now;
        ctx.request_repaint();
        Some((*cam, to, now))
    }
}

/// How near the view may go from one that is `home`.
pub(super) fn nearest(home: &Camera) -> f32 {
    (home.dist * NEAR).max(5.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_is_seen_from_its_side_and_a_face_is_looked_at() {
        let line = Sight::of(vec![Vec3::ZERO, Vec3::X * 10.0]).unwrap();
        assert_eq!(line.from, From::Across(Vec3::X));
        assert!(line.best(vec3(1.0, 0.05, 0.1).normalize(), 100.0, |_, _| false).x.abs() < 0.4);
        let flat = Sight::of(vec![Vec3::ZERO, Vec3::X * 10.0, vec3(10.0, 5.0, 0.0), Vec3::Y * 5.0]).unwrap();
        assert!(matches!(flat.from, From::Along(n) if n.z.abs() > 0.999));
        assert!(flat.best(vec3(1.0, 0.0, 0.1).normalize(), 100.0, |_, _| false).z > 0.85);
        // Well seen as it is, the view stays on its side.
        let now = vec3(0.2, -0.3, 1.0).normalize();
        assert_eq!(flat.best(now, 100.0, |_, _| false), now);
        // Not from where something is over it.
        assert!(flat.best(now, 100.0, |_, eye| eye.z > 0.0).z < 0.0);
    }

    #[test]
    fn the_view_goes_back_to_where_it_was() {
        let ctx = egui::Context::default();
        let (home, there) = (Camera::iso(), Camera { dist: 50.0, ..Camera::iso() });
        let mut p = Peek::default();
        let aim = |_: &Camera, _: &Camera| Some(there);
        // (It waits for the pointer to rest there.)
        assert!(p.step(&ctx, 1.0, Some(1), &home, None, aim).is_none());
        assert!(p.step(&ctx, 1.4, Some(1), &home, None, aim).is_none());
        let g = p.step(&ctx, 1.6, Some(1), &home, None, aim).unwrap();
        assert_eq!((g.0.dist, g.1.dist), (home.dist, 50.0));
        // On to another card, it still knows.
        assert!(p.step(&ctx, 1.7, Some(2), &home, Some(g), aim).is_none());
        let g = p.step(&ctx, 2.3, Some(2), &home, Some(g), aim).unwrap();
        assert_eq!(p.step(&ctx, 2.4, None, &home, Some(g), aim).unwrap().1.dist, home.dist);
        // Turned by hand meanwhile, it stays.
        p.step(&ctx, 3.0, Some(1), &home, None, aim);
        p.step(&ctx, 3.6, Some(1), &home, None, aim).unwrap();
        let by_hand = Camera { yaw: 1.0, ..there };
        assert!(p.step(&ctx, 5.0, Some(1), &by_hand, None, aim).is_none());
        assert!(p.step(&ctx, 5.1, None, &by_hand, None, aim).is_none());
    }
}
