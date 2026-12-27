//! What a part's page has only for how it stands: each push, tilt and slope asked of it to pick
//! from, with the model tried at that in the view; the edge it tips over and how near its balance
//! point is to that, what to do about it, and what all that assumes.
use super::answers::{self, figures, lower};
use super::panel::*;
use super::tested::{self, How, Pick, Row, Tested};
use super::vibration::{self, List, Shown};
use super::*;
use crate::moving;
use crate::theme::alpha;
use glam::{Quat, Vec2};
use sight::Solid;
use std::sync::{Arc, OnceLock};

pub(super) const WHERE: &str = "Where it tips";
pub(super) const STOPS: &str = "Where it stops";
pub(super) const GIVES: &str = "Where it gives way";

const G: f32 = 9.80665;
/// What is this near the floor stands on it, mm. (As the build has it.)
const ON_FLOOR: f32 = 0.05;

/// What stands there, as it is modelled or posed.
#[derive(Clone, Debug)]
pub(super) struct Stand {
    pub parts: Vec<&'static str>,
    /// Where each of them is moved to first, by its joint.
    at: Vec<(Quat, Vec3)>,
    grams: f32,
    /// Its balance point: the middle of its weight.
    pub middle: Vec3,
    floor: f32,
    top: f32,
    /// Round what touches the floor, the way round that goes left.
    foot: Vec<Vec2>,
    /// The room it takes, seen from above.
    plan: [Vec2; 2],
}

/// What is asked of it.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Ask {
    /// N, from how high up, mm.
    Push(f32, f32),
    /// Degrees.
    Tilt(f32),
    Slope(f32),
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum End {
    Stays,
    Slides,
    Rolls,
    Tips,
}

/// One of those tried: what it takes for it to go, and which way.
#[derive(Clone, Debug)]
pub(super) struct Try {
    pub stand: Stand,
    pub ask: Ask,
    /// The way it tips first, level, and how far the foot reaches past the balance point there.
    pub way: Vec2,
    pub reach: f32,
    /// How much it takes for it to tip, and to slide or roll: in N, or degrees.
    pub tips: f32,
    pub slides: f32,
    /// What it does when it goes before it tips.
    first: End,
    /// How it ends at what is asked, as the build has it.
    pub end: End,
    /// It is pushed one way only.
    one_way: bool,
    /// How far its side is from under its balance point where a push meets it.
    out: f32,
    /// A load of the design's is on it, or it stands otherwise than its shape alone says.
    loaded: bool,
}

fn cross(o: Vec2, a: Vec2, b: Vec2) -> f32 {
    (a - o).perp_dot(b - o)
}

fn round(mut pts: Vec<Vec2>) -> Vec<Vec2> {
    if pts.len() < 3 {
        return pts;
    }
    pts.sort_by(|a, b| a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y)));
    let half = |all: &mut dyn Iterator<Item = Vec2>| {
        let mut out: Vec<Vec2> = vec![];
        for p in all {
            while out.len() >= 2 && cross(out[out.len() - 2], out[out.len() - 1], p) <= 1e-6 {
                out.pop();
            }
            out.push(p);
        }
        out.pop();
        out
    };
    let mut out = half(&mut pts.iter().copied());
    out.extend(half(&mut pts.iter().rev().copied()));
    out
}

impl Stand {
    fn new(b: &Build, parts: Vec<&'static str>, vals: &HashMap<&str, f64>) -> Option<Stand> {
        let at: Vec<_> = parts.iter().map(|p| if vals.is_empty() { (Quat::IDENTITY, Vec3::ZERO) } else { moving::pose(b, p, vals) }).collect();
        let (mut grams, mut sum, mut lo, mut hi) = (0., Vec3::ZERO, Vec3::INFINITY, Vec3::NEG_INFINITY);
        for (name, (q, t)) in parts.iter().zip(&at) {
            let p = b.part(name)?;
            let (g, c) = p.weighs?;
            grams += g as f32;
            sum += (*q * c + *t) * g as f32;
            for v in p.tris.iter().flatten() {
                let v = *q * *v + *t;
                (lo, hi) = (lo.min(v), hi.max(v));
            }
        }
        let (floor, top) = (lo.z, hi.z);
        if !floor.is_finite() || grams <= 0. {
            return None;
        }
        let on = |(p, (q, t)): (&&str, &(Quat, Vec3))| b.part(p).into_iter().flat_map(|p| p.tris.iter().flatten()).map(|v| *q * *v + *t).filter(|v| v.z < floor + ON_FLOOR).map(|v| v.truncate()).collect::<Vec<_>>();
        let mut pts: Vec<Vec2> = parts.iter().zip(&at).flat_map(on).collect();
        pts.dedup();
        Some(Stand { foot: round(pts), parts, at, grams, middle: sum / grams, floor, top, plan: [lo.truncate(), hi.truncate()] })
    }
    fn weight(&self) -> f32 {
        self.grams * 1e-3 * G
    }
    fn high(&self) -> f32 {
        (self.middle.z - self.floor).max(1e-3)
    }
    /// How far the foot goes past a point that way.
    fn past(&self, from: Vec2, way: Vec2) -> f32 {
        self.foot.iter().map(|p| (*p - from).dot(way)).fold(f32::NEG_INFINITY, f32::max)
    }
    fn reach(&self, way: Vec2) -> f32 {
        self.past(self.middle.truncate(), way)
    }
    /// How far its side is behind its balance point, that high up.
    fn side(&self, b: &Build, way: Vec2, up: f32) -> f32 {
        let (o, d) = ((self.middle.truncate() - way * 1e4).extend(self.floor + up), way.extend(0.));
        let near = |down: f32| {
            let o = o - Vec3::Z * down;
            let tris = self.parts.iter().zip(&self.at).filter_map(|(p, at)| Some((b.part(p)?, at))).flat_map(|(p, (q, t))| p.tris.iter().map(move |x| x.map(|v| *q * v + *t)));
            tris.filter_map(|x| intersection(x, o, d, None)).map(|h| h.0).min_by(f32::total_cmp)
        };
        // (At its very top it would go over it.)
        let tall = self.top - self.floor;
        near(0.).or_else(|| near(0.02 * tall)).map_or_else(|| self.reach(-way), |far| 1e4 - far)
    }
    /// It stands on more than a point or a line.
    fn flat(&self) -> bool {
        self.foot.len() > 2
    }
    /// The edge of the foot nearest to under the balance point: square to it, and how far.
    fn nearest(&self) -> (Vec2, f32) {
        let c = self.middle.truncate();
        let n = self.foot.len();
        let of = |i: usize| {
            let (a, b) = (self.foot[i], self.foot[(i + 1) % n]);
            let out = -(b - a).perp().normalize_or_zero();
            (out, (a - c).dot(out))
        };
        self.seen((0..n).map(of).filter(|e| e.0 != Vec2::ZERO).collect())
    }
    /// The same of a few ways round, for a push or a slope that comes from any side.
    fn easiest(&self) -> (Vec2, f32) {
        self.seen(ways().map(|w| (w, self.reach(w))).collect())
    }
    /// The nearest edge; of several as near, one that is in sight from where the view starts.
    fn seen(&self, all: Vec<(Vec2, f32)>) -> (Vec2, f32) {
        let least = all.iter().map(|e| e.1).fold(f32::INFINITY, f32::min);
        // (Round, it goes to the side of the view, where its tilt shows best.)
        let to = if self.even() { Vec2::new(-1., -1.) } else { Vec2::new(0.2, -1.) };
        all.into_iter().filter(|e| e.1 <= least + 0.02 * least.abs()).max_by(|a, b| a.0.dot(to).total_cmp(&b.0.dot(to))).unwrap_or((Vec2::X, 0.))
    }
    /// As far that way as it is from edge to edge.
    fn across(&self, way: Vec2) -> f32 {
        self.past(Vec2::ZERO, way) + self.past(Vec2::ZERO, -way)
    }
    /// It is as near to its edge all round.
    fn even(&self) -> bool {
        let all: Vec<f32> = ways().map(|w| self.reach(w)).collect();
        let (lo, hi) = all.iter().fold((f32::INFINITY, 0f32), |(l, h), v| (l.min(*v), h.max(*v)));
        self.flat() && lo > 0.97 * hi
    }
    /// The two ends of the line it turns about, tipping that way.
    fn edge(&self, way: Vec2) -> [Vec3; 2] {
        let far = self.past(Vec2::ZERO, way);
        let side = way.perp();
        let near = |within: f32| self.foot.iter().filter(move |p| p.dot(way) > far - within).map(move |p| p.dot(side)).fold((f32::INFINITY, f32::NEG_INFINITY), |(l, h), v| (l.min(v), h.max(v)));
        let (mut lo, mut hi) = near(0.05);
        // (A round foot has it at a point only.)
        let some = 0.16 * self.across(side).max(0.2 * (self.top - self.floor));
        if hi - lo < 2. * some {
            let mid = (lo + hi) / 2.;
            (lo, hi) = (mid - some, mid + some);
        }
        [lo, hi].map(|s| (way * far + side * s).extend(self.floor))
    }
}

