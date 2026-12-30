//! The edges of the design under the pointer. With no tool out one is taken hold of and pulled. It
//! is between two sides, so there are two ways it can go: each has an arrow, to go that way and no
//! other. Pulled by itself it goes the way the pointer does, and that can still be the other one.

use egui::{Align2, Color32, CursorIcon, Pos2, Rect, Sense, Stroke, Ui, Vec2, vec2};
use glam::Vec3;

use super::super::measure::{self, Measurement};
use super::super::{ORANGE, traced};
use super::trace::{Number, Of, Traced, Tracer, What};
use super::{Hand, Pull, Rail, Stage, off_line};
use crate::data::ModelKind;
use crate::real::{Build, Doc};
use crate::theme::alpha;
use crate::widgets;

/// An edge between two sides, in the design.
pub struct Rim {
    pub part: &'static str,
    pub faces: [u32; 2],
    pub lines: Vec<[Vec3; 2]>,
}

/// The edges of a build, those between the same two sides as one.
pub fn rims(b: &Build) -> Vec<Rim> {
    let mut out: Vec<Rim> = vec![];
    for p in b.parts.iter().filter(|p| !p.reference && !p.bought) {
        let mut at = std::collections::HashMap::new();
        for (line, faces) in p.edges.iter().zip(&p.edge_faces) {
            let faces = [faces[0].min(faces[1]), faces[0].max(faces[1])];
            if faces[0] == faces[1] {
                continue;
            }
            let i = *at.entry(faces).or_insert_with(|| {
                out.push(Rim { part: p.name, faces, lines: vec![] });
                out.len() - 1
            });
            out[i].lines.push(*line);
        }
    }
    out
}

/// The one of `rims` nearest to `at` that is in sight, no further than `near` points, and where on it.
pub fn nearest(s: &Stage, rims: &[Rim], at: Pos2, near: f32, of: &dyn Fn(&Rim) -> bool) -> Option<(usize, Vec3)> {
    let mut found: Vec<(f32, usize, Vec3)> = vec![];
    for (i, r) in rims.iter().enumerate().filter(|(_, r)| (s.shown)(r.part) && of(r)) {
        let (q, off) = s.place(r.part);
        for l in &r.lines {
            let (Some(a), Some(b)) = (s.to(q * l[0] + off), s.to(q * l[1] + off)) else { continue };
            let ab = b - a;
            let k = if ab.length_sq() < 1e-6 { 0.0 } else { ((at - a).dot(ab) / ab.length_sq()).clamp(0.0, 1.0) };
            let d = (a + ab * k).distance(at);
            if d < near {
                found.push((d, i, q * l[0].lerp(l[1], k) + off));
            }
        }
    }
    found.sort_by(|a, b| a.0.total_cmp(&b.0));
    // (One further off that shows goes before one behind it that does not.)
    found.into_iter().take(24).find_map(|(_, i, v)| {
        let on = s.to(v)?;
        let far = s.ray(on).0.distance(v);
        s.hit(on).is_none_or(|h| h.2 > far - 0.1 - far * 2e-3).then_some((i, v))
    })
}

/// How near the pointer has to be, points, and how far it goes before it is plain which way.
const NEAR: f32 = 7.0;
const SURE: f32 = 4.0;
/// Where along its way an arrow begins and ends, and how near to it is on it.
pub(super) const ARROW: [f32; 2] = [11.0, 42.0];
pub(super) const BESIDE: f32 = 10.0;
/// How far the pointer goes along an edge before the arrows come after it.
const AFTER: f32 = 64.0;
/// How much better the other way has to fit for a pull to turn to it.
const TURN: f32 = 0.2;

/// The edge under the pointer.
struct On {
    rim: usize,
    /// Where its arrows are, and since when.
    root: Vec3,
    come: f64,
    sides: Vec<What>,
    since: f64,
}

/// One of its two sides that can be pulled: how far for one of its number, and which way.
#[derive(Clone)]
pub(super) struct Way {
    what: What,
    of: Of,
    number: Number,
    k: f64,
    way: Vec3,
    dir: Vec2,
    /// How far its arrow is to the side, where the two go nearly the same way.
    aside: Vec2,
    edges: Vec<[Vec3; 2]>,
}

