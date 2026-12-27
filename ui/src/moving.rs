//! Where moving parts run into each other, and the way they go: worked out from the joints and the
//! shapes of a build, and drawn over the model on Motion and on the Motion page of Checks.
//!
//! The build says which two parts meet and over what part of the range (`motion::Collision`), not
//! where: that is found here, by posing the two as they first touch and cutting one with the other.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use egui::{Color32, Painter, Pos2, Stroke};
use glam::{Mat3, Quat, Vec3};
use ploceus_eval::motion::{Joint, JointKind};

use crate::real::{Build, Part};
use crate::simulation::sight::Solid;
use crate::slider::AMBER;
use crate::theme::alpha;

type Tri = [Vec3; 3];
/// How a part is turned and moved from where it is built.
pub type Pose = (&'static str, Quat, Vec3);

/// One stretch of a movement in which two parts are in each other.
#[derive(Clone, Debug)]
pub struct Hit {
    /// What is moved (as `Build::inputs` name it), and the two parts.
    pub joint: &'static str,
    pub mover: &'static str,
    pub other: &'static str,
    pub from: f32,
    pub to: f32,
    /// Where they first touch, coming from where they are built.
    pub start: f32,
    /// Where on the model. (None: their shapes do not say.)
    pub place: Option<Place>,
}

#[derive(Clone, Debug)]
pub struct Place {
    pub at: Vec3,
    /// Out from both of them there; zero where they meet head on.
    pub normal: Vec3,
    /// Where the one's surface cuts the other's.
    pub line: Vec<[Vec3; 2]>,
}

/// A point of a part whose way is drawn, as the part is built.
#[derive(Clone, Copy, Debug)]
pub struct Tracked {
    pub joint: &'static str,
    pub part: &'static str,
    pub at: Vec3,
}

/// What is found of a build.
#[derive(Default, Debug)]
pub struct Traces {
    /// In the order of `Build::collisions`.
    pub hits: Vec<Option<Hit>>,
    pub points: Vec<Tracked>,
    /// Each part as it is built, for what of a way it hides.
    bodies: Vec<(&'static str, Solid)>,
}

/// What is in front of a way: the parts that are not seen through, as they are placed now.
pub struct Front<'a> {
    bodies: Vec<(&'a Solid, Quat, Vec3)>,
    eye: Vec3,
    clip: Option<(Vec3, f32)>,
}

impl Front<'_> {
    /// Whether a place is behind or inside one of them.
    fn hides(&self, at: Vec3) -> bool {
        self.bodies.iter().any(|(s, q, t)| {
            // (Asked in the part's own frame, so nothing is built again as it moves.)
            let i = q.inverse();
            s.covers_cut(i * (at - *t), i * (self.eye - *t), 0.3, self.clip.map(|(n, d)| (i * n, d - n.dot(*t))))
        })
    }
}

impl Traces {
    /// `solid`: whether a part hides what is behind it.
    pub fn front(&self, b: &Build, vals: &HashMap<&str, f64>, eye: Vec3, clip: Option<(Vec3, f32)>, solid: impl Fn(&Part) -> bool) -> Front<'_> {
        let shown = |n: &str| b.part(n).is_some_and(&solid);
        let bodies = self.bodies.iter().filter(|x| shown(x.0)).map(|(n, s)| {
            let (q, t) = pose(b, n, vals);
            (s, q, t)
        });
        Front { bodies: bodies.collect(), eye, clip }
    }
}

fn v3(p: ploceus_geom::Vec3) -> Vec3 {
    Vec3::new(p.x as f32, p.y as f32, p.z as f32)
}

/// The joint a part moves with: its own, or that of the part that carries it.
fn joint_of<'a>(b: &'a Build, part: &str) -> Option<&'a Joint> {
    b.joints.iter().find(|j| j.part == part).or_else(|| b.joints.iter().find(|j| j.carries.iter().any(|c| c == part)))
}

/// Every joint's value, from those of what is moved by hand.
pub fn spread<'a>(b: &'a Build, given: HashMap<&'a str, f64>) -> HashMap<&'a str, f64> {
    ploceus_eval::drive::Moves { joints: &b.joints, cycles: &b.cycles }.spread(given)
}