/// Every way round that the build tries.
fn ways() -> impl Iterator<Item = Vec2> {
    (0..16).map(|k| Vec2::from_angle(std::f32::consts::TAU * k as f32 / 16.))
}

fn toward(text: &str) -> Option<Vec2> {
    let (sign, axis) = text.trim().split_at_checked(1)?;
    let to = match axis {
        "x" => Vec2::X,
        "y" => Vec2::Y,
        _ => return None,
    };
    Some(if sign == "-" { -to } else { to })
}

/// The front is where y is least, as elsewhere in the app.
pub(super) fn side(way: Vec2) -> &'static str {
    match way {
        w if w.x.abs() > w.y.abs() => if w.x > 0. { "right" } else { "left" },
        w => if w.y > 0. { "back" } else { "front" },
    }
}

/// The figure after some words of the build's, where it is in the unit that goes with it.
fn said(detail: &str, after: &str, unit: &str) -> Option<f32> {
    let mut w = detail.split_once(after)?.1.split([' ', ';', ',', ')', ':']);
    let n = w.next()?.parse().ok()?;
    (w.next()? == unit).then_some(n)
}

/// The joints a check's `pose:` puts somewhere, and where: `"arm=90, lid=max"`.
fn jointed(text: &str) -> impl Iterator<Item = (&str, &str)> {
    let pose = tested::argument(text, "pose").unwrap_or_default().trim_matches('"');
    pose.split(',').filter_map(|x| x.split_once('=')).map(|(j, v)| (j.trim(), v.trim()))
}

/// Where that puts every joint. (None: it cannot be told.)
pub(super) fn posed<'a>(b: &'a Build, text: &str) -> Option<HashMap<&'a str, f64>> {
    let mut vals: HashMap<&str, f64> = HashMap::new();
    for (joint, v) in jointed(text) {
        let Some(j) = b.joints.iter().find(|j| j.part == joint) else { continue };
        let v = match v {
            "min" => j.range.0,
            "max" => j.range.1,
            v => v.parse().ok()?,
        };
        vals.insert(&j.part, v);
    }
    Some(if vals.is_empty() { vals } else { moving::spread(b, vals) })
}

impl Try {
    /// (None: not of how it stands, or there is nothing to try it with.)
    pub fn of(b: &Build, c: &crate::real::Check) -> Option<Try> {
        let what = c.text.split('(').next()?.trim();
        if !matches!(what, "stays_upright" | "stays_put" | "tip_angle") {
            return None;
        }
        let args = tested::arguments(&c.text);
        let mut parts = vec![b.part(args.first()?)?.name];
        let mut add = |n: &str| if let Some(p) = b.part(n.trim()).map(|p| p.name).filter(|p| !parts.contains(p)) { parts.push(p) };
        if let Some(w) = tested::argument(&c.text, "with") {
            // (What it does not say which is not shown wrong.)
            if w == "…" && c.with.is_empty() {
                return None;
            }
            add(w);
            c.with.iter().for_each(|n| add(n));
        }
        let vals = posed(b, &c.text)?;
        for j in b.joints.iter().filter(|j| jointed(&c.text).any(|(n, _)| n == j.part)) {
            add(&j.part);
            j.carries.iter().for_each(|c| add(c));
        }
        let mut stand = Stand::new(b, parts, &vals)?;
        let d = &c.detail;
        // (A round bottom has a few flat bits here, which are not there.)
        if d.contains("a point or a line") || d.contains("ROLLS") || d.contains("it rolls") {
            let under = stand.middle.truncate();
            stand.foot = stand.foot.iter().copied().min_by(|a, b| a.distance(under).total_cmp(&b.distance(under))).into_iter().collect();
        }
        let given = |key: &str, unit: &str| tested::argument(&c.text, key).and_then(answers::quantity).filter(|q| q.1 == unit).map(|q| q.0 as f32);
        let (w, high) = (stand.weight(), stand.high());
        let grip = d.split_once("(friction ").and_then(|x| x.1.split([')', ' ']).next()?.parse::<f32>().ok()).unwrap_or(0.3);
        let bad = c.pass == Some(false);
        let deg = |reach: f32| reach.atan2(high).to_degrees();
        let mut out = match what {
            "stays_upright" => {
                let asked = given("push", "N")?;
                let up = said(d, " at ", "mm").or_else(|| said(d.split_once(" pushed ")?.1, " at ", "mm")).unwrap_or(stand.top - stand.floor).max(1e-3);
                let (mut way, mut reach) = match tested::argument(&c.text, "toward").and_then(toward) {
                    Some(w) => (w, stand.reach(w)),
                    None => stand.easiest(),
                };
                // (Low and hard, its foot is knocked out from under it.)
                let back = d.contains("falls back toward the push");
                if back {
                    way = -way;
                    reach = stand.reach(way);
                }
                let from = d.rsplit_once("(from ").and_then(|x| x.1.split(' ').next()?.parse().ok());
                let tips = if !stand.flat() { 0. } else { from.or(said(d, "tips at ", "N")).unwrap_or(w * reach.max(0.) / up) };
                let slides = said(d, "slides at ", "N").unwrap_or(grip * w);
                let round = !stand.flat() && b.part(stand.parts[0]).is_some_and(|p| p.faces.iter().any(|f| matches!(f.surface, "sphere" | "cylinder" | "torus")));
                let end = if bad && round { End::Rolls } else if bad { End::Tips } else if slides < tips && asked >= slides || d.contains("it slides") { End::Slides } else { End::Stays };
                Try { ask: Ask::Push(asked, up), way, reach, tips: if matches!(end, End::Slides | End::Rolls) { f32::INFINITY } else { tips }, slides: if round { 0. } else { slides }, first: if round { End::Rolls } else { End::Slides }, end, loaded: false, out: 0., one_way: tested::argument(&c.text, "toward").is_some(), stand }
            }
            "stays_put" => {
                let asked = given("slope", "°")?;
                let (way, reach) = stand.easiest();
                let tips = if stand.flat() { said(d, "tips past ", "deg").unwrap_or(deg(reach.max(0.))) } else { f32::INFINITY };
                let rolls = d.contains("ROLLS") || !stand.flat();
                let slides = if rolls { 0. } else { said(d, "slides past ", "deg").unwrap_or(grip.atan().to_degrees()) };
                let end = if !bad { End::Stays } else if d.contains("TIPS OVER") { End::Tips } else if rolls { End::Rolls } else { End::Slides };
                Try { ask: Ask::Slope(asked), way, reach, tips, slides, first: if rolls { End::Rolls } else { End::Slides }, end, loaded: false, out: 0., one_way: tested::argument(&c.text, "toward").is_some(), stand }
            }
            _ => {
                let (less, right) = answers::limit(&c.text)?;
                let asked = answers::quantity(right).filter(|q| q.1 == "°").map(|q| q.0 as f32)?;
                let own = Some(stand.nearest()).filter(|_| stand.flat());
                let has = d.split_once(" is ").and_then(|x| x.1.split(' ').next()?.parse::<f32>().ok());
                let (way, reach) = own.unwrap_or((Vec2::X, 0.));
                let tips = has.unwrap_or(deg(reach));
                // (With a load on it, its own weight does not say where it tips: the build does.)
                let loaded = tested::argument(&c.text, "case").is_some();
                let at = d.split_once("near x ").filter(|_| loaded).and_then(|x| { let mut p = x.1.split(", y "); Some(Vec2::new(p.next()?.parse().ok()?, p.next()?.split([' ', ')']).next()?.parse().ok()?)) });
                let (way, reach) = at.map_or((way, reach), |p| {
                    let c = stand.foot.iter().copied().sum::<Vec2>() / stand.foot.len().max(1) as f32;
                    let way = ways().map(|w| (w, stand.past(p, w))).min_by(|a, b| a.1.total_cmp(&b.1)).map_or((p - c).normalize_or(Vec2::X), |w| w.0);
                    (way, high * tips.to_radians().tan())
                });
                let end = if !less && tips < asked { End::Tips } else { End::Stays };
                Try { ask: Ask::Tilt(asked), way, reach, tips: tips.max(0.), slides: f32::INFINITY, first: End::Slides, end, loaded, out: 0., one_way: tested::argument(&c.text, "toward").is_some(), stand }
            }
        };
        if let Ask::Push(_, up) = out.ask {
            out.out = out.stand.side(b, out.way, up);
        }
        Some(out)
    }
    /// It does not stand by itself.
    fn falls(&self) -> bool {
        self.stand.flat() && self.reach < 0.
    }
    /// It tips before it slides or rolls, so that where it does matters.
    fn edged(&self) -> bool {
        self.stand.flat() && self.tips <= self.slides
    }
    fn asked(&self) -> f32 {
        match self.ask {
            Ask::Push(v, _) | Ask::Tilt(v) | Ask::Slope(v) => v,
        }
    }
    /// How it ends with that much.
    fn at(&self, v: f32) -> End {
        if (v - self.asked()).abs() < 1e-4 && !matches!(self.ask, Ask::Tilt(_)) {
            return self.end;
        }
        let first = self.tips.min(self.slides);
        if self.falls() || v > self.tips && self.tips <= self.slides { End::Tips } else if v <= first { End::Stays } else if self.slides < self.tips && v > self.slides && v <= self.tips { self.first } else { End::Tips }
    }
    /// The most it is tried with.
    pub fn most(&self) -> f32 {
        let goes = [self.tips, self.slides].into_iter().filter(|v| v.is_finite()).fold(0., f32::max);
        let v = 1.4 * self.asked().max(if self.tips.is_finite() { self.tips } else { goes });
        if matches!(self.ask, Ask::Push(..)) { v.max(1e-3) } else { v.clamp(5., 88.) }
    }
    fn say(&self, v: f32) -> String {
        match self.ask {
            // (In the steps of what is asked.)
            Ask::Push(..) => format!("{} N", figures(if self.most() < 10. { (v * 100.).round() / 100. } else { (v * 10.).round() / 10. } as f64)),
            _ => format!("{}°", figures(v.round() as f64)),
        }
    }

