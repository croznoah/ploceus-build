//! The ruler: points put on the model by hand, and what there is to say of them. A point goes to a
//! corner, the middle of an edge, the center of a round one, or along an edge, whichever is near the
//! pointer and in sight; else it stays on the face under it. The edges are those of the solid
//! itself, not of its mesh, so what is measured from them is exact. The next one also goes to where
//! the line to it is square to what it is on: straight along a part, whatever its ends are like.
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
use super::measure::{Measurement, Dims, area_text, badge, clear_of, closest_on_tri, volume_text};
use super::menu::within;
use super::peek::{From, Sight as Seen};
use super::solids::{Solids, Stand};
use super::tools::{Done, Shown, come, track};
use super::{ORANGE, PEACH, PickPart, UNITS, length_text, traced, trimmed};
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
/// How near to where the line from the last point is square to what is pointed at.
const NEAR_SQUARE: f32 = 24.0;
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
    /// Where another part comes out of a flat face, that looks that way.
    Seam(Vec3),
    Square(Square),
}

/// Where the line from the point before is square to an edge, or to what a round edge or a face is
/// flat on. The point is always on the model, where it can be seen. The line may be beside it: from
/// the wide end of a cone it goes straight on to the level of the other.
#[derive(Clone, Debug, PartialEq)]
struct Square {
    line: Option<Arc<Line>>,
    level: Option<Level>,
    /// The way what it is on goes there, if that is a line.
    along: Option<Vec3>,
}

/// Straight from the level of one point to that of the next, which looks along `n` of `part`.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Level {
    part: &'static str,
    n: Vec3,
    /// It goes from the first of them, and ends beside the other; or the other way round.
    first: bool,
}

impl Level {
    /// The line, with `n` as that lies now.
    fn between(&self, n: Vec3, a: Vec3, b: Vec3) -> [Vec3; 2] {
        let way = n * (b - a).dot(n);
        if self.first { [a, a + way] } else { [b - way, b] }
    }