/// How a part is posed with the joints at `vals`.
pub fn pose(b: &Build, part: &str, vals: &HashMap<&str, f64>) -> (Quat, Vec3) {
    let Some(j) = joint_of(b, part) else { return (Quat::IDENTITY, Vec3::ZERO) };
    let f = ploceus_eval::motion::world_pose(&b.joints, &j.part, vals);
    (Quat::from_mat3(&Mat3::from_cols(v3(f.x), v3(f.y), v3(f.z))).normalize(), v3(f.origin))
}

/// The parts that are not where they are built, with the joints at `vals`.
pub fn poses(b: &Build, vals: &HashMap<&str, f64>) -> Vec<Pose> {
    let all = b.parts.iter().filter(|p| joint_of(b, p.name).is_some()).map(|p| (p.name, pose(b, p.name, vals)));
    all.filter(|(_, (q, t))| !q.abs_diff_eq(Quat::IDENTITY, 1e-6) || t.length() >= 1e-6).map(|(n, (q, t))| (n, q, t)).collect()
}

/// The same with one thing moved, and the rest as built.
pub fn moved<'a>(b: &'a Build, joint: &'a str, v: f32) -> HashMap<&'a str, f64> {
    let mut given: HashMap<&str, f64> = b.inputs.iter().map(|i| (i.part.as_str(), 0.)).collect();
    given.insert(joint, v as f64);
    spread(b, given)
}

/// What is moved by hand for a part to move.
pub fn input_of<'a>(b: &'a Build, part: &str) -> Option<&'a ploceus_eval::drive::Input> {
    let own = joint_of(b, part)?;
    let mut j = own;
    // (One on another's joint moves with that, where it is not moved itself.)
    for _ in 0..b.joints.len() {
        if let Some(i) = b.inputs.iter().find(|i| i.part == j.part || i.moves.contains(&j.part)) {
            return Some(i);
        }
        j = b.joints.iter().find(|x| Some(&x.part) == j.parent.as_ref())?;
    }
    None
}

/// How far an input goes. (What turns round and round: once.)
pub fn range(i: &ploceus_eval::drive::Input) -> (f32, f32) {
    let (a, b) = (i.range.0 as f32, i.range.1 as f32);
    if i.endless { (0., 360.) } else { (a.min(b), a.max(b)) }
}

/// Where in its range it is built.
pub fn rest(i: &ploceus_eval::drive::Input) -> f32 {
    let (lo, hi) = range(i);
    0f32.clamp(lo, hi)
}

// ---------------------------------------------------------------- where they meet

/// Where two triangles cut each other.
fn cut(a: &Tri, b: &Tri) -> Option<[Vec3; 2]> {
    let mut ends: [Vec3; 2] = [Vec3::ZERO; 2];
    let mut n = 0;
    for (edges, face) in [(a, b), (b, a)] {
        let [p, q, r] = *face;
        let (e1, e2) = (q - p, r - p);
        for i in 0..3 {
            let (o, d) = (edges[i], edges[(i + 1) % 3] - edges[i]);
            let h = d.cross(e2);
            let det = e1.dot(h);
            if det.abs() < 1e-9 {
                continue;
            }
            let s = o - p;
            let u = s.dot(h) / det;
            let k = s.cross(e1);
            let (v, t) = (d.dot(k) / det, e2.dot(k) / det);
            if u < 0. || v < 0. || u + v > 1. || !(0. ..=1.).contains(&t) {
                continue;
            }
            let at = o + d * t;
            if n == 0 {
                (ends[0], n) = (at, 1);
            } else if at.distance_squared(ends[0]) > ends[1].distance_squared(ends[0]) || n == 1 {
                (ends[1], n) = (at, 2);
            }
        }
    }
    (n == 2 && ends[0].distance_squared(ends[1]) > 1e-8).then_some(ends)
}

fn bounds(t: &Tri) -> (Vec3, Vec3) {
    (t[0].min(t[1]).min(t[2]), t[0].max(t[1]).max(t[2]))
}