impl Way {
    /// How well a pull that goes `went` on screen is one along it. (The edge of a hole is mostly
    /// taken to make that wider.)
    fn fit(&self, went: Vec2) -> f32 {
        self.dir.dot(went).abs() + if self.of == Of::Diameter { 0.25 } else { 0.0 }
    }
}

/// An edge that is held, and may yet go the other way.
pub(super) struct Fork {
    /// Where it was taken hold of, on screen and on the model.
    from: Pos2,
    root: Vec3,
    ways: Vec<Way>,
    /// The one it goes.
    is: usize,
    /// It was not taken by one of its arrows.
    free: bool,
}

impl Fork {
    /// Where what is said of it goes, from the pointer: clear of its arrows.
    pub fn beside(&self) -> (Vec2, Align2) {
        let spots = [
            (vec2(22.0, 0.0), Align2::LEFT_CENTER),
            (vec2(-22.0, 0.0), Align2::RIGHT_CENTER),
            (vec2(18.0, -24.0), Align2::LEFT_CENTER),
            (vec2(-18.0, -24.0), Align2::RIGHT_CENTER),
            (vec2(18.0, 26.0), Align2::LEFT_CENTER),
            (vec2(-18.0, 26.0), Align2::RIGHT_CENTER),
        ];
        // (By its arrow the pointer is at the tip of it, and the rest is behind that.)
        let near = |v: Vec2| self.shown().map(|w| v.normalized().dot(w.dir)).map(|d| if self.free { d } else { d.abs() }).fold(-1.0, f32::max);
        spots.into_iter().min_by(|a, b| near(a.0).total_cmp(&near(b.0))).unwrap_or(spots[0])
    }

    fn shown(&self) -> impl Iterator<Item = &Way> {
        self.ways.iter().enumerate().filter(|(i, _)| self.free || *i == self.is).map(|(_, w)| w)
    }

    /// The way that `went` is the better fit for, if that is not the one it goes.
    fn turns(&self, went: Vec2) -> Option<usize> {
        if !self.free || went.length() < 3.0 * SURE {
            return None;
        }
        let fit = |w: &Way| w.fit(went.normalized());
        let (i, w) = self.ways.iter().enumerate().max_by(|a, b| fit(a.1).total_cmp(&fit(b.1)))?;
        (i != self.is && fit(w) > fit(&self.ways[self.is]) + TURN).then_some(i)
    }

    /// Its arrows, over the model, with the side `out` of where it was.
    pub fn draw(&self, s: &Stage, p: &egui::Painter, ctx: &egui::Context, out: f32) {
        let Some(at) = s.to(self.root + self.ways[self.is].way * out) else { return };
        for (i, w) in self.ways.iter().enumerate().filter(|(i, _)| self.free || *i == self.is) {
            let k = lit(ctx, i, if i == self.is { 1.0 } else { -1.0 });
            arrow(p, at + w.aside, w.dir, 1.0, k);
        }
    }
}

#[derive(Default)]
pub struct Edges {
    rims: Option<(ModelKind, Vec<Rim>)>,
    on: Option<On>,
    /// The arrow under the pointer, and what else would go by it.
    hot: Option<usize>,
    others: Option<String>,
    /// Pressed, and not yet moved far enough.
    pressed: Option<Pos2>,
    tracers: [Tracer; 2],
    /// What is known of the sides that were pointed at, for the design as it is.
    known: (String, Vec<(What, Traced)>),
}

impl Edges {
    pub fn hovered(&self) -> bool {
        self.on.is_some()
    }

    pub fn hot_others(&self) -> Option<String> {
        self.others.clone().filter(|_| self.hot.is_some() && self.on.is_some())
    }

    fn of(&self, what: &What) -> Option<&Traced> {
        self.known.1.iter().find(|k| k.0 == *what).map(|k| &k.1)
    }
}