    /// How the ground and what stands on it are turned, with `v` of it and `gone` of the way it goes
    /// from there: on over its edge, or off down the slope.
    fn placed(&self, v: f32, gone: f32) -> [(Quat, Vec3); 2] {
        let s = &self.stand;
        let about = |q: Quat, p: Vec3| (q, p - q * p);
        let then = |(q, t): (Quat, Vec3), (r, u): (Quat, Vec3)| (q * r, q * u + t);
        let edge = s.edge(self.way);
        let mid = (edge[0] + edge[1]) / 2.;
        // (Turned about that, what is up goes the way it tips.)
        let turn = |deg: f32| about(Quat::from_axis_angle(self.way.perp().extend(0.), deg.to_radians()), mid);
        let slope = if let Ask::Slope(_) = self.ask { v } else { 0. };
        let ground = turn(slope);
        let held = if let Ask::Tilt(_) = self.ask { v } else { 0. };
        let end = self.at(v);
        let far = 0.45 * s.across(self.way).max(0.4 * (s.top - s.floor)) * gone;
        let own = match end {
            End::Slides => (Quat::IDENTITY, self.way.extend(0.) * far),
            End::Rolls => then((Quat::IDENTITY, self.way.extend(0.) * far), about(Quat::from_axis_angle(self.way.perp().extend(0.), far / s.high()), s.middle)),
            // (Caught as it falls: past its edge is where its weight is then.)
            _ => {
                let lean = self.reach.max(0.).atan2(s.high()).to_degrees();
                turn(held + gone * if matches!(self.ask, Ask::Push(..)) { lean + 12. } else { 12. })
            }
        };
        [ground, then(ground, own)]
    }

    /// Points round all it does, seen along `dir`.
    pub fn all(&self, b: &Build, dir: Vec3) -> Vec<Vec3> {
        let mut out = vec![];
        for (v, gone) in [(0., 0.), (self.asked(), if self.end == End::Stays { 0. } else { 1. })] {
            let [ground, own] = self.placed(v, gone);
            for (p, (q, t)) in self.stand.parts.iter().zip(&self.stand.at).filter_map(|(n, at)| Some((b.part(n)?, at))) {
                let (r, u) = (own.0 * *q, own.0 * *t + own.1);
                out.extend(crate::assemble::plan::extremes(p, r.inverse() * dir).into_iter().map(|x| r * x + u));
            }
            out.extend(self.table().map(|p| ground.0 * p + ground.1));
        }
        out
    }
    /// The corners of the piece of table it stands on.
    fn table(&self) -> [Vec3; 4] {
        let s = &self.stand;
        let side = self.way.perp();
        let [l, h] = s.plan;
        let more = 0.14 * (h - l).max_element().max(0.7 * (s.top - s.floor));
        let far = |w: Vec2| [l, h, Vec2::new(l.x, h.y), Vec2::new(h.x, l.y)].map(|p| p.dot(w)).into_iter().fold(f32::NEG_INFINITY, f32::max) + more;
        let ends = |w: Vec2| (-far(-w), far(w));
        let ((a, b), (c, d)) = (ends(self.way), ends(side));
        [(a, c), (b, c), (b, d), (a, d)].map(|(x, y)| (self.way * x + side * y).extend(s.floor))
    }

    /// How far its foot has to reach that way for what is asked, mm, with a little to spare. (As if
    /// it weighed no more: what is added down there only helps.)
    fn needs(&self) -> Option<f32> {
        const SPARE: f32 = 1.05;
        let s = &self.stand;
        Some(SPARE * match self.ask {
            Ask::Push(n, _) if self.tips < 1e-6 => n * (s.top - s.floor) / s.weight(),
            Ask::Push(n, up) => n * up / s.weight(),
            Ask::Tilt(v) | Ask::Slope(v) if v < 80. => s.high() * v.to_radians().tan(),
            _ => return None,
        })
    }
}