/// All the cuts of one surface with another, with the way out of both there.
fn cuts(a: &[Tri], b: &[Tri]) -> Vec<([Vec3; 2], Vec3)> {
    let whole = |x: &[Tri]| x.iter().map(bounds).fold((Vec3::INFINITY, Vec3::NEG_INFINITY), |(l, h), (a, b)| (l.min(a), h.max(b)));
    let ((al, ah), (bl, bh)) = (whole(a), whole(b));
    let (lo, hi) = (al.max(bl), ah.min(bh));
    let near = |x: &[Tri]| {
        let mut own: Vec<(Vec3, Vec3, Tri)> = x.iter().map(|t| (bounds(t), *t)).filter(|((l, h), _)| l.cmple(hi).all() && h.cmpge(lo).all()).map(|((l, h), t)| (l, h, t)).collect();
        own.sort_by(|x, y| x.0.x.total_cmp(&y.0.x));
        own
    };
    let (a, b) = (near(a), near(b));
    let out = |t: &Tri| (t[1] - t[0]).cross(t[2] - t[0]).normalize_or_zero();
    let mut found = vec![];
    // (Both in order along x: those of `b` still open are the ones to try.)
    let (mut open, mut next) = (Vec::<usize>::new(), 0);
    for (l, h, t) in &a {
        while next < b.len() && b[next].0.x <= h.x {
            open.push(next);
            next += 1;
        }
        open.retain(|&k| b[k].1.x >= l.x);
        for &k in &open {
            let (bl, bh, u) = &b[k];
            if bl.cmple(*h).all() && bh.cmpge(*l).all() && let Some(c) = cut(t, u) {
                found.push((c, out(t) + out(u)));
            }
        }
    }
    found
}

/// The parts that move as one with it.
fn body<'a>(b: &'a Build, part: &str) -> Vec<&'a Part> {
    let own = b.part(part);
    let carried = b.joints.iter().filter(|j| j.part == part).flat_map(|j| &j.carries).filter_map(|c| b.part(c));
    own.into_iter().chain(carried).collect()
}

fn placed(parts: &[&Part], b: &Build, vals: &HashMap<&str, f64>) -> Vec<Tri> {
    parts.iter().flat_map(|p| {
        let (q, t) = pose(b, p.name, vals);
        p.tris.iter().map(move |x| x.map(|v| q * v + t))
    }).collect()
}

/// Where two parts meet, with what is moved at `start` and a little past that toward `end`.
/// `free`: where they do not yet: what touches there as well (a pin in its hole) is no hit.
fn meeting(b: &Build, joint: &str, two: [&str; 2], start: f32, end: f32, free: Option<f32>) -> Option<Place> {
    let [x, y] = two.map(|n| body(b, n));
    let at = |v: f32| {
        let vals = moved(b, joint, v);
        cuts(&placed(&x, b, &vals), &placed(&y, b, &vals))
    };
    let mid = |c: &[Vec3; 2]| (c[0] + c[1]) / 2.;
    let before: Vec<Vec3> = free.map(|v| at(v).iter().map(|c| mid(&c.0)).collect()).unwrap_or_default();
    // (The build has the first touch to a hair: these shapes are coarser than its own.)
    for k in [0., 0.002, 0.005, 0.01, 0.02, 0.04, 0.08, 0.16, 0.32, 0.64, 1.] {
        let mut all = at(start + (end - start) * k);
        all.retain(|c| !before.iter().any(|p| p.distance(mid(&c.0)) < 0.25));
        let long: f32 = all.iter().map(|c| c.0[0].distance(c.0[1])).sum();
        if long < 1e-3 {
            continue;
        }
        let weighed = |f: &dyn Fn(&([Vec3; 2], Vec3)) -> Vec3| all.iter().map(|c| f(c) * c.0[0].distance(c.0[1])).sum::<Vec3>() / long;
        let middle = weighed(&|c| mid(&c.0));
        let on = |[p, q]: [Vec3; 2]| p.lerp(q, ((middle - p).dot(q - p) / (q - p).length_squared().max(1e-12)).clamp(0., 1.));
        let at = all.iter().map(|c| on(c.0)).min_by(|p, q| p.distance_squared(middle).total_cmp(&q.distance_squared(middle)))?;
        let normal = weighed(&|c| c.1);
        return Some(Place { at, normal: if normal.length() > 0.5 { normal.normalize() } else { Vec3::ZERO }, line: all.into_iter().map(|c| c.0).collect() });
    }
    None
}

