//! Build guide: the design going together step by step. Each step shows what is already there and
//! its own parts sliding in from where they come from; a strip of steps with a ruler over it is
//! what one goes through them by, or drags along.

use std::collections::HashMap;

use egui::{Align2, Color32, CursorIcon, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, Ui, Vec2, pos2, vec2};
use glam::Vec3;
use ploceus_eval::guide::Stage;

use super::plan::{self, Lot, Plan, Way, kit_name};
use super::{AssembleState, Cx, EDGE, GAP, WHOLE, cover, free, pressable, row, rule};
use crate::icons;
use crate::model_view::{GLIDE, glide_at};
use crate::theme::{Theme, alpha, sans};
use crate::viewer::{Camera, RenderOpts, Target, View, thumb_rect};
use crate::widgets::{self, cr, galley, galley_elide, lerp_color, put};

/// The step card's width.
const CARD: f32 = 292.0;
/// (In a narrow window it is beside the switch at the other side.)
pub fn card_width(ws: Rect) -> f32 {
    CARD.min(ws.width() - 2.0 * EDGE - 218.0).max(180.0)
}

const DOCK: f32 = 212.0;
/// The left of the dock, that says what to do in the step.
const SIDE: f32 = 300.0;
/// The dock without its strip, in a low window.
const DOCK_LOW: f32 = 60.0;
const STEP: Vec2 = vec2(148.0, 110.0);
const PITCH: f32 = STEP.x + 10.0;
const SPEEDS: [f32; 4] = [0.5, 1.0, 1.5, 2.0];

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
    speed: usize,
    folded: bool,
    parts_open: bool,
    view: View,
    /// The view turning to a side of the cube.
    turn: Option<(f64, Camera, Camera)>,
    /// Turned by hand: it stays so until it is time to look from elsewhere.
    mine: bool,
    /// Where the view was when what it shows changed at once, and since when.
    jump: Option<Jump>,
    /// The move shown last.
    beat: usize,
    /// The points of each part furthest out as seen from each side.
    outlines: Outlines,
    cube_drag: Option<(Pos2, bool)>,
    /// The middle of the strip, in steps.
    strip: f32,
    /// Where it is going, and since when from where.
    strip_to: f32,
    /// Where the playhead was when the step changed.
    head: (f64, f32),
    head_now: f32,
    thumbs: HashMap<(usize, Option<Color32>), (Target, Vec2)>,
    /// A menu to open, for screenshots.
    menu: Option<&'static str>,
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
            speed: 1,
            folded: false,
            parts_open: false,
            view: View::aimed(true),
            turn: None,
            mine: false,
            jump: None,
            beat: 0,
            outlines: HashMap::new(),
            cube_drag: None,
            strip: 0.0,
            strip_to: 0.0,
            head: (-100.0, 0.0),
            head_now: 0.0,
            thumbs: HashMap::new(),
            menu: None,
        }
    }
}

impl GuideState {
    /// The design was built again: the same step, if it still has it.
    pub fn rebuilt(&mut self, plan: &Plan) {
        let s = &plan.guide.stages;
        if s.get(self.step).is_none_or(|s| s.label != self.label) {
            self.step = s.iter().position(|s| s.label == self.label).unwrap_or(self.step.min(s.len().saturating_sub(1)));
            self.strip_to = self.step as f32;
        }
        self.outlines.clear();
    }

    /// There is more to see now than when it was framed.
    pub fn reframe(&mut self) {
        self.outlines.clear();
    }

    /// The view goes from where it is to where it should be.
    fn leap(&mut self, now: f64, with_turn: bool) {
        self.mine = false;
        self.turn = None;
        self.view.stop_tween();
        self.jump = Some(Jump { at: now, from: self.view.cam, with_turn });
    }

    /// Play, hold, or go on to what is next when the step is over.
    fn play(&mut self, q: f32, secs: f32, n: usize, now: f64) {
        match self.held {
            _ if self.done || q >= 1.0 => next(self, n, now),
            Some(h) => {
                self.leap(now, false);
                self.since = Some(now - (h * secs) as f64);
                self.held = None;
            }
            None => self.held = Some(q),
        }
    }

    /// Pictures of the steps are to be drawn again.
    pub fn redraw(&mut self, rs: &egui_wgpu::RenderState) {
        for (_, (t, _)) in self.thumbs.drain() {
            free(rs, &t);
        }
    }

    pub(super) fn restart(&mut self) {
        (self.step, self.done, self.since, self.held) = (0, false, None, None);
        (self.strip, self.strip_to, self.head_now) = (0.0, 0.0, 0.0);
        (self.mine, self.beat) = (false, 0);
    }

    pub(super) fn run(&mut self, stages: &[Stage], now: f64) {
        // (Before it is drawn as over, so that it plays right on.)
        if let (false, None, Some(since), Some(s)) = (self.done, self.held, self.since, stages.get(self.step))
            && (now - since) as f32 >= length(s) / SPEEDS[self.speed]
        {
            next(self, stages.len(), now);
        }
    }

    fn go(&mut self, step: usize, now: f64) {
        self.step = step;
        self.done = false;
        self.held = None;
        self.since = Some(now);
        self.strip_to = step as f32;
        // (It glides on to a later step, and starts an earlier one, or this one again, at once.)
        self.head = (now, self.head_now.min(step as f32));
        self.leap(now, true);
    }