/// What to do so that none of these tips: they are of the same thing standing the same way.
fn wider(of: &Try, all: &[Try]) -> Vec<(String, String)> {
    let s = &of.stand;
    let c = s.middle.truncate();
    let own: Vec<&Try> = all.iter().filter(|t| t.end == End::Tips && t.stand.parts == s.parts && t.stand.at == s.at && !t.loaded).collect();
    // (What a way has to reach: a push that only comes from one side asks it of that way alone.)
    let needs = |w: Vec2| own.iter().filter(|t| !t.one_way || t.way.dot(w) > 0.9).filter_map(|t| t.needs()).fold(0., f32::max);
    let up = |v: f32| v.ceil();
    let most = ways().map(needs).fold(0., f32::max);
    if most <= 0. {
        return vec![];
    }
    let base = if s.parts.len() > 1 { "the base" } else { "its base" };
    let short = |w: Vec2| needs(w) - s.reach(w);
    let bad: Vec<Vec2> = [Vec2::X, -Vec2::X, Vec2::Y, -Vec2::Y].into_iter().filter(|w| short(*w) > 0.).collect();
    let wide = |w: Vec2| if w.x != 0. { "wide" } else { "deep" };
    // Whether that is enough all round, with its foot made that much longer to those sides.
    let holds = || {
        let mut foot = s.foot.clone();
        for w in &bad {
            let far = c.dot(*w) + needs(*w);
            foot.extend(s.foot.iter().map(|p| *p + *w * (far - p.dot(*w)).max(0.)));
        }
        let new = Stand { foot: round(foot), ..s.clone() };
        ways().all(|w| new.reach(w) >= needs(w) / 1.04)
    };
    let (name, now) = if s.even() {
        (format!("Make {base} {} mm across", figures(up(2. * most) as f64)), format!("It is {} mm now.", figures(s.across(Vec2::X).round() as f64)))
    } else if let [w] = bad[..]
        && holds()
    {
        let to = match side(w) {
            "left" => "to the left",
            "right" => "to the right",
            x => if x == "back" { "to the back" } else { "to the front" },
        };
        (format!("Make {base} reach {} mm further {to}", figures(up(short(w)) as f64)), String::new())
    } else if let [a, z] = bad[..]
        && a == -z
        && holds()
    {
        (format!("Make {base} {} mm {}", figures(up(needs(a) + needs(z)) as f64), wide(a)), format!("It is {} mm now.", figures(s.across(a).round() as f64)))
    } else if holds() {
        // (Longer both ways: its new size, and where that goes, if not evenly round.)
        let grows = |w: Vec2| short(w).max(0.);
        let size = |f: &dyn Fn(Vec2) -> f32| format!("{} × {} mm", figures(f(Vec2::X) as f64), figures(f(Vec2::Y) as f64));
        let to: Vec<&str> = [Vec2::X, Vec2::Y].iter().filter_map(|w| match grows(*w) - grows(-*w) {
            d if d > 3. => Some(side(*w)),
            d if d < -3. => Some(side(-*w)),
            _ => None,
        }).collect();
        let to = if to.is_empty() { String::new() } else { format!(" Most of that goes to the {}.", to.join(" and the ")) };
        (format!("Make {base} {}", size(&|w| up(s.across(w) + grows(w) + grows(-w)))), format!("It is {} now.{to}", size(&|w| s.across(w).round())))
    } else {
        // (All of it by what the worst way lacks.)
        let more = ways().map(short).fold(0., f32::max);
        (format!("Make {base} {} mm wider all round", figures(up(more) as f64)), String::new())
    };
    // Or as much weight low down, in the middle of its foot, as does the same.
    let mid = s.foot.iter().copied().fold((Vec2::INFINITY, Vec2::NEG_INFINITY), |(l, h), p| (l.min(p), h.max(p)));
    let mid = (mid.0 + mid.1) / 2.;
    let adds = |w: Vec2| {
        let (lacks, arm) = (short(w) * s.grams, s.past(mid, w));
        if lacks <= 0. { 0. } else if arm > 0.5 { lacks / arm } else { f32::INFINITY }
    };
    let add = ways().map(adds).fold(0., f32::max);
    let or = (add > 0. && add < 4. * s.grams).then(|| {
        let to = if add > 1000. { 100. } else if add > 100. { 10. } else { 5. };
        format!("Or put {} of weight in the bottom of it.", answers::weight(((add / to).ceil() * to) as f64))
    });
    vec![(name, [now, or.unwrap_or_default()].iter().filter(|x| !x.is_empty()).map(String::as_str).collect::<Vec<_>>().join(" "))]
}

// ---------------------------------------------------------------- the page

