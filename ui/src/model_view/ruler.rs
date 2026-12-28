//! The ruler: points put on the model by hand, and what there is to say of them. A point goes to a
//! corner, the middle of an edge, the center of a round one, or along an edge, whichever is near the
//! pointer and in sight; else it stays on the face under it. The edges are those of the solid
//! itself, not of its mesh, so what is measured from them is exact.
//!
//! Or edges are picked, each whole. From one point to the next it goes straight, or by an edge; back at the first it has
//! gone round something, and there is an area to it, and what of the part is straight through that.
//!
//! A point keeps to the part it is on, as that moves in Motion or goes apart. Its own card is where
//! that of the page is while it is out: the figures, by what they are of.

use std::collections::HashMap;
use std::sync::Arc;

use egui::{Align2, Color32, Mesh, Pos2, Rect, Stroke, StrokeKind, Ui, Vec2, epaint, pos2, vec2};
use glam::{Quat, Vec3};

use super::deck::{self, HEAD};
use super::figure::{self, Figure, Shows};
use super::measure::{Dims, area_text, badge, clear_of, closest_on_tri, volume_text};
use super::menu::within;
use super::peek::{From, Sight as Seen};
use super::tools::{Done, Shown, come, track};
use super::{ORANGE, PEACH, PickPart, UNITS, length_text, pick, traced, trimmed};
use crate::data::ModelKind;
use crate::icons;
use crate::real::Build;
use crate::theme::{Theme, alpha, sans};
use crate::viewer::Camera;
use crate::widgets::{self, SegOpt, cr, galley, lerp_color, put};

/// How near the pointer has to be on screen: to a place on an edge, and to the edge.
const NEAR_POINT: f32 = 11.0;
const NEAR_EDGE: f32 = 9.0;
/// The same while edges are what is picked.
const NEAR_WHOLE: f32 = 14.0;
/// A length that is as good as none, mm.
const NONE: f32 = 5e-3;

// ---------------------------------------------------------------- edges

/// An edge of a part, from corner to corner.
#[derive(Debug, PartialEq)]
struct Line {
    pts: Vec<Vec3>,
    shape: Shape,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Shape {
    Straight,
    /// About `c`, square to `n`, `r` from it; all the way round or not.
    Round { c: Vec3, n: Vec3, r: f32, whole: bool },
    Other,
}

impl Line {
    fn new(pts: Vec<Vec3>) -> Self {
        let shape = shape(&pts);
        Self { pts, shape }
    }

    fn ends(&self) -> (Vec3, Vec3) {
        (self.pts[0], self.pts[self.pts.len() - 1])
    }

    fn length(&self) -> f32 {
        self.pts
            .windows(2)
            .map(|w| w[0].distance(w[1]))
            // (Round the circle, not along the chords drawn for it.)
            .map(|d| if let Shape::Round { r, .. } = self.shape { 2.0 * r * (d / (2.0 * r)).clamp(0.0, 1.0).asin() } else { d })
            .sum()
    }

    /// The way it goes, if that is the same all along.
    fn way(&self) -> Option<Vec3> {
        let (a, b) = self.ends();
        (self.shape == Shape::Straight).then(|| (b - a).normalize_or_zero())
    }

    /// The two as one, where they are pieces of the same line that meet.
    fn joined(&self, o: &Line) -> Option<Line> {
        let same = match (self.shape, o.shape) {
            (Shape::Straight, Shape::Straight) => self.way()?.dot(o.way()?).abs() > 0.999_99,
            (Shape::Round { c, r, whole: false, .. }, Shape::Round { c: d, r: q, whole: false, .. }) => c.distance(d) < 0.01 && (r - q).abs() < 0.01,
            _ => false,
        };
        let meet = |a: Vec3, b: Vec3| a.distance(b) < 1e-3;
        let ((a, b), (c, d)) = (self.ends(), o.ends());
        let mut pts = self.pts.clone();
        let mut more = o.pts.clone();
        match (meet(b, c), meet(b, d), meet(a, c), meet(a, d)) {
            _ if !same => return None,
            (true, ..) => {}
            (_, true, ..) => more.reverse(),
            (_, _, true, _) => pts.reverse(),
            (_, _, _, true) => {
                pts.reverse();
                more.reverse();
            }
            _ => return None,
        }
        pts.extend(more.into_iter().skip(1));
        Some(Line::new(pts))
    }
}

/// Whether points in turn are on a straight line, or on a circle.
fn shape(pts: &[Vec3]) -> Shape {
    let (a, b) = (pts[0], pts[pts.len() - 1]);
    let way = (b - a).normalize_or_zero();
    if way != Vec3::ZERO && pts.iter().all(|p| (*p - a - way * (*p - a).dot(way)).length() < 1e-3) {
        return Shape::Straight;
    }
    if pts.len() < 5 {
        return Shape::Other;
    }
    // (Through three of them.)
    let third = pts.len() / 3;
    let (u, v) = (pts[third] - a, pts[2 * third] - a);
    let w = u.cross(v);
    if w.length_squared() < 1e-9 {
        return Shape::Other;
    }
    let c = a + (v.cross(w) * u.length_squared() + w.cross(u) * v.length_squared()) / (2.0 * w.length_squared());
    let (n, r) = (w.normalize(), a.distance(c));
    let near = 2e-3 + r * 1e-4;
    let turned: f32 = pts.windows(2).map(|w| w[0].distance(w[1])).sum::<f32>() / r;
    // (Of a sliver of one there is no telling where its center is.)
    if turned > 0.5 && pts.iter().all(|p| (p.distance(c) - r).abs() < near && (*p - c).dot(n).abs() < near) {
        return Shape::Round { c, n, r, whole: a.distance(b) < 1e-3 };
    }
    Shape::Other
}

/// The edges of a part, put together from the pieces they are drawn in (`faces`: the two that each
/// is between).
fn lines(edges: &[[Vec3; 2]], faces: &[[u32; 2]]) -> Vec<Arc<Line>> {
    let mut runs: Vec<([u32; 2], Vec<Vec3>)> = vec![];
    for (e, f) in edges.iter().zip(faces) {
        let f = [f[0].min(f[1]), f[0].max(f[1])];
        if let Some((of, run)) = runs.last_mut()
            && *of == f
            && let [.., a, b] = run[..]
            && b == e[0]
            // (Not round a corner.)
            && (b - a).normalize_or_zero().dot((e[1] - b).normalize_or_zero()) > 0.94
        {
            run.push(e[1]);
        } else if e[0] != e[1] {
            runs.push((f, vec![e[0], e[1]]));
        }
    }
    // (One that is cut into pieces has no corner where they meet.)
    let mut by: HashMap<[u32; 2], Vec<Line>> = HashMap::new();
    for (f, run) in runs {
        let mut line = Line::new(run);
        let of = by.entry(f).or_default();
        while let Some((i, whole)) = of.iter().enumerate().find_map(|(i, o)| Some((i, o.joined(&line)?))) {
            of.swap_remove(i);
            line = whole;
        }
        of.push(line);
    }
    let mut by: Vec<_> = by.into_iter().collect();
    by.sort_by_key(|b| b.0);
    by.into_iter().flat_map(|b| b.1).map(Arc::new).collect()
}

// ---------------------------------------------------------------- points

/// What a point is on.
#[derive(Clone, Debug, PartialEq)]
enum On {
    Corner,
    Middle(Arc<Line>),
    Center(Arc<Line>),
    Edge(Arc<Line>),
    /// Facing that way.
    Face(Vec3),
}

/// A point, in the coordinates of its part.
#[derive(Clone, Debug, PartialEq)]
struct Point {
    part: &'static str,
    at: Vec3,
    on: On,
}

impl Point {
    fn name(&self) -> &'static str {
        match self.on {
            On::Corner => "Corner",
            On::Middle(_) => "Middle of an edge",
            On::Center(_) => "Center",
            On::Edge(_) => "On an edge",
            On::Face(_) => "On a face",
        }
    }

    fn line(&self) -> Option<&Arc<Line>> {
        match &self.on {
            On::Middle(l) | On::Center(l) | On::Edge(l) => Some(l),
            _ => None,
        }
    }
}

/// The view, as points are looked for in it.
pub(super) struct Sight<'a> {
    pub picks: &'a [PickPart],
    pub cam: &'a Camera,
    pub size: Vec2,
    pub offsets: &'a [(&'static str, Vec3)],
    pub rotations: &'a [(&'static str, Quat)],
    pub clip: Option<(Vec3, f32)>,
    pub shown: &'a dyn Fn(&str) -> bool,
}

impl Sight<'_> {
    fn place(&self, part: &str) -> (Quat, Vec3) {
        (self.rotations.iter().find(|r| r.0 == part).map_or(Quat::IDENTITY, |r| r.1), self.offsets.iter().find(|o| o.0 == part).map_or(Vec3::ZERO, |o| o.1))
    }

    fn hit(&self, at: Pos2) -> Option<(&'static str, u32, f32)> {
        let (o, d) = self.cam.ray(at, self.size);
        pick(self.picks, self.offsets, self.rotations, self.shown, |_| false, self.clip, o, d)
    }

    /// Nothing is in front of it.
    fn sees(&self, p: Vec3) -> bool {
        if self.clip.is_some_and(|(n, d)| p.dot(n) > d + 1e-3) {
            return false;
        }
        let Some(at) = self.cam.project(p, self.size) else { return false };
        let far = self.cam.ray(at, self.size).0.distance(p);
        // (What it is on is no further off than it is, give or take.)
        self.hit(at).is_none_or(|h| h.2 > far - 0.06 - far * 5e-4)
    }

    /// Where a point is on screen, in the world.
    fn at(&self, p: &Point) -> Vec3 {
        let (q, off) = self.place(p.part);
        q * p.at + off
    }

    /// The point for the pointer at `at`, of what is near it; `edges`: only along an edge.
    fn snap(&self, all: &[(&'static str, Vec<Arc<Line>>)], at: Pos2, edges: bool) -> Option<Point> {
        let vp = self.cam.view_proj(self.size.x / self.size.y);
        // On screen, and how far off.
        let on = |p: Vec3| {
            let c = vp * p.extend(1.0);
            (c.w > 1e-3).then(|| (pos2((c.x / c.w * 0.5 + 0.5) * self.size.x, (0.5 - c.y / c.w * 0.5) * self.size.y), c.w))
        };
        let mut found: Vec<(bool, f32, Point, Vec3)> = vec![];
        for (part, lines) in all.iter().filter(|p| (self.shown)(p.0)) {
            let (q, off) = self.place(part);
            for line in lines {
                let mut near = |v: Vec3, on_: On| {
                    let w = q * v + off;
                    if let Some(d) = on(w).map(|s| s.0.distance(at)).filter(|d| *d <= NEAR_POINT && !edges) {
                        found.push((false, d, Point { part, at: v, on: on_ }, w));
                    }
                };
                let (a, b) = line.ends();
                let round = if let Shape::Round { c, whole, .. } = line.shape {
                    near(c, On::Center(line.clone()));
                    whole
                } else {
                    a.distance(b) < 1e-3
                };
                if !round {
                    near(a, On::Corner);
                    near(b, On::Corner);
                }
                if line.shape == Shape::Straight {
                    near((a + b) / 2.0, On::Middle(line.clone()));
                }
                // The nearest it comes to the pointer.
                let mut best: Option<(f32, Vec3)> = None;
                let mut last = on(q * line.pts[0] + off);
                for w in line.pts.windows(2) {
                    let next = on(q * w[1] + off);
                    if let (Some((a, za)), Some((b, zb))) = (std::mem::replace(&mut last, next), next) {
                        let ab = b - a;
                        let s = if ab.length_sq() < 1e-6 { 0.0 } else { ((at - a).dot(ab) / ab.length_sq()).clamp(0.0, 1.0) };
                        let d = (a + ab * s).distance(at);
                        if d <= (if edges { NEAR_WHOLE } else { NEAR_EDGE }) && best.is_none_or(|b| d < b.0) {
                            // (Half way on screen is not half way along what goes off from the eye.)
                            best = Some((d, w[0].lerp(w[1], s * za / (s * za + (1.0 - s) * zb))));
                        }
                    }
                }
                if let Some((d, mut v)) = best {
                    // (On the circle, not on the chord drawn for it.)
                    if let Shape::Round { c, r, .. } = line.shape {
                        v = c + (v - c).normalize_or_zero() * r;
                    }
                    found.push((true, d, Point { part, at: v, on: On::Edge(line.clone()) }, q * v + off));
                }
            }
        }
        // Places on an edge come before the rest of it.
        found.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
        let mut tried: Vec<Vec3> = vec![];
        for (_, _, p, w) in found {
            if tried.iter().any(|t| t.distance(w) < 1e-3) {
                continue;
            }
            if self.sees(w) {
                return Some(p);
            }
            tried.push(w);
            if tried.len() > 8 {
                break;
            }
        }
        if edges {
            return None;
        }
        // None: on the face there.
        let (part, face, far) = self.hit(at)?;
        let (o, d) = self.cam.ray(at, self.size);
        let (q, off) = self.place(part);
        let v = q.inverse() * (o + d * far - off);
        let pp = self.picks.iter().find(|p| p.name == part)?;
        let on = pp.tris.iter().zip(&pp.face).filter(|(_, f)| **f == face).map(|(t, _)| t).min_by(|a, b| closest_on_tri(v, a).distance(v).total_cmp(&closest_on_tri(v, b).distance(v)))?;
        Some(Point { part, at: v, on: On::Face((on[1] - on[0]).cross(on[2] - on[0]).normalize_or_zero()) })
    }
}

/// A point where its part is: as built or posed, and as it is on screen.
#[derive(Clone, Copy, Debug)]
struct Spot {
    at: Vec3,
    seen: Vec3,
    way: Way,
}

/// What there is about a point to hold another's against.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Way {
    None,
    /// Along an edge, or the axis of a round one.
    Along(Vec3),
    Axis(Vec3),
    /// Out of a face.
    Out(Vec3),
}