/// The build looks along a movement in steps, and finds where one runs into something to a hair only
/// coming from the low end of its range. From the other end that is a step off: found here, or a stop
/// put just short of it would still touch.
pub fn sharpen(b: &mut Build) {
    let better: Vec<Option<f64>> = b.collisions.iter().map(|c| {
        let i = b.inputs.iter().find(|i| i.part == c.joint)?;
        let ((lo, hi), rest) = (range(i), rest(i));
        let (from, to) = (c.from as f32, c.to as f32);
        if i.endless || from > to || to >= rest - 1e-3 {
            return None;
        }
        let (other, moving) = crate::assembly::who_hits(&c.other);
        let [x, y] = [b.part(moving.unwrap_or(&c.joint))?.name, b.part(other)?.name].map(|n| body(b, n));
        let at = |v: f32| {
            let vals = moved(b, &i.part, v);
            cuts(&placed(&x, b, &vals), &placed(&y, b, &vals))
        };
        let mid = |c: &[Vec3; 2]| (c[0] + c[1]) / 2.;
        let free = (to + (hi - lo) / 30.).min(rest);
        let before: Vec<Vec3> = at(free).iter().map(|c| mid(&c.0)).collect();
        let touch = |v: f32| at(v).iter().any(|c| !before.iter().any(|p| p.distance(mid(&c.0)) < 0.25));
        let (mut hit, mut clear) = (to, free);
        if !touch(hit) {
            return None;
        }
        for _ in 0..12 {
            let v = (hit + clear) / 2.;
            if touch(v) { hit = v } else { clear = v }
        }
        Some(hit as f64)
    }).collect();
    for (c, to) in b.collisions.iter_mut().zip(better) {
        c.to = to.unwrap_or(c.to);
    }
}

/// One of the build's collisions, as its two parts and where they meet.
fn hit(b: &Build, c: &ploceus_eval::motion::Collision) -> Option<Hit> {
    let i = b.inputs.iter().find(|i| i.part == c.joint).or_else(|| input_of(b, &c.joint))?;
    let (other, moving) = crate::assembly::who_hits(&c.other);
    let (mover, other) = (b.part(moving.unwrap_or(&c.joint))?.name, b.part(other)?.name);
    let (from, to) = (c.from.min(c.to) as f32, c.from.max(c.to) as f32);
    let (lo, hi) = range(i);
    let rest = rest(i);
    let built = from <= rest + 1e-3 && rest <= to + 1e-3;
    let (start, end) = if built { (rest, if to - rest > rest - from { to } else { from }) } else if from > rest { (from, to) } else { (to, from) };
    let step = (hi - lo).abs() * 0.01;
    let free = (!built).then(|| start - step * (end - start).signum());
    let joint = crate::real::intern(&i.part);
    Some(Hit { joint, mover, other, from, to, start, place: meeting(b, joint, [mover, other], start, if end == start { start + step } else { end }, free) })
}

// ---------------------------------------------------------------- the way a part goes

/// The point of a part that is out furthest from what it turns about, or furthest along its slide:
/// the middle of the edge or face that is.
fn furthest(p: &Part, j: &Joint) -> Vec3 {
    let (o, axis) = (v3(j.point), v3(j.axis).normalize_or(Vec3::Z));
    let all = || p.tris.iter().flatten().copied();
    let off = |v: Vec3| (v - o) - axis * (v - o).dot(axis);
    // (The end it goes toward.)
    let way = if j.range.0.abs() > j.range.1.abs() { -axis } else { axis };
    let far = |v: Vec3| if j.kind == JointKind::Slide { v.dot(way) } else { off(v).length() };
    let Some(tip) = all().max_by(|x, y| far(*x).total_cmp(&far(*y))) else { return o };
    let near = 0.02 * (p.hi - p.lo).length();
    let with = |v: Vec3| if j.kind == JointKind::Slide { far(tip) - far(v) < near } else { off(v).distance(off(tip)) < near };
    let (lo, hi) = all().filter(|v| with(*v)).fold((Vec3::INFINITY, Vec3::NEG_INFINITY), |(l, h), v| (l.min(v), h.max(v)));
    (lo + hi) / 2.
}

