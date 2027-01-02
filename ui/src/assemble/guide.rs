//! Build: the design going together step by step. Each step shows what is already there and its own
//! parts sliding in from where they come from; what is glued comes back out again, to show where the
//! glue goes. The steps are listed at the left, what is built by itself first in a box of its own;
//! what to do in the one shown is on a card under it.

use std::collections::HashMap;
use std::sync::Arc;

use egui::{Align2, Color32, CursorIcon, Galley, Rect, Sense, Shape, Stroke, Ui, Vec2, pos2, vec2};
use glam::Vec3;
use ploceus_eval::guide::Stage;

use super::plan::{self, Lot, Plan, Way, kit_name};
use super::{Ask, AssembleState, Cx, EDGE, GAP, WHOLE, cover, free, look, marks, pressable, row};
use crate::icons;
use crate::model_view::{GLIDE, glide_at};
use crate::theme::{Theme, alpha, hex, sans};
use crate::viewer::{Camera, FieldSurface, RenderOpts, Target, View, thumb_rect};
use crate::widgets::{self, Pill, cr, galley, galley_elide, put};

/// The list of steps.
const LIST: f32 = 262.0;
/// The card of the step.
const CARD: f32 = 640.0;
/// With less room than this the list is opened from the card.
const ROOMY: f32 = 760.0;