/// What the page tries.
#[derive(Default)]
pub(super) struct Standing {
    /// The part and the build it is of. (None: the page is not up.)
    of: Option<(&'static str, String)>,
    card: Option<Pick>,
    pub now: Option<Arc<Try>>,
    /// All that is asked of the part.
    all: Vec<Try>,
    /// How much of it there is, and on the way from one to another, since then.
    pub at: f32,
    glide: Option<(f32, f32, f64)>,
    pub playing: bool,
    /// Held at the end of its way for a while.
    rests: f32,
    /// How far it has gone, where it does.
    gone: f32,
    lists: Vec<Shown>,
    /// Of one let go: how far down it goes, where that is straight.
    drops: Option<Vec3>,
    /// What pushes one that is to stay where it is: at, which way, and how hard.
    push: Option<(Vec3, Vec3, String)>,
    /// What else its card is about, to be seen with it.
    pub with: Vec<&'static str>,
    /// The parts, for what of the floor they hide.
    solids: Arc<OnceLock<Vec<Solid>>>,
}

impl Standing {
    /// Its page is there.
    pub fn here(&self) -> bool {
        self.of.is_some()
    }
    /// There is something to try.
    pub fn up(&self) -> bool {
        self.of.is_some() && self.now.is_some()
    }
    pub fn set(&mut self, at: f32) {
        (self.at, self.glide, self.playing) = (at, None, false);
    }
    pub fn play(&mut self, on: bool) {
        if on && self.now.as_ref().is_some_and(|n| self.at >= 0.98 * n.asked()) {
            self.at = 0.;
        }
        (self.glide, self.playing, self.rests) = (None, on, 0.);
    }
    fn go(&mut self, to: f32, now: f64) {
        self.playing = false;
        self.glide = Some((self.at, to, now));
    }
    /// Where each part is, `k` of the way there from where it is built.
    pub fn poses(&self, k: f32) -> Vec<moving::Pose> {
        let Some(n) = &self.now else {
            let drop = self.of.as_ref().zip(self.drops);
            return drop.map(|(of, down)| (of.0, Quat::IDENTITY, down * self.at * self.at * k)).into_iter().collect();
        };
        let [_, own] = n.placed(self.at * k, self.gone * k);
        n.stand.parts.iter().zip(&n.stand.at).map(|(p, (q, t))| {
            let (q, t) = (Quat::IDENTITY.slerp(*q, k), *t * k);
            (*p, own.0 * q, own.0 * t + own.1)
        }).collect()
    }
}

fn cards(p: &Tested) -> Vec<Row> {
    p.blocks.iter().filter(|x| x.title == tested::STANDS).flat_map(|x| x.rows.clone()).collect()
}

/// Keep what is tried to what the page is about, and on its way.
pub(super) fn step(sim: &mut Sim, b: &Arc<Build>, found: &[tested::Found], ctx: &egui::Context, now: f64) {
    let part = if let Page::Part(answers::Group::Stability, part) = sim.page { Some(part) } else { None };
    let page = part.and_then(|n| Some((n, found.iter().find(|f| f.group == answers::Group::Stability)?.part(n)?)));
    let Some((part, p)) = page else {
        if sim.standing.of.take().is_some() {
            sim.spots.clear();
            sim.standing.playing = false;
        }
        return;
    };
    let of = Some((part, format!("{} {:?}", b.revision, sim.build)));
    let all = cards(p);
    if sim.standing.of != of {
        let same = sim.standing.of.as_ref().is_some_and(|o| o.0 == part);
        let kept = Some(std::mem::take(&mut sim.standing)).filter(|_| same);
        let tries = all.iter().filter_map(|r| if let Pick::Check(k) = r.pick { Try::of(b, &b.checks[k]) } else { None }).collect();
        sim.standing = Standing { of, all: tries, ..Default::default() };
        if let Some(k) = kept {
            (sim.standing.at, sim.standing.lists) = (k.at, k.lists);
        }
        sim.spots.clear();
    }
    let asked = sim.wants_card.take().and_then(|n| all.get(n)).map(|r| r.pick);
    if sim.standing.card.is_none() || asked.is_some() {
        show(sim, b, asked.or(all.first().map(|r| r.pick)).unwrap_or(Pick::None), now);
    }
    let Some(n) = sim.standing.now.clone() else {
        // (Let go, it falls.)
        if let Some((from, to, since)) = sim.standing.glide {
            let k = widgets::play(ctx, since, 0.45, 0.6, widgets::linear);
            sim.standing.at = from + (to - from) * k;
        }
        return;
    };
    let dt = ctx.input(|i| i.stable_dt).min(0.05);
    let s = &mut sim.standing;
    if let Some((from, to, since)) = s.glide {
        let k = widgets::play(ctx, since, 0.25, 0.8, widgets::cubic_in_out);
        s.at = from + (to - from) * k;
        if k >= 1. {
            s.glide = None;
        }
    } else if s.playing {
        // Up to what is asked and a little on, there for a while, and from the start again.
        let top = if n.end == End::Stays { n.asked() } else { n.asked().min(1.15 * n.tips.min(n.slides)).max(0.1 * n.asked()) };
        if s.at < top {
            s.at = (s.at + dt * top / 1.6).min(top);
            s.rests = 0.;
        } else {
            s.rests += dt;
            if s.rests > 1.6 {
                (s.at, s.rests) = (0., 0.);
            }
        }
        ctx.request_repaint();
    }
    if let Some(h) = sim.hold {
        s.set(n.most() * h);
    }
    // Over its edge it goes faster and faster; back up it is put.
    let goes = n.at(s.at) != End::Stays;
    let to = if goes { 1. } else { 0. };
    if s.gone != to {
        let by = if goes { dt * (0.5 + 3.5 * s.gone) } else { -dt * 4. };
        s.gone = (s.gone + by).clamp(0., 1.);
        ctx.request_repaint();
    }
}

fn show(sim: &mut Sim, b: &Build, pick: Pick, now: f64) {
    let s = &mut sim.standing;
    s.card = Some(pick);
    let check = if let Pick::Check(k) = pick { Some(&b.checks[k]) } else { None };
    let new = check.and_then(|c| Try::of(b, c)).map(Arc::new);
    let same = new.as_ref().zip(s.now.as_ref()).is_some_and(|(a, z)| a.stand.parts == z.stand.parts && a.stand.at == z.stand.at);
    if !same && let Some(n) = &new {
        // (Beside the interface: it is only for how faint a line is.)
        let all = Arc::new(OnceLock::new());
        s.solids = all.clone();
        let tris: Vec<_> = n.stand.parts.iter().filter_map(|p| b.part(p)).map(|p| p.tris.clone()).collect();
        std::thread::spawn(move || all.set(tris.into_iter().map(|t| Solid::new(t, None)).collect()));
    }
    let (spots, _) = places(b, check, new.as_deref());
    match &new {
        Some(n) => {
            // (From where it stands, to what is asked.)
            (s.at, s.gone) = (0., 0.);
            s.go(n.asked(), now);
        }
        None => s.set(0.),
    }
    s.now = new;
    (s.drops, s.push, s.with) = Default::default();
    let part = s.of.as_ref().map(|o| o.0);
    if let Some(c) = check.filter(|_| s.now.is_none()) {
        let name = |t: &str| b.part(t.split('.').next().unwrap_or(t)).map(|p| p.name);
        s.with = ["in", "on"].iter().filter_map(|k| tested::argument(&c.text, k)).chain(c.detail.split('`').skip(1).step_by(2)).filter_map(name).collect();
        s.drops = part.and_then(|p| drop(b, c, p));
        if s.drops.is_some() {
            s.go(1., now);
        }
        // ("… mm under 5 N toward -x at (0, 140, 46): it comes loose")
        let load = c.detail.split_once(" mm under ").and_then(|x| Some((x.1.split_once(" toward ")?, point(x.1)?)));
        s.push = load.map(|((much, _), at)| {
            let to = tested::argument(&c.text, "toward").and_then(toward).map_or(if tested::argument(&c.text, "toward") == Some("+z") { Vec3::Z } else { -Vec3::Z }, |w| w.extend(0.));
            (at, to, much.to_string())
        });
    } else if s.now.is_none()
        && let Some(d) = b.diags.iter().find(|d| d.code == "W0541" && d.message.split('`').nth(1) == part)
    {
        s.with = d.message.split('`').nth(3).and_then(|n| b.part(n)).map(|p| p.name).into_iter().collect();
    }
    s.with.retain(|w| Some(*w) != part);
    sim.spots = spots;
    sim.first_spot(None);
    (sim.selected, sim.fault, sim.callout) = (None, None, None);
    sim.near = false;
    sim.refit = true;
}

/// How far down a part goes when it is let go, where that is straight down.
fn drop(b: &Build, c: &Check, part: &str) -> Option<Vec3> {
    let end = c.detail.split_once("with its center at ").and_then(|x| point(x.1))?;
    Some(end - centre(b.part(part)?)?).filter(|d| d.truncate().length() < 0.5 && d.z < 0.)
}

/// The middle of all of it.
fn centre(p: &crate::real::Part) -> Option<Vec3> {
    let near = (p.lo + p.hi) / 2.;
    let (mut all, mut sum) = (0., Vec3::ZERO);
    for [a, b, c] in p.tris.iter().map(|t| t.map(|v| v - near)) {
        let v = a.dot(b.cross(c));
        (all, sum) = (all + v, sum + v * (a + b + c) / 4.);
    }
    (all > 0.).then(|| near + sum / all)
}

/// "(1, 2, 3)", as the build has a place.
fn point(s: &str) -> Option<Vec3> {
    let mut p = s.split_once('(')?.1.split(')').next()?.split(',').map(|x| x.trim().parse::<f32>());
    let mut next = || p.next()?.ok();
    Some(Vec3::new(next()?, next()?, next()?))
}

/// "`leg.l` over x -15, y 121.9..160, z 40", or "`leg.l` near (-1, 2, 3)": what and where.
fn patch(s: &str) -> Option<(&str, Vec3)> {
    let mut it = s.splitn(3, '`');
    let (_, name, rest) = (it.next()?, it.next()?, it.next()?);
    let rest = rest.split_once("` ").filter(|x| x.0.starts_with(" and `")).map_or(rest.trim_start(), |x| x.1);
    if rest.starts_with("near") {
        return Some((name, point(rest)?));
    }
    let of = |axis: &str| {
        let v = rest.split_once(&format!("{axis} "))?.1.split([',', ' ', ')']).next()?;
        let (a, b) = v.split_once("..").unwrap_or((v, v));
        Some((a.parse::<f32>().ok()? + b.parse::<f32>().ok()?) / 2.)
    };
    rest.starts_with("over").then_some(())?;
    Some((name, Vec3::new(of("x")?, of("y")?, of("z")?)))
}

/// "the leg", and of it "Room of the chute", in the build's own words for it.
fn on(name: &str) -> String {
    let (part, feature) = name.split_once('.').unwrap_or((name, ""));
    let part = lower(&tested::title(part));
    if feature.chars().count() > 2 { format!("{} of the {part}", runs::pretty(feature)) } else { format!("On the {part}") }
}

/// The places a card has, and what they are called together.
fn places(b: &Build, check: Option<&crate::real::Check>, now: Option<&Try>) -> (Vec<answers::Spot>, &'static str) {
    let spot = |name: String, value: String, at: Vec3, normal: Vec3| vec![answers::Spot { name, value, share: 0., at, normal, node: None, hides: vec![] }];
    if let Some(n) = now {
        // (What rolls or stands on a point has no edge.)
        if !n.edged() {
            return (vec![], WHERE);
        }
        let edge = n.stand.edge(n.way);
        let twin = !n.loaded && (n.stand.reach(-n.way) - n.reach).abs() < 0.02 * n.reach.abs();
        let own = side(n.way);
        let name = if n.stand.even() {
            "Anywhere round its edge".into()
        } else if twin && !n.one_way {
            if matches!(own, "left" | "right") { "Left or right edge".into() } else { "Front or back edge".into() }
        } else {
            format!("{} edge", runs::pretty(own))
        };
        let far = figures(((n.reach.abs() * 10.).round() / 10.) as f64);
        return (spot(name, if n.reach < 0. { format!("{far} mm past it") } else { format!("{far} mm") }, (edge[0] + edge[1]) / 2., (n.way.extend(0.) + Vec3::Z).normalize()), WHERE);
    }
    let Some(c) = check.filter(|c| c.pass == Some(false)) else { return (vec![], WHERE) };
    if let Some((_, d)) = c.detail.split_once(" stops on ") {
        if let Some((name, at)) = patch(d) {
            return (spot(on(name), String::new(), at, Vec3::Z), STOPS);
        }
    } else if let Some((how, d)) = ["turns ", "slides "].iter().find_map(|w| Some((*w, c.detail.split_once(&format!("comes loose: it {w}"))?.1)))
        && let Some((name, at)) = d.split_once('`').and_then(|_| patch(d))
    {
        let _ = b;
        let value = if how == "turns " { d.split(" deg").next().map(|v| format!("Turns {v}°")).unwrap_or_default() } else { "Slides".into() };
        return (spot(on(name), value, at, Vec3::ZERO), GIVES);
    }
    (vec![], WHERE)
}

/// What goes under a card.
fn lists(b: &Build, row: &Row, s: &Standing, spots: &[answers::Spot], fixed: bool) -> Vec<List> {
    let mut out = vec![];
    let mut add = |title: &'static str, rows: Vec<Row>| {
        if !rows.is_empty() {
            out.push(List { title, most: None, first: rows.len(), rows });
        }
    };
    let Pick::Check(k) = row.pick else { return out };
    let c = &b.checks[k];
    let now = s.now.as_deref();
    let tips = now.is_some_and(|n| n.end == End::Tips);
    let title = places(b, Some(c), now).1;
    let words = |n: Option<&Try>| match n {
        Some(n) if n.loaded => "How near what presses down is to that edge.".to_string(),
        Some(n) if n.reach < 0. => "Its balance point is out over that edge.".into(),
        Some(_) => "How near its balance point is to that edge.".into(),
        None => String::new(),
    };
    let how = if tips || now.is_none() { row.how } else { How::Plain };
    add(title, spots.iter().enumerate().map(|(i, s)| Row { pick: Pick::Spot(i), ..Row::plain(&s.name, s.value.clone(), how) }.under(words(now))).collect());
    if !row.how.trouble() || fixed {
        return out;
    }
    let fix = |name: &str, words: &str| Row::plain(name, String::new(), How::ToFix).under(words.into());
    let all: Vec<Row> = match now {
        Some(n) if !n.stand.flat() || n.end == End::Rolls => vec![fix("Give it a flat foot", if n.end == End::Rolls { "It is round underneath." } else { "It stands on a point or a line." })],
        Some(n) if n.end == End::Slides => vec![fix("Give it more grip", "Rubber feet, for example.")],
        Some(n) if n.loaded => vec![fix(&format!("Make its base reach further to the {}", side(n.way)), "Or put what it carries nearer to its middle.")],
        Some(n) if n.end == End::Tips => wider(n, &s.all).iter().map(|(n, w)| fix(n, w)).collect(),
        Some(_) => vec![],
        None if c.detail.contains("comes loose") => vec![fix("Hold it in place", "With a screw, or a lip or hook behind what it sits on.")],
        None if c.detail.contains(" stops on ") => vec![fix("Make room for it there", "Or let it go from where it has a clear way.")],
        None if c.detail.contains("falls clear") => vec![fix("Let it go above where it should land", "Or make that wide enough to catch it.")],
        None if answers::measure(&c.text) == Some("moves") => vec![fix("Hold it more tightly", "It has that much play before anything holds it.")],
        None => vec![],
    };
    add(vibration::FIX, all);
    out
}