/// An edge, and the part it is of.
type Of1 = (&'static str, Arc<Line>);

/// How a point goes on to the next.
#[derive(Clone, Debug, PartialEq)]
enum By {
    Straight,
    Edge(Of1),
    /// It does not: edges that do not meet are each by themselves.
    Gap,
}

/// Points that go on one to the next, without a gap.
type Chain = (Vec<Point>, Vec<By>);

/// The points in turn, and how each goes on to the next. `shut`: the last goes on to the first.
#[derive(Clone, Default, Debug, PartialEq)]
struct Path {
    points: Vec<Point>,
    legs: Vec<By>,
    shut: bool,
}

fn curved(legs: &[By]) -> bool {
    legs.iter().any(|l| matches!(l, By::Edge(e) if e.1.shape != Shape::Straight))
}

impl Path {
    /// There is something for it to go round.
    fn closes(&self) -> bool {
        !self.shut && !self.legs.contains(&By::Gap) && (self.points.len() > 2 || self.points.len() == 2 && curved(&self.legs))
    }

    /// The edge it is on or is, if that is all there is of it.
    fn edge(&self) -> Option<Of1> {
        match (self.points.as_slice(), self.legs.as_slice()) {
            ([p], []) => p.line().map(|l| (p.part, l.clone())),
            (_, [By::Edge(l)]) => Some(l.clone()),
            _ => None,
        }
    }

    fn has(&self, e: &Of1) -> bool {
        self.legs.iter().any(|l| matches!(l, By::Edge(o) if o == e))
    }

    /// Without the last thing put on it.
    fn less(&mut self) {
        let by = self.legs.pop();
        if !std::mem::take(&mut self.shut) {
            self.points.pop();
        }
        // (An edge went on whole.)
        if matches!(by, Some(By::Edge(_))) && matches!(self.legs.last(), None | Some(By::Gap)) {
            self.points.pop();
            self.legs.pop();
        }
    }

    /// Pick an edge as well, or leave it out again. Those that meet go on from one to the other,
    /// whatever order they were picked in. `on` is where a point is.
    fn take(&mut self, e: Of1, on: &dyn Fn(&Point) -> Vec3) {
        let meet = |a: Option<&Point>, b: Option<&Point>| a.zip(b).is_some_and(|(a, b)| on(a).distance(on(b)) < 1e-3);
        let round = |c: &Chain| (c.1.len() > 2 || curved(&c.1)) && meet(c.0.first(), c.0.last());
        let had = self.has(&e);
        let mut points = std::mem::take(&mut self.points);
        if self.shut {
            points.extend(points.first().cloned());
        }
        let mut chains: Vec<Chain> = vec![];
        let mut legs = std::mem::take(&mut self.legs).into_iter();
        let mut now: Chain = (vec![], vec![]);
        for p in points {
            now.0.push(p);
            match legs.next() {
                Some(By::Edge(l)) if had && l == e => chains.push(std::mem::take(&mut now)),
                Some(By::Gap) | None => chains.push(std::mem::take(&mut now)),
                Some(by) => now.1.push(by),
            }
        }
        if had {
            chains.retain(|c| !c.1.is_empty());
        } else {
            let (a, b) = e.1.ends();
            let end = |at: Vec3| Point { part: e.0, at, on: On::Corner };
            chains.push((vec![end(a), end(b)], vec![By::Edge(e)]));
        }
        // (Each onto the first it meets, and that maybe onto another then.)
        let two = |c: &[Chain]| {
            (0..c.len()).flat_map(|i| (i + 1..c.len()).map(move |j| (i, j))).find(|&(i, j)| {
                let ends = |c: &Chain| [c.0.first().cloned(), c.0.last().cloned()];
                !round(&c[i]) && !round(&c[j]) && ends(&c[i]).iter().any(|a| ends(&c[j]).iter().any(|b| meet(a.as_ref(), b.as_ref())))
            })
        };
        while let Some((i, j)) = two(&chains) {
            let mut next = chains.remove(j);
            let to = &mut chains[i];
            if !meet(to.0.last(), next.0.first()) && !meet(to.0.last(), next.0.last()) {
                to.0.reverse();
                to.1.reverse();
            }
            if !meet(to.0.last(), next.0.first()) {
                next.0.reverse();
                next.1.reverse();
            }
            to.0.extend(next.0.into_iter().skip(1));
            to.1.extend(next.1);
        }
        self.shut = chains.len() == 1 && round(&chains[0]);
        for (points, legs) in chains {
            if !self.points.is_empty() {
                self.legs.push(By::Gap);
            }
            self.points.extend(points);
            self.legs.extend(legs);
        }
        if self.shut {
            self.points.pop();
        }
    }
}

/// From one point to the next, where the parts are.
#[derive(Clone, Debug)]
struct Leg {
    at: Vec<Vec3>,
    seen: Vec<Vec3>,
    len: f32,
    curved: bool,
    /// There is nothing between the two.
    gap: bool,
    /// The middle of the circle it goes along, square to what, and how far from it.
    round: Option<(Vec3, Vec3, f32)>,
}

impl Leg {
    /// The way it goes off from its start, or back from its end.
    fn off(&self, end: bool) -> Option<Vec3> {
        if self.gap {
            return None;
        }
        let n = self.at.len();
        let (p, q) = if end { (self.at[n - 1], self.at[n - 2]) } else { (self.at[0], self.at[1]) };
        match self.round {
            Some((c, n, _)) => {
                let w = n.cross(p - c).normalize_or_zero();
                Some(if w.dot(q - p) < 0.0 { -w } else { w })
            }
            None => (!self.curved).then(|| (q - p).normalize_or_zero()),
        }
    }

    /// Half way along it, on screen.
    fn half(&self) -> Vec3 {
        let mut left = self.seen.windows(2).map(|w| w[0].distance(w[1])).sum::<f32>() / 2.0;
        for w in self.seen.windows(2) {
            let l = w[0].distance(w[1]);
            if left <= l {
                return w[0].lerp(w[1], left / l.max(1e-6));
            }
            left -= l;
        }
        self.seen[0]
    }
}

/// The whole of what was put on the model, where its parts are.
#[derive(Clone, Default, Debug)]
pub(super) struct Trail {
    spots: Vec<Spot>,
    legs: Vec<Leg>,
    shut: bool,
    edge: Option<Arc<Line>>,
    /// How the part that is of is turned, and moved on screen.
    turned: Option<(Quat, Vec3)>,
    body: Option<Body>,
}

/// What is straight through a closed shape: how much, mm³, and from where to where, along the way
/// the shape looks.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Body {
    volume: f32,
    lo: f32,
    hi: f32,
    /// There is nothing in it: it is a hole, or a pocket.
    open: bool,
}

impl Trail {
    /// What there is from point to point, each with which that is.
    fn lines(&self) -> impl Iterator<Item = (usize, &Leg)> {
        self.legs.iter().enumerate().filter(|l| !l.1.gap)
    }

    fn gaps(&self) -> bool {
        self.legs.iter().any(|l| l.gap)
    }

    /// The number of each point: one place has one number, however many edges meet there.
    fn numbers(&self) -> Vec<usize> {
        let (mut out, mut next): (Vec<usize>, usize) = (vec![], 0);
        for (i, s) in self.spots.iter().enumerate() {
            let same = |o: &Spot| s.at.distance(o.at) < 1e-3 && s.seen.distance(o.seen) < 1e-3;
            out.push(self.spots[..i].iter().position(same).map_or_else(|| { next += 1; next - 1 }, |j| out[j]));
        }
        out
    }

    /// The two things there are to hold against each other: two points, or two edges that do not
    /// meet.
    fn pair(&self) -> Option<(Spot, Spot)> {
        if let ([a, b], [l], false) = (self.spots.as_slice(), self.legs.as_slice(), self.shut) {
            return (!l.gap && !l.curved).then_some((*a, *b));
        }
        let of = |i: usize| {
            let (l, s) = (&self.legs[i], &self.spots[i]);
            match l.round {
                Some((c, n, _)) => Some(Spot { at: c, seen: c + s.seen - s.at, way: Way::Axis(n) }),
                None => l.off(false).map(|w| Spot { at: l.at[0], seen: l.seen[0], way: Way::Along(w) }),
            }
        };
        match self.legs.as_slice() {
            [a, b, c] if !a.gap && b.gap && !c.gap => Some((of(0)?, of(2)?)),
            _ => None,
        }
    }

    /// The box round all of it.
    fn bounds(&self, seen: bool) -> (Vec3, Vec3) {
        let all = || self.lines().flat_map(|(_, l)| if seen { &l.seen } else { &l.at }).copied();
        (all().reduce(Vec3::min).unwrap_or_default(), all().reduce(Vec3::max).unwrap_or_default())
    }

    /// All the way round it, each place once.
    fn round(&self, seen: bool) -> Vec<Vec3> {
        self.legs.iter().flat_map(|l| { let p = if seen { &l.seen } else { &l.at }; p[..p.len() - 1].iter().copied() }).collect()
    }

    /// What it goes round, and the way that looks; or why it goes round nothing.
    fn area(&self) -> Result<(f32, Vec3), &'static str> {
        let (flat, way) = area(&self.round(false))?;
        // (Between an arc and the lines it is drawn in.)
        let more: f32 = self
            .legs
            .iter()
            .filter_map(|l| l.round.map(|r| (l, r)))
            .map(|(l, (c, _, r))| {
                l.at.windows(2)
                    .map(|w| {
                        let turn = 2.0 * (w[0].distance(w[1]) / (2.0 * r)).clamp(0.0, 1.0).asin();
                        r * r / 2.0 * (turn - turn.sin()) * (w[0] - c).cross(w[1] - c).dot(way).signum()
                    })
                    .sum::<f32>()
            })
            .sum();
        Ok((flat + more, way))
    }
}

/// Points as they are on a plane, `u` and `v` its ways.
fn plane(pts: &[Vec3], n: Vec3) -> (Vec3, Vec3, Vec<glam::Vec2>) {
    let u = n.any_orthonormal_vector();
    let v = n.cross(u);
    (u, v, pts.iter().map(|p| glam::vec2((*p - pts[0]).dot(u), (*p - pts[0]).dot(v))).collect())
}