impl Hand {
    /// The edge under the pointer lights up, and is pulled.
    pub(super) fn edges(&mut self, ui: &mut Ui, s: &Stage, doc: &mut Doc, free: bool) {
        let ctx = ui.ctx().clone();
        let id = self.id("edge");
        if self.pull.is_some() || self.shift.is_some() || self.typing.is_some() || !free || !doc.shows_text() || doc.holding() {
            (self.edge.on, self.edge.pressed) = (None, None);
            return;
        }
        let Some(b) = s.real else { return };
        if self.edge.rims.as_ref().is_none_or(|r| r.0 != s.kind) {
            (self.edge.rims, self.edge.on) = (Some((s.kind, rims(b))), None);
        }
        if self.edge.known.0 != doc.text {
            self.edge.known = (doc.text.clone(), vec![]);
        }
        // (With several parts it is the open one's: another is only clicked.)
        let one = b.parts.iter().filter(|p| !p.reference).count() == 1;
        let pointer = ui.input(|i| i.pointer.latest_pos());
        let down = ui.input(|i| i.pointer.any_down());
        if down && self.edge.pressed.is_none() && s.resp.is_pointer_button_down_on() {
            // (It is the view that is turned.)
            self.edge.on = None;
        }
        if !down {
            // (The edge has a place of its own over the view, which then is not pointed at.)
            let over = s.resp.hovered() || self.edge.on.is_some() && ctx.read_response(id).is_some_and(|r| r.hovered());
            let clear = |p: &Pos2| !self.tags.iter().any(|t| t.r.expand(4.0).contains(*p) || t.ends.iter().any(|e| e.distance(*p) < 11.0));
            // (An arrow goes before whatever it is over.)
            let was = self.edge.on.as_ref().and_then(|on| Some((s.to(on.root)?, self.ways(s, on))));
            let by = |i: usize| was.as_ref().zip(pointer).map_or(f32::MAX, |((at, ways), p)| ways.get(i).map_or(f32::MAX, |w| off_line(p, [ARROW[0], ARROW[1] + 5.0].map(|a| *at + w.aside + w.dir * a))));
            self.edge.hot = [0, 1].into_iter().filter(|i| over && by(*i) < BESIDE).min_by(|a, b| by(*a).total_cmp(&by(*b)));
            let found = pointer.filter(|p| over && s.ws.contains(*p) && clear(p)).and_then(|p| {
                let rims = &self.edge.rims.as_ref()?.1;
                nearest(s, rims, p, NEAR, &|r| one || s.at.part == Some(r.part))
            });
            // (And on the way to one it stays.)
            let near = over && was.as_ref().zip(pointer).is_some_and(|((at, _), p)| at.distance(p) < ARROW[1]);
            let stays = self.edge.hot.is_some() || found.is_none() && near;
            self.edge.on = if stays { self.edge.on.take() } else { found.map(|(rim, at)| match self.edge.on.take() {
                Some(o) if o.rim == rim => {
                    let far = s.to(at).zip(s.to(o.root)).is_none_or(|(a, b)| a.distance(b) > AFTER);
                    let (root, come) = if far { (at, s.now) } else { (o.root, o.come) };
                    On { root, come, ..o }
                }
                _ => {
                    let r = &self.edge.rims.as_ref().unwrap_or_else(|| unreachable!()).1[rim];
                    let faces = b.part(r.part).map(|p| &p.faces);
                    let sides = r.faces.iter().filter_map(|f| {
                        let f = faces?.get(*f as usize)?;
                        Some(What { part: r.part, feature: f.feature.clone(), face: Some((f.role.clone(), f.instance)) })
                    });
                    let mut sides: Vec<What> = sides.collect();
                    // (Of what is selected it is that that is pulled: a hole gets wider, and what it
                    // is in no thicker. What the part begins with is all round everything else.)
                    let first = b.part(r.part).and_then(|p| p.features.first()).map(|f| &f.name);
                    let own = s.at.feature.as_ref().filter(|f| Some(*f) != first);
                    if own.is_some_and(|f| sides.iter().any(|w| w.feature == *f)) {
                        sides.retain(|w| Some(&w.feature) == own);
                    }
                    On { rim, root: at, come: s.now, sides, since: s.now }
                }
            }) };
        }
        // Which numbers go with its sides. (Not for every edge the pointer only goes over.)
        if let Some(on) = &self.edge.on {
            if s.now - on.since < 0.05 {
                ctx.request_repaint();
            } else {
                let folder = doc.path.parent().map(std::path::Path::to_path_buf);
                for (i, what) in on.sides.iter().enumerate().take(2) {
                    if self.edge.of(what).is_some_and(|k| k.done) {
                        continue;
                    }
                    let got = self.edge.tracers[i].ask(&ctx, &doc.text, folder.clone(), Some(what.clone())).clone();
                    self.edge.known.1.retain(|k| k.0 != *what);
                    self.edge.known.1.push((what.clone(), got));
                }
            }
        }
        let (ways, done) = match &self.edge.on {
            Some(on) => (self.ways(s, on), on.sides.iter().all(|w| self.edge.of(w).is_some_and(|k| k.done))),
            None => (vec![], true),
        };
        // (Where nothing can be pulled it is not made to look so.)
        let can = self.edge.on.is_some() && (!ways.is_empty() || !done);
        let k = widgets::tween(&ctx, id.with("k"), if can && !ways.is_empty() { 1.0 } else { 0.0 }, 0.12, widgets::ease);
        let Some(on) = self.edge.on.as_ref().filter(|_| can) else {
            self.edge.pressed = None;
            return;
        };
        let r = &self.edge.rims.as_ref().unwrap_or_else(|| unreachable!()).1[on.rim];
        let (q, off) = s.place(r.part);
        let lines: Vec<[Vec3; 2]> = r.lines.iter().map(|l| l.map(|v| q * v + off)).collect();
        let p = s.painter(ui);
        for run in traced::runs(&lines) {
            let on: Vec<Pos2> = run.iter().filter_map(|v| s.to(*v)).collect();
            p.line(on.clone(), Stroke::new(7.0, alpha(ORANGE, 0.22 * k)));
            p.line(on, Stroke::new(2.5, alpha(ORANGE, k)));
        }
        // Its arrows: the one the pointer is on comes forward, and the other stands back.
        let hot = self.edge.hot.filter(|i| *i < ways.len());
        self.aim = hot.and_then(|i| ways[i].what.of(s.real?));
        self.edge.others = hot.and_then(|i| ways[i].number.others.clone());
        if let Some(root) = s.to(on.root) {
            let come = k * widgets::play(&ctx, on.come, 0.0, 0.2, widgets::ease);
            for (i, w) in ways.iter().enumerate() {
                let lit = lit(&ctx, i, hot.map_or(0.0, |h| if h == i { 1.0 } else { -1.0 }));
                arrow(&p, root + w.aside, w.dir, come, lit);
            }
        }
        let Some(at) = pointer else { return };
        // (On the way to an arrow there is nothing to take hold of.)
        let holds = hot.is_some() || self.edge.pressed.is_some() || lines.iter().any(|l| s.to(l[0]).zip(s.to(l[1])).is_some_and(|(a, b)| off_line(at, [a, b]) < NEAR));
        if !holds {
            return;
        }
        // (A click goes through to the side that is under it.)
        let resp = ui.interact(Rect::from_center_size(at, vec2(36.0, 36.0)), id, Sense::drag());
        let icon = match (hot, ways.as_slice()) {
            (Some(i), _) => across(ways[i].dir),
            (_, []) => CursorIcon::Default,
            (_, [w]) => across(w.dir),
            _ => CursorIcon::Grab,
        };
        let resp = resp.on_hover_cursor(icon);
        if resp.hovered() {
            self.over = Some(ctx.cumulative_pass_nr());
        }
        if resp.drag_started_by(egui::PointerButton::Primary) {
            self.edge.pressed = Some(at);
        }
        let Some(from) = self.edge.pressed else { return };
        if !ui.input(|i| i.pointer.primary_down()) {
            self.edge.pressed = None;
            return;
        }
        let went = at - from;
        if went.length() < SURE || ways.is_empty() {
            return;
        }
        let went = went.normalized();
        let fit = |i: &usize| ways[*i].fit(went);
        let Some(is) = hot.or_else(|| (0..ways.len()).max_by(|a, b| fit(a).total_cmp(&fit(b)))) else { return };
        let fork = Fork { from, root: on.root, ways, is, free: hot.is_none() };
        (self.edge.pressed, self.edge.on, self.edge.hot) = (None, None, None);
        self.begin(s, doc, fork.pull(), from);
        ctx.request_repaint();
    }