pub(super) fn page(ui: &mut Ui, t: &Theme, sim: &mut Sim, frame: &Frame<'_>, p: &Tested, a: &answers::Answer) {
    let b = frame.build;
    let cards = cards(p);
    if !cards.is_empty()
        && let Some(pick) = parts::load_cards(ui, t, &cards, sim.standing.card)
        && sim.standing.card != Some(pick)
    {
        show(sim, b, pick, widgets::now(ui));
        ui.ctx().request_repaint();
    }
    let on = sim.standing.card.and_then(|c| cards.iter().find(|r| r.pick == c));
    let fixed = p.blocks.iter().any(|x| x.title == tested::TO_FIX);
    if let Some(row) = on {
        let lists = lists(b, row, &sim.standing, &sim.spots, fixed);
        let same = !sim.standing.lists.is_empty();
        vibration::put(&mut sim.standing.lists, lists, None, same);
        let seen = sim.standing.lists.clone();
        vibration::shown(ui, t, sim, p.part, &seen);
    }
    for x in p.blocks.iter().filter(|x| x.title != tested::STANDS) {
        parts::block(ui, t, sim, frame, a, x, false);
    }
    if let Some(row) = on {
        rest(ui, t, sim, b, p.part, if let Pick::Check(k) = row.pick { Some(&b.checks[k]) } else { None });
    }
}

fn rest(ui: &mut Ui, t: &Theme, sim: &mut Sim, b: &Build, part: &str, c: Option<&crate::real::Check>) {
    ui.add_space(9.);
    let now = sim.standing.now.clone();
    if section(ui, t, "Assumptions", sim.assume_open) {
        sim.assume_open = !sim.assume_open;
    }
    reveal(ui, "assumptions", sim.assume_open, |ui| {
        let own = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        if let Some(n) = &now {
            let s = &n.stand;
            fact_with(ui, t, Some(icons::WEIGHT), "Weighs", &answers::weight(s.grams as f64), 0.);
            if s.parts.len() > 1 {
                fact_with(ui, t, Some(icons::LAYERS), "Stands with", &s.parts[1..].iter().map(|p| tested::title(p)).collect::<Vec<_>>().join(", "), 0.);
            }
            if let Ask::Push(_, up) = n.ask {
                fact_with(ui, t, Some(icons::ARROW_RIGHT), "Pushed at", &format!("{} mm up", figures(up as f64)), 0.);
            }
        } else if let Some((g, _)) = b.part(part).and_then(|p| p.weighs) {
            fact_with(ui, t, Some(icons::WEIGHT), "Weighs", &answers::weight(g), 0.);
        }
        if let Some(f) = c.and_then(|c| c.detail.split_once("(friction ")).and_then(|x| x.1.split([')', ' ']).next()) {
            fact_with(ui, t, Some(icons::LOCK), "Friction", f, 0.);
        }
        strength::made(ui, t, b, part);
        ui.add_space(8.);
        tags(ui, t, "Not counted", &own(match now.as_ref().map(|n| n.ask) {
            Some(Ask::Push(..)) => &["A soft or uneven floor", "Knocks"],
            Some(_) => &["A soft or uneven floor", "Bumps and shaking"],
            None => &["Bumps and shaking"],
        }));
        ui.add_space(14.);
    });
    let Some(c) = c else { return };
    let run = c.detail.contains("rigid-body dynamics");
    let method = if run { "Rigid parts in motion" } else if now.is_some() { "Balance of its weight" } else { "Let go, and followed" };
    if section(ui, t, "Simulation details", sim.solver_open) {
        sim.solver_open = !sim.solver_open;
    }
    reveal(ui, "solver", sim.solver_open, |ui| {
        fact(ui, t, None, "Method", method);
        if let Some(n) = c.detail.split_once("rigid-body dynamics").and_then(|x| x.1.split_once(" steps")?.0.rsplit(' ').next()) {
            fact(ui, t, None, "Steps", &n.parse().map_or(n.to_string(), |n: f64| figures(n)));
        }
        ui.add_space(8.);
    });
}

// ---------------------------------------------------------------- in the view