/// A flat shape in triangles, between its own corners. It goes round to the left.
fn ears(p: &[glam::Vec2]) -> Vec<[usize; 3]> {
    let turn = |a: usize, b: usize, c: usize| (p[b] - p[a]).perp_dot(p[c] - p[a]);
    let mut left: Vec<usize> = (0..p.len()).collect();
    let mut out = vec![];
    while left.len() > 3 {
        let n = left.len();
        let ear = (0..n).find(|&i| {
            let (a, b, c) = (left[(i + n - 1) % n], left[i], left[(i + 1) % n]);
            turn(a, b, c) > 0.0 && !left.iter().any(|&q| ![a, b, c].contains(&q) && turn(a, b, q) >= 0.0 && turn(b, c, q) >= 0.0 && turn(c, a, q) >= 0.0)
        });
        // (None but where some are on one line: that corner holds nothing.)
        let i = ear.unwrap_or_else(|| (0..n).min_by(|&i, &j| { let t = |i: usize| turn(left[(i + n - 1) % n], left[i], left[(i + 1) % n]).abs(); t(i).total_cmp(&t(j)) }).unwrap_or(0));
        out.push([left[(i + n - 1) % n], left[i], left[(i + 1) % n]]);
        left.remove(i);
    }
    if let [a, b, c] = left[..] {
        out.push([a, b, c]);
    }
    out
}

/// The part of a flat shape where `on` is not under nothing.
fn cut(shape: &[Vec3], on: impl Fn(Vec3) -> f32) -> Vec<Vec3> {
    let mut out = vec![];
    for (i, a) in shape.iter().enumerate() {
        let b = shape[(i + 1) % shape.len()];
        let (x, y) = (on(*a), on(b));
        if x >= 0.0 {
            out.push(*a);
        }
        if (x >= 0.0) != (y >= 0.0) {
            out.push(a.lerp(b, x / (x - y)));
        }
    }
    out
}

/// What of a solid (`tris`, looking out of it) is straight through a flat shape that looks `n`. A
/// shape round an opening has the opening instead, as deep as its walls are.
fn body(round: &[Vec3], n: Vec3, tris: impl Iterator<Item = [Vec3; 3]>) -> Option<Body> {
    const TOUCH: f32 = 0.02;
    let (u, v, flat) = plane(round, n);
    let area = flat.iter().enumerate().map(|(i, a)| a.perp_dot(flat[(i + 1) % flat.len()])).sum::<f32>() / 2.0;
    let within: Vec<[glam::Vec2; 3]> = ears(&flat).into_iter().map(|t| t.map(|i| flat[i])).collect();
    let (lo, hi) = flat.iter().fold((flat[0], flat[0]), |(lo, hi), p| (lo.min(*p), hi.max(*p)));
    // Under it and over it: how much, how much of it is there where the shape is, and how far.
    let mut side = [(0.0f32, 0.0f32, 0.0f32); 2];
    let mut walls = (0.0f32, 0.0f32, 0.0f32);
    for t in tris {
        // Across, up, and out of the shape.
        let t = t.map(|p| { let d = p - round[0]; Vec3::new(d.dot(u), d.dot(v), d.dot(n)) });
        if (0..2).any(|i| t.iter().all(|p| p[i] < lo[i] - TOUCH) || t.iter().all(|p| p[i] > hi[i] + TOUCH)) {
            continue;
        }
        let out = (t[1] - t[0]).cross(t[2] - t[0]);
        if out.z.abs() < 1e-3 * out.length() {
            let on = |p: Vec3| (0..flat.len()).any(|i| {
                let (a, b) = (flat[i], flat[(i + 1) % flat.len()]);
                let (p, ab) = (p.truncate(), b - a);
                p.distance(a + ab * ((p - a).dot(ab) / ab.length_squared().max(1e-9)).clamp(0.0, 1.0)) < TOUCH
            });
            if t.iter().all(|p| on(*p)) {
                walls.0 += out.length() / 2.0;
                (walls.1, walls.2) = t.iter().fold((walls.1, walls.2), |w, p| (w.0.min(p.z), w.1.max(p.z)));
            }
            continue;
        }
        for w in &within {
            let mut piece = t.to_vec();
            for i in 0..3 {
                let (a, b) = (w[i], w[(i + 1) % 3]);
                piece = cut(&piece, |p| (b - a).perp_dot(p.truncate() - a));
            }
            if piece.len() < 3 {
                continue;
            }
            for (s, up) in side.iter_mut().zip([-1.0, 1.0]) {
                let piece = cut(&piece, |p| p.z * up);
                for k in 1..piece.len().max(2) - 1 {
                    let (a, b, c) = (piece[0], piece[k], piece[k + 1]);
                    let (over, z) = ((b - a).truncate().perp_dot((c - a).truncate()) / 2.0, (a.z + b.z + c.z) / 3.0);
                    s.0 += z * over;
                    if z.abs() > TOUCH {
                        s.1 += over * up;
                    }
                    if over.abs() > 1e-5 {
                        s.2 = [a, b, c].iter().fold(s.2, |f, p| if p.z.abs() > f.abs() { p.z } else { f });
                    }
                }
            }
        }
    }
    let solid = side.map(|s| if s.1 > 0.02 * area { (s.0, s.2) } else { (0.0, 0.0) });
    let volume = solid[0].0 + solid[1].0;
    if volume > NONE {
        return Some(Body { volume, lo: solid[0].1, hi: solid[1].1, open: false });
    }
    let about: f32 = (0..flat.len()).map(|i| flat[i].distance(flat[(i + 1) % flat.len()])).sum();
    let deep = walls.2 - walls.1;
    (deep > NONE && walls.0 > 0.5 * about * deep).then_some(Body { volume: area * deep, lo: walls.1, hi: walls.2, open: true })
}

// ---------------------------------------------------------------- figures

/// What the figures are put together by, down the card.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
enum Group {
    /// Those most asked for, with no word over them.
    Top,
    Lines,
    Angles,
}

const GROUPS: [(Group, &str); 3] = [(Group::Top, ""), (Group::Lines, "Point to point"), (Group::Angles, "Angles")];

/// What a card says of the points.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(super) enum Of {
    /// All along them, or round them.
    Length,
    /// Of the only edge there is: how far across it is, or how long.
    Edge,
    /// From one to the next.
    Line(usize),
    /// From the first to the last, past the others.
    Straight,
    Apart,
    /// At one of them, between the lines to it and from it.
    Corner(usize),
    /// Between what the two are on.
    Angle,
    Slope,
    Area,
    Volume,
    Depth,
    /// Along X, Y or Z.
    Axis(usize),
}

impl Of {
    fn group(self) -> Group {
        match self {
            Of::Line(_) => Group::Lines,
            Of::Corner(_) | Of::Angle | Of::Slope => Group::Angles,
            _ => Group::Top,
        }
    }
}

#[derive(Clone, PartialEq, Debug)]
struct Fact {
    name: String,
    value: String,
    of: Of,
    /// There is something of it to draw.
    shows: bool,
}

fn angle(a: Vec3, b: Vec3) -> f32 {
    a.normalize_or_zero().dot(b.normalize_or_zero()).clamp(-1.0, 1.0).acos().to_degrees()
}

/// How far apart parallel things through two points are, as the way from the first to the other:
/// lines, faces, or a line and a face. None where they are not parallel.
fn apart(a: &Spot, b: &Spot) -> Option<Vec3> {
    let d = b.at - a.at;
    let across = |n: Vec3| n * d.dot(n);
    match (a.way, b.way) {
        (Way::Along(u) | Way::Axis(u), Way::Along(v) | Way::Axis(v)) => (u.dot(v).abs() > 0.999_99).then(|| d - u * d.dot(u)),
        (Way::Out(n), Way::Out(m)) => (n.dot(m).abs() > 0.999_99).then(|| across(n)),
        (Way::Out(n), Way::Along(u) | Way::Axis(u)) | (Way::Along(u) | Way::Axis(u), Way::Out(n)) => (n.dot(u).abs() < 1e-3).then(|| across(n)),
        _ => None,
    }
}

/// The area flat points in turn go round, and the way it looks; or why there is none.
fn area(p: &[Vec3]) -> Result<(f32, Vec3), &'static str> {
    let Some(&o) = p.first() else { return Err("") };
    let next = |i: usize| p[(i + 1) % p.len()];
    let n = (0..p.len()).map(|i| (p[i] - o).cross(next(i) - o)).sum::<Vec3>() / 2.0;
    let way = n.normalize_or_zero();
    if p.iter().any(|q| (*q - o).dot(way).abs() > 0.02) {
        return Err("These points aren't on one flat plane");
    }
    let side = |a: Vec3, b: Vec3, c: Vec3| (b - a).cross(c - a).dot(way);
    let cross = |i: usize, j: usize| {
        let (a, b, c, d) = (p[i], next(i), p[j], next(j));
        side(a, b, c) * side(a, b, d) < 0.0 && side(c, d, a) * side(c, d, b) < 0.0
    };
    if (0..p.len()).any(|i| (i + 1..p.len()).any(|j| cross(i, j))) {
        return Err("The lines cross each other");
    }
    if n.length() < 0.01 { Err("There's no area between these lines") } else { Ok((n.length(), way)) }
}

/// All there is to say of the points, group by group, and what is most asked for first.
fn facts(t: &Trail, u: usize) -> Vec<Fact> {
    let sym = UNITS[u].0;
    let len = |d: f32| format!("{} {sym}", length_text(d, u));
    let deg = |a: f32| format!("{}°", trimmed(format!("{a:.2}")));
    let mut out = vec![];
    let mut say = |name: &str, value: String, of: Of| out.push(Fact { name: name.into(), value, of, shows: true });
    let (Some(first), Some(last)) = (t.spots.first(), t.spots.last()) else { return out };
    let edge = t.edge.as_ref().map(|l| (l, l.shape));
    if t.legs.is_empty() {
        // One point: the edge it is on.
        match edge {
            Some((_, Shape::Round { r, whole: true, .. })) => say("Diameter", len(2.0 * r), Of::Edge),
            Some((_, Shape::Round { r, .. })) => say("Radius", len(r), Of::Edge),
            Some((l, _)) => say("Edge length", len(l.length()), Of::Edge),
            None => {}
        }
        return out;
    }
    let (n, d) = (t.spots.len(), last.at - first.at);
    let bent = t.lines().any(|(_, l)| l.curved);
    let whole = matches!(edge, Some((_, Shape::Round { whole: true, .. })));
    say(if whole { "Circumference" } else if t.shut { "Perimeter" } else if t.gaps() { "Total length" } else { "Length" }, len(t.legs.iter().map(|l| l.len).sum()), Of::Length);
    if let Some((_, Shape::Round { r, .. })) = edge {
        say(if whole { "Diameter" } else { "Radius" }, len(if whole { 2.0 * r } else { r }), Of::Edge);
    }
    let two = t.pair();
    let straight = d.length();
    if let Some((a, b)) = &two
        && let Some(way) = apart(a, b)
        // (Square across already, or on one line: the length says it.)
        && way.length() > NONE
        && (n > 2 || (way.length() - straight).abs() > NONE)
    {
        let axes = matches!((a.way, b.way), (Way::Axis(_), Way::Axis(_)));
        say(if axes { "Between centers" } else { "Apart" }, len(way.length()), Of::Apart);
    }
    if !t.shut && !t.gaps() && (n > 2 || bent) && straight > NONE {
        say("Start to end", len(straight), Of::Straight);
    }
    if t.lines().count() > 1 {
        let num = t.numbers();
        for (i, l) in t.lines() {
            let (a, b) = (num[i], num[(i + 1) % n]);
            say(&if a == b { format!("Around {}", a + 1) } else { format!("{} to {}", a + 1, b + 1) }, len(l.len), Of::Line(i));
        }
    }

    if let Some((a, b)) = &two {
        if apart(a, b).is_none() {
            match (a.way, b.way) {
                (Way::Along(u) | Way::Axis(u), Way::Along(v) | Way::Axis(v)) => say("Angle", deg(angle(u, v).min(180.0 - angle(u, v))), Of::Angle),
                (Way::Out(n), Way::Out(m)) => say("Angle", deg(angle(n, m)), Of::Angle),
                _ => {}
            }
        }
        // (Flat or upright says itself.)
        let slope = d.z.abs().atan2(d.truncate().length()).to_degrees();
        if n == 2 && straight > NONE && slope > 0.01 && slope < 89.99 {
            say("Slope", deg(slope), Of::Slope);
        }
    }
    let corners: Vec<(usize, f32)> = (0..n).filter_map(|i| corner(t, i).map(|(x, y)| (i, angle(x, y))))
        // (Straight on, or smoothly into a curve, is no corner.)
        .filter(|c| c.1 < 179.9)
        .collect();
    for (i, a) in &corners {
        say(&format!("At point {}", t.numbers()[*i] + 1), deg(*a), Of::Corner(*i));
    }

    if t.shut
        && let Ok((a, _)) = t.area()
    {
        say("Area", area_text(a, u), Of::Area);
        if let Some(b) = t.body {
            say("Volume", volume_text(b.volume, u), Of::Volume);
            say(if b.open { "Hole depth" } else { "Thickness" }, len(b.hi - b.lo), Of::Depth);
        }
    }

    // How far it goes each way: to where it ends, or all there is of it. (Not where that is nothing,
    // or the length again, or how far across a circle is.)
    let (lo, hi) = t.bounds(false);
    let all = t.shut || t.gaps();
    let by = if all { hi - lo } else { d };
    let ways: Vec<usize> = (0..3).filter(|i| by[*i].abs() > NONE).collect();
    if !whole && (all || ways.len() > 1) {
        for i in ways {
            say(if all { ["Width", "Depth", "Height"][i] } else { ["X", "Y", "Z"][i] }, len(by[i]), Of::Axis(i));
        }
    }
    let first = |of: Of| match of {
        Of::Apart if t.gaps() => 0,
        Of::Edge if whole => 0,
        Of::Area if !whole => 0,
        Of::Length => 1,
        Of::Edge | Of::Area => 2,
        Of::Apart => 3,
        Of::Straight => 4,
        Of::Volume => 5,
        Of::Depth => 6,
        _ => 7,
    };
    out.sort_by_key(|f| (f.of.group(), first(f.of)));
    out
}