pub struct GuideState {
    /// The step shown, and its name, to find it by in the next build.
    step: usize,
    label: String,
    /// Past the last one: all together.
    done: bool,
    /// When its parts started going in.
    since: Option<f64>,
    /// How far in they are, held there by hand.
    held: Option<f32>,
    view: View,
    /// Turned by hand: it stays so until it is time to look from elsewhere.
    mine: bool,
    /// Where the view was when what it shows changed at once, and since when.
    jump: Option<Jump>,
    /// The move shown last.
    beat: usize,
    /// The points of each part furthest out as seen from each side.
    outlines: Outlines,
    /// The list is to show the step that is on.
    follow: bool,
    thumbs: HashMap<(usize, Option<Color32>), (Target, Vec2)>,
    /// The marks where glue goes in a step, as they are drawn.
    marks: Option<(usize, Vec<(&'static str, FieldSurface)>)>,
    /// The list is to open from the card, for screenshots.
    menu: bool,
}

type Outlines = HashMap<(&'static str, [u32; 3]), Vec<Vec3>>;

#[derive(Clone, Copy)]
struct Jump {
    at: f64,
    from: Camera,
    /// It is over when the view would have turned for the move it is in, not after a set time.
    with_turn: bool,
}

impl Default for GuideState {
    fn default() -> Self {
        Self {
            step: 0,
            label: String::new(),
            done: false,
            since: None,
            held: None,
            view: View::aimed(true),
            mine: false,
            jump: None,
            beat: 0,
            outlines: HashMap::new(),
            follow: true,
            thumbs: HashMap::new(),
            marks: None,
            menu: false,
        }
    }
}

impl GuideState {
    /// The design was built again: the same step, if it still has it.
    pub fn rebuilt(&mut self, plan: &Plan) {
        let s = &plan.guide.stages;
        if s.get(self.step).is_none_or(|s| s.label != self.label) {
            self.step = s.iter().position(|s| s.label == self.label).unwrap_or(self.step.min(s.len().saturating_sub(1)));
            self.follow = true;
        }
        self.outlines.clear();
        self.marks = None;
    }

    /// There is more to see now than when it was framed.
    pub fn reframe(&mut self) {
        self.outlines.clear();
    }

    /// The view goes from where it is to where it should be.
    fn leap(&mut self, now: f64, with_turn: bool) {
        self.mine = false;
        self.view.stop_tween();
        self.jump = Some(Jump { at: now, from: self.view.cam, with_turn });
    }

    /// Pictures of the steps are to be drawn again.
    pub fn redraw(&mut self, rs: &egui_wgpu::RenderState) {
        for (_, (t, _)) in self.thumbs.drain() {
            free(rs, &t);
        }
    }

    pub(super) fn restart(&mut self) {
        (self.step, self.done, self.since, self.held) = (0, false, None, None);
        (self.mine, self.beat, self.follow) = (false, 0, true);
    }

    pub(super) fn run(&mut self, stages: &[Stage], now: f64) {
        // (Before it is drawn as over, so that it plays right on.)
        if let (false, None, Some(since), Some(s)) = (self.done, self.held, self.since, stages.get(self.step))
            && (now - since) as f32 >= length(s)
        {
            next(self, stages.len(), now);
        }
    }

    fn go(&mut self, step: usize, now: f64) {
        self.step = step;
        self.done = false;
        self.held = None;
        self.since = Some(now);
        self.follow = true;
        self.leap(now, true);
    }

    /// `assembly:step=6`, `:finish`, `:at=6.2` (part of the way through the sixth), `:play=6`,
    /// `:steps` (the list, in a narrow window).
    pub fn act(&mut self, a: &str, b: &str, now: f64) {
        match a {
            "step" => self.go(b.parse::<usize>().unwrap_or(1).max(1) - 1, now - 100.0),
            "play" => self.go(b.parse::<usize>().unwrap_or(1).max(1) - 1, now),
            "at" => {
                let x: f32 = b.parse().unwrap_or(1.0);
                self.go(x as usize - 1, now - 100.0);
                self.held = Some(x.fract());
            }
            "finish" => {
                self.since = Some(now - 100.0);
                self.done = true;
            }
            "steps" => self.menu = true,
            _ => {}
        }
    }
}

/// A move of a step, in seconds from the step's start: the view turns to where it is seen from,
/// then what it puts in goes in.
#[derive(Clone, Copy, Debug)]
struct Beat {
    start: f32,
    turned: f32,
    end: f32,
}

/// The view turning, or only making room for what is next, and a part going in.
const TURN: f32 = 0.6;
const ROOM: f32 = 0.38;
const GO_IN: f32 = 0.95;

fn beats(s: &Stage) -> Vec<Beat> {
    let mut at = 0.0;
    (0..s.views.len().max(1))
        .map(|k| {
            // (The first always: it comes from another step, or from the end of this one.)
            let turns = k == 0 || s.views[k] != s.views[k - 1];
            let start = at;
            let turned = start + if turns { TURN } else { ROOM };
            // (What a step starts with is there from its start.)
            at = turned + if k == 0 && s.before.is_empty() { 0.3 } else { GO_IN };
            Beat { start, turned, end: at }
        })
        .collect()
}

/// Once all is in, how long it is seen so, and how long what is glued takes to come back out.
const STAY: f32 = 0.5;
const COME_OUT: f32 = 0.8;

/// How long a step takes.
fn length(s: &Stage) -> f32 {
    beats(s).last().map_or(1.0, |b| b.end) + if s.glued.is_empty() { 0.0 } else { STAY + COME_OUT }
}

/// How far what is glued is back out, `q` through the step.
fn out_again(s: &Stage, q: f32) -> f32 {
    if s.glued.is_empty() { 0.0 } else { widgets::cubic_in_out(((q - 1.0) * length(s) / COME_OUT + 1.0).clamp(0.0, 1.0)) }
}

/// What comes back out to show the glue: the glued parts, and all that goes in after the first of them.
fn comes_out(s: &Stage) -> Vec<bool> {
    let from = s.pieces.iter().filter(|p| marks::stuck_on(s, p.item)).map(|p| p.turn).min().unwrap_or(usize::MAX);
    s.pieces.iter().map(|p| p.turn > from || p.turn == from && (from > 0 || marks::stuck_on(s, p.item))).collect()
}

/// The move a step is in, `t` seconds in.
fn beat_at(b: &[Beat], t: f32) -> usize {
    // (Just as one ends it is still that one, all in place.)
    b.iter().position(|b| t < b.end + 1e-3).unwrap_or(b.len() - 1)
}

fn v3(v: ploceus_geom::Vec3) -> Vec3 {
    glam::vec3(v.x as f32, v.y as f32, v.z as f32)
}

/// What is there in a step: its own parts, and those before them.
fn there(cx: &Cx, i: usize) -> Vec<&'static str> {
    let s = &cx.s.plan.guide.stages[i];
    s.before.iter().copied().chain(s.pieces.iter().map(|p| p.item)).map(|it| kit_name(&cx.s.plan, it)).collect()
}

/// All but these, and what they go on: the table is there, faint, once the clamp's jaw is.
fn hidden(cx: &Cx, seen: &[&'static str]) -> Vec<&'static str> {
    let parts = &cx.s.kit.build.parts;
    let near = |p: &crate::real::Part| parts.iter().any(|q| seen.contains(&q.name) && p.lo.cmple(q.hi + 1.0).all() && q.lo.cmple(p.hi + 1.0).all());
    parts.iter().filter(|p| !seen.contains(&p.name) && !(p.reference && near(p))).map(|p| p.name).collect()
}

fn tints(cx: &Cx) -> Vec<(&'static str, Color32, f32)> {
    cx.one.map(|c| cx.s.kit.made.iter().map(|n| (*n, c, 1.0)).collect()).unwrap_or_default()
}

/// The points to frame these parts by, seen from `dir`.
fn points(cx: &Cx, names: &[&'static str], dir: Vec3) -> Vec<Vec3> {
    names.iter().filter_map(|n| cx.s.kit.build.part(n)).flat_map(|p| plan::extremes(p, dir)).collect()
}

/// Where each part of a step sets out, from its place: just clear of what is there in its way.
/// Those that go in together the same way go as one, and what a step starts with is in its place.
fn ways_in(cx: &Cx, i: usize) -> Vec<(&'static str, usize, Vec3)> {
    let s = &cx.s.plan.guide.stages[i];
    let part = |it| cx.s.kit.build.part(kit_name(&cx.s.plan, it));
    let (lo, hi) = there(cx, i).iter().filter_map(|n| cx.s.kit.build.part(n)).fold((Vec3::MAX, Vec3::MIN), |(lo, hi), p| (lo.min(p.lo), hi.max(p.hi)));
    let across = (hi - lo).length();
    let far: Vec<f32> = s
        .pieces
        .iter()
        .map(|p| {
            let (Some(own), from) = (part(p.item), v3(p.from)) else { return 0.0 };
            let along = |lo: Vec3, hi: Vec3| ((lo + hi) / 2.0).dot(from) + ((hi - lo) / 2.0).dot(from.abs());
            // (Those beside its way are not in it.)
            let in_way = |o: &crate::real::Part| (0..3).all(|k| from[k].abs() > 0.3 || own.lo[k] < o.hi[k] - 0.05 && o.lo[k] < own.hi[k] - 0.05);
            let before = s.before.iter().copied().chain(s.pieces.iter().filter(|x| x.turn < p.turn).map(|x| x.item));
            let clear = before.filter_map(part).filter(|o| in_way(o)).map(|o| along(o.lo, o.hi)).fold(f32::MIN, f32::max);
            let back = along(own.lo, own.hi) - (own.hi - own.lo).dot(from.abs());
            (clear - back + across * 0.05).clamp(across * 0.16, across)
        })
        .collect();
    s.pieces
        .iter()
        .map(|p| {
            let with = s.pieces.iter().zip(&far).filter(|(x, _)| x.turn == p.turn && x.from.dot(p.from) > 0.99).map(|x| *x.1).fold(0.0, f32::max);
            let name = kit_name(&cx.s.plan, p.item);
            let start = p.turn == 0 && s.before.is_empty();
            // (Stuck on from the start, it comes out straight off the face it is on.)
            let off = cx.s.plan.marks[i].iter().find(|m| m.part == name).map_or(Vec3::ZERO, |m| m.out * across * 0.3);
            (name, p.turn, if start { off } else { v3(p.from) * with })
        })
        .collect()
}

/// The outline of all that is in its place after move `k` of step `i`, as it is seen from `dir`.
fn outline(cx: &Cx, known: &mut Outlines, i: usize, k: usize, dir: Vec3) -> Vec<Vec3> {
    let s = &cx.s.plan.guide.stages[i];
    let mut out = vec![];
    // (What comes back out at its end is to be seen there.)
    if k + 1 >= s.views.len() && !s.glued.is_empty() {
        for ((name, _, way), _) in ways_in(cx, i).into_iter().zip(comes_out(s)).filter(|x| x.1) {
            out.extend(points(cx, &[name], dir).iter().map(|p| *p + way));
        }
    }
    for it in s.before.iter().copied().chain(s.pieces.iter().filter(|p| p.turn <= k).map(|p| p.item)) {
        let name = kit_name(&cx.s.plan, it);
        if let Some(p) = cx.s.kit.build.part(name) {
            out.extend(known.entry((name, dir.to_array().map(f32::to_bits))).or_insert_with(|| plan::extremes(p, dir)).iter());
        }
    }
    out
}

/// The view of a step `q` through: from the side its move is seen from, with all that is
/// in place at the move's end in the middle of `mid`, and as large as it fits. So it keeps still
/// while parts go in, and goes closer or further only between moves. `turning`: on its way there from the view
/// before, as the move starts.
fn on_rails(cx: &Cx, known: &mut Outlines, i: usize, q: f32, turning: bool, size: Vec2, mid: Rect) -> Camera {
    let stages = &cx.s.plan.guide.stages;
    let mut at = |i: usize, k: usize| {
        let mut cam = stages[i].views.get(k).map_or_else(Camera::iso, |v| Camera::from_dir(v3(*v)));
        let pts = outline(cx, known, i, k, cam.dir());
        cam.frame(&pts, size, mid);
        cam
    };
    let b = beats(&stages[i]);
    let t = q * length(&stages[i]);
    let k = beat_at(&b, t);
    let to = at(i, k);
    if !turning || t >= b[k].turned || (i, k) == (0, 0) {
        return to;
    }
    let from = if k > 0 { at(i, k - 1) } else { at(i - 1, stages[i - 1].views.len().max(1) - 1) };
    glide(&from, &to, (t - b[k].start) / (b[k].turned - b[k].start))
}

fn glide(from: &Camera, to: &Camera, k: f32) -> Camera {
    let mut c = glide_at(from, to, k);
    c.shift = from.shift + (to.shift - from.shift) * widgets::smoothstep(k);
    c
}

/// `active`: nothing is open over it, so that keys are for it.
pub(super) fn show(ui: &mut Ui, cx: &mut Cx, st: &mut AssembleState, ws: Rect, edges: bool, active: bool, asks: &mut Vec<Ask>) {
    let t = cx.t.clone();
    let stages = &cx.s.plan.guide.stages;
    let n = stages.len();
    let g = &mut st.guide;
    let now = widgets::now(ui);
    g.step = g.step.min(n - 1);
    if g.since.is_none() {
        // (Opened for the first time.)
        g.go(g.step, now);
        g.jump = None;
    }
    g.label.clone_from(&stages[g.step].label);

    // ---- where everything goes
    let roomy = ws.width() >= ROOMY;
    let top = ws.top() + EDGE + widgets::SWITCH + GAP;
    let list = Rect::from_min_max(pos2(ws.left() + EDGE, top), pos2(ws.left() + EDGE + LIST, ws.bottom() - EDGE));
    let free = if roomy { ws.with_min_x(list.right()) } else { ws };
    let w = CARD.min(free.width() - 2.0 * EDGE);
    let card = Card::lay(ui, cx, g, w, (ws.height() * 0.5).max(120.0));
    let at = Rect::from_min_size(pos2(free.center().x - w / 2.0, ws.bottom() - EDGE - card.h), vec2(w, card.h));

    // ---- how far through the step is
    let s = &stages[g.step];
    let beats = beats(s);
    let q = match (g.done, g.held) {
        (true, _) => 1.0,
        (_, Some(h)) => h,
        _ => widgets::play(ui.ctx(), g.since.unwrap_or(now), 0.0, length(s), widgets::linear),
    };
    let secs = q * length(s);

    // ---- the view, in the middle of what is free over the card
    let names = if g.done { cx.s.kit.build.parts.iter().map(|p| p.name).collect() } else { there(cx, g.step) };
    let free_r = Rect::from_min_max(pos2(free.left(), if roomy { ws.top() } else { top - GAP }), pos2(free.right(), at.top()));
    let mid = free_r.shrink2(vec2((free_r.width() * 0.13).min(110.0), (free_r.height() * 0.1).min(44.0))).translate(-ws.min.to_vec2());
    let resp = ui.interact(ws, ui.scope_id().with("guide-view"), Sense::click_and_drag());
    if resp.dragged() || resp.hovered() && ui.input(crate::viewer::gesturing) {
        g.mine = true;
        g.jump = None;
    }
    let beat = beat_at(&beats, secs);
    let playing = !g.done && g.held.is_none();
    if g.mine && playing && beat != g.beat && s.views.get(beat) != s.views.get(g.beat) {
        g.leap(now, true);
    }
    g.beat = beat;
    if !g.mine {
        let jump = g.jump.map(|j| {
            let k = if j.with_turn && playing {
                (secs - beats[beat].start) / (beats[beat].turned - beats[beat].start)
            } else {
                widgets::play(ui.ctx(), j.at, 0.0, GLIDE, widgets::linear)
            };
            (j, k)
        });
        let turning = !jump.is_some_and(|(j, _)| j.with_turn && playing);
        let to = if g.done {
            // (All together, from the usual corner.)
            let mut cam = Camera::iso();
            cam.frame(&points(cx, &names, cam.dir()), ws.size(), mid);
            cam
        } else {
            on_rails(cx, &mut g.outlines, g.step, q, turning, ws.size(), mid)
        };
        g.view.cam = match jump {
            Some((j, k)) if k < 1.0 => glide(&j.from, &to, k.max(0.0)),
            _ => {
                g.jump = None;
                to
            }
        };
    }
    if resp.hovered() || resp.dragged() {
        ui.ctx().set_cursor_icon(if resp.dragged() { CursorIcon::Grabbing } else { CursorIcon::Grab });
    }
    let mut o = RenderOpts { background: Some(t.viewer), dark: t.dark, edges, hidden: hidden(cx, &names), tints: tints(cx), ..Default::default() };
    let back = if g.done { 0.0 } else { out_again(s, q) };
    if !g.done && (q < 1.0 || back > 0.0) {
        for ((name, turn, way), out) in ways_in(cx, g.step).into_iter().zip(comes_out(s)) {
            let start = turn == 0 && s.before.is_empty();
            let k = if start { 1.0 } else { beats.get(turn).map_or(1.0, |b| ((secs - b.turned) / (b.end - b.turned)).clamp(0.0, 1.0)) };
            let off = if k < 1.0 { 1.0 - widgets::cubic_in_out(k) } else if out { back } else { 0.0 };
            if way == Vec3::ZERO || off == 0.0 {
                continue;
            }
            o.offsets.push((name, way * off));
            if k <= 0.0 {
                o.hidden.push(name);
            } else if k < 0.25 {
                o.opacity.push((name, k * 4.0));
            }
        }
    }
    let moved = o.offsets.clone();
    if back > 0.0 {
        o.bought = glue_marks(cx, g);
    }
    let kind = cx.s.kit.kind;
    g.view.show(ui, cx.renderer, &cx.rs, ws, &resp, kind, cx.s.theme, o);
    if back > 0.0 {
        // From each marked face to the part that goes on it.
        let p = ui.painter().with_clip_rect(ws);
        let off = |n: &str| moved.iter().find(|m| m.0 == n).map_or(Vec3::ZERO, |m| m.1);
        for m in &cx.s.plan.marks[g.step] {
            let on = |v: Vec3| g.view.cam.project(v, ws.size()).map(|p| p + ws.min.to_vec2());
            // (It may be in a hole, or behind a wall: it shows through what is over it.)
            let mut mesh = egui::Mesh::default();
            for (tri, dark) in marks::stripes(m) {
                if let [Some(a), Some(b), Some(c)] = tri.map(|v| on(v + off(m.on))) {
                    let (i, c3) = (mesh.vertices.len() as u32, alpha(hex(if dark { 0xe0982c } else { 0xf8dfae }), 0.6 * back));
                    [a, b, c].into_iter().for_each(|p| mesh.colored_vertex(p, c3));
                    mesh.add_triangle(i, i + 1, i + 2);
                }
            }
            p.add(Shape::mesh(mesh));
            if let (Some(a), Some(b)) = (on(m.mid + off(m.on)), on(m.mid + off(m.part)))
                && a.distance(b) > 6.0
            {
                p.add(Shape::Vec(Shape::dashed_line(&[a, b], Stroke::new(1.6, alpha(if t.dark { t.warn } else { hex(0xa8701a) }, back)), 6.0, 4.5)));
            }
        }
    }

    // ---- over it
    if free.width() > 620.0 && !g.done {
        built(ui, cx, g, pos2(ws.right() - EDGE, ws.top() + EDGE), at.top() - GAP, now);
    }
    let mut to = None;
    if roomy {
        let tall = list_height(cx).min(list.height());
        let r = list.with_max_y(list.top() + tall);
        widgets::card_blur(ui.painter(), r, 18.0, t.raised, Some(t.line), &t.shadow_sm(), 12.0);
        cover(ui, r, "steps");
        let mut c = widgets::child(ui, r.shrink2(vec2(1.0, 1.0)), "steps");
        to = steps(&mut c, cx, g, r.shrink(1.0));
    }
    card.show(ui, cx, g, at, !roomy, now, asks);
    if let Some(i) = to {
        g.go(i, now);
    }
    if active && ui.ctx().memory(|m| m.focused().is_none()) {
        let key = |k| ui.input(|i| i.key_pressed(k) && i.modifiers.is_none());
        if key(egui::Key::ArrowRight) {
            next(g, n, now);
        } else if key(egui::Key::ArrowLeft) {
            go_back(g, now);
        }
    }
}

/// The patches where glue goes in the step that is on.
fn glue_marks(cx: &Cx, g: &mut GuideState) -> Vec<(&'static str, FieldSurface)> {
    if g.marks.as_ref().is_none_or(|m| m.0 != g.step) {
        let all = cx.s.plan.marks[g.step]
            .iter()
            .map(|m| {
                let (dark, light) = (hex(0xe0982c), hex(0xf8dfae));
                let corners = marks::stripes(m).into_iter().flat_map(|(t, d)| t.map(|v| (v, m.out, if d { dark } else { light })));
                (m.on, FieldSurface::new(&cx.rs.device, corners))
            })
            .collect();
        g.marks = Some((g.step, all));
    }
    g.marks.as_ref().unwrap().1.clone()
}

fn next(g: &mut GuideState, n: usize, now: f64) {
    if g.done {
        g.go(0, now);
    } else if g.step + 1 < n {
        g.go(g.step + 1, now);
    } else {
        g.done = true;
        g.held = None;
        g.leap(now, false);
        g.follow = true;
    }
}

fn go_back(g: &mut GuideState, now: f64) {
    if g.done {
        g.go(g.step, now);
    } else if g.step > 0 {
        g.go(g.step - 1, now);
    }
}

// ---------------------------------------------------------------- the list

const STEP: f32 = 42.0;
const HEAD: f32 = 30.0;
const PAD: f32 = 8.0;

/// What the box round what is built first is, and its words.
fn first_colors(t: &Theme) -> (Color32, Color32) {
    if t.dark { (hex(0x2b3140), hex(0x9dbbea)) } else { (hex(0xf1f4fb), hex(0x44669c)) }
}

/// "Wings", "Wheels ×2".
fn sub_name(cx: &Cx, k: usize) -> String {
    let s = &cx.s.plan.guide.subs[k];
    if s.count > 1 { format!("{} ×{}", s.title, s.count) } else { s.title.clone() }
}

/// The steps in runs: those of one thing built first, or others.
fn runs(stages: &[Stage]) -> Vec<(Option<usize>, std::ops::Range<usize>)> {
    let mut out: Vec<(Option<usize>, std::ops::Range<usize>)> = vec![];
    for (i, s) in stages.iter().enumerate() {
        match out.last_mut().filter(|r| r.0 == s.within) {
            Some(r) => r.1.end = i + 1,
            None => out.push((s.within, i..i + 1)),
        }
    }
    out
}

fn list_height(cx: &Cx) -> f32 {
    let stages = &cx.s.plan.guide.stages;
    2.0 * PAD + stages.len() as f32 * STEP + runs(stages).iter().filter(|r| r.0.is_some()).count() as f32 * (HEAD + 8.0) + 2.0
}

/// The list of steps in `r`. Returns the one that was pressed.
fn steps(ui: &mut Ui, cx: &mut Cx, g: &mut GuideState, r: Rect) -> Option<usize> {
    let t = cx.t.clone();
    let s = cx.s;
    let stages = &s.plan.guide.stages;
    let mut to = None;
    ui.style_mut().spacing.item_spacing = Vec2::ZERO;
    ui.style_mut().spacing.scroll.bar_outer_margin = 2.0;
    egui::ScrollArea::vertical().id_salt("steps").auto_shrink([false, false]).show(ui, |ui| {
        ui.add_space(PAD);
        for (within, steps) in runs(stages) {
            if let Some(k) = within {
                let (ground, ink) = first_colors(&t);
                let (h, _) = ui.allocate_exact_size(vec2(ui.available_width(), HEAD + 4.0), Sense::hover());
                let b = Rect::from_min_max(pos2(r.left() + PAD, h.top() + 4.0), pos2(r.right() - PAD, h.bottom() + steps.len() as f32 * STEP));
                ui.painter().rect_filled(b, cr(13.0), ground);
                put(ui.painter(), pos2(b.left() + 36.0, h.top() + 20.0), Align2::LEFT_CENTER, galley_elide(ui, &format!("Build first: {}", sub_name(cx, k)), sans(12.0, 620), ink, b.width() - 48.0));
            }
            for i in steps {
                let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), STEP), Sense::hover());
                let b = Rect::from_x_y_ranges(r.left() + PAD..=r.right() - PAD, row.y_range());
                let on = i == g.step && !g.done;
                if on && g.follow {
                    ui.scroll_to_rect(b.expand2(vec2(0.0, 90.0)), None);
                    g.follow = false;
                }
                if !ui.is_rect_visible(b) {
                    continue;
                }
                let st = &stages[i];
                let resp = ui.interact(b, ui.scope_id().with(("step", i)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
                resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, &st.label));
                let h = widgets::hover_css(ui, &resp);
                let k = widgets::anim(ui, resp.id.with("on"), on, 0.18);
                ui.painter().rect_filled(b, cr(12.0), alpha(if t.dark { t.bg3 } else { hex(0xe9ebee) }, k.max(0.45 * h)));
                let past = g.done || i < g.step;
                let y = b.center().y;
                put(ui.painter(), pos2(b.left() + 27.0, y), Align2::RIGHT_CENTER, galley(ui, (i + 1).to_string(), sans(12.5, 540), t.muted));
                let pic = Rect::from_center_size(pos2(b.left() + 53.0, y), vec2(33.0, 33.0));
                ui.painter().rect_filled(pic, cr(8.0), t.viewer);
                picture(ui, cx, g, i, pic.shrink(1.5));
                let mut right = b.right() - 12.0;
                if !st.glued.is_empty() {
                    icons::paint(ui.painter(), icons::DROPLET, pos2(right - 7.0, y), 14.0, if t.dark { t.warn } else { hex(0xb5781a) });
                    right -= 22.0;
                }
                let ink = if on || !past { t.text } else { t.muted };
                put(ui.painter(), pos2(b.left() + 81.0, y), Align2::LEFT_CENTER, galley_elide(ui, &st.label, sans(13.0, if on { 640 } else { 520 }), ink, right - b.left() - 81.0));
                widgets::ring(ui.painter(), &resp, b, 12.0, t.accent);
                if resp.clicked() {
                    to = Some(i);
                }
            }
            if within.is_some() {
                ui.add_space(4.0);
            }
        }
        ui.add_space(PAD);
    });
    to
}

/// What was built before and goes in now, as it was when it was done, from `corner` down.
fn built(ui: &mut Ui, cx: &mut Cx, g: &mut GuideState, corner: egui::Pos2, foot: f32, now: f64) {
    let t = cx.t.clone();
    let s = cx.s;
    let mut subs = s.plan.guide.stages[g.step].brings.clone();
    subs.dedup();
    let size = vec2(148.0, 172.0);
    let mut y = corner.y;
    let mut to = None;
    for k in subs {
        if y + size.y > foot {
            break;
        }
        let step = s.plan.guide.subs[k].built;
        let r = Rect::from_min_size(pos2(corner.x - size.x, y), size);
        let resp = ui.interact(r, ui.scope_id().with(("built", k)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Built in step {}", step + 1)));
        widgets::card_blur(ui.painter(), r, 16.0, t.raised, Some(t.line), &t.shadow_sm(), 12.0);
        let pic = Rect::from_min_max(r.min + vec2(8.0, 8.0), pos2(r.right() - 8.0, r.bottom() - 31.0));
        ui.painter().rect_filled(pic, cr(10.0), t.viewer);
        picture(ui, cx, g, step, pic.shrink(5.0));
        put(ui.painter(), pos2(r.center().x, r.bottom() - 16.0), Align2::CENTER_CENTER, galley(ui, format!("Built in step {}", step + 1), sans(12.5, 520), t.text2));
        widgets::ring(ui.painter(), &resp, r, 16.0, t.accent);
        if resp.clicked() {
            to = Some(step);
        }
        y += size.y + GAP;
    }
    if let Some(i) = to {
        g.go(i, now);
    }
}

// ---------------------------------------------------------------- the card

/// What goes in in a step, each kind of thing once, but for what was built before.
fn used<'p>(plan: &'p Plan, s: &Stage) -> Vec<(Way, &'p Lot, u32)> {
    let mut out: Vec<(Way, &Lot, u32)> = vec![];
    for (w, l) in s.pieces.iter().filter(|p| !s.brought.contains(&p.item)).filter_map(|p| plan.lot(p.item)) {
        match out.iter_mut().find(|o| std::ptr::eq(o.1, l)) {
            Some(o) => o.2 += 1,
            None => out.push((w, l, 1)),
        }
    }
    // (What is made first, as in the list.)
    out.sort_by_key(|o| o.0 == Way::Hardware);
    out
}

/// Words in lines, the first of them bold.
fn said(ui: &Ui, bold: &str, rest: &str, color: Color32, w: f32) -> Arc<Galley> {
    let mut job = egui::text::LayoutJob::default();
    job.wrap.max_width = w;
    for (s, weight) in [(bold, 640), (rest, 500)] {
        job.append(s, 0.0, egui::TextFormat { font_id: sans(13.0, weight), color, line_height: Some(19.0), ..Default::default() });
    }
    ui.painter().layout_job(job)
}

/// A line of the card on a ground of its own.
struct Note {
    icon: &'static str,
    ink: Color32,
    ground: Color32,
    words: Arc<Galley>,
}

impl Note {
    fn h(&self) -> f32 {
        self.words.size().y + 16.0
    }
}

/// What the card says, laid out.
struct Card {
    title: String,
    text: Option<Arc<Galley>>,
    stuck: Option<Arc<Galley>>,
    notes: Vec<Note>,
    /// What is between its title and its foot, and how much of that there is room for.
    body: f32,
    room: f32,
    h: f32,
}

const SIDES: f32 = 18.0;
const TOP: f32 = 42.0;
const FOOT: f32 = 58.0;

impl Card {
    fn lay(ui: &Ui, cx: &Cx, g: &GuideState, w: f32, most: f32) -> Card {
        let t = &cx.t;
        let s = &cx.s.plan.guide.stages[g.step];
        let wide = w - 2.0 * SIDES;
        let words = |s: &str, c, weight| (!s.is_empty()).then(|| widgets::galley_lh(ui, s, sans(13.0, weight), c, wide, 19.5, 60));
        let mut c = Card { title: if g.done { "All assembled".into() } else { s.label.clone() }, text: None, stuck: None, notes: vec![], body: 0.0, room: 0.0, h: 0.0 };
        if !g.done {
            c.text = words(&s.text, t.text2, 480);
            c.stuck = s.stuck.as_deref().and_then(|s| words(s, t.warn, 520));
            for l in &s.glued {
                let rest = l.text.strip_prefix(&l.name);
                let (bold, rest) = rest.map_or(("", l.text.as_str()), |r| (l.name.as_str(), r));
                let ink = if t.dark { t.warn } else { hex(0x6b4a0a) };
                c.notes.push(Note { icon: icons::DROPLET, ink, ground: t.warn_bg, words: said(ui, bold, rest, ink, wide - 52.0) });
            }
            for x in &s.tries {
                let ink = if t.dark { t.ok } else { hex(0x0f5c36) };
                c.notes.push(Note { icon: icons::CIRCLE_CHECK, ink, ground: t.ok_bg, words: said(ui, "Try it. ", x, ink, wide - 52.0) });
            }
        }
        c.body = c.text.iter().chain(&c.stuck).map(|g| g.size().y + 8.0).sum::<f32>() + c.notes.iter().map(|n| n.h() + 8.0).sum::<f32>();
        c.room = c.body.min((most - TOP - FOOT).max(40.0));
        c.h = TOP + c.room + FOOT;
        c
    }

    /// `lists`: which step it is opens the list of them.
    #[allow(clippy::too_many_arguments)]
    fn show(&self, ui: &mut Ui, cx: &mut Cx, g: &mut GuideState, r: Rect, lists: bool, now: f64, asks: &mut Vec<Ask>) {
        let t = cx.t.clone();
        let s = cx.s;
        let n = s.plan.guide.stages.len();
        let stage = &s.plan.guide.stages[g.step];
        widgets::card_blur(ui.painter(), r, 18.0, t.raised, Some(t.line), &t.shadow(), 12.0);
        cover(ui, r, "step-card");
        // ---- what it is called, and which one it is
        let y = r.top() + 25.0;
        let of = galley(ui, if g.done { format!("{n} step{}", if n == 1 { "" } else { "s" }) } else { format!("{} of {n}", g.step + 1) }, sans(12.5, 520), t.muted);
        let mut right = r.right() - SIDES;
        if lists {
            let b = Rect::from_min_max(pos2(right - of.size().x - 28.0, y - 14.0), pos2(right + 8.0, y + 14.0));
            let resp = pressable(ui, b, "steps-of", &t);
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, "Steps"));
            icons::paint(ui.painter(), icons::CHEVRON_DOWN, pos2(b.right() - 13.0, y), 13.0, t.muted);
            put(ui.painter(), pos2(b.right() - 24.0, y), Align2::RIGHT_CENTER, of);
            right = b.left();
            if std::mem::take(&mut g.menu) {
                egui::Popup::open_id(ui.ctx(), egui::Popup::default_response_id(&resp));
            }
            let menu = egui::Popup::menu(&resp).align(egui::RectAlign::TOP_END).width(LIST + 12.0).gap(10.0).frame(widgets::popup_frame(&t));
            let tall = list_height(cx).min((r.top() - 90.0).clamp(160.0, 460.0));
            let to = menu.show(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(LIST, tall), Sense::hover());
                let mut c = widgets::child(ui, r, "steps");
                steps(&mut c, cx, g, r)
            });
            if let Some(i) = to.and_then(|o| o.inner) {
                g.go(i, now);
            }
        } else {
            right = put(ui.painter(), pos2(right, y), Align2::RIGHT_CENTER, of).left();
        }
        let (ground, ink) = first_colors(&t);
        let tag = stage.within.filter(|_| !g.done).map(|k| {
            let c = s.plan.guide.subs[k].count;
            galley(ui, if c > 1 { format!("Build first ×{c}") } else { "Build first".into() }, sans(11.5, 620), ink)
        });
        let tag_w = tag.as_ref().map_or(0.0, |g| g.size().x + 18.0 + 9.0);
        let name = put(ui.painter(), pos2(r.left() + SIDES, y), Align2::LEFT_CENTER, galley_elide(ui, &self.title, sans(15.5, 650), t.text, right - r.left() - SIDES - 14.0 - tag_w));
        if let Some(tag) = tag {
            let b = Rect::from_min_size(pos2(name.right() + 9.0, y - 10.5), vec2(tag_w - 9.0, 21.0));
            ui.painter().rect_filled(b, cr(10.5), ground);
            put(ui.painter(), b.center(), Align2::CENTER_CENTER, tag);
        }
        // ---- what to do
        let area = Rect::from_min_size(pos2(r.left() + 2.0, r.top() + TOP), vec2(r.width() - 4.0, self.room));
        let mut c = widgets::child(ui, area, "step-body");
        c.style_mut().spacing.item_spacing = Vec2::ZERO;
        egui::ScrollArea::vertical().id_salt(("step-body", g.step)).auto_shrink([false, false]).show(&mut c, |ui| {
            let (b, _) = ui.allocate_exact_size(vec2(ui.available_width(), self.body), Sense::hover());
            let (x, mut y) = (r.left() + SIDES, b.top());
            for words in self.text.iter().chain(&self.stuck) {
                ui.painter().galley(pos2(x, y), words.clone(), t.text2);
                y += words.size().y + 8.0;
            }
            for n in &self.notes {
                let b = Rect::from_min_size(pos2(x, y), vec2(r.width() - 2.0 * SIDES, n.h()));
                ui.painter().rect_filled(b, cr(12.0), n.ground);
                icons::paint(ui.painter(), n.icon, pos2(b.left() + 20.0, b.top() + 8.0 + 9.5), 15.0, n.ink);
                ui.painter().galley(pos2(b.left() + 38.0, b.top() + 8.0), n.words.clone(), n.ink);
                y += n.h() + 8.0;
            }
        });
        // ---- back, once more, and on
        let y = r.bottom() - FOOT / 2.0 - 2.0;
        let last = g.step + 1 == n;
        let on = if g.done { "Start over" } else if last { "Finish" } else { "Next" };
        let mut pill = Pill::new(on).primary().height(34.0).pad(17.0).font(sans(13.5, 620)).icon_size(14.0);
        pill.icon_right = (!g.done).then(|| if last { icons::CHECK.into() } else { icons::CHEVRON_RIGHT.into() });
        let on = pill.show_at(ui, pos2(r.right() - SIDES, y), Align2::RIGHT_CENTER);
        let mut round = |icon, x: f32, live: bool, tip: &str, salt: &str| {
            let c = pos2(x, y);
            let b = widgets::IconBtn::new(icon).size(36.0).icon_size(16.0).color(t.text).bg(t.surface).hover_bg(t.bg2).enabled(live).show(ui, c, salt);
            ui.painter().circle_stroke(c, 18.0, Stroke::new(1.0, t.line2));
            b.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, live, tip));
            b.on_hover_text(tip).clicked()
        };
        let x = on.rect.left() - 14.0 - 18.0;
        let prev = round(icons::CHEVRON_LEFT, x, g.step > 0 || g.done, "Previous step", "back");
        let again = !g.done && round(icons::ROTATE_CCW, x - 50.0, true, "Replay this step", "again");
        let left = x - if g.done { 18.0 } else { 68.0 } - 16.0;
        if on.clicked() {
            next(g, n, now);
        } else if prev {
            go_back(g, now);
        } else if again {
            g.go(g.step, now);
        } else if !g.done {
            takes(ui, cx, g, Rect::from_min_max(pos2(r.left() + SIDES, y - 20.0), pos2(left, y + 20.0)), now, asks);
        }
    }
}