    /// An edge that is held goes the other way, where that is where the pointer goes.
    pub(super) fn turned(&mut self, s: &Stage, doc: &mut Doc, pointer: Option<Pos2>) {
        let Some(p) = &mut self.pull else { return };
        let Some((f, to)) = p.fork.as_ref().zip(pointer).and_then(|(f, at)| Some((f, f.turns(at - f.from)?))) else { return };
        let from = f.from;
        let Some(grip) = Rail::Way { from: f.root, way: f.ways[to].way }.reach(s, from) else { return };
        let Some(fork) = p.fork.take() else { return };
        let (text, before) = (std::mem::take(&mut p.text), p.before.take());
        doc.hold(text.clone(), s.now);
        *p = Pull { text, before, grip, ..Fork { is: to, ..fork }.pull() };
        // (Of the other side nothing is known until that is as it was.)
        self.ahead = None;
    }

    /// The ways the edge under the pointer can go.
    fn ways(&self, s: &Stage, on: &On) -> Vec<Way> {
        let mut out: Vec<Way> = vec![];
        for what in &on.sides {
            let Some((known, (role, nth))) = self.edge.of(what).zip(what.face.as_ref()) else { continue };
            let face = s.real.and_then(|b| b.part(what.part)).and_then(|p| p.faces.iter().position(|f| f.feature == what.feature && f.role == *role && f.instance == *nth));
            let Some(face) = face else { continue };
            let m: Measurement = measure::measure(s.picks, s.real, (what.part, face as u32), s.rotations, &[]);
            let Some(f) = &m.face else { continue };
            let apart = s.place(what.part).1;
            let (of, k, way) = match (f.normal, f.axis) {
                (Some(n), _) => (Of::Out, 1.0, n),
                (None, Some((c, d))) if !f.arc && f.surface == "Cylinder" => {
                    let r = on.root - apart - c;
                    (Of::Diameter, 0.5, (r - d * r.dot(d)).normalize_or_zero())
                }
                _ => continue,
            };
            let Some(number) = known.of(of).cloned() else { continue };
            // (What goes towards the eye goes nowhere on screen.)
            if way == Vec3::ZERO || (on.root - s.cam.eye()).normalize_or_zero().dot(way).abs() > 0.96 {
                continue;
            }
            let (Some(a), Some(b)) = (s.to(on.root), s.to(on.root + way * (s.cam.dist * 0.01))) else { continue };
            let edges = f.outline.iter().map(|e| e.map(|v| v + apart)).collect();
            out.push(Way { what: what.clone(), of, k: number.k * k, number, way, dir: (b - a).normalized(), aside: Vec2::ZERO, edges });
        }
        if let [a, b] = out.as_mut_slice() {
            (a.aside, b.aside) = apart(a.dir, b.dir);
        }
        out
    }
}