/// The points to follow: of what runs into something, where it does; else its furthest. Of what is
/// moved with it, those that do more than turn in place, or run into something.
fn points(b: &Build, hits: &[Option<Hit>]) -> Vec<Tracked> {
    const MOST: usize = 6;
    let mut out = vec![];
    for i in &b.inputs {
        let joint = crate::real::intern(&i.part);
        let mut own = vec![];
        for name in std::iter::once(&i.part).chain(&i.moves) {
            let (Some(p), Some(j)) = (b.part(name), b.joints.iter().find(|j| j.part == *name)) else { continue };
            let met = hits.iter().flatten().filter(|h| h.joint == joint && h.mover == p.name && h.place.is_some());
            let first = met.min_by(|x, y| (x.start - rest(i)).abs().total_cmp(&(y.start - rest(i)).abs()));
            // (Not what only rides on another that is followed.)
            let rides = j.parent.as_ref().is_some_and(|p| own.iter().any(|t: &Tracked| t.part == p));
            let swings = (j.parent.is_some() || j.kind == JointKind::Slide) && !(rides && *name != i.part);
            let far = furthest(p, j);
            let out = |v: Vec3| (v - v3(j.point)).reject_from_normalized(v3(j.axis).normalize_or(Vec3::Z)).length();
            let at = first.and_then(|h| Some((h, h.place.as_ref()?))).map(|(h, place)| {
                // (As it is built: from where it is when it hits.)
                let (q, t) = pose(b, p.name, &moved(b, joint, h.start));
                q.inverse() * (place.at - t)
            });
            let at = match at {
                // (Close to its hinge it hardly moves: its far end says more of the way it goes.)
                Some(at) if j.kind == JointKind::Slide || out(at) > 0.3 * out(far) => at,
                Some(_) => far,
                None if *name == i.part || swings => far,
                None => continue,
            };
            own.push(Tracked { joint, part: p.name, at });
        }
        own.truncate(MOST);
        out.extend(own);
    }
    out
}

/// The way of a point as what moves it goes through its range, the others at `given`: (value, place).
pub fn way(b: &Build, of: &Tracked, given: &HashMap<&'static str, f64>) -> Vec<(f32, Vec3)> {
    const STEPS: usize = 72;
    let Some(i) = b.inputs.iter().find(|i| i.part == of.joint) else { return vec![] };
    let (lo, hi) = range(i);
    let at = |k: usize| {
        let v = lo + (hi - lo) * k as f32 / STEPS as f32;
        let mut given: HashMap<&str, f64> = given.iter().map(|(k, v)| (*k, *v)).collect();
        given.insert(of.joint, v as f64);
        let (q, t) = pose(b, of.part, &spread(b, given));
        (v, q * of.at + t)
    };
    let mut all: Vec<_> = (0..=STEPS).map(at).collect();
    if i.endless {
        // (What turns slower than what moves it is not back after one turn of that.)
        let first = all[0].1;
        let step = |all: &[(f32, Vec3)]| 1.2 * all.windows(2).map(|w| w[0].1.distance(w[1].1)).fold(0., f32::max);
        while all.len() <= 4 * STEPS && all.last().is_some_and(|l| l.1.distance(first) > step(&all).max(1e-3)) {
            all.push(at(all.len()));
        }
        let last = all.last().unwrap().0;
        all.push((last, first));
    }
    all
}

pub fn traces(b: &Build) -> Traces {
    let hits: Vec<_> = b.collisions.iter().map(|c| hit(b, c)).collect();
    let points = points(b, &hits);
    let bodies = if points.is_empty() { vec![] } else { b.parts.iter().map(|p| (p.name, Solid::new(p.tris.clone(), None))).collect() };
    Traces { hits, points, bodies }
}