/// What goes in in the step, in `r`: what was built before, by name, then each kind of part with how
/// many. Pressed, a part opens to be looked at closely.
fn takes(ui: &mut Ui, cx: &mut Cx, g: &mut GuideState, r: Rect, now: f64, asks: &mut Vec<Ask>) {
    let t = cx.t.clone();
    let s = cx.s;
    let stage = &s.plan.guide.stages[g.step];
    let mut x = r.left() - 4.0;
    let y = r.center().y;
    let mut subs: Vec<(usize, usize)> = vec![];
    for &k in &stage.brings {
        match subs.iter_mut().find(|s| s.0 == k) {
            Some(s) => s.1 += 1,
            None => subs.push((k, 1)),
        }
    }
    let mut to = None;
    let parts = used(&s.plan, stage);
    for (k, many) in subs {
        let sub = &s.plan.guide.subs[k];
        let words = format!("{}{}, from step {}", sub.title, if many > 1 { format!(" ×{many}") } else { String::new() }, sub.built + 1);
        let words = galley_elide(ui, &words, sans(12.5, 520), t.text2, (r.right() - x - 52.0).max(20.0));
        let b = Rect::from_min_size(pos2(x, r.top()), vec2(44.0 + words.size().x + 9.0, r.height()));
        if b.right() > r.right() + 1.0 || b.width() < 76.0 {
            break;
        }
        let resp = pressable(ui, b, ("from", k), &t);
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &sub.title));
        picture(ui, cx, g, sub.built, Rect::from_center_size(pos2(x + 21.0, y), vec2(34.0, 34.0)));
        put(ui.painter(), pos2(x + 44.0, y), Align2::LEFT_CENTER, words);
        if resp.clicked() {
            to = Some(sub.built);
        }
        x = b.right() + 3.0;
    }
    for (i, (w, l, n)) in parts.iter().enumerate() {
        let words = galley(ui, format!("×{n}"), sans(12.5, 520), t.text2);
        let b = Rect::from_min_size(pos2(x, r.top()), vec2(42.0 + words.size().x + 9.0, r.height()));
        // (With room after it to say how many more.)
        let more = parts.len() - i;
        if b.right() + if more > 1 { 40.0 } else { 0.0 } > r.right() {
            let words = galley(ui, format!("+{more}"), sans(12.5, 540), t.text2);
            let b = Rect::from_min_size(pos2(x, r.top()), vec2(words.size().x + 18.0, r.height()));
            let resp = pressable(ui, b, "more-parts", &t);
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, "More parts"));
            put(ui.painter(), b.center(), Align2::CENTER_CENTER, words);
            egui::Popup::menu(&resp).align(egui::RectAlign::TOP_START).width(260.0).gap(8.0).frame(widgets::popup_frame(&t)).show(|ui| {
                ui.set_width(248.0);
                ui.style_mut().spacing.item_spacing = Vec2::ZERO;
                egui::ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
                    for (w, l, n) in &parts[i..] {
                        let b = row(ui, 44.0);
                        let resp = pressable(ui, b.expand2(vec2(9.0, -2.0)), ("more", l.id()), &t);
                        let y = b.center().y;
                        cx.picture(ui, l, Rect::from_center_size(pos2(b.left() + 15.0, y), vec2(32.0, 30.0)), false, cx.one);
                        let k = put(ui.painter(), pos2(b.right(), y), Align2::RIGHT_CENTER, galley(ui, format!("×{n}"), sans(12.5, 520), t.text2));
                        put(ui.painter(), pos2(b.left() + 41.0, y), Align2::LEFT_CENTER, galley_elide(ui, &l.name, sans(13.0, 540), t.text, k.left() - b.left() - 50.0));
                        if resp.clicked() {
                            asks.push(Ask::Dialog(look(*w, l)));
                        }
                    }
                });
            });
            break;
        }
        let resp = pressable(ui, b, ("takes", l.id()), &t).on_hover_text(if l.material.is_empty() || *w != Way::Hardware { l.name.clone() } else { format!("{}, {}", l.name, l.material) });
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &l.name));
        cx.picture(ui, l, Rect::from_center_size(pos2(x + 20.0, y), vec2(32.0, 32.0)), false, cx.one);
        put(ui.painter(), pos2(x + 42.0, y), Align2::LEFT_CENTER, words);
        if resp.clicked() {
            asks.push(Ask::Dialog(look(*w, l)));
        }
        x = b.right() + 3.0;
    }
    if let Some(i) = to {
        g.go(i, now);
    }
}