    /// `assembly:step=6`, `:finish`, `:at=6.2` (part of the way through the sixth), `:steps`,
    /// `:parts`, `:speeds`.
    pub fn act(&mut self, a: &str, b: &str, now: f64) {
        match a {
            "step" => {
                self.go(b.parse::<usize>().unwrap_or(1).max(1) - 1, now - 100.0);
                self.strip = self.strip_to;
            }
            "play" => self.go(b.parse::<usize>().unwrap_or(1).max(1) - 1, now),
            "at" => {
                let x: f32 = b.parse().unwrap_or(1.0);
                self.go(x as usize - 1, now - 100.0);
                self.held = Some(x.fract());
                self.strip = self.strip_to;
            }
            "finish" => {
                self.since = Some(now - 100.0);
                self.done = true;
            }
            "parts" => {
                self.parts_open = true;
                self.menu = Some("parts");
            }
            "tuck" => self.folded = true,
            "steps" => self.menu = Some("steps"),
            "speeds" => self.menu = Some("speeds"),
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

/// How long a step takes.
fn length(s: &Stage) -> f32 {
    beats(s).last().map_or(1.0, |b| b.end)
}

/// The move a step is in when it is `q` through.
fn beat_at(b: &[Beat], q: f32) -> usize {
    let t = q * b.last().map_or(1.0, |b| b.end);
    // (Just as one ends it is still that one, all in place.)
    b.iter().position(|b| t < b.end + 1e-3).unwrap_or(b.len() - 1)
}

/// Where on the ruler a step is when it is `q` through, 0 to 1 over its card: its moves part it
/// evenly, with a line where each has gone in.
fn on_ruler(b: &[Beat], q: f32) -> f32 {
    let k = beat_at(b, q);
    let t = q * b[b.len() - 1].end;
    (k as f32 + ((t - b[k].start) / (b[k].end - b[k].start)).clamp(0.0, 1.0)) / (b.len() + 1) as f32
}

/// And the other way: how far through it is at `x` over its card.
fn off_ruler(b: &[Beat], x: f32) -> f32 {
    let x = x * (b.len() + 1) as f32;
    let k = x as usize;
    if k >= b.len() { 1.0 } else { (b[k].start + x.fract() * (b[k].end - b[k].start)) / b[b.len() - 1].end }
}

/// The line on the ruler nearest to `s` (in steps), no further than `reach`: its step, and which of
/// its moves it is the end of.
fn tick_near(marks: &[Vec<Beat>], s: f32, reach: f32) -> Option<(usize, usize)> {
    let i = (s as usize).min(marks.len().checked_sub(1)?);
    let one = 1.0 / (marks[i].len() + 1) as f32;
    let k = ((s - i as f32) / one).round().clamp(1.0, marks[i].len() as f32);
    ((s - i as f32 - k * one).abs() <= reach.min(one / 2.0)).then_some((i, k as usize - 1))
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
            let start = p.turn == 0 && s.before.is_empty();
            (kit_name(&cx.s.plan, p.item), p.turn, if start { Vec3::ZERO } else { v3(p.from) * with })
        })
        .collect()
}

/// The outline of all that is in its place after move `k` of step `i`, as it is seen from `dir`.
fn outline(cx: &Cx, known: &mut Outlines, i: usize, k: usize, dir: Vec3) -> Vec<Vec3> {
    let s = &cx.s.plan.guide.stages[i];
    let mut out = vec![];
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
    let k = beat_at(&b, q);
    let t = q * length(&stages[i]);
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
pub fn show(ui: &mut Ui, cx: &mut Cx, st: &mut AssembleState, ws: Rect, edges: bool, active: bool) {
    let t = cx.t.clone();
    let stages = &cx.s.plan.guide.stages;
    let n = stages.len();
    if n == 0 {
        widgets::text(ui, ui.painter(), ws.center(), Align2::CENTER_CENTER, "There is nothing to put together.", sans(13.5, 500), t.muted);
        return;
    }
    let g = &mut st.guide;
    let now = widgets::now(ui);
    g.step = g.step.min(n - 1);
    if g.since.is_none() {
        // (Opened for the first time.)
        g.go(g.step, now);
        g.jump = None;
    }
    g.label.clone_from(&stages[g.step].label);

    let low = ws.height() < 500.0;
    let dock = Rect::from_min_max(pos2(ws.left() + EDGE, ws.bottom() - EDGE - if low { DOCK_LOW } else { DOCK }), pos2(ws.right() - EDGE, ws.bottom() - EDGE));

    // What to do is said at the left of the dock; without room there, in a card of its own.
    let side = (!low && dock.width() >= SIDE + 390.0).then(|| dock.with_max_x(dock.left() + SIDE));

    // ---- how far through the step is
    let s = &stages[g.step];
    let beats = beats(s);
    let secs = length(s) / SPEEDS[g.speed];
    let q = match (g.done, g.held) {
        (true, _) => 1.0,
        (_, Some(h)) => h,
        _ => widgets::play(ui.ctx(), g.since.unwrap_or(now), 0.0, secs, widgets::linear),
    };

    // ---- the view
    let names = if g.done { cx.s.kit.build.parts.iter().map(|p| p.name).collect() } else { there(cx, g.step) };
    // In the middle of what is free over the dock, clear of the switch, the cube and the card.
    let free_r = ws.with_max_y(dock.top());
    let mid = if g.folded || side.is_some() {
        free_r.shrink2(vec2((free_r.width() * 0.15).min(116.0), 0.0))
    } else {
        Rect::from_min_max(pos2(free_r.left() + EDGE + card_width(ws) + 22.0, free_r.top()), pos2(free_r.right() - EDGE - 8.0, free_r.bottom()))
    };
    let (part, most) = if side.is_some() { (0.18, 72.0) } else { (0.2, 72.0) };
    let mid = mid.shrink2(vec2(0.0, (free_r.height() * part).min(most))).translate(-ws.min.to_vec2());
    let resp = ui.interact(ws, ui.scope_id().with("guide-view"), Sense::click_and_drag());
    if resp.dragged() || resp.hovered() && ui.input(crate::viewer::gesturing) {
        g.mine = true;
        g.turn = None;
        g.jump = None;
    }
    let beat = beat_at(&beats, q);
    let playing = !g.done && g.held.is_none();
    if g.mine && playing && beat != g.beat && s.views.get(beat) != s.views.get(g.beat) {
        g.leap(now, true);
    }
    g.beat = beat;
    if !g.mine {
        let jump = g.jump.map(|j| {
            let k = if j.with_turn && playing {
                (q * length(s) - beats[beat].start) / (beats[beat].turned - beats[beat].start)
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
    } else if let Some((at, from, to)) = g.turn {
        let k = widgets::play(ui.ctx(), at, 0.0, GLIDE, widgets::linear);
        g.view.cam = glide(&from, &to, k);
        if k >= 1.0 {
            g.turn = None;
        }
    }
    if resp.hovered() || resp.dragged() {
        ui.ctx().set_cursor_icon(if resp.dragged() { CursorIcon::Grabbing } else { CursorIcon::Grab });
    }
    let mut o = RenderOpts { background: Some(t.viewer), dark: t.dark, edges, hidden: hidden(cx, &names), tints: tints(cx), ..Default::default() };
    if !g.done && q < 1.0 {
        for (name, turn, way) in ways_in(cx, g.step) {
            let k = beats.get(turn).map_or(1.0, |b| ((q * length(s) - b.turned) / (b.end - b.turned)).clamp(0.0, 1.0));
            if way == Vec3::ZERO {
                continue;
            }
            o.offsets.push((name, way * (1.0 - widgets::cubic_in_out(k))));
            if k <= 0.0 {
                o.hidden.push(name);
            } else if k < 0.25 {
                o.opacity.push((name, k * 4.0));
            }
        }
    }
    let kind = cx.s.kit.kind;
    g.view.show(ui, cx.renderer, &cx.rs, ws, &resp, kind, cx.s.theme, o);
    if free_r.height() > 200.0 {
        // (Where it is in the Model tab.)
        let corner = pos2(ws.right() - EDGE - 59.0, ws.top() + EDGE + 54.0);
        if let Some(face) = crate::simulation::view_cube(ui, &mut g.view, corner, &t, &mut g.cube_drag, &mut g.turn) {
            let mut to = g.view.cam;
            to.face(face);
            let pts = if g.done { points(cx, &names, to.dir()) } else { outline(cx, &mut g.outlines, g.step, beat, to.dir()) };
            to.frame(&pts, ws.size(), mid);
            g.turn = Some((now, g.view.cam, to));
        }
        // (Turned by the cube, it is turned by hand.)
        if g.turn.is_some() || g.cube_drag.is_some() {
            g.mine = true;
            g.jump = None;
        }
    }

    if side.is_none() {
        step_card(ui, cx, g, ws, dock.top());
    }
    controls(ui, cx, g, dock, side, low, q, now);
    if active && ui.ctx().memory(|m| m.focused().is_none()) {
        let key = |k| ui.input(|i| i.key_pressed(k) && i.modifiers.is_none());
        if key(egui::Key::ArrowRight) {
            next(g, n, now);
        } else if key(egui::Key::ArrowLeft) {
            back(g, now);
        }
    }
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
        g.head = (now, g.head_now);
        g.strip_to = g.step as f32;
    }
}

fn back(g: &mut GuideState, now: f64) {
    if g.done {
        g.go(g.step, now);
    } else if g.step > 0 {
        g.go(g.step - 1, now);
    }
}

// ---------------------------------------------------------------- the card

/// What goes in in a step, each kind of thing once.
fn used<'p>(plan: &'p Plan, s: &Stage) -> Vec<(Way, &'p Lot, u32)> {
    let mut out: Vec<(Way, &Lot, u32)> = vec![];
    for (w, l) in s.pieces.iter().filter_map(|p| plan.lot(p.item)) {
        match out.iter_mut().find(|o| std::ptr::eq(o.1, l)) {
            Some(o) => o.2 += 1,
            None => out.push((w, l, 1)),
        }
    }
    // (What is made first, as in the list.)
    out.sort_by_key(|o| o.0 == Way::Hardware);
    out
}

fn title(cx: &Cx, g: &GuideState) -> String {
    if g.done { "All assembled".into() } else { cx.s.plan.guide.stages[g.step].label.clone() }
}

/// Which step it is, of how many.
fn count(ui: &Ui, cx: &Cx, g: &GuideState) -> std::sync::Arc<egui::Galley> {
    let n = cx.s.plan.guide.stages.len();
    let words = if g.done { format!("{n} step{}", if n == 1 { "" } else { "s" }) } else { format!("{} of {n}", g.step + 1) };
    galley(ui, words, sans(12.5, 500), cx.t.muted)
}

/// What to do in the step, and what is in the way of it.
fn instructions(ui: &mut Ui, t: &Theme, stage: &Stage, done: bool, w: f32) {
    let said = if done { "Rotate the model to inspect it, or replay any step." } else { &stage.text };
    let words = widgets::galley_lh(ui, said, sans(12.5, 480), t.text2, w - 36.0, 19.0, 40);
    let r = row(ui, words.size().y + 2.0);
    ui.painter().galley(r.min + vec2(1.0, 0.0), words, t.text2);
    if let Some(why) = stage.stuck.as_ref().filter(|_| !done) {
        let words = widgets::galley_lh(ui, why, sans(12.5, 520), t.warn, w - 36.0, 19.0, 12);
        let r = row(ui, words.size().y + 10.0);
        ui.painter().galley(r.min + vec2(1.0, 8.0), words, t.warn);
    }
}

/// The parts at a glance, in `r`. `up`: how far open the list of them is.
fn glance(ui: &mut Ui, cx: &mut Cx, parts: &[(Way, &Lot, u32)], r: Rect, up: f32) {
    let t = cx.t.clone();
    let y = r.center().y;
    let word = put(ui.painter(), pos2(r.left() + 1.0, y), Align2::LEFT_CENTER, galley(ui, "Parts", sans(12.5, 580), t.text));
    icons::paint_rotated(ui.painter(), icons::CHEVRON_DOWN, pos2(r.right() - 7.0, y), 14.0, t.muted, std::f32::consts::PI * up);
    // (As many as fit, from the right, with room to say how many more.)
    let (mut x, room) = (r.right() - 22.0, word.right() + 12.0);
    let wide = |ui: &Ui, n: u32| 24.0 + widgets::text_width(ui, &format!("×{n}"), sans(12.0, 500)) + 9.0;
    let mut fits = parts.len().min(3);
    while fits > 1 && parts[..fits].iter().map(|p| wide(ui, p.2)).sum::<f32>() + if fits < parts.len() { 28.0 } else { 0.0 } > x - room {
        fits -= 1;
    }
    if fits < parts.len() {
        x = put(ui.painter(), pos2(x, y), Align2::RIGHT_CENTER, galley(ui, format!("+{}", parts.len() - fits), sans(12.0, 500), t.muted)).left() - 9.0;
    }
    for (_, l, n) in parts[..fits].iter().rev() {
        let num = put(ui.painter(), pos2(x, y), Align2::RIGHT_CENTER, galley(ui, format!("×{n}"), sans(12.0, 500), t.text2));
        cx.picture(ui, l, Rect::from_center_size(pos2(num.left() - 14.0, y), vec2(22.0, 22.0)), false, cx.one);
        x = num.left() - 24.0 - 9.0;
    }
}

/// Each of them, what is made first.
fn parts_list(ui: &mut Ui, cx: &mut Cx, parts: &[(Way, &Lot, u32)]) {
    let t = cx.t.clone();
    for (hw, head) in [(false, "Made parts"), (true, "Hardware")] {
        let some: Vec<_> = parts.iter().filter(|p| (p.0 == Way::Hardware) == hw).collect();
        if some.is_empty() {
            continue;
        }
        ui.add_space(5.0);
        let r = row(ui, 28.0);
        put(ui.painter(), pos2(r.left() + 1.0, r.center().y), Align2::LEFT_CENTER, galley(ui, head, sans(12.0, 540), t.muted));
        put(ui.painter(), r.right_center(), Align2::RIGHT_CENTER, galley(ui, some.iter().map(|p| p.2).sum::<u32>().to_string(), sans(12.0, 540), t.muted));
        for (_, l, n) in some {
            let r = row(ui, 44.0);
            let y = r.center().y;
            cx.picture(ui, l, Rect::from_center_size(pos2(r.left() + 17.0, y), vec2(32.0, 30.0)), false, cx.one);
            let k = put(ui.painter(), pos2(r.right(), y), Align2::RIGHT_CENTER, galley(ui, format!("×{n}"), sans(12.5, 500), t.text2));
            let (x, wide) = (r.left() + 45.0, k.left() - r.left() - 53.0);
            if hw && !l.material.is_empty() {
                put(ui.painter(), pos2(x, y - 8.0), Align2::LEFT_CENTER, galley_elide(ui, &l.name, sans(13.0, 560), t.text, wide));
                put(ui.painter(), pos2(x, y + 9.0), Align2::LEFT_CENTER, galley_elide(ui, &l.material, sans(11.5, 480), t.muted, wide));
            } else {
                put(ui.painter(), pos2(x, y), Align2::LEFT_CENTER, galley_elide(ui, &l.name, sans(13.0, 560), t.text, wide));
            }
        }
        ui.add_space(6.0);
    }
}

/// The left of the dock: what to do in the step, over what it takes.
fn step_side(ui: &mut Ui, cx: &mut Cx, g: &mut GuideState, r: Rect) {
    let t = cx.t.clone();
    let s = cx.s;
    let stage = &s.plan.guide.stages[g.step];
    let parts = if g.done { vec![] } else { used(&s.plan, stage) };
    ui.painter().line_segment([pos2(r.right(), r.top() + 16.0), pos2(r.right(), r.bottom() - 16.0)], Stroke::new(1.0, t.line));
    let of = put(ui.painter(), pos2(r.right() - 19.0, r.top() + 30.0), Align2::RIGHT_CENTER, count(ui, cx, g));
    let name = galley_elide(ui, &title(cx, g), sans(15.0, 650), t.text, of.left() - r.left() - 31.0);
    put(ui.painter(), pos2(r.left() + 19.0, r.top() + 30.0), Align2::LEFT_CENTER, name);
    let foot = if parts.is_empty() { r.bottom() - 12.0 } else { r.bottom() - 48.0 };
    let area = Rect::from_min_max(pos2(r.left() + 3.0, r.top() + 50.0), pos2(r.right() - 3.0, foot));
    let mut body = widgets::child(ui, area, "step-side");
    body.style_mut().spacing.item_spacing = Vec2::ZERO;
    body.style_mut().spacing.scroll.bar_outer_margin = 2.0;
    egui::ScrollArea::vertical().id_salt(("step", g.step, g.done)).auto_shrink([false, false]).show(&mut body, |ui| instructions(ui, &t, stage, g.done, area.width()));
    if parts.is_empty() {
        return;
    }
    let line = Rect::from_min_max(pos2(r.left() + 18.0, foot), pos2(r.right() - 18.0, r.bottom() - 4.0));
    widgets::hline(ui.painter(), line.left(), line.right(), foot, t.line);
    let resp = pressable(ui, line.expand2(vec2(7.0, -5.0)), "parts", &t);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, "Parts"));
    let menu = egui::Popup::menu(&resp).align(egui::RectAlign::TOP_START).width(SIDE - 20.0).gap(10.0).frame(widgets::popup_frame(&t));
    let up = widgets::anim(ui, resp.id.with("up"), menu.is_open(), 0.22);
    glance(ui, cx, &parts, line, up);
    if g.menu == Some("parts") {
        egui::Popup::open_id(ui.ctx(), egui::Popup::default_response_id(&resp));
        g.menu = None;
    }
    let tall = (r.top() - 120.0).clamp(160.0, 420.0);
    menu.show(|ui| {
        ui.set_width(SIDE - 32.0);
        ui.style_mut().spacing.item_spacing = Vec2::ZERO;
        egui::ScrollArea::vertical().max_height(tall).show(ui, |ui| parts_list(ui, cx, &parts));
    });
}

/// The same in a card of its own.
fn step_card(ui: &mut Ui, cx: &mut Cx, g: &mut GuideState, ws: Rect, bottom: f32) {
    let t = cx.t.clone();
    let s = cx.s;
    let stage = &s.plan.guide.stages[g.step];
    let title = title(cx, g);
    let parts = if g.done { vec![] } else { used(&s.plan, stage) };
    let id = ui.scope_id().with("step-card");
    let ctx = ui.ctx().clone();
    let w = card_width(ws);
    let head = 46.0;
    // As tall as it was last drawn, going there when that changes.
    let known = ctx.data(|d| d.get_temp::<f32>(id));
    let open = widgets::tween(&ctx, id.with("open"), if g.folded { 0.0 } else { 1.0 }, 0.28, widgets::ease);
    let tall = widgets::tween(&ctx, id.with("tall"), known.unwrap_or(120.0), 0.24, widgets::ease);
    // Folded, it is only as wide as its title and which step it is.
    let of = count(ui, cx, g);
    let of_wide = of.size().x + 12.0;
    let name = galley_elide(ui, &title, sans(15.0, 650), t.text, w - 62.0 - of_wide);
    let slim = name.size().x + of_wide + 66.0;
    // (Under the switch.)
    let top = ws.top() + EDGE + widgets::SWITCH + GAP;
    let shown = tall.min(bottom - top - EDGE - head - 2.0);
    let r = Rect::from_min_size(pos2(ws.left() + EDGE, top), vec2(slim + (w - slim) * open, head + (shown + 2.0) * open));
    let mut child = widgets::child(ui, r.expand(40.0), "step-card");
    let ui = &mut child;
    widgets::card_blur(ui.painter(), r, 18.0, t.raised, Some(t.line), &t.shadow(), 12.0);
    cover(ui, r, "step-card");
    let cy = r.top() + head / 2.0 + 0.5;
    put(ui.painter(), pos2(r.left() + 17.0, cy), Align2::LEFT_CENTER, name);
    put(ui.painter(), pos2(r.right() - 44.0, cy), Align2::RIGHT_CENTER, of);
    let fold = ui.interact(r.with_max_y(r.top() + head), id.with("fold"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    fold.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, if g.folded { "Unfold" } else { "Fold" }));
    let h = widgets::hover_css(ui, &fold);
    let c = pos2(r.right() - 24.0, cy);
    ui.painter().circle_filled(c, 13.0, alpha(t.bg2, h));
    icons::paint_rotated(ui.painter(), icons::CHEVRON_UP, c, 16.0, lerp_color(t.muted, t.text, h), std::f32::consts::PI * (1.0 - open));
    if fold.clicked() {
        g.folded = !g.folded;
        ctx.request_repaint();
    }
    if open <= 0.0 {
        return;
    }
    let area = Rect::from_min_max(pos2(r.left() + 1.0, r.top() + head), pos2(r.left() + w - 1.0, r.bottom() - 1.0));
    let mut body = widgets::child(ui, area, "step-body");
    body.multiply_opacity(open);
    body.style_mut().spacing.item_spacing = Vec2::ZERO;
    body.style_mut().spacing.scroll.bar_outer_margin = 2.0;
    let out = egui::ScrollArea::vertical().id_salt(("step", g.step, g.done)).auto_shrink([false, false]).show(&mut body, |ui| {
        let top = ui.cursor().top();
        instructions(ui, &t, stage, g.done, w);
        ui.add_space(13.0);
        if parts.is_empty() {
            return ui.min_rect().bottom() - top;
        }
        rule(ui, &t);
        // ---- the parts at a glance
        let r = row(ui, 46.0);
        if pressable(ui, r.expand2(vec2(7.0, -5.0)), "parts", &t).clicked() {
            g.parts_open = !g.parts_open;
        }
        let up = widgets::anim(ui, id.with("up"), g.parts_open, 0.22);
        glance(ui, cx, &parts, r, up);
        if g.parts_open {
            rule(ui, &t);
            parts_list(ui, cx, &parts);
        }
        ui.min_rect().bottom() - top
    });
    if known.is_none_or(|k| (k - out.inner).abs() > 0.5) {
        ctx.data_mut(|d| d.insert_temp(id, out.inner));
        if known.is_none() {
            widgets::tween_set(&ctx, id.with("tall"), out.inner);
        }
        ctx.request_repaint();
    }
}

// ---------------------------------------------------------------- the dock

#[allow(clippy::too_many_arguments)]
fn controls(ui: &mut Ui, cx: &mut Cx, g: &mut GuideState, dock: Rect, side: Option<Rect>, low: bool, q: f32, now: f64) {
    let t = cx.t.clone();
    let s = cx.s;
    let stages = &s.plan.guide.stages;
    let n = stages.len();
    let mut child = widgets::child(ui, dock.expand(40.0), "dock");
    let ui = &mut child;
    widgets::card_blur(ui.painter(), dock, 22.0, t.raised, Some(t.line), &t.shadow(), 12.0);
    cover(ui, dock, "dock");
    if let Some(r) = side {
        step_side(ui, cx, g, r);
    }
    // (The rest is for the controls and the strip.)
    let dock = side.map_or(dock, |r| dock.with_min_x(r.right()));
    let y = dock.top() + 30.0;

    // ---- which step, and the list of them, where there is no strip to say so
    let (mut to, mut left) = (None, dock.left() + 14.0);
    if low {
        let word = if g.done { format!("{n} steps") } else { format!("{} / {n}", g.step + 1) };
        let word = galley(ui, word, sans(13.0, 580), t.text);
        let r = Rect::from_min_size(pos2(dock.left() + 14.0, y - 17.0), vec2(word.size().x + 45.0, 34.0));
        left = r.right() + 6.0;
        let resp = ui.interact(r, ui.scope_id().with("steps"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, "Steps"));
        let menu = egui::Popup::menu(&resp).align(egui::RectAlign::TOP_START).width(310.0).gap(10.0).frame(widgets::popup_frame(&t));
        let lit = widgets::anim(ui, resp.id.with("lit"), resp.hovered() || menu.is_open(), 0.16);
        ui.painter().rect_filled(r, cr(17.0), alpha(t.bg2, lit));
        put(ui.painter(), pos2(r.left() + 13.0, y), Align2::LEFT_CENTER, word);
        icons::paint(ui.painter(), icons::CHEVRON_DOWN, pos2(r.right() - 17.0, y), 14.0, t.muted);
        widgets::ring(ui.painter(), &resp, r, 17.0, t.accent);
        if g.menu == Some("steps") {
            egui::Popup::open_id(ui.ctx(), egui::Popup::default_response_id(&resp));
            g.menu = None;
        }
        let tall = (dock.top() - 120.0).clamp(160.0, 460.0);
        menu.show(|ui| {
            ui.set_width(298.0);
            ui.style_mut().spacing.item_spacing = Vec2::ZERO;
            let (r, _) = ui.allocate_exact_size(vec2(298.0, 38.0), Sense::hover());
            icons::paint(ui.painter(), icons::LIST, pos2(r.left() + 18.0, r.center().y), 15.0, t.text2);
            put(ui.painter(), pos2(r.left() + 36.0, r.center().y), Align2::LEFT_CENTER, galley(ui, "Assembly steps", sans(13.5, 640), t.text));
            put(ui.painter(), pos2(r.right() - 10.0, r.center().y), Align2::RIGHT_CENTER, galley(ui, format!("{n} step{}", if n == 1 { "" } else { "s" }), sans(12.0, 500), t.muted));
            egui::ScrollArea::vertical().max_height(tall).show(ui, |ui| {
                for (i, s) in stages.iter().enumerate() {
                    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 48.0), Sense::click());
                    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
                    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &s.label));
                    let on = i == g.step && !g.done;
                    if on {
                        ui.painter().rect_filled(r.shrink2(vec2(0.0, 1.0)), 10.0, t.bg2);
                    } else if resp.hovered() {
                        ui.painter().rect_filled(r.shrink2(vec2(0.0, 1.0)), 10.0, alpha(t.bg2, 0.6));
                    }
                    let y = r.center().y;
                    put(ui.painter(), pos2(r.left() + 18.0, y), Align2::CENTER_CENTER, galley(ui, (i + 1).to_string(), sans(12.5, 560), t.muted));
                    if ui.is_rect_visible(r) {
                        picture(ui, cx, g, i, Rect::from_center_size(pos2(r.left() + 54.0, y), vec2(44.0, 38.0)));
                    }
                    put(ui.painter(), pos2(r.left() + 86.0, y), Align2::LEFT_CENTER, galley_elide(ui, &s.label, sans(13.0, if on { 640 } else { 540 }), t.text, r.width() - 118.0));
                    if on {
                        icons::paint(ui.painter(), icons::CHECK, pos2(r.right() - 17.0, y), 14.0, t.text);
                    }
                    if resp.clicked() {
                        to = Some(i);
                    }
                }
            });
        });
    }

    // ---- how fast, and once more
    let speed = |v: f32| format!("{v}×");
    let word = galley(ui, speed(SPEEDS[g.speed]), sans(13.0, 580), t.text);
    let r = Rect::from_min_size(pos2(dock.right() - 14.0 - word.size().x - 42.0, y - 16.0), vec2(word.size().x + 42.0, 32.0));
    let resp = ui.interact(r, ui.scope_id().with("speed"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, "Speed"));
    let menu = egui::Popup::menu(&resp).align(egui::RectAlign::TOP_END).width(112.0).gap(10.0).frame(widgets::popup_frame(&t));
    let lit = widgets::anim(ui, resp.id.with("lit"), resp.hovered() || menu.is_open(), 0.16);
    ui.painter().rect_filled(r, cr(16.0), alpha(t.bg2, lit));
    put(ui.painter(), pos2(r.left() + 13.0, y), Align2::LEFT_CENTER, word);
    icons::paint(ui.painter(), icons::CHEVRON_DOWN, pos2(r.right() - 16.0, y), 14.0, t.muted);
    widgets::ring(ui.painter(), &resp, r, 16.0, t.accent);
    if g.menu == Some("speeds") {
        egui::Popup::open_id(ui.ctx(), egui::Popup::default_response_id(&resp));
        g.menu = None;
    }
    menu.show(|ui| {
        ui.set_width(100.0);
        for (i, v) in SPEEDS.iter().enumerate() {
            if widgets::menu_item(ui, &t, &speed(*v), i == g.speed) {
                // (What is moving goes on from where it is.)
                g.since = Some(now - (q * length(&stages[g.step]) / v) as f64);
                g.speed = i;
            }
        }
    });
    let speed_left = r.left();

    // ---- one back, play or hold, one on
    let c = pos2(dock.center().x.max(left + 74.0), y);
    let round = |icon: &'static str| widgets::IconBtn::new(icons::icon(icon).stroke(1.0).filled()).size(36.0).icon_size(19.0).color(t.text);
    let prev = round(icons::REWIND).enabled(g.step > 0 || g.done).show(ui, pos2(c.x - 48.0, y), "back");
    prev.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Previous step"));
    let on = round(icons::FAST_FORWARD).enabled(!g.done).show(ui, pos2(c.x + 48.0, y), "on");
    on.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Next step"));
    let moving = !g.done && g.held.is_none() && q < 1.0;
    let (does, icon) = if moving { ("Pause", icons::PAUSE) } else { ("Play", icons::PLAY) };
    let play = widgets::IconBtn::new(icons::Icon::from(icon).filled()).size(42.0).icon_size(16.0).bg(t.text).hover_bg(alpha(t.text, 0.88)).color(t.surface).show(ui, c, "play");
    play.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, does));
    if prev.on_hover_text("Previous step").clicked() {
        back(g, now);
    }
    if on.on_hover_text(if g.step + 1 == n { "Finish" } else { "Next step" }).clicked() {
        next(g, n, now);
    }
    if play.on_hover_text(does).clicked() {
        g.play(q, length(&stages[g.step]) / SPEEDS[g.speed], n, now);
    }

    // ---- the step once more, said in full where there is room to
    let word = galley(ui, "Replay step", sans(13.0, 580), t.text);
    let right = speed_left - 6.0;
    let full = word.size().x + 48.0;
    let fits = right - full > c.x + 48.0 + 18.0 + 8.0;
    let r = Rect::from_min_max(pos2(right - if fits { full } else { 34.0 }, y - 17.0), pos2(right, y + 17.0));
    let again = ui.interact(r, ui.scope_id().with("replay"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    let h = widgets::hover_css(ui, &again);
    ui.painter().rect_filled(r, cr(17.0), lerp_color(t.bg2, t.bg3, h));
    icons::paint(ui.painter(), icons::ROTATE_CCW, pos2(if fits { r.left() + 21.0 } else { r.center().x }, y), 14.0, t.text);
    widgets::ring(ui.painter(), &again, r, 17.0, t.accent);
    if fits {
        put(ui.painter(), pos2(r.left() + 34.0, y), Align2::LEFT_CENTER, word);
    }
    again.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Replay step"));
    if again.clicked() {
        g.go(g.step, now);
    }
    if let Some(i) = to {
        g.go(i, now);
    }
    if !low {
        strip(ui, cx, g, dock, q, now);
    }
}

/// The ruler and the steps under it.
fn strip(ui: &mut Ui, cx: &mut Cx, g: &mut GuideState, dock: Rect, q: f32, now: f64) {
    let t = cx.t.clone();
    let stages = &cx.s.plan.guide.stages;
    let n = stages.len();
    let view = Rect::from_min_max(pos2(dock.left() + 34.0, dock.top() + 56.0), pos2(dock.right() - 34.0, dock.bottom() - 6.0));
    // It glides to where it is going, steadily whatever the frame rate.
    let dt = ui.input(|i| i.stable_dt).min(0.05);
    let d = g.strip_to - g.strip;
    if d.abs() * PITCH > 0.3 {
        g.strip += d * (1.0 - (-dt * 11.0).exp());
        ui.ctx().request_repaint();
    } else {
        g.strip = g.strip_to;
    }
    let end = (n - 1) as f32;
    let held_id = ui.scope_id().with("ruler");
    let at = |s: f32, strip: f32| view.center().x + (s - 0.5 - strip) * PITCH;
    let all = ui.interact(view, ui.scope_id().with("strip"), Sense::click_and_drag());
    if all.dragged() {
        g.strip_to = (g.strip_to - all.drag_delta().x / PITCH).clamp(0.0, end);
        g.strip = g.strip_to;
    }
    if ui.rect_contains_pointer(view) {
        let s = ui.input(|i| i.smooth_scroll_delta);
        let s = if s.x.abs() > s.y.abs() { s.x } else { s.y };
        if s != 0.0 {
            g.strip_to = (g.strip_to - s / PITCH).clamp(0.0, end);
            g.strip = g.strip_to;
        }
    }

    // ---- the ruler: each step's is over its card, parted by its moves
    let marks: Vec<Vec<Beat>> = stages.iter().map(beats).collect();
    let ruler = Rect::from_min_max(pos2(view.left(), view.top()), pos2(view.right(), view.top() + 28.0));
    let resp = ui.interact(ruler, held_id, Sense::click_and_drag());
    let along = |x: f32| (g.strip + 0.5 + (x - view.center().x) / PITCH).clamp(0.0, n as f32 - 1e-3);
    // The line under the pointer: pressed, it holds the step just as that move is in.
    let under = resp.hover_pos().or(resp.interact_pointer_pos()).filter(|_| !resp.dragged()).and_then(|p| tick_near(&marks, along(p.x), 12.0 / PITCH));
    if resp.hovered() || resp.dragged() {
        ui.ctx().set_cursor_icon(if under.is_some() { CursorIcon::PointingHand } else { CursorIcon::ResizeHorizontal });
    }
    if let Some(p) = resp.interact_pointer_pos().filter(|_| resp.dragged() || resp.is_pointer_button_down_on()) {
        let (i, s, q) = match under {
            Some((i, k)) => (i, i as f32 + (k + 1) as f32 / (marks[i].len() + 1) as f32, marks[i][k].end / marks[i][marks[i].len() - 1].end),
            None => {
                let s = along(p.x);
                (s as usize, s, off_ruler(&marks[s as usize], s.fract()))
            }
        };
        if g.held.is_none() || g.done || g.mine || resp.drag_started() || ui.input(|i| i.pointer.any_pressed()) {
            g.leap(now, false);
        }
        g.step = i;
        g.done = false;
        g.held = Some(q);
        g.head = (-100.0, s);
        g.head_now = s;
        // On along the strip when held near its end.
        let edge = 70.0;
        let push = if p.x < view.left() + edge { p.x - view.left() - edge } else if p.x > view.right() - edge { p.x - view.right() + edge } else { 0.0 };
        if push != 0.0 && resp.dragged() {
            g.strip_to = (g.strip + push / edge * dt * 4.0).clamp(0.0, end);
            g.strip = g.strip_to;
            ui.ctx().request_repaint();
        }
    } else if resp.drag_stopped() || resp.clicked() {
        // Let go, it stays there to be looked at.
        g.strip_to = g.step as f32;
    }
    let dragging = resp.dragged() || resp.is_pointer_button_down_on();
    let mut p = ui.painter().with_clip_rect(view);
    // (Towards its ends the strip fades out.)
    let fade = |x: f32| ((x - view.left()) / 46.0).min((view.right() - x) / 46.0).clamp(0.0, 1.0);
    let base = ruler.bottom() - 4.0;
    let to = if g.done {
        n as f32
    } else if dragging {
        g.head_now
    } else {
        g.step as f32 + on_ruler(&marks[g.step], q)
    };
    let k = if dragging { 1.0 } else { widgets::play(ui.ctx(), g.head.0, 0.0, 0.3, widgets::cubic_out) };
    g.head_now = g.head.1 + (to - g.head.1) * k;
    // A line where each move of a step has gone in, and none between steps or under the marker.
    let head = at(g.head_now, g.strip);
    for (i, m) in marks.iter().enumerate() {
        let parts = m.len() + 1;
        for k in 1..parts {
            let x = at(i as f32 + k as f32 / parts as f32, g.strip);
            if x < view.left() || x > view.right() || (x - head).abs() < widgets::MARKER.y / 2.0 + 2.0 {
                continue;
            }
            let lit = under == Some((i, k - 1));
            p.line_segment([pos2(x, base - if lit { 11.0 } else { 6.5 }), pos2(x, base)], Stroke::new(if lit { 1.5 } else { 1.0 }, alpha(if lit { t.text } else { t.muted }, fade(x))));
        }
    }

    // ---- the steps
    let top = ruler.bottom() + 4.0;
    let mut to = None;
    for (i, s) in stages.iter().enumerate() {
        let x = at(i as f32 + 0.5, g.strip);
        let r = Rect::from_center_size(pos2(x, top + STEP.y / 2.0), STEP);
        if r.right() < view.left() || r.left() > view.right() {
            continue;
        }
        let id = ui.scope_id().with(("step", i));
        let resp = ui.interact(r.intersect(view), id, Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, i == g.step, &s.label));
        let on = widgets::anim(ui, id.with("on"), i == g.step && !g.done, 0.2);
        let h = widgets::hover_css(ui, &resp);
        let line = lerp_color(t.line2, t.text, on);
        p.rect(r, cr(15.0), lerp_color(t.surface, t.bg2, 0.35 * h), Stroke::new(1.0 + on, line), StrokeKind::Inside);
        let mut c = widgets::child(ui, view, ("step-pic", i));
        c.set_clip_rect(view);
        picture(&mut c, cx, g, i, Rect::from_min_max(r.min + vec2(14.0, 9.0), r.max - vec2(14.0, 33.0)));
        let num = galley(ui, (i + 1).to_string(), sans(12.5, 560), lerp_color(t.muted, t.text, on));
        let name = galley_elide(ui, &s.label, sans(12.5, 580), lerp_color(t.text2, t.text, on), STEP.x - 24.0);
        put(&p, r.min + vec2(12.0, 17.0), Align2::LEFT_CENTER, num);
        put(&p, pos2(x, r.bottom() - 18.0), Align2::CENTER_CENTER, name);
        if resp.clicked() {
            to = Some(i);
        }
    }
    // What is at its ends goes into the card's own colour.
    let solid = crate::theme::mix(alpha(t.raised, 1.0 / (t.raised.a() as f32 / 255.0)).to_opaque(), 1.0, t.viewer);
    for (a, b, on) in [(view.left(), view.left() + 46.0, true), (view.right(), view.right() - 46.0, true)] {
        if on {
            let mut m = egui::Mesh::default();
            let (y0, y1) = (top - 1.0, top + STEP.y + 1.0);
            for (x, c) in [(a, solid), (b, alpha(solid, 0.0))] {
                m.colored_vertex(pos2(x, y0), c);
                m.colored_vertex(pos2(x, y1), c);
            }
            m.add_triangle(0, 1, 2);
            m.add_triangle(1, 2, 3);
            p.add(Shape::mesh(m));
        }
    }
    // The marker, over it all.
    p.set_clip_rect(view.expand2(vec2(0.0, 8.0)));
    widgets::ruler_marker(&p, pos2(head, base + 3.0), vec2(0.0, 1.0), alpha(t.accent, if dragging { 1.0 } else { fade(head) }));

    // ---- along the strip
    let y = top + STEP.y / 2.0;
    for (x, icon, by) in [(dock.left() + 18.0, icons::CHEVRON_LEFT, -3.0), (dock.right() - 18.0, icons::CHEVRON_RIGHT, 3.0)] {
        let more = if by < 0.0 { g.strip_to > 0.0 } else { g.strip_to < end };
        if widgets::IconBtn::new(icon).size(30.0).icon_size(18.0).enabled(more).show(ui, pos2(x, y), ("along", by as i32)).clicked() {
            g.strip_to = (g.strip_to + by).clamp(0.0, end);
        }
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

    #[test]
    fn the_marker_starts_at_the_left_of_a_step() {
        let mut g = GuideState::default();
        g.go(0, 0.0);
        assert_eq!(g.head.1, 0.0);
        // Again from the end, and then on.
        g.head_now = 2.0;
        g.go(0, 5.0);
        assert_eq!(g.head.1, 0.0);
        g.head_now = 0.8;
        g.go(1, 6.0);
        assert_eq!(g.head.1, 0.8);
    }

    fn seen_from(views: &[(f64, f64)]) -> Stage {
        Stage { label: String::new(), text: String::new(), pieces: vec![], before: vec![], views: views.iter().map(|v| ploceus_geom::v3(v.0, v.1, 0.5)).collect(), stuck: None }
    }

    #[test]
    fn moves_follow_each_other_and_the_ruler_has_a_line_for_each() {
        for n in 1..7 {
            let b = beats(&seen_from(&(0..n).map(|k| (1.0, (k / 2) as f64)).collect::<Vec<_>>()));
            assert_eq!(b.len(), n);
            assert!(b.windows(2).all(|w| w[0].end == w[1].start && w[0].turned > w[0].start));
            let all = b[n - 1].end;
            for (k, x) in b.iter().enumerate() {
                let line = (k + 1) as f32 / (n + 1) as f32;
                assert!((on_ruler(&b, x.end / all) - line).abs() < 1e-3, "{k} of {n}");
            }
            for q in [0.0, 0.2, 0.55, 0.93, 1.0] {
                assert!((off_ruler(&b, on_ruler(&b, q)) - q).abs() < 1e-3, "{q} of {n}");
            }
        }
        // Held at a line, it is still the move that line ends; and a line is found from near it.
        let b = beats(&seen_from(&[(1.0, 1.0), (1.0, -1.0), (1.0, 1.0)]));
        for k in 0..3 {
            assert_eq!(beat_at(&b, b[k].end / b[2].end), k);
            assert_eq!(tick_near(&[b.clone(), b.clone()], 1.0 + (k + 1) as f32 / 4.0 + 0.03, 0.06), Some((1, k)));
        }
        assert_eq!(tick_near(&[b.clone()], 0.02, 0.06), None);
        assert_eq!(tick_near(&[b], 0.375, 0.06), None);
        // The view turns only where it is another.
        let b = beats(&seen_from(&[(1.0, 1.0), (1.0, 1.0), (1.0, -1.0)]));
        assert!(b[1].turned - b[1].start < 0.4 && b[2].turned - b[2].start > 0.5);
    }

    #[test]
    fn going_through_the_steps() {
        let mut g = GuideState::default();
        g.go(0, 1.0);
        back(&mut g, 2.0);
        assert_eq!((g.step, g.done), (0, false));
        next(&mut g, 2, 3.0);
        assert_eq!((g.step, g.done), (1, false));
        next(&mut g, 2, 4.0);
        assert_eq!((g.step, g.done), (1, true));
        back(&mut g, 5.0);
        assert_eq!((g.step, g.done), (1, false));
        next(&mut g, 2, 6.0);
        next(&mut g, 2, 7.0);
        assert_eq!((g.step, g.done), (0, false));
    }

    #[test]
    fn a_new_build_keeps_the_step_by_its_name() {
        let stage = |l: &str| Stage { label: l.into(), ..seen_from(&[(0.0, -1.0)]) };
        let plan = |l: &[&str]| Plan { groups: vec![], names: vec![], guide: ploceus_eval::guide::Guide { stages: l.iter().map(|l| stage(l)).collect() } };
        let mut g = GuideState { step: 1, label: "Legs".into(), ..Default::default() };
        g.rebuilt(&plan(&["Body", "Motor", "Legs"]));
        assert_eq!(g.step, 2);
        g.label = "Tail".into();
        g.rebuilt(&plan(&["Body"]));
        assert_eq!(g.step, 0);
    }
}