/// What is found of a build: worked out once, beside the interface. (None: not there yet.)
pub fn traced(b: &Arc<Build>, ctx: &egui::Context) -> Option<Arc<Traces>> {
    type Kept = Vec<(String, Option<Arc<Traces>>)>;
    static KEPT: Mutex<Kept> = Mutex::new(vec![]);
    let key = format!("{} {} {} {}", b.revision, b.partial, b.inputs.len(), b.collisions.len());
    let mut kept = KEPT.lock().unwrap();
    if let Some(k) = kept.iter().find(|k| k.0 == key) {
        return k.1.clone();
    }
    if kept.len() > 12 {
        kept.remove(0);
    }
    kept.push((key.clone(), None));
    let (b, ctx) = (b.clone(), ctx.clone());
    std::thread::spawn(move || {
        let found = Arc::new(traces(&b));
        if let Some(k) = KEPT.lock().unwrap().iter_mut().find(|k| k.0 == key) {
            k.1 = Some(found);
        }
        ctx.request_repaint();
    });
    None
}

// ---------------------------------------------------------------- drawn

/// A dot every so far along a line on the screen, and at both its ends, each with where it is on
/// the model.
fn dotted(line: &[(Pos2, Vec3)], apart: f32) -> Vec<(Pos2, Vec3)> {
    let long: f32 = line.windows(2).map(|w| w[0].0.distance(w[1].0)).sum();
    let Some(first) = line.first().filter(|_| long > 0.5) else { return vec![] };
    let step = long / (long / apart).round().max(1.);
    let (mut all, mut gone, mut next) = (vec![*first], 0., step);
    for w in line.windows(2) {
        let d = w[0].0.distance(w[1].0);
        while d > 0. && next <= gone + d + 1e-2 {
            let k = ((next - gone) / d).min(1.);
            all.push((w[0].0.lerp(w[1].0, k), w[0].1.lerp(w[1].1, k)));
            next += step;
        }
        gone += d;
    }
    all
}

/// (Dotted: a way to go, not a part or an edge of one. Each has a dark rim, to be seen on white too.
/// Behind or inside a part they are only a shade on it.)
fn dots(p: &Painter, line: &[(Pos2, Vec3)], r: f32, ink: Color32, front: &Front<'_>, k: f32) {
    let all: Vec<(Pos2, f32)> = dotted(line, 7.5).into_iter().map(|(at, v)| (at, if front.hides(v) { SHADED } else { 1. })).collect();
    for (r, ink) in [(r + 1., Color32::from_black_alpha(130)), (r, ink)] {
        p.extend(all.iter().map(|(at, on)| egui::Shape::circle_filled(*at, r, alpha(ink, k * on))));
    }
}

/// How much of a way shows through what is in front of it.
const SHADED: f32 = 0.42;

/// The way of a point, amber where it runs into something (`clashes`: from and to), with a dot
/// where it is at `now`.
pub fn draw_way(p: &Painter, project: &dyn Fn(Vec3) -> Option<Pos2>, way: &[(f32, Vec3)], clashes: &[(f32, f32)], now: Option<Vec3>, front: &Front<'_>, k: f32) {
    if k <= 0. {
        return;
    }
    let within = |v: f32| clashes.iter().any(|(a, b)| v >= a - 1e-3 && v <= b + 1e-3);
    // (Cut at the very ends of a clash, not at the nearest step.)
    let mut all: Vec<(f32, Vec3)> = way.to_vec();
    for v in clashes.iter().flat_map(|(a, b)| [*a, *b]) {
        if let Some(n) = way.windows(2).position(|w| w[0].0 < v && v < w[1].0) {
            let (a, b) = (way[n], way[n + 1]);
            all.push((v, a.1.lerp(b.1, (v - a.0) / (b.0 - a.0))));
        }
    }
    all.sort_by(|a, b| a.0.total_cmp(&b.0));
    for amber in [false, true] {
        let (r, ink) = if amber { (2.25, AMBER) } else { (1.75, Color32::WHITE) };
        let mut run: Vec<(Pos2, Vec3)> = vec![];
        for w in all.windows(2) {
            let on = within((w[0].0 + w[1].0) / 2.) == amber;
            match (project(w[0].1), project(w[1].1)) {
                (Some(a), Some(b)) if on => {
                    if run.is_empty() {
                        run.push((a, w[0].1));
                    }
                    run.push((b, w[1].1));
                }
                _ => {
                    dots(p, &run, r, ink, front, k);
                    run.clear();
                }
            }
        }
        dots(p, &run, r, ink, front, k);
    }
    if let Some((v, at)) = now.and_then(|v| Some((v, project(v)?))) {
        let k = if front.hides(v) { k * 0.5 } else { k };
        p.circle(at, 4., alpha(Color32::WHITE, k), Stroke::new(1.5, Color32::from_black_alpha((140. * k) as u8)));
    }
}