/// The design as it is after a step, in the step's own view.
fn picture(ui: &mut Ui, cx: &mut Cx, g: &mut GuideState, i: usize, r: Rect) {
    let key = (i, cx.one);
    if !g.thumbs.contains_key(&key) {
        // (A few at a time, for the page to come up at once.)
        let id = egui::Id::NULL.with("assembly-steps-drawn");
        let pass = ui.ctx().cumulative_pass_nr();
        let (at, n) = ui.ctx().data(|d| d.get_temp::<(u64, u32)>(id)).filter(|x| x.0 == pass).unwrap_or((pass, 0));
        if n >= 3 {
            ui.ctx().request_repaint();
            return;
        }
        ui.ctx().data_mut(|d| d.insert_temp(id, (at, n + 1)));
        let names = there(cx, i);
        let cam = cx.s.plan.guide.stages[i].views.first().map_or_else(Camera::iso, |v| Camera::from_dir(v3(*v)));
        let pts = points(cx, &names, cam.dir());
        let o = RenderOpts { hidden: hidden(cx, &names), tints: tints(cx), dark: cx.t.dark, ..Default::default() };
        let made = cx.renderer.thumbnail_from(&cx.rs, cx.s.kit.kind, cx.s.theme, &pts, cam, 120.0, ui.ctx().pixels_per_point().max(1.0), 0.6, o);
        g.thumbs.insert(key, made);
    }
    let (target, size) = &g.thumbs[&key];
    if let Some(tex) = target.tex {
        ui.painter().image(tex, thumb_rect(*size, r), WHOLE, Color32::WHITE);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seen_from(views: &[(f64, f64)]) -> Stage {
        Stage { views: views.iter().map(|v| ploceus_geom::v3(v.0, v.1, 0.5)).collect(), ..Default::default() }
    }

    #[test]
    fn moves_follow_each_other_and_what_is_glued_comes_back_out() {
        for n in 1..7 {
            let mut s = seen_from(&(0..n).map(|k| (1.0, (k / 2) as f64)).collect::<Vec<_>>());
            let b = beats(&s);
            assert_eq!(b.len(), n);
            assert!(b.windows(2).all(|w| w[0].end == w[1].start && w[0].turned > w[0].start));
            // Just as one ends it is still that one.
            assert!((0..n).all(|k| beat_at(&b, b[k].end) == k));
            assert_eq!((length(&s), out_again(&s, 1.0)), (b[n - 1].end, 0.0));
            s.glued.push(ploceus_eval::guide::Glued { name: "Glue".into(), form: &ploceus_eval::adhesives::Form::Glue, text: String::new(), pairs: vec![(1, 0)], line: None });
            let all = length(&s);
            assert!(out_again(&s, b[n - 1].end / all) == 0.0 && out_again(&s, 1.0) == 1.0 && beat_at(&b, all) == n - 1);
        }
        // The view turns only where it is another.
        let b = beats(&seen_from(&[(1.0, 1.0), (1.0, 1.0), (1.0, -1.0)]));
        assert!(b[1].turned - b[1].start < 0.4 && b[2].turned - b[2].start > 0.5);
    }

    #[test]
    fn what_is_built_first_is_listed_together() {
        let s = |within| Stage { within, ..Default::default() };
        let all = [s(None), s(Some(0)), s(Some(0)), s(Some(1)), s(None), s(None)];
        assert_eq!(runs(&all), [(None, 0..1), (Some(0), 1..3), (Some(1), 3..4), (None, 4..6)]);
    }

    #[test]
    fn going_through_the_steps() {
        let mut g = GuideState::default();
        g.go(0, 1.0);
        go_back(&mut g, 2.0);
        assert_eq!((g.step, g.done), (0, false));
        next(&mut g, 2, 3.0);
        assert_eq!((g.step, g.done), (1, false));
        next(&mut g, 2, 4.0);
        assert_eq!((g.step, g.done), (1, true));
        go_back(&mut g, 5.0);
        assert_eq!((g.step, g.done), (1, false));
        next(&mut g, 2, 6.0);
        next(&mut g, 2, 7.0);
        assert_eq!((g.step, g.done), (0, false));
    }

    #[test]
    fn a_new_build_keeps_the_step_by_its_name() {
        let stage = |l: &str| Stage { label: l.into(), ..seen_from(&[(0.0, -1.0)]) };
        let plan = |l: &[&str]| Plan { guide: ploceus_eval::guide::Guide { stages: l.iter().map(|l| stage(l)).collect(), ..Default::default() }, ..Default::default() };
        let mut g = GuideState { step: 1, label: "Legs".into(), ..Default::default() };
        g.rebuilt(&plan(&["Body", "Motor", "Legs"]));
        assert_eq!(g.step, 2);
        g.label = "Tail".into();
        g.rebuilt(&plan(&["Body"]));
        assert_eq!(g.step, 0);
    }
}