/// The piece of table it stands on, its foot, the edge it goes over and where its weight is.
#[allow(clippy::too_many_arguments)]
pub(super) fn draw(ui: &Ui, t: &Theme, sim: &Sim, project: &dyn Fn(Vec3) -> Option<Pos2>, eye: Vec3, k: f32) -> Vec<Rect> {
    let mut taken = vec![];
    let s = &sim.standing;
    let p = ui.painter();
    let Some(n) = &s.now else {
        if let Some((at, way, much)) = &s.push
            && let (Some(tip), Some(ahead)) = (project(*at), project(*at + *way * 10.))
        {
            taken.extend(push(ui, t, tip, (ahead - tip).normalized(), 80., much, k));
        }
        return taken;
    };
    let [ground, own] = n.placed(s.at, s.gone);
    let put = |(q, t): (Quat, Vec3), v: Vec3| q * v + t;
    // (Asked in each part's own frame.)
    let hidden = |v: Vec3| {
        s.solids.get().is_some_and(|all| all.iter().zip(&n.stand.at).any(|(x, (q, t))| {
            let (q, t) = (own.0 * *q, own.0 * *t + own.1);
            let i = q.inverse();
            x.covers(i * (v - t), i * (eye - t), 0.3)
        }))
    };
    // A line in short pieces, each as faint as what is in front of it makes it.
    let line = |ends: [Vec3; 2], wide: f32, ink: Color32, dark: f32, shade: f32| {
        const PIECES: usize = 24;
        let at = |i: usize| ends[0].lerp(ends[1], i as f32 / PIECES as f32);
        for i in 0..PIECES {
            let (Some(a), Some(b)) = (project(at(i)), project(at(i + 1))) else { continue };
            let k = k * if hidden((at(i) + at(i + 1)) / 2.) { shade } else { 1. };
            if dark > 0. {
                p.line_segment([a, b], Stroke::new(wide + 2.5, Color32::from_black_alpha((dark * k * 255.) as u8)));
            }
            p.line_segment([a, b], Stroke::new(wide, alpha(ink, k)));
        }
    };
    let table = n.table().map(|v| put(ground, v));
    for i in 0..4 {
        line([table[i], table[(i + 1) % 4]], 1.25, alpha(t.muted, 0.6), 0., 0.);
    }
    let foot: Vec<Vec3> = n.stand.foot.iter().map(|v| put(ground, v.extend(n.stand.floor))).collect();
    for i in 0..if foot.len() > 1 { foot.len() } else { 0 } {
        line([foot[i], foot[(i + 1) % foot.len()]], 1.75, t.accent, 0., 0.55);
    }
    let goes = n.at(s.at) != End::Stays;
    let amber = crate::slider::AMBER;
    if n.edged() {
        line(n.stand.edge(n.way).map(|v| put(ground, v)), 3.5, amber, 0.45, 0.6);
    }
    // Its weight, straight down from its balance point to the table.
    let mid = put(own, n.stand.middle);
    let up = ground.0 * Vec3::Z;
    let on = ground.0 * Vec3::new(0., 0., n.stand.floor) + ground.1;
    let down = Vec3::new(mid.x, mid.y, mid.z - (mid - on).dot(up) / up.z.max(0.05));
    if let (Some(a), Some(z)) = (project(mid), project(down)) {
        let ink = if goes && n.at(s.at) == End::Tips { amber } else { Color32::WHITE };
        let long = a.distance(z);
        let dots = (long / 7.5).floor().max(1.) as usize;
        for (r, ink) in [(2.6, Color32::from_black_alpha((130. * k) as u8)), (1.7, alpha(ink, k))] {
            for i in 1..=dots {
                p.circle_filled(a.lerp(z, i as f32 / dots as f32), r, ink);
            }
        }
        weight_mark(p, a, k);
        taken.extend([Rect::from_center_size(a, vec2(24., 24.)), Rect::from_two_pos(a, z).expand(4.)]);
    }
    // What pushes it.
    if let Ask::Push(full, high) = n.ask {
        let v = put(own, pushed(n, high));
        let way = n.way.extend(0.);
        if let (Some(tip), Some(ahead)) = (project(v), project(v + way * 10.)) {
            let to = (ahead - tip).normalized();
            let much = (s.at / full.max(1e-6)).clamp(0.25, 1.5);
            let k = k * (s.at / full.max(1e-6) * 6.).clamp(0., 1.);
            taken.extend(push(ui, t, tip, to, 30. + 50. * much, &n.say(s.at), k));
        }
    }
    taken
}

/// An arrow with how much it is, and where those are on the screen.
fn push(ui: &Ui, t: &Theme, tip: Pos2, to: egui::Vec2, long: f32, much: &str, k: f32) -> [Rect; 2] {
    let p = ui.painter();
    let tip = tip - to * 5.;
    let tail = tip - to * long;
    viewport::arrow(p, tail, tip, alpha(t.text, k), 2.);
    let g = widgets::galley(ui, much, sans(13., 600), alpha(t.text, k));
    let at = tail - to * (9. + g.size().x / 2. * to.x.abs() + g.size().y / 2. * to.y.abs());
    let own = Rect::from_center_size(at, g.size() + vec2(12., 8.));
    widgets::put(p, at, Align2::CENTER_CENTER, g);
    [Rect::from_two_pos(tail, tip).expand(9.), own]
}

/// Where a push that high up meets it, coming the way it tips.
fn pushed(n: &Try, high: f32) -> Vec3 {
    let s = &n.stand;
    let high = high.min(0.98 * (s.top - s.floor));
    (s.middle.truncate() - n.way * n.out).extend(s.floor + high)
}

/// The mark for a balance point on drawings: a round in quarters.
fn weight_mark(p: &egui::Painter, at: Pos2, k: f32) {
    const R: f32 = 7.5;
    let (dark, light) = (Color32::from_black_alpha((235. * k) as u8), Color32::from_white_alpha((255. * k) as u8));
    p.circle(at, R + 1.5, light, Stroke::NONE);
    p.circle_filled(at, R, dark);
    for q in [0f32, 2.] {
        let arc = (0..=8).map(|i| (q + i as f32 / 8.) * std::f32::consts::FRAC_PI_2).map(|a| at + (R - 1.) * vec2(a.cos(), a.sin()));
        p.add(egui::Shape::convex_polygon(std::iter::once(at).chain(arc).collect(), light, Stroke::NONE));
    }
}