/// Where two parts cut each other: the line of it.
pub fn draw_line(p: &Painter, project: &dyn Fn(Vec3) -> Option<Pos2>, place: &Place, k: f32) {
    let ends: Vec<[Pos2; 2]> = place.line.iter().filter_map(|[a, b]| Some([project(*a)?, project(*b)?])).collect();
    for (wide, ink) in [(6.5, Color32::from_black_alpha((110. * k) as u8)), (3.5, alpha(AMBER, k))] {
        for e in &ends {
            p.line_segment(*e, Stroke::new(wide, ink));
        }
    }
}

/// What runs into what, beside the place it does.
pub fn draw_name(p: &Painter, t: &crate::theme::Theme, at: Pos2, text: &str, k: f32) {
    let g = p.layout_no_wrap(text.into(), crate::theme::sans(13., 600), alpha(t.text, k));
    let size = g.size() + egui::vec2(24., 12.);
    // (Up and to the right, or to the left where there is no room.)
    let way = if at.x + 44. + size.x < p.clip_rect().right() - 8. { 1. } else { -1. };
    let end = at + egui::vec2(34. * way, -44.);
    let r = egui::Rect::from_center_size(end + egui::vec2(size.x / 2. * way, 0.), size);
    p.line_segment([at, end], Stroke::new(3., Color32::from_black_alpha((60. * k) as u8)));
    p.line_segment([at, end], Stroke::new(1.25, alpha(if t.dark { t.text } else { t.surface }, k)));
    p.circle(at, 5., alpha(AMBER, k), Stroke::new(2., Color32::from_white_alpha((255. * k) as u8)));
    let soft: Vec<_> = t.shadow_sm().into_iter().map(|s| egui::Shadow { color: alpha(s.color, k), ..s }).collect();
    crate::widgets::shadows(p, r, crate::widgets::cr(size.y / 2.), &soft);
    p.rect(r, size.y / 2., alpha(t.raised, k), Stroke::new(1., alpha(t.line2, k)), egui::StrokeKind::Inside);
    p.galley(r.center() - g.size() / 2., g, alpha(t.text, k));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn build(src: &str) -> Build {
        crate::real::build(src, std::path::Path::new("design.weave"))
    }

    /// A door that swings into a wall, a drawer that runs into a stop, and a wheel that is free.
    const CASE: &str = "design d \"d\"
part wall material PLA { w = box(120, 6, h: 80) at {x: 0, y: 40, z: 0} }
part stop_ material PLA { s = box(20, 6, h: 20) at {x: 60, y: -40, z: 0} }
part door material PLA { d = box(4, 60, h: 60) at {x: -20, y: 6, z: 10} }
part drawer material PLA { d = box(20, 30, h: 20) at {x: 60, y: 10, z: 0} }
part wheel material PLA { c = cylinder(d: 20, h: 6) at {x: 200, y: 0, z: 0} }
assembly {
  door hinge +z at {x: -20, y: 36, z: 10} range [-90, 0]
  drawer slide -y range [0, 50]
  wheel hinge +z at {x: 200, y: 0, z: 0} continuous
}
";

    #[test]
    fn dots_are_even_and_end_where_the_line_does() {
        let line = [Pos2::ZERO, Pos2::new(10., 0.), Pos2::new(10., 20.)].map(|p| (p, Vec3::new(p.x, 0., p.y)));
        let all = dotted(&line, 7.5);
        assert_eq!(all.len(), 5);
        for (n, at) in [(1, Pos2::new(7.5, 0.)), (2, Pos2::new(10., 5.)), (4, Pos2::new(10., 20.))] {
            assert!(all[n].0.distance(at) < 0.1 && all[n].1.distance(Vec3::new(at.x, 0., at.y)) < 0.1, "{all:?}");
        }
        assert!(dotted(&line[..1], 7.5).is_empty());
    }

    /// A way is shaded behind a part, wherever that part has been moved to, and not where it is cut
    /// away or seen through.
    #[test]
    fn a_way_is_hidden_by_what_is_in_front_of_it() {
        let b = build(CASE);
        let t = traces(&b);
        let slab = b.part("drawer").unwrap();
        let (lo, hi) = slab.tris.iter().flatten().fold((Vec3::MAX, Vec3::MIN), |(a, c), v| (a.min(*v), c.max(*v)));
        let (mid, up) = ((lo + hi) / 2., Vec3::Z * 500.);
        let under = Vec3::new(mid.x, mid.y, lo.z - 1.);
        let hides = |at: Vec3, v: f32, clip, solid: bool| t.front(&b, &moved(&b, "drawer", v), at + up, clip, |p| p.name == "drawer" && solid).hides(at);
        assert!(hides(under, 0., None, true));
        assert!(!hides(under, 0., None, false));
        assert!(!hides(Vec3::new(mid.x, mid.y, hi.z + 1.), 0., None, true));
        // (All of it above this height is gone.)
        assert!(!hides(under, 0., Some((Vec3::Z, lo.z - 0.5)), true));
        let (q, off) = pose(&b, "drawer", &moved(&b, "drawer", 30.));
        assert!(hides(q * under + off, 30., None, true) && off.length() > 29.);
        assert!(!hides(Vec3::new(mid.x, hi.y + 1., lo.z - 1.), 0., None, true));
    }

    #[test]
    fn a_hit_is_where_the_two_first_touch() {
        let b = build(CASE);
        assert_eq!(b.errors, 0, "{:?}", b.diags.iter().map(|d| &d.message).collect::<Vec<_>>());
        let t = traces(&b);
        let of = |n: &str| t.hits.iter().flatten().find(|h| h.joint == n).unwrap_or_else(|| panic!("no {n}: {:?}", b.collisions));
        // The drawer's front is at y -5 and the stop's face at y -37: 32 mm on, at the height they share.
        let d = of("drawer");
        assert!((d.start - 32.).abs() < 0.2 && (d.mover, d.other) == ("drawer", "stop_"), "{d:?}");
        let at = d.place.as_ref().unwrap().at;
        assert!((at.y + 37.).abs() < 0.3 && (at.x - 60.).abs() < 10.1 && (0. ..=20.).contains(&at.z), "{at}");
        // The door meets the wall's front face, y 37, along its own height.
        let d = of("door");
        let place = d.place.as_ref().unwrap();
        assert!((place.at.y - 37.).abs() < 0.3 && (10. ..=70.).contains(&place.at.z), "{place:?}");
        // (Where it does by the sum: its corner is 2 mm off its axis, 1 mm from the wall.)
        assert!((d.start + 30.).abs() < 0.8, "{d:?}");
        assert!(t.hits.iter().flatten().all(|h| h.joint != "wheel"));
    }

    #[test]
    fn the_way_goes_through_the_hit() {
        let b = build(CASE);
        let t = traces(&b);
        let of = |n: &str| *t.points.iter().find(|p| p.joint == n).unwrap();
        for h in t.hits.iter().flatten() {
            let vals = moved(&b, h.joint, h.start);
            let (q, m) = pose(&b, h.mover, &vals);
            // (The door hits right at its hinge: what is followed is its far end.)
            let off = (q * of(h.joint).at + m).distance(h.place.as_ref().unwrap().at);
            assert_eq!(off < 1e-2, h.joint == "drawer", "{off} {h:?}");
        }
        // A slide goes straight, as far as its range; a wheel comes back to where it was.
        let line = way(&b, &of("drawer"), &HashMap::new());
        assert!((line[0].1 - line.last().unwrap().1 - Vec3::new(0., 50., 0.)).length() < 1e-2);
        let round = way(&b, &of("wheel"), &HashMap::new());
        assert!(round[0].1.distance(round.last().unwrap().1) < 1e-2);
        assert!((round[0].1.truncate().distance(glam::Vec2::new(200., 0.)) - 10.).abs() < 0.2, "{}", round[0].1);
    }
}