/// What it is at a glance.
fn icon(f: &Fact) -> &'static str {
    match (f.of, f.name.as_str()) {
        (Of::Length, "Perimeter") => icons::PERIMETER,
        (Of::Length, "Circumference") => icons::AROUND,
        (Of::Edge, "Diameter") => icons::DIAMETER,
        (Of::Edge, "Radius") => icons::RADIUS,
        (Of::Apart, "Between centers") => icons::CENTERS,
        (Of::Apart, _) => icons::CLEARANCE,
        (Of::Straight, _) => icons::ENDS,
        (Of::Area, _) => icons::AREA,
        (Of::Volume, _) => icons::BOX,
        (Of::Depth, _) => icons::THICKNESS,
        (Of::Axis(0), _) => icons::MOVE_HORIZONTAL,
        (Of::Axis(1), _) => icons::MOVE_DIAGONAL,
        (Of::Axis(_), _) => icons::MOVE_VERTICAL,
        _ => icons::RULER,
    }
}

/// The ways the lines go off from a point, back and on.
fn corner(t: &Trail, i: usize) -> Option<(Vec3, Vec3)> {
    if t.spots.len() < 2 {
        return None;
    }
    let back = if i > 0 { i - 1 } else if t.shut { t.legs.len() - 1 } else { return None };
    Some((t.legs[back].off(true)?, t.legs.get(i)?.off(false)?))
}

// ---------------------------------------------------------------- the tool

/// What a click would do.
#[derive(Clone, Debug)]
enum Next {
    Point(Point),
    /// Take an edge, the last of these, and before it those on the way there.
    Edge(Vec<Of1>),
    /// Go back to the first point.
    Close,
}