impl Fork {
    /// The side it goes with, to be pulled.
    fn pull(self) -> Pull {
        let w = self.ways[self.is].clone();
        let rail = Rail::Way { from: self.root, way: w.way };
        let slid = if w.of == Of::Out { w.number.mid } else { 0.0 };
        Pull { fork: Some(self), slid, ..Pull::new(w.what, w.of, w.number, w.k, rail, w.edges) }
    }
}

/// How far two arrows go to the side, for neither to be on the other.
fn apart(a: Vec2, b: Vec2) -> (Vec2, Vec2) {
    let near = ((a.dot(b) - 0.7) / 0.3).clamp(0.0, 1.0);
    let mid = (a + b).normalized();
    let side = vec2(-mid.y, mid.x) * 15.0 * near;
    if side.dot(a) >= side.dot(b) { (side, -side) } else { (-side, side) }
}

/// How much the arrow `i` is forward (to 1) or back (to -1), on its way to `to`.
fn lit(ctx: &egui::Context, i: usize, to: f32) -> f32 {
    widgets::tween(ctx, egui::Id::NULL.with(("hand-arrow", i)), to, 0.14, widgets::css_ease)
}

/// An arrow from an edge at `at`, along `dir`: `k` of it there, and `lit` forward or back.
pub(super) fn arrow(p: &egui::Painter, at: Pos2, dir: Vec2, k: f32, lit: f32) {
    if k <= 0.0 {
        return;
    }
    let (on, back) = (lit.max(0.0), (-lit).max(0.0));
    let big = 1.0 + 0.16 * on;
    let n = vec2(-dir.y, dir.x);
    let from = at + dir * ARROW[0];
    let tip = from + dir * (ARROW[1] - ARROW[0]) * k * big;
    let neck = tip - dir * 12.0 * big;
    let head = |by: f32| vec![tip + dir * by * 1.5, neck + n * (7.0 * big + by * 1.3) - dir * by, neck - n * (7.0 * big + by * 1.3) - dir * by];
    let show = k * (1.0 - 0.68 * back);
    let bar = |w: f32, c: Color32| {
        p.line_segment([from, neck + dir], Stroke::new(w, c));
        p.circle_filled(from, w / 2.0, c);
    };
    if on > 0.0 {
        p.line_segment([from, tip], Stroke::new(24.0 * on, alpha(ORANGE, 0.16 * on * k)));
    }
    // (White round it, to be seen on whatever it is over.)
    let white = alpha(Color32::WHITE, show);
    bar(4.0 * big + 3.4, white);
    p.add(egui::Shape::convex_polygon(head(1.8), white, Stroke::NONE));
    let ink = alpha(ORANGE, show);
    bar(4.0 * big, ink);
    p.add(egui::Shape::convex_polygon(head(0.0), ink, Stroke::NONE));
}