    /// The line as it is drawn, from point to point without a break: with a corner in it where the
    /// one is well to the side of the other. (Along a cone, which is hardly aslant, it lies on that.)
    fn path(line: [Vec3; 2], a: Vec3, b: Vec3) -> Vec<Vec3> {
        let [x, y] = line;
        if x.distance(a) + y.distance(b) < 0.14 * x.distance(y) { vec![a, b] } else if x.distance(a) < y.distance(b) { vec![a, y, b] } else { vec![a, x, b] }
    }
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
            On::Seam(_) => "Where two parts meet",
            On::Square(_) => "Straight across",
        }
    }

    fn line(&self) -> Option<&Arc<Line>> {
        match &self.on {
            On::Middle(l) | On::Center(l) | On::Edge(l) => Some(l),
            On::Square(s) => s.line.as_ref(),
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
    pub solids: &'a Solids,
}

impl Sight<'_> {
    fn place(&self, part: &str) -> (Quat, Vec3) {
        (self.rotations.iter().find(|r| r.0 == part).map_or(Quat::IDENTITY, |r| r.1), self.offsets.iter().find(|o| o.0 == part).map_or(Vec3::ZERO, |o| o.1))
    }

    fn stand<T>(&self, with: impl FnOnce(&Stand) -> T) -> T {
        with(&Stand { place: &|n| self.place(n), there: self.shown, clip: self.clip })
    }

    fn hit(&self, at: Pos2) -> Option<(&'static str, u32, f32)> {
        let (o, d) = self.cam.ray(at, self.size);
        self.stand(|s| self.solids.first(s, o, d))
    }

    /// Nothing is in front of it.
    fn sees(&self, p: Vec3) -> bool {
        if self.clip.is_some_and(|(n, d)| p.dot(n) > d + 1e-3) {
            return false;
        }
        let eye = self.cam.eye();
        // (What it is on is no further off than it is, give or take.)
        self.cam.project(p, self.size).is_some() && !self.stand(|s| self.solids.hide(s, eye, p, 0.06 + eye.distance(p) * 5e-4))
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
        self.face(at)
    }

    /// The place on the face that is under the pointer.
    fn face(&self, at: Pos2) -> Option<Point> {
        let (part, face, far) = self.hit(at)?;
        let (o, d) = self.cam.ray(at, self.size);
        let (q, off) = self.place(part);
        let v = q.inverse() * (o + d * far - off);
        let pp = self.picks.iter().find(|p| p.name == part)?;
        let on = pp.tris.iter().zip(&pp.face).filter(|(_, f)| **f == face).map(|(t, _)| t).min_by(|a, b| closest_on_tri(v, a).distance(v).total_cmp(&closest_on_tri(v, b).distance(v)))?;
        Some(Point { part, at: v, on: On::Face((on[1] - on[0]).cross(on[2] - on[0]).normalize_or_zero()) })
    }

    /// The triangles of the flat face a place is on.
    fn flat(&self, part: &str, at: Vec3, n: Vec3) -> Option<Vec<&[Vec3; 3]>> {
        let pp = self.picks.iter().find(|p| p.name == part)?;
        let way = |t: &[Vec3; 3]| (t[1] - t[0]).cross(t[2] - t[0]).normalize_or_zero();
        let on = pp.tris.iter().zip(&pp.face).filter(|(t, _)| (t[0] - at).dot(n).abs() < 0.05 && way(t).dot(n) > 0.999_9);
        let face = *on.min_by(|a, b| closest_on_tri(at, a.0).distance(at).total_cmp(&closest_on_tri(at, b.0).distance(at)))?.1;
        let of: Vec<_> = pp.tris.iter().zip(&pp.face).filter(|(_, f)| **f == face).map(|(t, _)| t).collect();
        of.iter().all(|t| { let m = way(t); m == Vec3::ZERO || m.dot(n) > 0.999_9 }).then_some(of)
    }

    /// Where the other parts come out of the flat face at `at` of `part`, that looks along `n`: in
    /// pieces, as that part has it.
    fn seams(&self, part: &'static str, at: Vec3, n: Vec3) -> Vec<[Vec3; 2]> {
        let (q, off) = self.place(part);
        let w = q * n;
        // (Just over it: what only lies on it does not come out of it.)
        let far = (q * at + off).dot(w) + 0.01;
        let mut out = vec![];
        for p in self.picks.iter().filter(|p| p.name != part && !p.reference && (self.shown)(p.name)) {
            let (r, by) = self.place(p.name);
            let (m, d) = (r.inverse() * w, far - by.dot(w));
            for t in &p.tris {
                let over = t.map(|v| v.dot(m) > d);
                if over[0] == over[1] && over[1] == over[2] {
                    continue;
                }
                if let Some(e) = traced::cut(t, (m, d)) {
                    out.push(e.map(|v| q.inverse() * (r * v + by - w * 0.01 - off)));
                }
            }
        }
        out
    }

    /// The first of these places, from the nearest on, that is on the face and in sight.
    fn on_face(&self, part: &'static str, tris: &[&[Vec3; 3]], mut of: Vec<(f32, Vec3)>) -> Option<(f32, Vec3)> {
        let (q, off) = self.place(part);
        of.sort_by(|a, b| a.0.total_cmp(&b.0));
        of.into_iter().take(24).find(|(_, v)| tris.iter().any(|t| closest_on_tri(*v, t).distance(*v) < 0.02) && self.sees(q * *v + off))
    }

    /// The line near the pointer where one part comes out of a flat side of another.
    fn seam(&self, at: Pos2) -> Option<Point> {
        let mut faces: Vec<(&'static str, u32, Pos2)> = vec![];
        for at in std::iter::once(at).chain((0..8).map(|i| at + NEAR_EDGE * Vec2::angled(i as f32 * std::f32::consts::FRAC_PI_4))) {
            if let Some((part, face, _)) = self.hit(at).filter(|h| !faces.iter().any(|f| (f.0, f.1) == (h.0, h.1))) {
                faces.push((part, face, at));
            }
        }
        if faces.iter().all(|f| f.0 == faces[0].0) {
            return None;
        }
        let near = |(part, _, on): &(&'static str, u32, Pos2)| {
            let p = self.face(*on)?;
            let On::Face(n) = p.on else { return None };
            let tris = self.flat(part, p.at, n)?;
            let (q, off) = self.place(part);
            let to = |v: Vec3| self.cam.project(q * v + off, self.size);
            let of = self.seams(part, p.at, n).into_iter().filter_map(|[a, b]| {
                let (x, y) = (to(a)?, to(b)?);
                let k = if x.distance_sq(y) < 1e-6 { 0.0 } else { ((at - x).dot(y - x) / x.distance_sq(y)).clamp(0.0, 1.0) };
                Some((x.lerp(y, k).distance(at), a.lerp(b, k))).filter(|f| f.0 <= NEAR_EDGE)
            });
            self.on_face(part, &tris, of.collect()).map(|(d, v)| (d, Point { part, at: v, on: On::Seam(n) }))
        };
        faces.iter().filter_map(near).min_by(|a, b| a.0.total_cmp(&b.0)).map(|f| f.1)
    }

    /// Where a line from `from` is square to what `p` is on, as the pointer at `at` is on that: the
    /// place on the model that it goes to.
    fn square(&self, from: Vec3, p: &Point, at: Pos2) -> Option<Point> {
        let (q, off) = self.place(p.part);
        // (All of it as the part has it.)
        let a = q.inverse() * (from - off);
        let world = |v: Vec3| q * v + off;
        let point = |v: Vec3, line: Option<&Arc<Line>>, n: Option<Vec3>, along: Option<Vec3>| {
            let far = n.map_or(v.distance(a), |n| (v - a).dot(n).abs());
            if far <= NONE || !self.sees(world(v)) {
                return None;
            }
            let level = n.map(|n| {
                // (By whichever of the two it goes in the open.)
                let by = |first: bool| {
                    let l = Level { part: p.part, n, first };
                    let [x, y] = l.between(n, a, v);
                    (l, (1..8).filter(|i| !self.sees(world(x.lerp(y, *i as f32 / 8.0)))).count())
                };
                let (x, y) = (by(true), by(false));
                if x.1 <= y.1 { x.0 } else { y.0 }
            });
            Some(Point { part: p.part, at: v, on: On::Square(Square { line: line.cloned(), level, along }) })
        };
        let level = |n: Vec3| a + n * (p.at - a).dot(n);
        match &p.on {
            On::Edge(l) => match l.shape {
                Shape::Straight => {
                    let (b, u) = (l.ends().0, l.way()?);
                    let far = (a - b).dot(u);
                    (0.0..=l.length()).contains(&far).then(|| point(b + u * far, Some(l), None, Some(u))).flatten()
                }
                Shape::Round { c, n, r, .. } => {
                    let v = level(n);
                    // (From its middle any place on it will do.)
                    let out = (v - c).try_normalize().unwrap_or((p.at - c).normalize_or_zero());
                    let on = |v: Vec3| l.pts.windows(2).any(|w| { let k = ((v - w[0]).dot(w[1] - w[0]) / w[0].distance_squared(w[1])).clamp(0.0, 1.0); w[0].lerp(w[1], k).distance(v) < 0.05 + r * 5e-3 });
                    if v.distance(a) > NONE {
                        return Some(c + out * r).filter(|v| on(*v)).and_then(|v| point(v, Some(l), Some(n), Some(n.cross(v - c))));
                    }
                    // (Level with it already: to the near side of it, or the far one.)
                    let far = |v: &Vec3| self.cam.project(world(*v), self.size).map_or(f32::MAX, |c| c.distance(at));
                    let v = [c + out * r, c - out * r].into_iter().min_by(|a, b| far(a).total_cmp(&far(b)))?;
                    if on(v) { point(v, Some(l), None, Some(n.cross(v - c))) } else { None }
                }
                Shape::Other => None,
            },
            On::Face(n) | On::Seam(n) => {
                let tris = self.flat(p.part, p.at, *n)?;
                let v = level(*n);
                // The nearest place on it, unless another part is over that; and the nearest on each
                // line where one comes out of it. Of those in sight, the one that is pointed at. (Under
                // the rim of a tube there is a place in it, one inside its wall, and one outside.)
                let on = tris.iter().map(|t| closest_on_tri(v, t)).min_by(|a, b| a.distance(v).total_cmp(&b.distance(v)))?;
                let over = self.stand(|s| self.solids.inside(s, world(on + *n * 0.01), p.part));
                let mut of: Vec<(Vec3, Option<Vec3>)> = rings(&self.seams(p.part, p.at, *n)).iter().filter_map(|r| r.iter().map(|[a, b]| { let k = ((v - *a).dot(*b - *a) / a.distance_squared(*b).max(1e-9)).clamp(0.0, 1.0); (a.lerp(*b, k), Some(*b - *a)) }).min_by(|a, b| a.0.distance(v).total_cmp(&b.0.distance(v)))).collect();
                of.extend((!over).then_some((on, None)));
                let far = |v: Vec3| self.cam.project(world(v), self.size).map_or(f32::MAX, |c| c.distance(at));
                let on = self.on_face(p.part, &tris, of.iter().map(|v| (far(v.0), v.0)).collect())?.1;
                let along = of.iter().find(|v| v.0 == on).and_then(|v| v.1);
                point(on, None, Some(*n), along)
            }
            _ => None,
        }
    }
}

/// Pieces of lines, put together by which of them meet.
fn rings(of: &[[Vec3; 2]]) -> Vec<Vec<[Vec3; 2]>> {
    let key = |v: Vec3| (v * 1000.0).to_array().map(|x| x.round() as i64);
    let mut ends: HashMap<[i64; 3], Vec<usize>> = HashMap::new();
    for (i, e) in of.iter().enumerate() {
        e.iter().for_each(|v| ends.entry(key(*v)).or_default().push(i));
    }
    let mut had = vec![false; of.len()];
    let mut out = vec![];
    for i in 0..of.len() {
        let (mut next, mut ring) = (vec![i], vec![]);
        while let Some(j) = next.pop() {
            if !std::mem::replace(&mut had[j], true) {
                ring.push(of[j]);
                next.extend(of[j].iter().flat_map(|v| &ends[&key(*v)]));
            }
        }
        if !ring.is_empty() {
            out.push(ring);
        }
    }
    out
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
    /// On a round edge, which is flat on what looks that way, or the other.
    Flat(Vec3),
}

/// An edge, and the part it is of.
type Of1 = (&'static str, Arc<Line>);

/// How a point goes on to the next.
#[derive(Clone, Debug, PartialEq)]
enum By {
    Straight,
    Level(Level),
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
    /// The line there is for it on screen, where that is not from point to point.
    level: Option<[Vec3; 2]>,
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
        if let Some([a, b]) = self.level {
            return Some(if end { a - b } else { b - a }.normalize_or_zero());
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

    /// The line that is drawn for it.
    fn drawn(&self) -> Vec<Vec3> {
        self.level.map_or_else(|| self.seen.clone(), |l| Level::path(l, self.seen[0], self.seen[1]))
    }

    /// From where to where the length of it is written.
    fn span(&self) -> (Vec3, Vec3) {
        match self.level {
            Some([a, b]) if self.drawn().len() > 2 => (a, b),
            _ => (self.seen[0], self.seen[self.seen.len() - 1]),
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
pub(super) fn ears(p: &[glam::Vec2]) -> Vec<[usize; 3]> {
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
    let flat = |w: Way| if let Way::Flat(n) = w { Way::Out(n) } else { w };
    match (flat(a.way), flat(b.way)) {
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
    let n = t.spots.len();
    // (Straight across, it is that far, and not from the one to the other.)
    let d = match t.legs.as_slice() {
        [Leg { level: Some([a, b]), .. }] => *b - *a,
        _ => last.at - first.at,
    };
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
    /// Where on what is pointed at the line would be square to it, in the view.
    hint: Option<Vec3>,
    /// What is in the way of what.
    solids: Option<(ModelKind, Arc<Solids>)>,
    /// The edges of the design's parts.
    lines: Option<(ModelKind, Vec<(&'static str, Vec<Arc<Line>>)>)>,
    /// What is through the shape, and where its parts were when that was worked out.
    body: Option<(Vec<(Quat, Vec3)>, Option<Body>)>,
    pub(super) cards: Shows<Of>,
    /// How far the card is scrolled.
    scroll: f32,
    /// A click picks an edge, not a point.
    pub edges: bool,
    /// Or a side, to say all there is of that: the one picked, and whether that is of all it is a
    /// side of.
    pub sides: bool,
    side: super::menu::Place,
    whole: bool,
    /// The cards of it.
    pub(super) figures: Shows<traced::Show>,
    /// Clicks to make, as a share of the view, for screenshots.
    pub clicks: Vec<(f32, f32)>,
    /// And where the pointer is.
    pub held: Option<(f32, f32)>,
    /// And a card to click, or `@end`, to scroll to the last of them.
    pub wants: Option<String>,
}

type Place<'a> = &'a dyn Fn(&str) -> (Quat, Vec3, Vec3);

impl Ruler {
    /// It was taken out, or put away. Each time it is taken out it is as new: nothing is on the model,
    /// and a click adds a point. (What was there goes with its card, so it is only wiped then.)
    /// With something selected (`side`), it says what there is of that.
    pub fn turn(&mut self, on: bool, side: super::menu::Place) {
        if on {
            let some = side.feature.is_some() || side.face.is_some();
            *self = Self {
                on,
                lines: self.lines.take(),
                solids: self.solids.take(),
                sides: some,
                whole: side.face.is_none(),
                side: if some { side } else { Default::default() },
                clicks: std::mem::take(&mut self.clicks),
                held: self.held,
                wants: self.wants.take(),
                ..Self::default()
            };
        } else if self.on {
            (self.on, self.next, self.hint) = (false, None, None);
            self.cards.clear();
        }
    }

    /// The side it is on, or all of what that is a side of.
    pub fn side(&self) -> super::menu::Place {
        super::menu::Place { face: self.side.face.filter(|_| !self.whole), ..self.side.clone() }
    }

    /// This side was clicked (none: nothing was).
    pub fn pick(&mut self, side: Option<super::menu::Place>) {
        let side = side.unwrap_or_default();
        if side != self.side {
            self.figures.clear();
            self.scroll = 0.0;
            self.whole = false;
            self.side = side;
        }
    }

    /// The last point goes; there may be none.
    pub fn less(&mut self) -> bool {
        if self.sides {
            let any = self.side.part.is_some();
            self.pick(None);
            return any;
        }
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
        // (Its sides may be numbered anew.)
        self.pick(None);
        (self.lines, self.solids, self.next, self.hint) = (None, None, None, None);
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
                    Some(By::Level(l)) if whole => By::Level(*l),
                    Some(By::Straight | By::Level(_)) => By::Straight,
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

    /// The parts, for what is in the way of what.
    pub fn solids(&mut self, kind: ModelKind, picks: &[PickPart]) -> Arc<Solids> {
        self.solids.take_if(|s| s.0 != kind);
        self.solids.get_or_insert_with(|| (kind, Arc::new(Solids::new(picks)))).1.clone()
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
        let at = at.or(self.held.map(|(x, y)| on(x, y)));
        self.next = at.and_then(|at| self.near(all, sight, at));
        self.hint = match (&self.next, at) {
            // (Of a face it would be off by itself in the middle of nowhere.)
            (Some(Next::Point(p)), Some(at)) if !matches!(p.on, On::Face(_)) => self.square(sight, p, at).map(|s| sight.at(&s)),
            _ => None,
        };
        self.lines = lines;
    }

    /// Where the line from the last point is square to what `p` is on.
    fn square(&self, sight: &Sight, p: &Point, at: Pos2) -> Option<Point> {
        let last = self.path.points.last().filter(|_| !self.path.shut)?;
        sight.square(sight.at(last), p, at)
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
        let mut p = sight.snap(all, at, false)?;
        if matches!(p.on, On::Face(_)) {
            p = sight.seam(at).unwrap_or(p);
        }
        let square = self.square(sight, &p, at).filter(|s| sight.cam.project(sight.at(s), sight.size).is_some_and(|c| c.distance(at) <= NEAR_SQUARE));
        let p = square.unwrap_or(p);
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
                    path.legs.push(match &p.on {
                        On::Square(Square { level: Some(l), .. }) => By::Level(*l),
                        _ => By::Straight,
                    });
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
                    let level = if let By::Level(l) = by { let n = place(l.part).0 * l.n; Some((l.between(n, a.seen, b.seen), (b.at - a.at).dot(n).abs())) } else { None };
                    let len = if gap { 0.0 } else { level.map_or(a.at.distance(b.at), |l| l.1) };
                    return Leg { at: vec![a.at, b.at], seen: vec![a.seen, b.seen], level: level.map(|l| l.0), len, curved: false, gap, round: None };
                };
                let (q, posed, seen) = place(part);
                let mut pts: Vec<Vec3> = l.pts.iter().map(|p| q * *p).collect();
                if (pts[0] + posed).distance(a.at) > (pts[pts.len() - 1] + posed).distance(a.at) {
                    pts.reverse();
                }
                let round = if let Shape::Round { c, n, r, .. } = l.shape { Some((q * c + posed, q * n, r)) } else { None };
                Leg { at: pts.iter().map(|p| *p + posed).collect(), seen: pts.iter().map(|p| *p + seen).collect(), level: None, len: l.length(), curved: l.shape != Shape::Straight, gap: false, round }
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
    pub fn draw(&mut self, ui: &Ui, t: &Theme, ws: Rect, cam: &Camera, trail: &Trail, place: Place, hides: &dyn Fn(Vec3) -> bool, unit: usize, show: f32, now: f64) {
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
            trail.trace(&dims, cam, &to, hides, what, value, run, &len);
            last = Some(dims.tags());
        }
        let tags = last.unwrap_or_default();

        // What a click does: the edge it goes to, the line to it, and what it is on.
        if let Some(n) = self.next.as_ref().filter(|_| self.on) {
            let dims = Dims::new(ui, t, &p, 1.0);
            let light = |part: &str, l: &Line, w: f32| {
                let (q, _, off) = place(part);
                along_run(&dims, &to, hides, l.pts.iter().map(|v| q * *v + off), w, 1.0);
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
            // (Where to go for it to be square.)
            if let (Some(c), false) = (self.hint.and_then(to), matches!(n, Next::Point(Point { on: On::Square(_), .. }))) {
                p.circle(c, 4.0, alpha(Color32::WHITE, 0.8), Stroke::new(1.5, alpha(ORANGE, 0.7)));
            }
            if let Some(c) = at {
                if let Some(s) = s {
                    let from = spots.last().filter(|_| !trail.shut).and_then(|a| Some((a, to(a.seen)?))).filter(|a| a.0.at.distance(s.at) > NONE);
                    if let Some((a, _)) = from {
                        let square = if let Next::Point(Point { on: On::Square(k), part, .. }) = n { Some((k, place(part).0)) } else { None };
                        let level = square.and_then(|k| k.0.level).map(|l| (l, place(l.part).0 * l.n));
                        let [x, y] = level.map_or([a.seen, s.seen], |(l, n)| l.between(n, a.seen, s.seen));
                        let path = if level.is_some() { Level::path([x, y], a.seen, s.seen) } else { vec![a.seen, s.seen] };
                        if let Some((k, turn)) = square {
                            // The corner of a square on it, to say that it is: over to the point, along the
                            // edge, or on the face whichever way shows best from here.
                            let bent = path.len() > 2 && level.is_some_and(|l| l.0.first);
                            let on = if bent { y } else { s.seen };
                            let ways = match (k.along, level) {
                                _ if bent => vec![s.seen - y],
                                (Some(w), _) => vec![turn * w, turn * -w],
                                (_, Some((_, n))) => { let u = n.any_orthonormal_vector(); let w = n.cross(u); vec![u, u + w, w, w - u, -u, -u - w, -w, u - w] }
                                _ => vec![],
                            };
                            corner_mark(&dims, &to, on, path[path.len() - if bent { 3 } else { 2 }] - on, &ways);
                        }
                        broken(&dims, &to, hides, &path, 2.0, true);
                        let ends = if path.len() > 2 { (to(x), to(y)) } else { (to(a.seen), to(s.seen)) };
                        if let (Some(q), Some(c)) = ends {
                            dims.value(q, c, None, &len(level.map_or(a.at.distance(s.at), |(_, n)| (s.at - a.at).dot(n).abs())));
                        }
                    }
                    if matches!(n, Next::Close) {
                        p.circle(c, 10.0, alpha(ORANGE, 0.25), Stroke::new(2.0, ORANGE));
                    } else {
                        // (Smaller on a square, which is to be seen.)
                        let r = if matches!(n, Next::Point(Point { on: On::Square(_), .. })) { 3.5 } else { 5.5 };
                        p.circle(c, r, Color32::WHITE, Stroke::new(2.0, ORANGE));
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
            // (Behind something it is only hinted at.)
            if hides(spots[i].seen) {
                p.circle(c, 3.5, alpha(ORANGE, 0.3), Stroke::new(1.5, alpha(Color32::WHITE, 0.45)));
            } else {
                p.circle(c, 4.5, ORANGE, Stroke::new(2.0, Color32::WHITE));
            }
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
    fn trace(&self, dims: &Dims, cam: &Camera, to: &dyn Fn(Vec3) -> Option<Pos2>, hides: &dyn Fn(Vec3) -> bool, what: Option<Of>, value: &str, run: f32, len: &dyn Fn(f32) -> String) {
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
            self.lines().for_each(|(_, l)| faint(&l.drawn()));
        }
        match (what, s) {
            (None, _) => {
                for (_, l) in self.lines() {
                    along_run(dims, to, hides, l.drawn().into_iter(), 2.0, 1.0);
                    let ends = (to(l.span().0), to(l.span().1));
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
                        along_run(dims, to, hides, l.drawn().into_iter(), 3.0, (left / l.len).min(1.0));
                    }
                    left -= l.len;
                }
                let all: Vec<Vec3> = self.lines().flat_map(|(_, l)| l.drawn()).collect();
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
                    along_run(dims, to, hides, l.pts.iter().map(|v| on(*v)), 3.0, run);
                    if let (Some(a), Some(b)) = (to(on(l.ends().0)), to(on(l.ends().1))) {
                        dims.value(a, b, None, value);
                    }
                }
            }
            (Some(Of::Line(i)), _) => {
                let Some(l) = self.legs.get(i) else { return };
                if l.curved {
                    along_run(dims, to, hides, l.seen.iter().copied(), 3.0, run);
                    if let Some(c) = to(l.half()) {
                        dims.tag(c, value);
                    }
                } else {
                    let (a, b) = l.span();
                    for (x, y) in [(a, l.seen[0]), (b, l.seen[1])] {
                        if let (true, Some(x), Some(y)) = (x.distance(y) > NONE, to(x), to(y)) {
                            dims.line(x, y, 1.0);
                        }
                    }
                    line(a, b, value, run);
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
        On::Seam(n) | On::Square(Square { level: Some(Level { n, .. }), .. }) => Way::Flat(q * *n),
        On::Square(Square { line: Some(l), .. }) | On::Middle(l) | On::Edge(l) => match l.shape {
            Shape::Straight => l.way().map_or(Way::None, |w| Way::Along(q * w)),
            Shape::Round { n, .. } => Way::Flat(q * n),
            Shape::Other => Way::None,
        },
        On::Center(l) => if let Shape::Round { n, .. } = l.shape { Way::Axis(q * n) } else { Way::None },
        On::Face(n) => Way::Out(q * *n),
        On::Corner | On::Square(_) => Way::None,
    };
    Spot { at: q * p.at + posed, seen: q * p.at + seen, way }
}

/// A line through points, `run` of the way.
fn along_run(dims: &Dims, to: &dyn Fn(Vec3) -> Option<Pos2>, hides: &dyn Fn(Vec3) -> bool, pts: impl Iterator<Item = Vec3>, w: f32, run: f32) {
    let pts: Vec<Vec3> = pts.collect();
    let mut left = run * pts.windows(2).map(|w| w[0].distance(w[1])).sum::<f32>();
    let mut on: Vec<Vec3> = pts.first().copied().into_iter().collect();
    for e in pts.windows(2) {
        if left <= 0.0 {
            break;
        }
        let l = e[0].distance(e[1]);
        on.push(e[0].lerp(e[1], (left / l.max(1e-6)).min(1.0)));
        left -= l;
    }
    broken(dims, to, hides, &on, w, false);
}

/// A line through points as it lies in the view: faint, in dashes, where something is before it.
/// `dashed`: all of it is in dashes.
fn broken(dims: &Dims, to: &dyn Fn(Vec3) -> Option<Pos2>, hides: &dyn Fn(Vec3) -> bool, pts: &[Vec3], w: f32, dashed: bool) {
    let mut runs: Vec<(bool, Vec<Pos2>)> = vec![];
    for e in pts.windows(2) {
        let (Some(a), Some(b)) = (to(e[0]), to(e[1])) else { continue };
        let n = (a.distance(b) / 5.0).ceil().clamp(1.0, 200.0) as usize;
        let at = |i: f32| e[0].lerp(e[1], i / n as f32);
        for i in 0..n {
            let (Some(x), Some(y)) = (to(at(i as f32)), to(at(i as f32 + 1.0))) else { continue };
            let behind = hides(at(i as f32 + 0.5));
            match runs.last_mut() {
                Some((was, run)) if *was == behind && run.last().is_some_and(|l| l.distance(x) < 0.5) => run.push(y),
                _ => runs.push((behind, vec![x, y])),
            }
        }
    }
    // (What lies on a side goes in and out of it by a hair: too short a piece is as those beside it.)
    let long = |r: &[Pos2]| r.windows(2).map(|w| w[0].distance(w[1])).sum::<f32>();
    let mut whole: Vec<(bool, Vec<Pos2>)> = vec![];
    for (behind, run) in runs {
        match whole.last_mut() {
            Some((was, last)) if last.last().is_some_and(|l| l.distance(run[0]) < 0.5) && (*was == behind || long(&run) < 11.0 || long(last) < 11.0) => {
                if *was != behind && long(last) < 11.0 {
                    *was = behind;
                }
                last.extend(&run[1..]);
            }
            _ => whole.push((behind, run)),
        }
    }
    for (behind, run) in whole {
        // (Only its corners: a line in many short pieces is not as smooth.)
        let mut line: Vec<Pos2> = vec![run[0]];
        for i in 1..run.len() {
            let last = line[line.len() - 1];
            let straight = run.get(i + 1).is_some_and(|n| { let (u, v) = ((run[i] - last).normalized(), (*n - run[i]).normalized()); u.dot(v) > 0.999_99 });
            if !straight {
                line.push(run[i]);
            }
        }
        match (behind, dashed) {
            (true, _) => dashes(dims, &line, Stroke::new((w * 0.8).max(1.2), alpha(ORANGE, 0.65)), 3.0, 4.0),
            (_, true) => dashes(dims, &line, Stroke::new(w, ORANGE), 6.0, 4.0),
            _ => dims.run_through(line, w),
        }
    }
}

/// A line in dashes that starts with one and ends with one.
fn dashes(dims: &Dims, on: &[Pos2], stroke: Stroke, dash: f32, gap: f32) {
    let long: f32 = on.windows(2).map(|w| w[0].distance(w[1])).sum();
    let n = ((long + gap) / (dash + gap)).round().max(1.0);
    let k = long / (n * (dash + gap) - gap);
    let (mut from, mut next) = (0.0, 0.0);
    let mut piece: Vec<Pos2> = vec![];
    for w in on.windows(2) {
        let (l, end) = (w[0].distance(w[1]), from + w[0].distance(w[1]));
        // (Round a corner a dash goes on.)
        while next < end - 1e-3 {
            let (a, b) = (next, next + dash * k);
            let at = |d: f32| w[0].lerp(w[1], ((d - from) / l.max(1e-6)).clamp(0.0, 1.0));
            if piece.is_empty() {
                piece.push(at(a));
            }
            piece.push(at(b));
            if b > end + 1e-3 {
                break;
            }
            dims.p.line(std::mem::take(&mut piece), stroke);
            next = b + gap * k;
        }
        from = end;
    }
    if piece.len() > 1 {
        dims.p.line(piece, stroke);
    }
}

/// A small square at `on`, as it lies there: one side along `back`, one along the best to be seen of
/// `ways`.
fn corner_mark(dims: &Dims, to: &dyn Fn(Vec3) -> Option<Pos2>, on: Vec3, back: Vec3, ways: &[Vec3]) {
    let Some(c) = to(on) else { return };
    // (How large a mm is there.)
    let mm = [Vec3::X, Vec3::Y, Vec3::Z].into_iter().filter_map(|v| Some(to(on + v * 0.1)?.distance(c) * 10.0)).fold(0.0, f32::max);
    if mm < 1e-3 {
        return;
    }
    let square = |w: &Vec3, side: f32| {
        let (u, w) = (back.normalize_or_zero() * side, w.normalize_or_zero() * side);
        [on, on + u, on + u + w, on + w].into_iter().map(to).collect::<Option<Vec<Pos2>>>()
    };
    let area = |q: &[Pos2]| { let (a, b) = (q[2] - q[0], q[3] - q[1]); (a.x * b.y - a.y * b.x).abs() / 2.0 };
    let one = 10.0 / mm;
    let best = ways.iter().filter_map(|w| Some((w, area(&square(w, one)?)))).max_by(|a, b| a.1.total_cmp(&b.1));
    // (Aslant it is larger, to stand out from under the dot; right from the side it is only a line.)
    if let Some((w, a)) = best.filter(|b| b.1 > 6.0)
        && let Some(q) = square(w, (one * (17.0 / a.sqrt()).min(3.4)).min(back.length() * 0.3))
    {
        dims.p.add(egui::Shape::convex_polygon(q, alpha(ORANGE, 0.18), Stroke::new(1.5, ORANGE)));
    }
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
    /// `side`: what is measured of the side that is picked, and what that is called.
    pub fn card(&mut self, ui: &mut Ui, v: &Shown, trail: &Trail, side: Option<(&Measurement, String)>) -> Done {
        if self.sides && self.side.part.is_some() {
            return self.side_card(ui, v, side);
        }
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
            let (title, more) = if self.sides { ("Pick a side", "For its area, its perimeter and more") } else if self.edges { ("Pick edges", "Their lengths add up") } else { ("Add points", "They snap to edges, corners and holes") };
            for (i, (at, text, font, ink)) in [(81.0, title, sans(14.0, 620), t.text), (105.0, more, sans(12.5, 450), t.text2)].into_iter().enumerate() {
                come(ui, under, ["said", "more"][i], k(2 + i), up, |ui| put(ui.painter(), pos2(x, y + at), Align2::CENTER_CENTER, galley(ui, text, font, ink)));
            }
            // What a click picks.
            let live = v.live && n == 0;
            let opts = ["Points", "Edges", "Sides"].map(|l| SegOpt { off: !live, ..SegOpt::label(l) });
            let mut sel = if self.sides { 2 } else { usize::from(self.edges) };
            come(ui, under, "picks", k(4), up, |ui| {
                let at = Rect::from_center_size(pos2(x, y + 151.0), vec2(widgets::segmented_width(ui, &opts, true), 34.0));
                track(ui, t, at);
                widgets::segmented_with(ui, at.min, Align2::LEFT_TOP, "ruler-picks", &opts, &mut sel, true, true);
            });
            (self.edges, self.sides) = (sel == 1 || sel == 2 && self.edges, sel == 2);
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

impl Ruler {
    /// What there is to say of a side, or of all it is a side of.
    fn side_card(&mut self, ui: &mut Ui, v: &Shown, side: Option<(&Measurement, String)>) -> Done {
        let (t, r) = (v.t, v.r);
        let ctx = ui.ctx().clone();
        let id = ui.scope_id().with("ruler-side");
        let now = ui.input(|i| i.time);
        let wide = r.width() - 28.0;
        const NAME: f32 = 40.0;
        let (facts, name) = side.map_or((vec![], String::new()), |(m, name)| {
            let (mut a, mut b) = m.facts(v.unit);
            // (The long ones come last, to leave no gaps.)
            b.sort_by_key(|f| figure::fitted(ui, t, &f.value, wide).1);
            a.extend(b);
            (a, name)
        });
        // The side itself, whether all of it is meant, and a card for each figure.
        let two = self.side.face.is_some();
        let first = 14.0 + NAME + figure::GAP + if two { 34.0 + figure::GAP } else { 0.0 };
        let laid = figure::laid(facts.iter().map(|f| figure::fitted(ui, t, &f.value, wide).1), wide);
        let body = first + laid.last().map_or(MORE, |c| c.bottom()) + 10.0;
        let seen = body.min(v.most - FOOT);
        let mut cui = within(ui, v.clip, "side-on", 1.0);
        let ui = &mut cui;
        let head = v.head();
        let left = r.left() + 14.0;
        let out = v.title(ui, "Measure", "Put the ruler away");
        let units = come(ui, head, "tools", v.k(1), vec2(32.0, 0.0), |ui| v.units(ui, 0));
        put(ui.painter(), pos2(r.center().x, r.bottom() - 19.0), Align2::CENTER_CENTER, galley(ui, "Hover a card to see it on the model", sans(12.5, 500), alpha(t.muted, v.k(6))));
        let view = Rect::from_min_max(pos2(r.left(), head.bottom()), r.max - vec2(0.0, FOOT));
        if v.live && ui.rect_contains_pointer(view) {
            self.scroll -= ui.input(|i| i.smooth_scroll_delta.y);
        }
        self.scroll = self.scroll.clamp(0.0, (body - seen).max(0.0));
        let mut bui = within(ui, view, "side-body", 1.0);
        let ui = &mut bui;
        let y = view.top() - self.scroll;
        let up = vec2(0.0, 16.0);
        let card = Rect::from_min_size(pos2(left, y + 14.0), vec2(wide, NAME));
        let drop = come(ui, view, "name", v.k(1), up, |ui| {
            ui.painter().rect(card, cr(14.0), t.surface, Stroke::new(1.0, t.line), StrokeKind::Inside);
            put(ui.painter(), pos2(card.left() + 12.0, card.center().y), Align2::LEFT_CENTER, widgets::galley_elide(ui, &name, sans(13.0, 500), t.text, wide - 50.0));
            figure::button(ui, t, pos2(card.right() - 19.0, card.center().y), id.with("drop"), icons::X, 13.0, v.live, "Clear (Esc)")
        });
        if two {
            let opts = ["This side", "All of it"].map(|l| SegOpt { off: !v.live, ..SegOpt::label(l) });
            let mut sel = usize::from(self.whole);
            let at = Rect::from_min_size(pos2(left, card.bottom() + figure::GAP), vec2(widgets::segmented_width(ui, &opts, true), 34.0));
            come(ui, view, "of", v.k(2), up, |ui| {
                track(ui, t, at);
                widgets::segmented_with(ui, at.min, Align2::LEFT_TOP, "ruler-of", &opts, &mut sel, true, true);
            });
            if (sel == 1) != self.whole {
                self.whole = sel == 1;
                self.figures.clear();
            }
        }
        if facts.is_empty() {
            put(ui.painter(), pos2(left + 2.0, y + first + 10.0), Align2::LEFT_CENTER, galley(ui, "It left no side of its own", sans(12.5, 500), t.muted));
        }
        for (i, (f, c)) in facts.iter().zip(laid).enumerate() {
            let value = figure::fitted(ui, t, &f.value, wide).0;
            let fresh = widgets::appeared(&ctx, id.with(("value", i, &f.value)), true).map_or(1.0, |at| widgets::play(&ctx, at, 0.0, 0.18, widgets::ease));
            let card = Figure { name: f.name, icon: None, text: &f.value, value, number: f.number, shows: true, picked: self.figures.picked == Some(f.show), live: v.live, pad: 12.0, fresh };
            let did = come(ui, view, &format!("fact-{i}"), v.k(2 + i / 2), up, |ui| figure::figure(ui, t, c.translate(vec2(left, y + first)), id.with(("card", f.show)), &card));
            if v.live {
                self.figures.did(&ctx, f.show, did, now);
            }
        }
        let below = body - self.scroll - view.height();
        if below > 1.0 {
            deck::fade(ui, view.shrink2(vec2(16.0, 0.0)), (below / 24.0).min(1.0), t);
        }
        if drop {
            self.pick(None);
            ctx.request_repaint();
        }
        Done { out, units, tall: HEAD + seen + FOOT }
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
            Of::Line(i) => Seen::of(self.legs.get(i)?.drawn()),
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
        let leg = |i: usize| { let (a, b) = (p[i].at, p[(i + 1) % p.len()].at); Leg { at: vec![a, b], seen: vec![a, b], level: None, len: a.distance(b), curved: false, gap: false, round: None } };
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
        let picks = [PickPart { core: vec![], name: "plate", reference: false, tris: p.tris.clone(), face: p.tri_face.clone() }];
        let all = [("plate", lines(&p.edges, &p.edge_faces))];
        let cam = Camera { target: vec3(0.0, 0.0, 2.5), ..Camera::iso() };
        let sight = Sight { solids: &Solids::new(&picks), picks: &picks, cam: &cam, size: vec2(800.0, 600.0), offsets: &[], rotations: &[], clip: None, shown: &|_| true };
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
        let sight = Sight { solids: &Solids::new(&[]), picks: &[], cam: &cam, size: vec2(800.0, 600.0), offsets: &[], rotations: &[], clip: None, shown: &|_| true };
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

    #[test]
    fn it_is_as_new_each_time_it_is_taken_out() {
        let mut r = Ruler::default();
        r.turn(true, Default::default());
        r.change(|p| p.points.push(Point { part: "a", at: Vec3::ZERO, on: On::Corner }));
        (r.edges, r.sides, r.scroll) = (true, true, 9.0);
        r.turn(false, Default::default());
        r.turn(true, Default::default());
        assert!(r.on && !r.edges && !r.sides && r.scroll == 0.0 && r.path == Path::default() && r.past.is_empty() && r.ahead.is_empty());
    }

    #[test]
    fn a_line_goes_straight_along_what_gets_narrower() {
        let b = crate::real::build("part a material PLA {\n  flange = cylinder(d: 84, h: 3)\n  core = add cone(42, 34, h: 92) on flange.top\n}\n", std::path::Path::new("square.weave"));
        assert_eq!(b.errors, 0, "{}", b.digest);
        let p = b.part("a").unwrap();
        let picks = [PickPart { core: vec![], name: p.name, reference: false, tris: p.tris.clone(), face: p.tri_face.clone() }];
        let all = [(p.name, lines(&p.edges, &p.edge_faces))];
        let cam = Camera { target: vec3(0.0, 0.0, 47.0), dist: 400.0, ..Camera::iso() };
        let sight = Sight { solids: &Solids::new(&picks), picks: &picks, cam: &cam, size: vec2(1000.0, 800.0), offsets: &[], rotations: &[], clip: None, shown: &|_| true };
        let rim = |z: f32, r: f32| all[0].1.iter().find(|l| matches!(l.shape, Shape::Round { r: q, .. } if (q - r).abs() < 0.01) && (l.pts[0].z - p.lo.z - z).abs() < 0.01).unwrap().clone();
        let (foot, end) = (rim(3.0, 21.0), rim(95.0, 17.0));
        let near = (cam.eye() * vec3(1.0, 1.0, 0.0)).normalize();
        let on = |r: f32, z: f32, turn: f32| Quat::from_rotation_z(turn) * near * r + Vec3::Z * (p.lo.z + z);
        let mut r = Ruler::default();
        r.change(|path| path.points.push(Point { part: p.name, at: on(21.0, 3.0, 0.0), on: On::Edge(foot) }));
        let aim = |r: &Ruler, v: Vec3| match r.near(&all, &sight, cam.project(v, sight.size).unwrap()) { Some(Next::Point(p)) => p, n => panic!("{n:?}") };
        // Close to straight above it goes there: the point is on the rim, and it is 92 to the level of
        // that, not the 92.09 along the side.
        let to = aim(&r, on(17.0, 95.0, 0.1));
        assert!(matches!(&to.on, On::Square(q) if q.line.as_ref() == Some(&end)) && to.at.distance(on(17.0, 95.0, 0.0)) < 1e-2, "{to:?}");
        r.next = Some(Next::Point(to));
        r.add(&sight);
        let t = r.trail(Some(&b), &HERE);
        assert_eq!(super::tests::all(&t), "Length 92 mm");
        // (The line is where it can be seen, off the narrow end, and not in the part.)
        assert!(t.legs[0].level.is_some_and(|[a, b]| a.distance(on(21.0, 3.0, 0.0)) < 1e-2 && b.distance(on(21.0, 95.0, 0.0)) < 1e-2), "{t:?}");
        r.undo();
        // Well off it, it stays on the edge; and how far apart the two are is still said.
        let to = aim(&r, on(17.0, 95.0, 1.2));
        assert!(matches!(to.on, On::Edge(_)), "{to:?}");
        r.next = Some(Next::Point(to));
        r.add(&sight);
        let said = super::tests::all(&r.trail(Some(&b), &HERE));
        assert!(said.contains("Apart 92 mm"), "{said}");
        // It is one line from point to point: with a corner only where they are well apart sideways.
        let (o, x) = (Vec3::ZERO, vec3(100.0, 0.0, 0.0));
        assert_eq!(Level::path([o, x], o, vec3(100.0, 4.0, 0.0)), [o, vec3(100.0, 4.0, 0.0)]);
        assert_eq!(Level::path([o, x], o, vec3(100.0, 40.0, 0.0)), [o, x, vec3(100.0, 40.0, 0.0)]);
        assert_eq!(Level::path([o, x], vec3(0.0, 40.0, 0.0), x), [vec3(0.0, 40.0, 0.0), o, x]);
    }

    #[test]
    fn a_point_stays_on_the_model_where_a_part_goes_into_another() {
        let b = crate::real::build("part lid material PLA {\n  plate = cylinder(d: 90, h: 30)\n}\npart spool material PLA {\n  core = cone(42, 34, h: 92) at {z: 3}\n  hollow = cut cone(38, 31, h: 71) at {z: 24.5}\n}\n", std::path::Path::new("into.weave"));
        assert_eq!(b.errors, 0, "{}", b.digest);
        let picks: Vec<PickPart> = b.parts.iter().map(|p| PickPart { core: vec![], name: p.name, reference: false, tris: p.tris.clone(), face: p.tri_face.clone() }).collect();
        let all: Vec<_> = b.parts.iter().map(|p| (p.name, lines(&p.edges, &p.edge_faces))).collect();
        let cam = Camera { target: vec3(0.0, 0.0, 50.0), dist: 400.0, ..Camera::iso() };
        let sight = Sight { solids: &Solids::new(&picks), picks: &picks, cam: &cam, size: vec2(1000.0, 800.0), offsets: &[], rotations: &[], clip: None, shown: &|_| true };
        let near = (cam.eye() * vec3(1.0, 1.0, 0.0)).normalize();
        // (How wide the cone is where it comes out of the lid.)
        let wide = 21.0 - 4.0 * 27.0 / 92.0;
        let rim = all[1].1.iter().find(|l| (l.pts[0].z - 95.0).abs() < 1e-2 && matches!(l.shape, Shape::Round { r, .. } if r > 16.5)).unwrap().clone();
        let mut r = Ruler::default();
        let seam = near * wide + Vec3::Z * 30.0;
        let aim = |r: &Ruler, v: Vec3| match r.near(&all, &sight, cam.project(v, sight.size).unwrap() + vec2(1.0, 2.0)) { Some(Next::Point(p)) => p, n => panic!("{n:?}") };
        // Where the one comes out of the other there is a line to be on, of neither.
        let on = aim(&r, seam);
        assert!(on.on == On::Seam(Vec3::Z) && on.at.distance(seam) < 1.0 && (on.at.z - 30.0).abs() < 1e-3, "{on:?}");
        // From the far rim: that line, straight up from it; not the place in the cone under the rim.
        r.change(|path| path.points.push(Point { part: "spool", at: near * 17.0 + Vec3::Z * 95.0, on: On::Edge(rim) }));
        let to = aim(&r, seam);
        assert!(matches!(to.on, On::Square(_)) && to.at.distance(seam) < 0.1, "{to:?}");
        r.next = Some(Next::Point(to));
        r.add(&sight);
        let t = r.trail(Some(&b), &HERE);
        assert_eq!(super::tests::all(&t), "Length 65 mm");
        assert!(t.legs[0].level.is_some_and(|l| l.iter().all(|v| (v.truncate().length() - wide).abs() < 0.1)), "{t:?}");
    }

    #[test]
    fn a_line_to_an_edge_or_a_face_is_square_to_it() {
        let b = plate();
        let p = b.part("plate").unwrap();
        let picks = [PickPart { core: vec![], name: "plate", reference: false, tris: p.tris.clone(), face: p.tri_face.clone() }];
        let all = lines(&p.edges, &p.edge_faces);
        let cam = Camera { target: vec3(0.0, 0.0, 2.5), ..Camera::iso() };
        let sight = Sight { solids: &Solids::new(&picks), picks: &picks, cam: &cam, size: vec2(800.0, 600.0), offsets: &[], rotations: &[], clip: None, shown: &|_| true };
        let top = p.hi.z;
        let to = |from: Vec3, at: Vec3, on: On| sight.square(from, &Point { part: "plate", at, on }, cam.project(at, sight.size).unwrap()).map(|p| p.at);
        let near = |a: Option<Vec3>, b: Vec3| a.is_some_and(|a| a.distance(b) < 1e-2);
        let front = all.iter().find(|l| l.shape == Shape::Straight && l.pts.iter().all(|v| (v.y + 10.0).abs() < 1e-3 && (v.z - top).abs() < 1e-3)).unwrap();
        let rim = all.iter().find(|l| matches!(l.shape, Shape::Round { .. }) && (l.pts[0].z - top).abs() < 1e-3).unwrap();
        // Across the plate; not past the end of an edge; to the near side of the hole; up to a face.
        assert!(near(to(vec3(-7.0, 10.0, top), vec3(-9.0, -10.0, top), On::Edge(front.clone())), vec3(-7.0, -10.0, top)));
        assert_eq!(to(vec3(-30.0, 10.0, top), vec3(-19.0, -10.0, top), On::Edge(front.clone())), None);
        assert!(near(to(vec3(-20.0, 0.0, top), vec3(7.1, -0.5, top), On::Edge(rim.clone())), vec3(7.0, 0.0, top)));
        assert!(near(to(vec3(-9.0, 1.0, top + 5.0), vec3(-8.0, 0.0, top), On::Face(Vec3::Z)), vec3(-9.0, 1.0, top)));
        // Level with it there is no way to it.
        assert_eq!(to(vec3(-9.0, 1.0, top), vec3(-8.0, 0.0, top), On::Face(Vec3::Z)), None);
    }
}