#[derive(Default)]
pub(crate) struct Ruler {
    pub on: bool,
    path: Path,
    /// As it was before each change, and after those that were undone.
    past: Vec<Path>,
    ahead: Vec<Path>,
    next: Option<Next>,
    /// The edges of the design's parts.
    lines: Option<(ModelKind, Vec<(&'static str, Vec<Arc<Line>>)>)>,
    /// What is through the shape, and where its parts were when that was worked out.
    body: Option<(Vec<(Quat, Vec3)>, Option<Body>)>,
    pub(super) cards: Shows<Of>,
    /// How far the card is scrolled.
    scroll: f32,
    /// A click picks an edge, not a point.
    pub edges: bool,
    /// Clicks to make, as a share of the view, for screenshots.
    pub clicks: Vec<(f32, f32)>,
    /// And where the pointer is.
    pub held: Option<(f32, f32)>,
    /// And a card to click, or `@end`, to scroll to the last of them.
    pub wants: Option<String>,
}

type Place<'a> = &'a dyn Fn(&str) -> (Quat, Vec3, Vec3);

impl Ruler {
    /// It was taken out, or put away. Each time it is taken out there is nothing on the model yet.
    /// (What was there goes with its card.)
    pub fn turn(&mut self, on: bool) {
        if self.on != on {
            (self.on, self.next) = (on, None);
            self.cards.clear();
        }
        if on {
            (self.path, self.past, self.ahead) = Default::default();
            self.changed();
        }
    }

    /// The last point goes; there may be none.
    pub fn less(&mut self) -> bool {
        let any = !self.path.points.is_empty();
        if any {
            self.change(Path::less);
        }
        any
    }

    fn change(&mut self, with: impl FnOnce(&mut Path)) {
        let was = self.path.clone();
        with(&mut self.path);
        if self.path != was {
            self.past.push(was);
            self.ahead.clear();
            self.changed();
        }
    }

    fn changed(&mut self) {
        self.cards.clear();
        self.body = None;
        self.scroll = 0.0;
    }

    pub fn undo(&mut self) {
        if let Some(p) = self.past.pop() {
            self.ahead.push(std::mem::replace(&mut self.path, p));
            self.changed();
        }
    }

    pub fn redo(&mut self) {
        if let Some(p) = self.ahead.pop() {
            self.past.push(std::mem::replace(&mut self.path, p));
            self.changed();
        }
    }

    /// What is still on the design as it is now stays.
    pub fn rebuilt(&mut self, b: &Build) {
        (self.lines, self.next) = (None, None);
        (self.past, self.ahead) = (vec![], vec![]);
        self.changed();
        let mut edges: HashMap<&'static str, Vec<Arc<Line>>> = HashMap::new();
        let same = |a: Vec3, b: Vec3| a.distance(b) < 1e-3;
        let mut has = |part: &'static str, on: &dyn Fn(&Line) -> bool| {
            let of = edges.entry(part).or_insert_with(|| b.part(part).map_or(vec![], |p| lines(&p.edges, &p.edge_faces)));
            of.iter().any(|e| on(e))
        };
        let is = |e: &Line, l: &Line| {
            let ((a, b), (c, d)) = (e.ends(), l.ends());
            std::mem::discriminant(&e.shape) == std::mem::discriminant(&l.shape) && (e.length() - l.length()).abs() < 1e-3 && (same(a, c) && same(b, d) || same(a, d) && same(b, c))
        };
        let was = std::mem::take(&mut self.path);
        let mut whole = true;
        for (i, p) in was.points.into_iter().enumerate() {
            let stays = match (&p.on, p.line()) {
                (_, Some(l)) => has(p.part, &|e| is(e, l)),
                (On::Corner, _) => has(p.part, &|e| same(e.ends().0, p.at) || same(e.ends().1, p.at)),
                _ => b.part(p.part).is_some_and(|q| q.tris.iter().any(|t| closest_on_tri(p.at, t).distance(p.at) < 1e-2)),
            };
            if !stays {
                whole = false;
                continue;
            }
            if !self.path.points.is_empty() {
                // (Past one that went it is straight, or edges go on without it.)
                let by = match i.checked_sub(1).and_then(|i| was.legs.get(i)) {
                    Some(By::Edge(l)) if whole && has(l.0, &|e| is(e, &l.1)) => By::Edge(l.clone()),
                    Some(By::Straight) => By::Straight,
                    _ => By::Gap,
                };
                self.path.legs.push(by);
            }
            self.path.points.push(p);
        }
        if was.shut && whole {
            let there = match was.legs.last() {
                Some(By::Edge(l)) => has(l.0, &|e| is(e, &l.1)),
                _ => true,
            };
            if there && !self.path.legs.contains(&By::Gap) {
                self.path.legs.extend(was.legs.last().cloned());
                self.path.shut = true;
            }
        }
    }

    /// What a click at `at` in the view would do.
    pub fn aim(&mut self, kind: ModelKind, build: Option<&Build>, sight: &Sight, at: Option<Pos2>) {
        if self.lines.as_ref().is_none_or(|l| l.0 != kind) {
            self.lines = build.map(|b| (kind, b.parts.iter().map(|p| (p.name, lines(&p.edges, &p.edge_faces))).collect()));
        }
        let lines = self.lines.take();
        let all = lines.as_ref().map_or(&[][..], |l| l.1.as_slice());
        let on = |x: f32, y: f32| pos2(x * sight.size.x, y * sight.size.y);
        for (x, y) in std::mem::take(&mut self.clicks) {
            self.next = self.near(all, sight, on(x, y));
            self.add(sight);
        }
        self.next = at.or(self.held.map(|(x, y)| on(x, y))).and_then(|at| self.near(all, sight, at));
        self.lines = lines;
    }

    fn near(&self, all: &[(&'static str, Vec<Arc<Line>>)], sight: &Sight, at: Pos2) -> Option<Next> {
        if self.edges {
            let p = sight.snap(all, at, true)?;
            return p.line().map(|l| Next::Edge(self.way(all, sight, (p.part, l.clone()))));
        }
        let first = self.path.points.first();
        if self.path.closes()
            && let Some(p) = first
            && sight.cam.project(sight.at(p), sight.size).is_some_and(|c| c.distance(at) <= NEAR_POINT + 2.0)
        {
            return Some(Next::Close);
        }
        let p = sight.snap(all, at, false)?;
        // (There is one there: a line back over itself goes round nothing.)
        let there = |q: Option<&Point>| q.is_some_and(|q| sight.at(q).distance(sight.at(&p)) < 1e-3);
        (self.path.shut || !(there(first) || there(self.path.points.last()))).then_some(Next::Point(p))
    }

    /// The edge, after the shortest way to it along others from an end of what is picked. By itself
    /// where it meets that already, or no edges go there.
    fn way(&self, all: &[(&'static str, Vec<Arc<Line>>)], sight: &Sight, to: Of1) -> Vec<Of1> {
        let on: Vec<Vec3> = self.path.points.iter().map(|p| sight.at(p)).collect();
        let world = |(part, l): &Of1| {
            let ((q, off), (a, b)) = (sight.place(part), l.ends());
            (q * a + off, q * b + off)
        };
        let same = |a: Vec3, b: Vec3| a.distance(b) < 1e-3;
        let (a, b) = world(&to);
        if on.is_empty() || self.path.shut || self.path.has(&to) || same(a, b) || on.iter().any(|p| same(*p, a) || same(*p, b)) {
            return vec![to];
        }
        // Where edges meet, each place once.
        let mut places: HashMap<[i64; 3], usize> = HashMap::new();
        let mut node = |p: Vec3| {
            let cell = |by: Vec3| ((p + by) * 100.0).to_array().map(|v| v.round() as i64);
            let near = (0..8).map(|i| cell(Vec3::new(if i & 1 == 0 { -5e-4 } else { 5e-4 }, if i & 2 == 0 { -5e-4 } else { 5e-4 }, if i & 4 == 0 { -5e-4 } else { 5e-4 })));
            let next = places.len();
            near.into_iter().find_map(|c| places.get(&c).copied()).unwrap_or_else(|| *places.entry(cell(Vec3::ZERO)).or_insert(next))
        };
        let mut meet: Vec<Vec<(usize, u64, usize)>> = vec![];
        let mut edges: Vec<Of1> = vec![];
        for (part, lines) in all.iter().filter(|p| (sight.shown)(p.0)) {
            for l in lines {
                let e = (*part, l.clone());
                let (a, b) = world(&e);
                if same(a, b) || self.path.has(&e) {
                    continue;
                }
                let (a, b) = (node(a), node(b));
                meet.resize(meet.len().max(a.max(b) + 1), vec![]);
                // (In millionths of a mm, to be put in order.)
                let long = (l.length() as f64 * 1e6) as u64;
                meet[a].push((b, long, edges.len()));
                meet[b].push((a, long, edges.len()));
                edges.push(e);
            }
        }
        // From the ends of what is picked, not from where it goes on already.
        let mut from: Vec<usize> = vec![];
        let mut past: Vec<usize> = vec![];
        let mut start = 0;
        for i in 0..on.len() {
            if i + 1 < on.len() && self.path.legs[i] != By::Gap {
                continue;
            }
            let ends = if i > start && same(on[start], on[i]) { vec![] } else { vec![start, i] };
            for k in start..=i {
                let n = node(on[k]);
                if ends.contains(&k) { from.push(n) } else { past.push(n) }
            }
            start = i + 1;
        }
        let goals = [node(a), node(b)];
        let many = places.len();
        meet.resize(many, vec![]);
        let mut far = vec![u64::MAX; many];
        let mut by: Vec<Option<(usize, usize)>> = vec![None; many];
        let mut next = std::collections::BinaryHeap::new();
        for n in from.into_iter().filter(|n| !past.contains(n)) {
            far[n] = 0;
            next.push(std::cmp::Reverse((0, n)));
        }
        while let Some(std::cmp::Reverse((d, n))) = next.pop() {
            if goals.contains(&n) {
                let (mut out, mut n) = (vec![], n);
                while let Some((was, e)) = by[n] {
                    out.push(edges[e].clone());
                    n = was;
                }
                out.reverse();
                out.push(to);
                return out;
            }
            if d > far[n] {
                continue;
            }
            for &(m, long, e) in &meet[n] {
                if d + long < far[m] && !past.contains(&m) {
                    (far[m], by[m]) = (d + long, Some((n, e)));
                    next.push(std::cmp::Reverse((d + long, m)));
                }
            }
        }
        vec![to]
    }

    /// Do it.
    pub fn add(&mut self, sight: &Sight) {
        let Some(next) = self.next.clone() else { return };
        self.change(|path| match next {
            Next::Close => {
                path.legs.push(By::Straight);
                path.shut = true;
            }
            Next::Edge(all) => all.into_iter().for_each(|e| path.take(e, &|p| sight.at(p))),
            Next::Point(p) => {
                // (A closed shape is done: this is the first of another.)
                if path.shut {
                    *path = Path::default();
                }
                if !path.points.is_empty() {
                    path.legs.push(By::Straight);
                }
                path.points.push(p);
            }
        });
    }

    pub fn aims(&self) -> bool {
        self.next.is_some()
    }

    /// All of it where the parts are. `place` is how a part is turned, and moved: as posed, and on
    /// screen.
    pub fn trail(&mut self, build: Option<&Build>, place: Place) -> Trail {
        let spots: Vec<Spot> = self.path.points.iter().map(|p| spot(p, place)).collect();
        let legs = self
            .path
            .legs
            .iter()
            .enumerate()
            .map(|(i, by)| {
                let (a, b) = (&spots[i], &spots[(i + 1) % spots.len()]);
                let By::Edge((part, l)) = by else {
                    let gap = *by == By::Gap;
                    return Leg { at: vec![a.at, b.at], seen: vec![a.seen, b.seen], len: if gap { 0.0 } else { a.at.distance(b.at) }, curved: false, gap, round: None };
                };
                let (q, posed, seen) = place(part);
                let mut pts: Vec<Vec3> = l.pts.iter().map(|p| q * *p).collect();
                if (pts[0] + posed).distance(a.at) > (pts[pts.len() - 1] + posed).distance(a.at) {
                    pts.reverse();
                }
                let round = if let Shape::Round { c, n, r, .. } = l.shape { Some((q * c + posed, q * n, r)) } else { None };
                Leg { at: pts.iter().map(|p| *p + posed).collect(), seen: pts.iter().map(|p| *p + seen).collect(), len: l.length(), curved: l.shape != Shape::Straight, gap: false, round }
            })
            .collect();
        let edge = self.path.edge();
        let turned = edge.as_ref().map(|e| { let (q, _, seen) = place(e.0); (q, seen) });
        let mut t = Trail { spots, legs, shut: self.path.shut, edge: edge.map(|e| e.1), turned, body: None };
        if let (true, Some(b), Ok((exact, way))) = (t.shut, build, t.area()) {
            let mut parts: Vec<&'static str> = self.path.points.iter().map(|p| p.part).collect();
            parts.sort_unstable();
            parts.dedup();
            // (Where they are from the first: of one part alone it is always the same.)
            let on: Vec<(Quat, Vec3)> = parts.iter().map(|p| { let (q, posed, _) = place(p); (q, posed) }).collect();
            let from: Vec<(Quat, Vec3)> = on[1..].iter().map(|(q, o)| (on[0].0.inverse() * *q, on[0].0.inverse() * (*o - on[0].1))).collect();
            if self.body.as_ref().is_none_or(|b| b.0 != from) {
                let round = t.round(false);
                let tris = parts.iter().zip(&on).filter_map(|(p, at)| Some((b.part(p)?, *at))).flat_map(|(p, (q, o))| p.tris.iter().map(move |t| t.map(|v| q * v + o)));
                let mut body = body(&round, way, tris);
                if let (Some(b), Ok((flat, _))) = (&mut body, area(&round)) {
                    b.volume *= exact / flat;
                }
                self.body = Some((from, body));
            }
            t.body = self.body.as_ref().and_then(|b| b.1);
        }
        t
    }

    /// The points and what the card pointed at says of them, on the model; and where the next would
    /// go. `show` is how much of it is there.
    #[allow(clippy::too_many_arguments)]
    pub fn draw(&mut self, ui: &Ui, t: &Theme, ws: Rect, cam: &Camera, trail: &Trail, place: Place, unit: usize, show: f32, now: f64) {
        let ctx = ui.ctx();
        let mut p = ui.painter().with_clip_rect(ws.intersect(ui.clip_rect()));
        p.multiply_opacity(show);
        let to = |v: Vec3| cam.project(v, ws.size()).map(|q| q + ws.min.to_vec2());
        let len = |d: f32| format!("{} {}", length_text(d, unit), UNITS[unit].0);
        let spots = &trail.spots;
        let all = facts(trail, unit);
        if let Some(name) = self.wants.take() {
            if name == "@end" {
                self.scroll = f32::MAX;
            } else if let Some(f) = all.iter().find(|f| f.name.starts_with(&name)) {
                self.cards.picked = Some(f.of);
            }
        }
        let (is, was, since, held) = self.cards.at(now);
        let turn = widgets::play(ctx, since, 0.0, 0.18, widgets::ease);
        let run = is.map_or(1.0, |_| widgets::play(ctx, since, 0.0, super::DRAWN, widgets::cubic_in_out));
        // What it goes round, once it does.
        let shut = widgets::anim(ui, ui.scope_id().with("ruler-shut"), trail.shut, 0.3);
        if trail.shut && !matches!(is, Some(Of::Area | Of::Volume)) {
            fill(&p, &to, trail, 0.2 * shut);
        }
        let mut last = None;
        for (what, k, run) in [(was, 1.0 - turn, widgets::cubic_in_out((held as f32 / super::DRAWN).min(1.0))), (is, turn, run)] {
            if k <= 0.0 {
                continue;
            }
            let mut p = p.clone();
            p.multiply_opacity(k);
            let dims = Dims::new(ui, t, &p, run);
            let value = what.and_then(|w| all.iter().find(|f| f.of == w)).map_or("", |f| f.value.as_str());
            trail.trace(&dims, cam, &to, what, value, run, &len);
            last = Some(dims.tags());
        }
        let tags = last.unwrap_or_default();

        // What a click does: the edge it goes to, the line to it, and what it is on.
        if let Some(n) = self.next.as_ref().filter(|_| self.on) {
            let dims = Dims::new(ui, t, &p, 1.0);
            let light = |part: &str, l: &Line, w: f32| {
                let (q, _, off) = place(part);
                along_run(&dims, &to, l.pts.iter().map(|v| q * *v + off), w, 1.0);
            };
            let (s, name, more) = match n {
                Next::Point(p) => {
                    if let Some(l) = p.line() {
                        light(p.part, l, 2.5);
                    }
                    (Some(spot(p, place)), if matches!(p.on, On::Face(_)) { String::new() } else { p.name().to_string() }, String::new())
                }
                Next::Edge(all) => {
                    all.iter().for_each(|(part, l)| light(part, l, 4.0));
                    let had = all.iter().any(|e| self.path.has(e));
                    let name = if had { "Remove edge".into() } else if all.len() > 1 { format!("{} edges", all.len()) } else { "Edge".into() };
                    (None, name, if had { String::new() } else { len(all.iter().map(|e| e.1.length()).sum()) })
                }
                Next::Close => (spots.first().copied(), "Close the shape".to_string(), String::new()),
            };
            let at = match (s, n) {
                (Some(s), _) => to(s.seen),
                (_, Next::Edge(all)) => all.last().and_then(|(part, l)| {
                    let (q, _, off) = place(part);
                    to(q * l.pts[l.pts.len() / 2].lerp(l.pts[(l.pts.len() - 1) / 2], 0.5) + off)
                }),
                _ => None,
            };
            if let Some(c) = at {
                if let Some(s) = s {
                    let from = spots.last().filter(|_| !trail.shut).and_then(|a| Some((a, to(a.seen)?))).filter(|a| a.0.at.distance(s.at) > NONE);
                    if let Some((a, q)) = from {
                        p.extend(egui::Shape::dashed_line(&[q, c], Stroke::new(1.5, ORANGE), 5.0, 4.0));
                        dims.value(q, c, None, &len(a.at.distance(s.at)));
                    }
                    if matches!(n, Next::Close) {
                        p.circle(c, 10.0, alpha(ORANGE, 0.25), Stroke::new(2.0, ORANGE));
                    } else {
                        p.circle(c, 5.5, Color32::WHITE, Stroke::new(2.0, ORANGE));
                    }
                }
                if !name.is_empty() {
                    let g = galley(ui, &name, sans(11.5, 600), t.text);
                    let m = galley(ui, &more, sans(11.5, 500), t.text2);
                    let gap = if more.is_empty() { 0.0 } else { 7.0 };
                    let size = vec2(g.size().x + gap + m.size().x + 22.0, 25.0);
                    let r = dims.clear(Rect::from_min_size(c + vec2(14.0, 12.0), size));
                    widgets::shadows(&p, r, cr(12.5), &t.shadow_sm());
                    p.rect(r, cr(12.5), t.surface, Stroke::new(1.0, t.line), StrokeKind::Inside);
                    let end = put(&p, pos2(r.left() + 11.0, r.center().y), Align2::LEFT_CENTER, g).right();
                    put(&p, pos2(end + gap, r.center().y), Align2::LEFT_CENTER, m);
                }
            }
        }

        // The points, each with its number beside it, off the lines there.
        let on: Vec<Option<Pos2>> = spots.iter().map(|s| to(s.seen)).collect();
        let num = trail.numbers();
        // (Off the values, the dots, and each other.)
        let mut taken = tags;
        taken.extend(on.iter().flatten().map(|c| Rect::from_center_size(*c, vec2(8.0, 8.0))));
        for (i, c) in on.iter().enumerate() {
            if num[..i].contains(&num[i]) {
                continue;
            }
            let Some(c) = *c else { continue };
            p.circle(c, 4.5, ORANGE, Stroke::new(2.0, Color32::WHITE));
            if on.len() > 1 {
                let one = |i: Option<usize>, end: bool| trail.legs.get(i?)?.off(end);
                let ways = corner(trail, i).or_else(|| Some((one(Some(i), false).or_else(|| one(i.checked_sub(1), true))?, Vec3::ZERO)));
                let away = ways.map_or(Vec2::ZERO, |(x, y)| {
                    let by = |w: Vec3| to(spots[i].seen + w).map_or(Vec2::ZERO, |q| (q - c).normalized());
                    -(by(x) + by(y))
                });
                let away = if away.length() < 0.2 { vec2(0.0, -1.0) } else { away.normalized() };
                let r = clear_of(Rect::from_center_size(c + away * 17.0, vec2(20.0, 20.0)), &taken);
                taken.push(r);
                badge(ui, &p, r.center(), num[i], false);
            }
        }
    }

}

/// What a closed shape goes round, filled in.
fn fill(p: &egui::Painter, to: &dyn Fn(Vec3) -> Option<Pos2>, t: &Trail, k: f32) {
    let Ok((_, way)) = t.area() else { return };
    let round = t.round(true);
    let Some(on) = round.iter().map(|v| to(*v)).collect::<Option<Vec<Pos2>>>() else { return };
    let mut mesh = Mesh::default();
    mesh.vertices.extend(on.into_iter().map(|pos| epaint::Vertex { pos, uv: epaint::WHITE_UV, color: alpha(lerp_color(ORANGE, PEACH, 0.5), k) }));
    for [a, b, c] in ears(&plane(&round, way).2) {
        mesh.add_triangle(a as u32, b as u32, c as u32);
    }
    p.add(mesh);
}

impl Trail {
    /// The lines from point to point, or only what one card says of them.
    #[allow(clippy::too_many_arguments)]
    fn trace(&self, dims: &Dims, cam: &Camera, to: &dyn Fn(Vec3) -> Option<Pos2>, what: Option<Of>, value: &str, run: f32, len: &dyn Fn(f32) -> String) {
        let s = self.spots.as_slice();
        let line = |a: Vec3, b: Vec3, text: &str, run: f32| {
            if let (Some(a), Some(b)) = (to(a), to(b)) {
                dims.dimension_run(a, b, text, run);
            }
        };
        let faint = |pts: &[Vec3]| {
            dims.p.line(pts.iter().filter_map(|v| to(*v)).collect(), Stroke::new(1.5, alpha(ORANGE, 0.4)));
        };
        // (Under what a card says of them the lines stand back.)
        if !matches!(what, None | Some(Of::Length)) {
            self.lines().for_each(|(_, l)| faint(&l.seen));
        }
        match (what, s) {
            (None, _) => {
                for (_, l) in self.lines() {
                    along_run(dims, to, l.seen.iter().copied(), 2.0, 1.0);
                    let ends = (to(l.seen[0]), to(l.seen[l.seen.len() - 1]));
                    // (Of many, those too short to hold it have it only on their card.)
                    let short = ends.0.zip(ends.1).is_none_or(|(a, b)| a.distance(b) < 74.0);
                    if self.legs.len() > 4 && short {
                        continue;
                    }
                    if l.curved {
                        if let Some(c) = to(l.half()) {
                            dims.tag(c, &len(l.len));
                        }
                    } else if let (Some(a), Some(b)) = ends {
                        dims.value(a, b, None, &len(l.len));
                    }
                }
            }
            (Some(Of::Length), _) => {
                // One after the other, and all of it at the end.
                let whole: f32 = self.lines().map(|(_, l)| l.len).sum();
                let mut left = run * whole;
                for (_, l) in self.lines().filter(|(_, l)| l.len > 0.0) {
                    if left > 0.0 {
                        along_run(dims, to, l.seen.iter().copied(), 3.0, (left / l.len).min(1.0));
                    }
                    left -= l.len;
                }
                let all: Vec<Vec3> = self.lines().flat_map(|(_, l)| l.seen.iter().copied()).collect();
                let on: Vec<Pos2> = all.iter().filter_map(|v| to(*v)).collect();
                match on.as_slice() {
                    [a, b] => dims.value(*a, *b, None, value),
                    [] => {}
                    _ => {
                        let r = Rect::from_points(&on);
                        dims.tag(pos2(r.center().x, r.top() - 34.0), value);
                    }
                }
            }
            (Some(Of::Edge), _) => {
                let (Some(l), Some((q, off))) = (&self.edge, self.turned) else { return };
                let on = |v: Vec3| q * v + off;
                if let Shape::Round { c, n, r, whole } = l.shape {
                    // Across it as it is seen; or from its middle out to the middle of it.
                    let (c, n) = (on(c), q * n);
                    let side = if whole { n.cross(cam.eye() - c).try_normalize().unwrap_or_else(|| n.any_orthonormal_vector()) } else { (on(l.pts[l.pts.len() / 2]) - c).normalize_or_zero() };
                    line(if whole { c - side * r } else { c }, c + side * r, &if whole { format!("⌀ {value}") } else { format!("R {value}") }, run);
                } else {
                    along_run(dims, to, l.pts.iter().map(|v| on(*v)), 3.0, run);
                    if let (Some(a), Some(b)) = (to(on(l.ends().0)), to(on(l.ends().1))) {
                        dims.value(a, b, None, value);
                    }
                }
            }
            (Some(Of::Line(i)), _) => {
                let Some(l) = self.legs.get(i) else { return };
                if l.curved {
                    along_run(dims, to, l.seen.iter().copied(), 3.0, run);
                    if let Some(c) = to(l.half()) {
                        dims.tag(c, value);
                    }
                } else {
                    line(l.seen[0], l.seen[1], value, run);
                }
            }
            (Some(Of::Straight), [a, .., b]) => line(a.seen, b.seen, value, run),
            (Some(Of::Corner(i)), _) if i < s.len() => {
                let Some((x, y)) = corner(self, i) else { return };
                let far = |l: Option<&Leg>| l.map_or(f32::MAX, |l| l.seen[0].distance(l.seen[l.seen.len() - 1]));
                let back = if i > 0 { i - 1 } else { self.legs.len() - 1 };
                traced::arc(dims, to, s[i].seen, (x, y), far(self.legs.get(back)).min(far(self.legs.get(i))) * 0.4, value, run);
            }
            (Some(Of::Slope), [a, b]) => {
                // From the lower of the two, against the level.
                let (a, b) = if a.at.z <= b.at.z { (a, b) } else { (b, a) };
                let d = b.seen - a.seen;
                let level = d.with_z(0.0).try_normalize().unwrap_or(Vec3::X);
                traced::arc(dims, to, a.seen, (level, d.normalize_or_zero()), d.length() * 0.4, value, run);
            }
            (Some(Of::Angle), _) => {
                let Some((a, b)) = self.pair() else { return };
                match (a.way, b.way) {
                    (Way::Out(n), Way::Out(m)) => {
                        let deg = angle(n, m);
                        if let Some((p, x, y, far)) = traced::corner((n, a.seen), (m, b.seen), deg) {
                            traced::arc(dims, to, p, (x, y), far * 0.5, value, run);
                        }
                    }
                    (Way::Along(u) | Way::Axis(u), Way::Along(v) | Way::Axis(v)) => {
                        let v = if u.dot(v) < 0.0 { -v } else { v };
                        traced::arc(dims, to, a.seen, (u, v), a.seen.distance(b.seen).max(5.0) * 0.4, value, run);
                    }
                    _ => {}
                }
            }
            (Some(Of::Apart), _) => {
                let Some((a, b)) = self.pair() else { return };
                let Some(way) = apart(&a, &b) else { return };
                // Square across from the first, and from there on to the other.
                let end = a.seen + way;
                if let (Some(x), Some(y)) = (to(b.seen), to(end)) {
                    dims.extension(x, y);
                }
                line(a.seen, end, value, run);
            }
            (Some(Of::Axis(i)), _) if self.shut || self.gaps() => {
                let (lo, hi) = self.bounds(true);
                dims.side(cam, to, lo, hi, i, value, 8.0);
            }
            (Some(Of::Axis(i)), [a, .., b]) => {
                // From one to the other along each in turn, this one drawn.
                let d = b.seen - a.seen;
                let mut at = a.seen;
                for k in 0..3 {
                    let mut next = at;
                    next[k] += d[k];
                    if k == i { line(at, next, value, run) } else { faint(&[at, next]) }
                    at = next;
                }
            }
            (Some(Of::Area), _) => {
                fill(dims.p, to, self, 0.5 * run);
                let round = self.round(true);
                if let Some(c) = to(round.iter().sum::<Vec3>() / round.len().max(1) as f32) {
                    dims.tag(c, value);
                }
            }
            (Some(Of::Volume | Of::Depth), _) => {
                let (Some(b), Ok((_, n))) = (self.body, self.area()) else { return };
                let round = self.round(true);
                if what == Some(Of::Depth) {
                    line(round[0] + n * b.hi, round[0] + n * b.lo, value, run);
                    return;
                }
                let (lo, hi) = (n * b.lo, n * b.hi);
                let mut tris: Vec<([Vec3; 3], u32)> = vec![];
                for [i, j, k] in ears(&plane(&round, n).2) {
                    tris.push(([round[i] + hi, round[j] + hi, round[k] + hi], 0));
                    tris.push(([round[k] + lo, round[j] + lo, round[i] + lo], 1));
                }
                // (A side is of the line it goes up from.)
                let of = self.legs.iter().enumerate().flat_map(|(i, l)| std::iter::repeat_n(i as u32 + 2, l.seen.len() - 1));
                for (i, of) in of.enumerate() {
                    let (p, q) = (round[i], round[(i + 1) % round.len()]);
                    tris.push(([p + lo, q + lo, q + hi], of));
                    tris.push(([p + lo, q + hi, p + hi], of));
                }
                traced::Shell::new(tris.into_iter()).draw(dims, cam, to, Vec3::ZERO, run);
                if let Some(c) = to(round.iter().sum::<Vec3>() / round.len() as f32 + (lo + hi) / 2.0) {
                    dims.tag(c, value);
                }
            }
            _ => {}
        }
    }
}

fn spot(p: &Point, place: Place) -> Spot {
    let (q, posed, seen) = place(p.part);
    let way = match &p.on {
        On::Middle(l) | On::Edge(l) => l.way().map_or(Way::None, |w| Way::Along(q * w)),
        On::Center(l) => if let Shape::Round { n, .. } = l.shape { Way::Axis(q * n) } else { Way::None },
        On::Face(n) => Way::Out(q * *n),
        On::Corner => Way::None,
    };
    Spot { at: q * p.at + posed, seen: q * p.at + seen, way }
}

/// A line through points, `run` of the way.
fn along_run(dims: &Dims, to: &dyn Fn(Vec3) -> Option<Pos2>, pts: impl Iterator<Item = Vec3>, w: f32, run: f32) {
    let pts: Vec<Vec3> = pts.collect();
    let mut left = run * pts.windows(2).map(|w| w[0].distance(w[1])).sum::<f32>();
    let mut on: Vec<Pos2> = pts.first().and_then(|p| to(*p)).into_iter().collect();
    for e in pts.windows(2) {
        if left <= 0.0 {
            break;
        }
        let l = e[0].distance(e[1]);
        on.extend(to(e[0].lerp(e[1], (left / l.max(1e-6)).min(1.0))));
        left -= l;
    }
    dims.run_through(on, w);
}

// ---------------------------------------------------------------- its card

/// The line at the foot, with what the cards do.
const FOOT: f32 = 31.0;
/// What the card says while nothing is picked.
const EMPTY: f32 = 204.0;
/// And while there is only a point, with nothing to say of it.
const ALONE: f32 = 76.0;
/// A line of words in the place of figures.
const MORE: f32 = 36.0;
/// The word over some of them.
const LABEL: f32 = 30.0;

impl Ruler {
    /// Draw its card.
    pub fn card(&mut self, ui: &mut Ui, v: &Shown, trail: &Trail) -> Done {
        let (t, r) = (v.t, v.r);
        let ctx = ui.ctx().clone();
        let id = ui.scope_id().with("ruler");
        let now = ui.input(|i| i.time);
        let wide = r.width() - 28.0;
        let n = trail.spots.len();
        let all = facts(trail, v.unit);
        // (Why a closed shape has no area.)
        let hint = if trail.shut { trail.area().err().unwrap_or("") } else { "" };
        // Where all of it goes, down the card.
        let mut tall = 14.0;
        let mut cards: Vec<(&Fact, Rect)> = vec![];
        let mut words: Vec<(&str, f32)> = vec![];
        for (g, label) in GROUPS {
            let of: Vec<&Fact> = all.iter().filter(|f| f.of.group() == g).collect();
            if !of.is_empty() {
                // (Edges that each go round by themselves go from no point to another.)
                let label = if g == Group::Lines && of.iter().all(|f| f.name.starts_with("Around")) { "Each edge" } else { label };
                if !label.is_empty() {
                    words.push((label, tall + LABEL / 2.0));
                    tall += LABEL;
                }
                let laid = figure::laid(of.iter().map(|f| figure::fitted(ui, t, &f.value, wide).1), wide);
                let end = laid.last().map_or(0.0, |r| r.bottom() + figure::GAP);
                cards.extend(of.into_iter().zip(laid.into_iter().map(|c| c.translate(vec2(0.0, tall)))));
                tall += end;
            }
            if g == Group::Top && !hint.is_empty() {
                words.push((hint, tall + MORE / 2.0 - 6.0));
                tall += MORE - 9.0;
            }
        }
        let body = if n == 0 { EMPTY } else if all.is_empty() { ALONE } else { tall };
        // (Its body scrolls once it is as tall as any page's may be.)
        let foot = if all.is_empty() { 0.0 } else { FOOT };
        let seen = body.min(v.most - foot);
        let mut cui = within(ui, v.clip, "ruler-on", 1.0);
        let ui = &mut cui;
        let k = |i: usize| v.k(i);
        let up = vec2(0.0, 16.0);

        // What is done to all of it.
        let head = v.head();
        let left = r.left() + 14.0;
        let out = v.title(ui, "Measure", "Put the ruler away");
        let (undo, redo, wipe, units) = come(ui, head, "tools", k(1), vec2(32.0, 0.0), |ui| {
            let undo = v.button(ui, 2, "undo", icons::UNDO2, !self.past.is_empty(), &format!("Undo ({})", crate::chrome::keys("Z")));
            let redo = v.button(ui, 1, "redo", icons::REDO2, !self.ahead.is_empty(), if crate::chrome::is_mac() { "Redo (⇧⌘Z)" } else { "Redo (Ctrl+Shift+Z)" });
            (undo, redo, v.button(ui, 0, "clear", icons::ROTATE_CW, n > 0, "Clear"), v.units(ui, 3))
        });

        // Nothing on it yet.
        let none = widgets::anim(ui, id.with("none"), n == 0, 0.26);
        if none > 0.0 {
            let under = r.with_min_y(head.bottom());
            let mut eui = within(ui, under, "empty", (1.4 * none - 0.4).max(0.0));
            let ui = &mut eui;
            let (x, y) = (r.center().x, head.bottom());
            // (It turns upright, and to its size.)
            let there = widgets::spring(k(1));
            icons::paint_rotated(ui.painter(), icons::RULER, pos2(x, y + 44.0), 24.0 * (0.4 + 0.6 * there), alpha(ORANGE, k(1)), 1.6 * (there - 1.0));
            let (title, more) = if self.edges { ("Pick edges", "Their lengths add up") } else { ("Add points", "They snap to edges, corners and holes") };
            for (i, (at, text, font, ink)) in [(81.0, title, sans(14.0, 620), t.text), (105.0, more, sans(12.5, 450), t.text2)].into_iter().enumerate() {
                come(ui, under, ["said", "more"][i], k(2 + i), up, |ui| put(ui.painter(), pos2(x, y + at), Align2::CENTER_CENTER, galley(ui, text, font, ink)));
            }
            // What a click picks.
            let live = v.live && n == 0;
            let opts = ["Points", "Edges"].map(|l| SegOpt { off: !live, ..SegOpt::label(l) });
            let mut sel = usize::from(self.edges);
            come(ui, under, "picks", k(4), up, |ui| {
                let at = Rect::from_center_size(pos2(x, y + 151.0), vec2(widgets::segmented_width(ui, &opts, true), 34.0));
                track(ui, t, at);
                widgets::segmented_with(ui, at.min, Align2::LEFT_TOP, "ruler-picks", &opts, &mut sel, true, true);
            });
            self.edges = sel == 1;
        }
        let mut fui = within(ui, r.with_min_y(head.bottom()), "full", (1.4 - 1.4 * none).min(1.0) * if n > 0 { 1.0 } else { 0.0 });
        let ui = &mut fui;
        if foot > 0.0 {
            put(ui.painter(), pos2(r.center().x, r.bottom() - 19.0), Align2::CENTER_CENTER, galley(ui, "Hover a card to see it on the model", sans(12.5, 500), alpha(t.muted, k(6))));
        } else if n > 0 {
            put(ui.painter(), pos2(r.center().x, head.bottom() + ALONE / 2.0), Align2::CENTER_CENTER, galley(ui, "Add another point", sans(13.0, 500), alpha(t.text2, k(2))));
        }

        let view = Rect::from_min_max(pos2(r.left(), head.bottom()), r.max - vec2(0.0, foot.max(1.0)));
        if v.live && ui.rect_contains_pointer(view) {
            self.scroll -= ui.input(|i| i.smooth_scroll_delta.y);
        }
        self.scroll = self.scroll.clamp(0.0, (body - seen).max(0.0));
        if n > 0 {
            let mut bui = within(ui, view, "body", 1.0);
            let ui = &mut bui;
            let y = view.top() - self.scroll;
            for (i, (f, c)) in cards.into_iter().enumerate() {
                let value = figure::fitted(ui, t, &f.value, wide).0;
                let icon = (f.of.group() == Group::Top).then(|| icon(f));
                let card = Figure { name: &f.name, icon, text: &f.value, value, number: true, shows: f.shows, picked: self.cards.picked == Some(f.of), live: v.live, pad: 12.0, fresh: 1.0 };
                let did = come(ui, view, &format!("card-{i}"), k(1 + i / 2), up, |ui| figure::figure(ui, t, c.translate(vec2(left, y)), id.with(("card", f.of)), &card));
                if v.live {
                    self.cards.did(&ctx, f.of, did, now);
                }
            }
            for (word, at) in words {
                put(ui.painter(), pos2(left + 2.0, y + at), Align2::LEFT_CENTER, galley(ui, word, sans(12.5, 500), alpha(if word == hint { t.muted } else { t.text2 }, k(3))));
            }
            let below = body - self.scroll - view.height();
            if below > 1.0 {
                deck::fade(ui, view.shrink2(vec2(16.0, 0.0)), (below / 24.0).min(1.0), t);
            }
        }
        if undo {
            self.undo();
        }
        if redo {
            self.redo();
        }
        if wipe {
            self.change(|p| *p = Path::default());
        }
        if undo || redo || wipe {
            ctx.request_repaint();
        }
        Done { out, units, tall: HEAD + seen + foot }
    }
}

impl Trail {
    /// What there is to see of what one card says, for the view to turn to.
    pub(super) fn sight(&self, what: Of) -> Option<Seen> {
        let s = self.spots.as_slice();
        let seen = || self.lines().flat_map(|(_, l)| l.seen.iter().copied()).collect::<Vec<_>>();
        match what {
            Of::Length => Seen::of(seen()),
            Of::Edge => {
                let (l, (q, off)) = (self.edge.as_ref()?, self.turned?);
                let pts = l.pts.iter().map(|v| q * *v + off).collect();
                match l.shape {
                    Shape::Round { n, .. } => Seen::new(pts, From::Along(q * n)),
                    _ => Seen::of(pts),
                }
            }
            Of::Line(i) => Seen::of(self.legs.get(i)?.seen.clone()),
            Of::Straight => Seen::of(vec![s.first()?.seen, s.last()?.seen]),
            Of::Apart => {
                let (a, b) = self.pair()?;
                Seen::of(vec![a.seen, a.seen + apart(&a, &b)?, b.seen])
            }
            Of::Corner(i) => {
                let (x, y) = corner(self, i)?;
                let back = if i > 0 { i - 1 } else { self.legs.len().checked_sub(1)? };
                let far = |l: Option<&Leg>| l.map_or(f32::MAX, |l| l.seen[0].distance(l.seen[l.seen.len() - 1]));
                let r = far(self.legs.get(back)).min(far(self.legs.get(i)));
                let at = s.get(i)?.seen;
                Seen::of(vec![at, at + x * r, at + y * r])
            }
            Of::Slope => {
                let (a, b) = (s.first()?.seen, s.last()?.seen);
                let low = a.z.min(b.z);
                Seen::of(vec![a, b, if a.z <= b.z { b.with_z(low) } else { a.with_z(low) }])
            }
            Of::Angle => {
                let (a, b) = self.pair()?;
                match (a.way, b.way) {
                    (Way::Out(n), Way::Out(m)) => {
                        let (p, x, y, far) = traced::corner((n, a.seen), (m, b.seen), angle(n, m))?;
                        Seen::of(vec![p, p + x * far, p + y * far])
                    }
                    (Way::Along(u) | Way::Axis(u), Way::Along(v) | Way::Axis(v)) => {
                        let far = a.seen.distance(b.seen).max(5.0) * 0.5;
                        Seen::of(vec![a.seen, a.seen + u * far, a.seen + if u.dot(v) < 0.0 { -v } else { v } * far])
                    }
                    _ => None,
                }
            }
            Of::Axis(i) => {
                let mut way = Vec3::ZERO;
                way[i] = 1.0;
                let (lo, hi) = if self.shut || self.gaps() { self.bounds(true) } else { let (a, b) = (s.first()?.seen, s.last()?.seen); (a.min(b), a.max(b)) };
                Some(Seen::span(lo, hi, From::Across(way)))
            }
            Of::Area => Seen::new(self.round(true), From::Along(self.area().ok()?.1)),
            Of::Volume | Of::Depth => {
                let (b, (_, n)) = (self.body?, self.area().ok()?);
                let round = self.round(true);
                if what == Of::Depth {
                    return Seen::of(vec![*round.first()? + n * b.lo, round[0] + n * b.hi]);
                }
                Seen::new(round.iter().flat_map(|p| [*p + n * b.lo, *p + n * b.hi]).collect(), From::Any)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::vec3;

    const HERE: fn(&str) -> (Quat, Vec3, Vec3) = |_| (Quat::IDENTITY, Vec3::ZERO, Vec3::ZERO);

    fn at(x: f32, y: f32, z: f32) -> Spot {
        Spot { at: vec3(x, y, z), seen: vec3(x, y, z), way: Way::None }
    }

    /// From one to the next, straight.
    fn trail(p: &[Spot], shut: bool) -> Trail {
        let leg = |i: usize| { let (a, b) = (p[i].at, p[(i + 1) % p.len()].at); Leg { at: vec![a, b], seen: vec![a, b], len: a.distance(b), curved: false, gap: false, round: None } };
        Trail { spots: p.to_vec(), legs: (0..if shut { p.len() } else { p.len() - 1 }).map(leg).collect(), shut, ..Trail::default() }
    }

    fn all(t: &Trail) -> String {
        facts(t, 0).iter().map(|f| format!("{} {}", f.name, f.value)).collect::<Vec<_>>().join(", ")
    }

    fn said(p: &[Spot]) -> String {
        all(&trail(p, false))
    }

    fn plate() -> Build {
        let b = crate::real::build("part plate material PLA {\n  body = box(40, 20, h: 5)\n  hole = cut hole(d: 6) on body.top at {x: 10} through\n}\n", std::path::Path::new("ruler.weave"));
        assert_eq!(b.errors, 0, "{}", b.digest);
        b
    }

    #[test]
    fn edges_are_whole_and_go_from_corner_to_corner() {
        let b = plate();
        let p = b.part("plate").unwrap();
        let all = lines(&p.edges, &p.edge_faces);
        let straight: Vec<f32> = all.iter().filter(|l| l.shape == Shape::Straight).map(|l| l.length()).collect();
        assert_eq!(straight.len(), 12, "{straight:?}");
        assert!((straight.iter().sum::<f32>() - 4.0 * 65.0).abs() < 1e-2);
        // The two rims of the hole, each all the way round.
        let round: Vec<_> = all.iter().filter_map(|l| if let Shape::Round { c, r, whole, .. } = l.shape { Some((c, r, whole)) } else { None }).collect();
        assert_eq!((round.len(), all.len()), (2, 14), "{round:?}");
        assert!(round.iter().all(|(c, r, whole)| (r - 3.0).abs() < 1e-3 && *whole && c.truncate().distance(glam::vec2(10.0, 0.0)) < 1e-3), "{round:?}");
    }

    #[test]
    fn a_point_goes_to_what_is_near_and_in_sight() {
        let b = plate();
        let p = b.part("plate").unwrap();
        let picks = [PickPart { name: "plate", reference: false, tris: p.tris.clone(), face: p.tri_face.clone() }];
        let all = [("plate", lines(&p.edges, &p.edge_faces))];
        let cam = Camera { target: vec3(0.0, 0.0, 2.5), ..Camera::iso() };
        let sight = Sight { picks: &picks, cam: &cam, size: vec2(800.0, 600.0), offsets: &[], rotations: &[], clip: None, shown: &|_| true };
        let top = p.hi.z;
        let snap = |v: Vec3, by: Vec2| sight.snap(&all, cam.project(v, sight.size).unwrap() + by, false).unwrap();
        let near = |a: Vec3, b: Vec3| a.distance(b) < 1e-3;
        // The corner nearest to the eye, a few pixels off; the middle of the edge there; the center.
        let corner = snap(vec3(20.0, -10.0, top), vec2(4.0, -3.0));
        assert!(corner.on == On::Corner && near(corner.at, vec3(20.0, -10.0, top)), "{corner:?}");
        let middle = snap(vec3(0.0, -10.0, top), vec2(-3.0, 2.0));
        assert!(matches!(middle.on, On::Middle(_)) && near(middle.at, vec3(0.0, -10.0, top)), "{middle:?}");
        let center = snap(vec3(10.0, 0.0, top), vec2(2.0, 2.0));
        assert!(matches!(center.on, On::Center(_)) && near(center.at, vec3(10.0, 0.0, top)), "{center:?}");
        // Along an edge it is on that; and on a face where there is nothing near.
        let edge = snap(vec3(-9.0, -10.0, top), vec2(0.0, 4.0));
        assert!(matches!(edge.on, On::Edge(_)) && (edge.at.y + 10.0).abs() < 1e-3 && (edge.at.z - top).abs() < 1e-3, "{edge:?}");
        let face = snap(vec3(-9.0, 0.0, top), Vec2::ZERO);
        // (Where the ray meets it: as exact as the view is, not as a corner is.)
        assert!(face.on == On::Face(Vec3::Z) && face.at.distance(vec3(-9.0, 0.0, top)) < 5e-3, "{face:?}");
        // The corner under the far side is behind the plate.
        let hidden = snap(vec3(-20.0, 10.0, p.lo.z), Vec2::ZERO);
        assert!(!near(hidden.at, vec3(-20.0, 10.0, p.lo.z)), "{hidden:?}");
    }

    #[test]
    fn the_length_comes_first() {
        assert_eq!(said(&[at(0.0, 0.0, 0.0), at(30.0, 40.0, 0.0)]), "Length 50 mm, X 30 mm, Y 40 mm");
        assert_eq!(said(&[at(0.0, 0.0, 0.0), at(30.0, 0.0, 0.0)]), "Length 30 mm");
        assert_eq!(said(&[at(0.0, 0.0, 0.0), at(10.0, 0.0, 10.0)]), "Length 14.14 mm, X 10 mm, Z 10 mm, Slope 45°");
        // Three: each line, and the angle between them.
        assert_eq!(said(&[at(0.0, 0.0, 0.0), at(30.0, 0.0, 0.0), at(30.0, 40.0, 0.0)]), "Length 70 mm, Start to end 50 mm, X 30 mm, Y 40 mm, 1 to 2 30 mm, 2 to 3 40 mm, At point 2 90°");
    }

    #[test]
    fn a_closed_shape_has_an_area() {
        let p = [at(0.0, 0.0, 0.0), at(30.0, 0.0, 0.0), at(30.0, 40.0, 0.0)];
        assert_eq!(all(&trail(&p, true)), "Area 600 mm², Perimeter 120 mm, Width 30 mm, Depth 40 mm, 1 to 2 30 mm, 2 to 3 40 mm, 3 to 1 50 mm, At point 1 53.13°, At point 2 90°, At point 3 36.87°");
        // (Over itself it goes round nothing, and out of flat there is no telling.)
        assert!(area(&[at(0.0, 0.0, 0.0), at(10.0, 10.0, 0.0), at(10.0, 0.0, 0.0), at(0.0, 12.0, 0.0)].map(|s| s.at)).is_err());
        assert!(area(&[at(0.0, 0.0, 0.0), at(10.0, 0.0, 0.0), at(10.0, 10.0, 5.0), at(0.0, 10.0, 0.0)].map(|s| s.at)).is_err());
    }

    #[test]
    fn what_is_through_a_shape_is_what_is_there() {
        let b = plate();
        let p = b.part("plate").unwrap();
        let top = p.hi.z;
        let through = |pts: &[Vec3]| body(pts, area(pts).unwrap().1, p.tris.iter().copied()).unwrap();
        // A square of the plate; all of it, less the hole; and the hole by itself.
        let some = through(&[(-15.0, -5.0), (-5.0, -5.0), (-5.0, 5.0), (-15.0, 5.0)].map(|(x, y)| vec3(x, y, top)));
        assert!((some.volume - 500.0).abs() < 0.5 && (some.hi - some.lo - 5.0).abs() < 1e-2, "{some:?}");
        let all = through(&[(-20.0, -10.0), (20.0, -10.0), (20.0, 10.0), (-20.0, 10.0)].map(|(x, y)| vec3(x, y, top)));
        assert!((all.volume - p.volume as f32).abs() < 4.0, "{all:?} {}", p.volume);
        let rim = lines(&p.edges, &p.edge_faces).into_iter().find(|l| matches!(l.shape, Shape::Round { .. }) && (l.pts[0].z - top).abs() < 1e-3).unwrap();
        let hole = through(&rim.pts[..rim.pts.len() - 1]);
        assert!((hole.volume - 9.0 * std::f32::consts::PI * 5.0).abs() < 2.0 && (hole.hi - hole.lo - 5.0).abs() < 1e-2, "{hole:?}");
    }

    #[test]
    fn edges_taken_one_after_the_other_go_round() {
        let b = plate();
        let p = b.part("plate").unwrap();
        let on = |p: &Point| p.at;
        let edges: Vec<_> = lines(&p.edges, &p.edge_faces).into_iter().filter(|l| l.shape == Shape::Straight && l.pts.iter().all(|v| (v.z - p.hi.z).abs() < 1e-3)).collect();
        assert_eq!(edges.len(), 4);
        let mut r = Ruler::default();
        // The two that do not meet first: each by itself, then all the way round.
        let meet = |a: &Line, b: &Line| [b.ends().0, b.ends().1].iter().any(|v| v.distance(a.ends().0) < 1e-3 || v.distance(a.ends().1) < 1e-3);
        let next: Vec<_> = edges[1..].iter().filter(|e| meet(e, &edges[0])).collect();
        let far = edges[1..].iter().find(|e| !meet(e, &edges[0])).unwrap();
        for e in [&edges[0], far] {
            r.change(|path| path.take(("plate", e.clone()), &on));
        }
        assert_eq!((r.path.points.len(), r.path.legs.len(), r.path.shut), (4, 3, false));
        let both = 2.0 * edges[0].length();
        let two = super::tests::all(&r.trail(Some(&b), &HERE));
        assert!(two.starts_with(&format!("Apart {:.0} mm, Total length {both:.0} mm", 60.0 - both / 2.0)), "{two}");
        for e in next {
            r.change(|path| path.take(("plate", e.clone()), &on));
        }
        assert!(r.path.shut && r.path.points.len() == 4 && r.path.legs.len() == 4, "{:?}", r.path);
        assert!((r.trail(Some(&b), &HERE).area().unwrap().0 - 800.0).abs() < 1e-2);
        // Back, and on again.
        r.undo();
        assert!(!r.path.shut && r.path.points.len() == 4);
        r.redo();
        assert!(r.path.shut);
        // One picked again is left out.
        r.change(|path| path.take(("plate", far.clone()), &on));
        assert!(!r.path.shut && r.path.points.len() == 4 && r.path.legs.len() == 3, "{:?}", r.path);
        r.change(|p| *p = Path::default());
        // The rim of the hole goes round by itself.
        let rim = lines(&p.edges, &p.edge_faces).into_iter().find(|l| l.shape != Shape::Straight).unwrap();
        r.change(|path| path.take(("plate", rim), &on));
        assert!(super::tests::all(&r.trail(Some(&b), &HERE)).starts_with("Diameter 6 mm, Circumference 18.85 mm, Area 28.27 mm², Volume 141.4 mm³, Hole depth 5 mm"), "{}", super::tests::all(&r.trail(Some(&b), &HERE)));
    }

    #[test]
    fn the_shortest_way_goes_to_an_edge_further_off() {
        let b = plate();
        let p = b.part("plate").unwrap();
        let all = [("plate", lines(&p.edges, &p.edge_faces))];
        let cam = Camera::iso();
        let sight = Sight { picks: &[], cam: &cam, size: vec2(800.0, 600.0), offsets: &[], rotations: &[], clip: None, shown: &|_| true };
        let side = |y: f32| ("plate", all[0].1.iter().find(|l| l.shape == Shape::Straight && l.pts.iter().all(|v| (v.z - p.hi.z).abs() < 1e-3 && (v.y - y).abs() < 1e-3)).unwrap().clone());
        let mut r = Ruler::default();
        r.change(|path| path.take(side(-10.0), &|p| sight.at(p)));
        // Over the end of the plate, not down and round it.
        let way = r.way(&all, &sight, side(10.0));
        assert_eq!(way.iter().map(|e| e.1.length().round() as i32).collect::<Vec<_>>(), [20, 40]);
        r.next = Some(Next::Edge(way));
        r.add(&sight);
        assert_eq!((r.path.points.len(), r.path.legs.contains(&By::Gap)), (4, false));
        // The one that is left meets it at both ends.
        assert_eq!(r.way(&all, &sight, ("plate", all[0].1.iter().find(|l| (l.length() - 20.0).abs() < 1e-3 && l.pts.iter().all(|v| (v.z - p.hi.z).abs() < 1e-3) && !r.path.has(&("plate", (*l).clone()))).unwrap().clone())).len(), 1);
    }

    #[test]
    fn one_place_has_one_number() {
        let mut t = trail(&[at(0.0, 0.0, 0.0), at(9.0, 0.0, 0.0), at(9.0, 9.0, 0.0), at(9.0, 0.0, 0.0), at(9.0, 0.0, 5.0)], false);
        t.legs[2].gap = true;
        assert_eq!(t.numbers(), [0, 1, 2, 1, 3]);
    }

    #[test]
    fn two_edges_say_how_they_lie() {
        let on = |s: Spot, way: Way| Spot { way, ..s };
        // Side by side, measured aslant.
        let a = on(at(0.0, 0.0, 0.0), Way::Along(Vec3::X));
        assert_eq!(said(&[a, on(at(30.0, 40.0, 0.0), Way::Along(-Vec3::X))]), "Length 50 mm, Apart 40 mm, X 30 mm, Y 40 mm");
        assert!(said(&[a, on(at(30.0, 40.0, 0.0), Way::Along(vec3(1.0, 1.0, 0.0).normalize()))]).contains("Angle 45°"));
        assert!(said(&[on(a, Way::Axis(Vec3::Z)), on(at(3.0, 4.0, 5.0), Way::Axis(Vec3::Z))]).contains("Between centers 5 mm"));
        // Faces: square across.
        assert!(said(&[on(a, Way::Out(Vec3::Z)), on(at(3.0, 0.0, 5.0), Way::Out(-Vec3::Z))]).contains("Apart 5 mm"));
    }

    #[test]
    fn a_new_build_keeps_the_points_that_are_still_on_it() {
        let b = plate();
        let p = b.part("plate").unwrap();
        let edge = lines(&p.edges, &p.edge_faces).into_iter().find(|l| l.shape == Shape::Straight).unwrap();
        let mut r = Ruler::default();
        for (at, on) in [(p.hi, On::Corner), (p.hi + 3.0, On::Corner), ((edge.ends().0 + edge.ends().1) / 2.0, On::Middle(edge.clone())), (vec3(-9.0, 0.0, p.hi.z), On::Face(Vec3::Z)), (vec3(-9.0, 0.0, 90.0), On::Face(Vec3::Z))] {
            if !r.path.points.is_empty() {
                r.path.legs.push(By::Straight);
            }
            r.path.points.push(Point { part: "plate", at, on });
        }
        r.rebuilt(&b);
        assert_eq!(r.path.points.iter().map(Point::name).collect::<Vec<_>>(), ["Corner", "Middle of an edge", "On a face"]);
        assert_eq!(r.trail(Some(&b), &HERE).legs.len(), 2);
    }
}