/// The pointer for what goes along `d`.
pub fn across(d: Vec2) -> CursorIcon {
    let turn = d.y.atan2(d.x).to_degrees().rem_euclid(180.0);
    match turn {
        22.5..67.5 => CursorIcon::ResizeNwSe,
        67.5..112.5 => CursorIcon::ResizeVertical,
        112.5..157.5 => CursorIcon::ResizeNeSw,
        _ => CursorIcon::ResizeHorizontal,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pointer_shows_the_way_an_edge_goes() {
        assert_eq!(across(vec2(1.0, 0.1)), CursorIcon::ResizeHorizontal);
        assert_eq!(across(vec2(-1.0, 0.1)), CursorIcon::ResizeHorizontal);
        assert_eq!(across(vec2(0.0, -1.0)), CursorIcon::ResizeVertical);
        assert_eq!(across(vec2(1.0, 1.0)), CursorIcon::ResizeNwSe);
        assert_eq!(across(vec2(1.0, -1.0)), CursorIcon::ResizeNeSw);
    }

    #[test]
    fn two_arrows_that_go_the_same_way_are_side_by_side() {
        let (a, b) = apart(vec2(0.0, -1.0), vec2(1.0, 0.0));
        assert_eq!((a.length(), b.length()), (0.0, 0.0));
        let (l, r) = (vec2(-0.1, -1.0).normalized(), vec2(0.1, -1.0).normalized());
        let (a, b) = apart(l, r);
        assert!(a.x < -10.0 && b.x > 10.0, "{a:?} {b:?}");
    }

    #[test]
    fn each_edge_of_a_box_is_there_once() {
        let b = crate::real::sketch("part a material PLA {\n  b = box(20, 10, h: 5)\n}\n", None);
        let r = rims(&b);
        assert_eq!(r.len(), 12);
        assert!(r.iter().all(|r| r.faces[0] < r.faces[1] && !r.lines.is_empty()));
    }
}