/// Its slider under the model: how hard it is pushed or how far it is tilted, amber from where it goes.
pub(super) fn player(ui: &mut Ui, t: &Theme, sim: &mut Sim, free: Rect, k: f32) {
    let Some(n) = sim.standing.now.clone() else { return };
    let most = n.most();
    let from = n.tips.min(n.slides).max(0.) / most;
    let marks: Vec<(f32, f32)> = if from < 1. { vec![(from, 1.)] } else { vec![] };
    let goes = n.at(sim.standing.at) != End::Stays;
    let said = n.say(sim.standing.at);
    let tip = match n.ask {
        Ask::Push(..) => "Push it",
        _ => "Tilt it",
    };
    let look = crate::slider::Look { marks: &marks, mark: crate::slider::AMBER, free: Some((0., t.ok)), ..Default::default() };
    let got = viewport::playing(ui, t, free, k, viewport::Player { playing: sim.standing.playing, tip, said, warn: goes, room: 78., at: sim.standing.at / most, look });
    if got.pressed {
        let on = !sim.standing.playing;
        sim.standing.play(on);
        ui.ctx().request_repaint();
    }
    if let Some(at) = got.moved {
        sim.standing.set(at * most);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn build(src: &str) -> Build {
        let b = crate::real::test(src, std::path::Path::new("design.weave"), &[]);
        assert_eq!(b.errors, 0, "{:?}", b.diags.iter().map(|d| &d.message).collect::<Vec<_>>());
        b
    }
    const DESK: &str = "design d \"d\"\nprinter { nozzle: 0.4 mm, layer: 0.2 mm, material: PETG }\n";
    fn tries(b: &Build) -> Vec<Try> {
        b.checks.iter().map(|c| Try::of(b, c).unwrap_or_else(|| panic!("{}", c.text))).collect()
    }

    #[test]
    fn how_it_stands_is_worked_out_as_the_build_does() {
        let b = build(&format!("{DESK}part lamp {{\n  foot = cylinder(d: 70, h: 10)\n  pole = add cylinder(d: 12, h: 150) on foot.top\n}}\npart hook {{\n  f = box(30, 20, h: 8) at {{x: 100, y: 0, z: 0}}\n  p = add box(12, 10, h: 60) at {{x: 108, y: 0, z: 8}}\n}}\npart cap {{ c = box(20, 20, h: 10) at {{x: 0, y: 0, z: 160}} }}\ncheck stays_upright(lamp, push: 0.1 N)\ncheck stays_upright(hook, push: 0.05 N, at: 40 mm, toward: +y)\ncheck stays_upright(lamp, push: 0.1 N, with: [cap])\ncheck stays_put(hook, slope: 5 deg)\ncheck tip_angle(hook) >= 3 deg\ncheck tip_angle(lamp, with: [cap]) >= 3 deg\n"));
        for (t, c) in tries(&b).iter().zip(&b.checks) {
            let s = &t.stand;
            let own = match t.ask {
                Ask::Push(_, up) => s.weight() * t.reach / up,
                _ => t.reach.atan2(s.high()).to_degrees(),
            };
            let says = match t.ask {
                Ask::Push(..) => said(&c.detail, "tips at ", "N"),
                Ask::Slope(_) => said(&c.detail, "tips past ", "deg"),
                Ask::Tilt(_) => said(&c.detail, " is ", "deg"),
            };
            let says = says.unwrap_or_else(|| panic!("{}", c.detail));
            assert!((own - says).abs() < 0.02 * says + 0.006, "{}: {own} and {}", c.text, c.detail);
        }
        let all = tries(&b);
        assert_eq!((all[1].way, all[1].one_way, all[1].ask), (Vec2::Y, true, Ask::Push(0.05, 40.)));
        assert_eq!(all[2].stand.parts, ["lamp", "cap"]);
        assert_eq!(all[5].stand.parts, ["lamp", "cap"]);
        assert!(all[0].stand.even() && !all[1].stand.even());
    }

    #[test]
    fn what_it_says_to_do_makes_it_stand() {
        let checks = "check stays_upright(sign, push: 0.5 N)\ncheck tip_angle(sign) >= 15 deg\n";
        let sign = |foot: &str| build(&format!("{DESK}part sign {{\n  s = box(60, 14, h: 110)\n{foot}}}\n{checks}"));
        let b = sign("");
        let all = tries(&b);
        assert!(all.iter().all(|t| t.end == End::Tips));
        let does = wider(&all[0], &all);
        // (One answer, whichever of its cards is picked.)
        assert_eq!(does, wider(&all[1], &all));
        assert_eq!(does[0].1, "It is 60 × 14 mm now.");
        let size = does[0].0.strip_prefix("Make its base ").unwrap().trim_end_matches(" mm").replace(" ×", ",");
        let b = sign(&format!("  f = add box({size}, h: 3)\n"));
        assert!(b.checks.iter().all(|c| c.pass == Some(true)), "{size}: {:?}", b.checks.iter().map(|c| &c.detail).collect::<Vec<_>>());

        // Out over one side: by a longer foot there, or by weight in it.
        let lean = |foot: &str, with: &str, more: &str| build(&format!("{DESK}part lean {{\n  f = box(30, 20, h: 8)\n  p = add box(90, 10, h: 10) at {{x: 30, y: 0, z: 8}}\n{foot}}}\n{more}check tip_angle(lean{with}) >= 10 deg\ncheck stays_upright(lean, push: 0.1 N{with})\n"));
        let b = lean("", "", "");
        let all = tries(&b);
        assert!(all[0].falls());
        let does = wider(&all[0], &all);
        assert_eq!(does, [("Make its base 46 × 22 mm".into(), "It is 30 × 20 mm now. Most of that goes to the right. Or put 20 g of weight in the bottom of it.".into())]);
        let b = lean("  g = add box(46, 22, h: 1) at {x: 8, y: 0, z: 0}\n", "", "");
        assert!(b.checks.iter().all(|c| c.pass == Some(true)), "{:?}", b.checks.iter().map(|c| &c.detail).collect::<Vec<_>>());
        let b = lean("", ", with: [slug]", "part slug material steel { s = box(20, 16, h: 8) }\n");
        assert!((b.part("slug").unwrap().weighs.unwrap().0 - 20.1).abs() < 0.2);
        assert!(b.checks.iter().all(|c| c.pass == Some(true)), "{:?}", b.checks.iter().map(|c| &c.detail).collect::<Vec<_>>());
    }

    #[test]
    fn it_goes_where_the_check_says_and_not_before() {
        let b = build(&format!("{DESK}part sign {{ s = box(60, 14, h: 110) }}\npart ball {{ s = sphere(d: 40) at {{x: 90, y: 0, z: 20}} }}\npart slab {{ s = box(60, 60, h: 10) at {{x: 200, y: 0, z: 0}} }}\ncheck stays_upright(sign, push: 0.5 N)\ncheck stays_put(ball, slope: 5 deg)\ncheck stays_upright(ball, push: 0.1 N)\ncheck stays_put(slab, slope: 25 deg)\ncheck stays_upright(slab, push: 0.5 N)\n"));
        let all = tries(&b);
        assert_eq!(all.iter().map(|t| t.end).collect::<Vec<_>>(), [End::Tips, End::Rolls, End::Rolls, End::Slides, End::Slides]);
        let sign = &all[0];
        assert_eq!([0., 0.05, 0.1, 0.5].map(|v| sign.at(v)), [End::Stays, End::Stays, End::Tips, End::Tips]);
        // (Past its edge its weight is over nothing.)
        let mid = |v: f32, gone: f32| { let own = sign.placed(v, gone)[1]; own.0 * sign.stand.middle + own.1 };
        assert!(sign.stand.past(mid(0., 0.).truncate(), sign.way) > 6.9 && sign.stand.past(mid(0.5, 1.).truncate(), sign.way) < -5.);
        // On its slope what slides goes down, with the ground.
        let slab = &all[3];
        assert!(slab.at(16.) == End::Stays && slab.at(18.) == End::Slides);
        let z = |gone: f32| { let own = slab.placed(25., gone)[1]; (own.0 * slab.stand.middle + own.1).z };
        assert!(z(1.) < z(0.) - 5.);
    }

    #[test]
    fn the_build_says_where_it_lands_or_gives_way() {
        assert_eq!(patch("`leg.l` over x -15, y 121.9..160, z 40 and is still going"), Some(("leg.l", Vec3::new(-15., 140.95, 40.))));
        assert_eq!(patch("`base.b` near (-1.1, -3.2, 8)"), Some(("base.b", Vec3::new(-1.1, -3.2, 8.))));
        assert_eq!(patch("toward -x along `leg.l`, turning 30.8 deg"), None);
        assert_eq!((on("chute.c"), on("dice_tower.baffle")), ("On the chute".into(), "Baffle of the dice tower".into()));
    }

    #[test]
    fn what_is_let_go_drops_to_where_the_build_says() {
        let b = build(&format!("{DESK}part tray {{ b = box(80, 80, h: 30)\n room = cut pocket(inset: 3, depth: 26) on b.top }}\npart marble reference {{ d = sphere(d: 12) at {{x: 10, y: 0, z: 60}} }}\ncheck lands(marble, in: tray)\n"));
        let c = centre(b.part("marble").unwrap()).unwrap();
        assert!((c - Vec3::new(10., 0., 60.)).length() < 0.05, "{c}");
        let d = drop(&b, &b.checks[0], "marble").unwrap_or_else(|| panic!("{}", b.checks[0].detail));
        assert!((d - Vec3::new(0., 0., -50.)).length() < 0.05, "{d}");
    }
}
