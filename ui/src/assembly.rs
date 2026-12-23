//! The Motion tab's card over the model: the design's joints. (The exploded view is
//! the Assembled / Exploded switch in the model's toolbar.)
//!
//! Laid out as the parts menu is, in its place. One card for each joint nothing else moves
//! (`ploceus_eval::drive::Input`), with what moves with it: a wheel that drives gears, a cam and
//! two linkages is one card. What stops has a slider over as far as it goes; what turns round and
//! round has a play button and its speed. The parts that move with it fold out under it, each with
//! what it does. The parts are posed by `drive::Moves`, the same values the build's motion check and `--pose` use. A
//! slider marks in red where that check found parts running into each other (W0570, W0720).

use std::collections::HashMap;

use egui::{Align2, Color32, CursorIcon, Id, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use glam::{Mat3, Quat, Vec3};
use ploceus_eval::motion::JointKind;

use crate::app::App;
use crate::data::ModelKind;
use crate::icons;
use crate::tween::{Ease, ease_at, slow, tween_mount};
use crate::theme::{alpha, mono, sans};
use crate::model_view::menu::pretty;
use crate::widgets::{self, cr, galley, galley_elide, lerp_color, put, theme};

#[derive(Clone, Debug)]
pub struct Clash {
    pub from: f32,
    pub to: f32,
    pub other: String,
}

/// One thing to move by hand: a joint nothing else moves.
#[derive(Clone, Debug)]
pub struct Joint {
    /// The moving part (joints are named by it).
    pub name: &'static str,
    /// What it is, in the design's words or by its part.
    pub label: String,
    /// All the design says of it, when that is more than its label.
    pub about: Option<String>,
    pub kind: JointKind,
    pub range: (f32, f32),
    /// It turns round and round: played, not dragged.
    pub endless: bool,
    /// Parts are built at the joint's 0 (or the nearest end of its range).
    pub rest: f32,
    /// The parts that move with it: driven by it, and fixed to it.
    pub moves: Vec<String>,
    pub stopped_by: Option<String>,
    pub clashes: Vec<Clash>,
    /// The motion check's note when it found a snap past another part.
    pub snap: Option<String>,
}

/// What the card drives, from the design's last good build.
fn joints(kind: ModelKind) -> Vec<Joint> {
    let Some(b) = crate::real::get(kind) else { return vec![] };
    b.inputs
        .iter()
        .filter_map(|i| {
            let j = b.joints.iter().find(|j| j.part == i.part)?;
            let range = (i.range.0 as f32, i.range.1 as f32);
            let prefix = format!("motion: {}", j.describe());
            // "push forward: the wheels turn and the legs walk" is "Push forward" on the card.
            let said = j.label.as_deref().map(str::trim).filter(|l| !l.is_empty());
            let short = said.map(|l| l.split([':', ',', ';', '(']).next().unwrap_or(l).trim()).filter(|l| !l.is_empty());
            Some(Joint {
                name: crate::real::intern(&j.part),
                label: pretty(short.unwrap_or(&j.part)),
                about: said.filter(|l| Some(*l) != short).map(pretty),
                kind: j.kind.clone(),
                range,
                endless: i.endless,
                rest: 0f32.clamp(range.0.min(range.1), range.0.max(range.1)),
                moves: with_carried(&b, i),
                stopped_by: i.stopped_by.clone(),
                clashes: b.collisions.iter().filter(|c| c.joint == j.part).map(|c| Clash { from: c.from as f32, to: c.to as f32, other: c.other.clone() }).collect(),
                snap: b.notes.iter().find(|n| n.starts_with(&prefix) && n.contains("snaps past")).map(|n| {
                    let i = n.find("snaps past").unwrap_or(0);
                    let s = &n[i..];
                    s.split(':').next().unwrap_or(s).replace('`', "")
                }),
            })
        })
        .collect()
}

/// What an input moves: what it carries itself, then each driven part and what that carries.
fn with_carried(b: &crate::real::Build, i: &ploceus_eval::drive::Input) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    for name in std::iter::once(&i.part).chain(&i.moves) {
        let carried = b.joints.iter().find(|j| j.part == *name).map(|j| j.carries.as_slice()).unwrap_or_default();
        for p in std::iter::once(name).chain(carried).filter(|p| **p != i.part) {
            if !out.contains(p) {
                out.push(p.clone());
            }
        }
    }
    // (And what is mounted on any of those with a joint of its own.)
    loop {
        let more: Vec<String> = b.joints.iter().filter(|j| j.part != i.part && !out.contains(&j.part) && j.parent.as_ref().is_some_and(|p| *p == i.part || out.contains(p))).map(|j| j.part.clone()).collect();
        if more.is_empty() {
            return out;
        }
        out.extend(more);
    }
}

/// What each part an input moves does, in a few characters, and in words: "0.95×" for what turns
/// with it, "±26°" or "0 to 12 mm" for what goes to and fro. Empty for what only rides along.
fn doings(b: &crate::real::Build, input: &str) -> HashMap<String, (String, String)> {
    let Some(i) = b.inputs.iter().find(|i| i.part == input) else { return HashMap::new() };
    let Some(ij) = b.joints.iter().find(|j| j.part == input) else { return HashMap::new() };
    let moves = ploceus_eval::drive::Moves { joints: &b.joints, cycles: &b.cycles };
    // Ten turns of what turns round and round: enough for what it turns slowly.
    let (from, to, n) = if i.endless { (0.0, 3600.0, 720) } else { (i.range.0, i.range.1, 90) };
    let mut seen: HashMap<&str, (f64, f64, f64, f64)> = HashMap::new();
    for k in 0..=n {
        for (name, v) in moves.values(input, from + (to - from) * k as f64 / n as f64) {
            let e = seen.entry(name).or_insert((v, v, v, v));
            *e = (e.0.min(v), e.1.max(v), e.2, v);
        }
    }
    let lead = pretty(input);
    let mut out = HashMap::new();
    for name in &i.moves {
        let (Some(j), Some(&(lo, hi, first, last))) = (b.joints.iter().find(|j| &j.part == name), seen.get(name.as_str())) else { continue };
        let u = if j.kind == JointKind::Slide { " mm" } else { "°" };
        let net = (last - first).abs();
        let said = if i.endless && j.kind != JointKind::Slide && net > 1.0 && net >= (hi - lo) * 0.95 {
            let r = net / (to - from);
            let r = if r >= 0.1 { format!("{r:.2}") } else { format!("{r:.3}") };
            let r = r.trim_end_matches('0').trim_end_matches('.').to_string();
            let way = if (last < first) == (to < from) { "the same way" } else { "the other way" };
            (format!("{r}×"), if r == "1" { format!("Turns as {lead} does, {way} round") } else { format!("Turns {r} times for each turn of {lead}, {way} round") })
        } else {
            let (a, b) = (fixed1(lo as f32), fixed1(hi as f32));
            let verb = if j.kind == JointKind::Slide { "Slides" } else { "Swings" };
            let short = if (lo + hi).abs() < 0.06 { format!("±{b}{u}") } else { format!("{a} to {b}{u}") };
            (short, format!("{verb} from {a} to {b}{u}{}", if ij.kind != JointKind::Slide && i.endless { ", to and fro" } else { "" }))
        };
        out.insert(name.clone(), said);
    }
    out
}

/// A turn or less from rest, the way round it is nearer: many turns back in one go is a blur.
fn within_a_turn(v: f32) -> f32 {
    (v + 180.0).rem_euclid(360.0) - 180.0
}

/// Where each moved part is drawn: its rotation and translation (local to world), for the
/// joint values on the card scaled by `weight` (the card easing in and out).
pub fn poses(st: &AssemblyState, kind: ModelKind, weight: f32) -> Vec<(&'static str, Quat, Vec3)> {
    if weight <= 0.0 || st.values.is_empty() {
        return vec![];
    }
    let Some(b) = crate::real::get(kind) else { return vec![] };
    if b.joints.is_empty() {
        return vec![];
    }
    // The card's own values, and from them everything they move.
    let mut given: HashMap<&str, f64> = HashMap::new();
    for i in &b.inputs {
        let v = st.values.get(i.part.as_str()).copied().unwrap_or(0.0);
        let v = if i.endless && weight < 1.0 { within_a_turn(v) } else { v };
        given.insert(i.part.as_str(), (v * weight) as f64);
    }
    let vals = ploceus_eval::drive::Moves { joints: &b.joints, cycles: &b.cycles }.spread(given);
    let v3 = |p: ploceus_geom::Vec3| Vec3::new(p.x as f32, p.y as f32, p.z as f32);
    let mut out = vec![];
    for p in &b.parts {
        // A part moves with its own joint, or with the joint of the part that carries it.
        let carrier = if b.joints.iter().any(|j| j.part == p.name) {
            Some(p.name)
        } else {
            b.joints.iter().find(|j| j.carries.iter().any(|c| c == p.name)).map(|j| j.part.as_str())
        };
        let Some(c) = carrier else { continue };
        let f = ploceus_eval::motion::world_pose(&b.joints, c, &vals);
        let q = Quat::from_mat3(&Mat3::from_cols(v3(f.x), v3(f.y), v3(f.z))).normalize();
        let t = v3(f.origin);
        if q.abs_diff_eq(Quat::IDENTITY, 1e-6) && t.length() < 1e-6 {
            continue;
        }
        out.push((p.name, q, t));
    }
    out
}

#[derive(Default)]
pub struct AssemblyState {
    /// Joint (its part) -> value (absent = at rest).
    pub values: HashMap<String, f32>,
    reset: Option<Reset>,
    /// Turning by itself: joint (its part) -> how fast, as a place in `SPEEDS`.
    pub playing: HashMap<String, bool>,
    speed: HashMap<String, usize>,
    /// Folded to its top line.
    folded: bool,
    /// Whose moved parts are folded out.
    pub unfolded: Option<String>,
    /// What each moved part does, of the build and the input named.
    does: Option<(String, HashMap<String, (String, String)>)>,
    /// The height all of it takes, as last drawn, and how far it is scrolled.
    full: f32,
    scroll: f32,
    /// The design the values are for: another design starts at rest.
    project: Option<u32>,
    /// The fly-in/out progress last drawn.
    vis: f32,
}

/// Turns a minute the speed control steps through.
const SPEEDS: [f32; 8] = [1.0, 2.0, 5.0, 10.0, 20.0, 40.0, 80.0, 160.0];
const SPEED: usize = 3;

struct Reset {
    start: f64,
    /// (joint, value it started from)
    moving: Vec<(&'static str, f32, f32)>,
    only: Option<&'static str>,
}

impl AssemblyState {
    /// Drawn: the Motion tab is up, or the card is still flying out after it.
    /// model_view keeps calling `show` while this holds so the card can leave.
    pub fn shown(&self) -> bool {
        self.vis > 0.0
    }

    /// A joint's value (its rest value when untouched), inside its range.
    pub fn value(&self, j: &Joint) -> f32 {
        if j.endless {
            return self.values.get(j.name).copied().unwrap_or(j.rest);
        }
        let (lo, hi) = (j.range.0.min(j.range.1), j.range.0.max(j.range.1));
        self.values.get(j.name).copied().unwrap_or(j.rest).clamp(lo, hi)
    }

    /// Turn what is playing on by `dt` seconds. True while anything plays.
    fn step_play(&mut self, joints: &[Joint], dt: f32) -> bool {
        let mut any = false;
        for j in joints.iter().filter(|j| j.endless && self.playing.get(j.name) == Some(&true)) {
            let rpm = SPEEDS[self.speed.get(j.name).copied().unwrap_or(SPEED)];
            let v = self.value(j) + rpm * 6.0 * dt;
            self.values.insert(j.name.to_string(), v);
            any = true;
        }
        any
    }

    /// `resetMotion`: ease joints (all, or `only` one) back to
    /// rest over 240ms with cubicOut, as the old requestAnimationFrame loop did.
    fn start_reset(&mut self, joints: &[Joint], only: Option<&'static str>, now: f64) {
        let moving = joints
            .iter()
            .filter(|j| only.is_none_or(|o| o == j.name) && self.value(j) != j.rest)
            .map(|j| (j.name, if j.endless { within_a_turn(self.value(j)) } else { self.value(j) }, j.rest))
            .collect();
        match only {
            Some(o) => {
                self.playing.remove(o);
            }
            None => self.playing.clear(),
        }
        self.reset = Some(Reset { start: now, moving, only });
    }

    fn step_reset(&mut self, now: f64) -> bool {
        let Some(r) = &self.reset else { return false };
        let t = ((now - r.start) as f32 / (0.24 * slow())).clamp(0.0, 1.0);
        let remaining = 1.0 - ease_at(Ease::CubicOut, t);
        for (name, from, rest) in &r.moving {
            self.values.insert(name.to_string(), rest + (from - rest) * remaining);
        }
        if t >= 1.0 {
            if r.only.is_none() {
                self.values.clear();
            }
            self.reset = None;
        }
        true
    }
}

fn unit(j: &Joint) -> &'static str {
    if j.kind == JointKind::Slide { " mm" } else { "°" }
}

fn span(j: &Joint) -> f32 {
    let s = j.range.1 - j.range.0;
    if s == 0.0 { 1.0 } else { s }
}

/// Whole degrees; slides in steps that suit their travel.
fn step_of(j: &Joint) -> f32 {
    let s = span(j).abs();
    match j.kind {
        JointKind::Hinge | JointKind::Screw | JointKind::Ball => {
            if s > 20.0 {
                1.0
            } else {
                0.5
            }
        }
        JointKind::Slide => {
            if s > 50.0 {
                1.0
            } else if s > 10.0 {
                0.5
            } else {
                0.1
            }
        }
    }
}

/// JS `+Number(v).toFixed(1)`.
fn fixed1(v: f32) -> String {
    let s = format!("{v:.1}");
    let s = s.strip_suffix(".0").map(String::from).unwrap_or(s);
    if s == "-0" { "0".into() } else { s.replace('-', "−") }
}

fn clash_at(j: &Joint, v: f32) -> Option<&Clash> {
    j.clashes.iter().find(|c| v >= c.from - 1e-3 && v <= c.to + 1e-3)
}

fn sid(salt: impl std::hash::Hash + std::fmt::Debug) -> Id {
    Id::NULL.with(salt)
}

/// A native `<input type="range">` with `accent-color`: 16px tall, a 4px track
/// filled with the accent up to a 16px round thumb. Returns the response and
/// writes the new fraction (0..1) while dragged or clicked.
fn range_input(ui: &mut Ui, rect: Rect, id: Id, frac: &mut f32, accent: Color32, marks: &[(f32, f32)], warn: Color32) -> egui::Response {
    let t = theme(ui.ctx());
    let resp = ui.interact(rect, id, Sense::click_and_drag()).on_hover_cursor(CursorIcon::PointingHand);
    let (l, r) = (rect.left() + 8.0, rect.right() - 8.0);
    if resp.is_pointer_button_down_on() || resp.dragged() {
        if let Some(pp) = resp.interact_pointer_pos() {
            *frac = ((pp.x - l) / (r - l)).clamp(0.0, 1.0);
        }
    }
    let p = ui.painter();
    let cy = rect.center().y;
    let track = Rect::from_min_max(pos2(rect.left() + 1.0, cy - 2.0), pos2(rect.right() - 1.0, cy + 2.0));
    // Track pieces stop at the thumb so nothing overlaps while the card fades as a whole.
    let x = l + (r - l) * frac.clamp(0.0, 1.0);
    if x + 8.0 < track.right() {
        p.rect_filled(Rect::from_min_max(pos2(x + 8.0, track.top()), track.max), cr(2.0), t.line2);
    }
    if x - 8.0 > track.left() {
        p.rect_filled(Rect::from_min_max(track.min, pos2(x - 8.0, track.bottom())), cr(2.0), accent);
    }
    // `.marks`: clash spans, 4px, at least 3px wide.
    for (a, b) in marks {
        let x0 = l + (r - l) * a;
        let x1 = (l + (r - l) * b).max(x0 + 3.0);
        p.rect_filled(Rect::from_min_max(pos2(x0, cy - 2.0), pos2(x1, cy + 2.0)), cr(3.0), alpha(warn, 0.85));
    }
    p.circle_filled(pos2(x, cy), 8.0, accent);
    resp
}

/// The card's measures: those of the parts menu, which it stands in for.
const WIDTH: f32 = 300.0;
const HEAD: f32 = 44.0;
const HEAD_FOLDED: f32 = 36.0;
const ROW: f32 = 42.0;
/// The controls under a movement's name, a warning, and a moved part.
const CONTROL: f32 = 40.0;
const NOTE: f32 = 30.0;
const MOVED: f32 = 36.0;
const SEP: f32 = 13.0;

/// One movement's card being drawn: where, and what it draws with.
struct Draw<'a> {
    kind: ModelKind,
    theme: Color32,
    previews: &'a HashMap<(ModelKind, u32, &'static str), (egui::TextureId, egui::Vec2)>,
    /// The part the pointer is on.
    lit: Option<&'static str>,
}

impl Draw<'_> {
    fn picture(&self, p: &egui::Painter, name: &str, r: Rect) {
        let key = (self.kind, u32::from_be_bytes(self.theme.to_array()), crate::real::intern(name));
        if let Some((tex, size)) = self.previews.get(&key) {
            p.image(*tex, crate::viewer::thumb_rect(*size, r), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        }
    }

    /// The movement's picture, name and, for what stops, where it is.
    fn title(&mut self, ui: &Ui, j: &Joint, v: f32, r: Rect, warn: f32) {
        let t = theme(ui.ctx());
        let (p, cy) = (ui.painter(), r.center().y);
        self.picture(p, j.name, Rect::from_min_size(pos2(r.left() + 6.0, cy - 15.0), vec2(34.0, 30.0)));
        let mut end = r.right() - 8.0;
        if !j.endless {
            let g = galley(ui, format!("{}{}", fixed1(v), unit(j)), mono(12.0, 500), lerp_color(t.text2, t.warn, warn));
            end = put(p, pos2(end, cy), Align2::RIGHT_CENTER, g).left() - 8.0;
        }
        let x = r.left() + 52.0;
        put(p, pos2(x, cy), Align2::LEFT_CENTER, galley_elide(ui, &j.label, sans(13.5, 600), t.text, end - x));
        let resp = ui.interact(r, sid(("motion-title", j.name)), Sense::hover());
        if resp.hovered() {
            self.lit = Some(j.name);
        }
        if let Some(a) = &j.about {
            resp.on_hover_text(a);
        }
    }

    /// Play or pause, and how fast.
    fn play(&self, ui: &mut Ui, st: &mut AssemblyState, j: &Joint, r: Rect) {
        let t = theme(ui.ctx());
        let p = ui.painter().clone();
        let r = Rect::from_min_max(pos2(r.left() + 6.0, r.top() + 2.0), pos2(r.right() - 6.0, r.bottom() - 6.0));
        let cy = r.center().y;
        let playing = st.playing.get(j.name) == Some(&true);
        let (icon, word) = if playing { (icons::PAUSE, "Pause") } else { (icons::PLAY, "Play") };
        let b = Rect::from_min_max(r.min, pos2(r.center().x - 4.0, r.bottom()));
        let resp = widgets::Pill::new(word).primary().icon(icons::icon(icon).filled()).icon_size(11.0).show_in(ui, b);
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{word} {}", j.label)));
        if resp.clicked() {
            st.reset = None;
            st.playing.insert(j.name.to_string(), !playing);
            ui.ctx().request_repaint();
        }
        // The speed: a step down, what it is, a step up.
        let s = Rect::from_min_max(pos2(r.center().x + 4.0, r.top()), r.max);
        p.rect(s, cr(s.height() / 2.0), t.surface, Stroke::new(1.0, t.line2), StrokeKind::Inside);
        let k = st.speed.get(j.name).copied().unwrap_or(SPEED);
        let mut to = k;
        for (c, icon, on, tip, next) in [(s.left() + s.height() / 2.0, icons::MINUS, k > 0, "Slower", k.saturating_sub(1)), (s.right() - s.height() / 2.0, icons::PLUS, k + 1 < SPEEDS.len(), "Faster", k + 1)] {
            let b = Rect::from_center_size(pos2(c, cy), vec2(26.0, 26.0));
            let resp = ui.interact(b, sid(("motion-speed", j.name, tip)), if on { Sense::click() } else { Sense::hover() });
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, on, tip));
            let hv = if on { widgets::hover_css(ui, &resp) } else { 0.0 };
            p.rect_filled(b, cr(13.0), alpha(t.bg2, hv));
            icons::paint(&p, icon, b.center(), 12.0, alpha(lerp_color(t.text2, t.text, hv), if on { 1.0 } else { 0.35 }));
            if on && resp.on_hover_cursor(CursorIcon::PointingHand).on_hover_text(tip).clicked() {
                to = next;
            }
        }
        st.speed.insert(j.name.to_string(), to);
        put(&p, s.center(), Align2::CENTER_CENTER, galley(ui, format!("{} rpm", SPEEDS[to]), sans(12.5, 560), t.text));
    }

    /// A slider between the ends of its range.
    fn slider(&self, ui: &mut Ui, st: &mut AssemblyState, joints: &[Joint], j: &Joint, v: f32, r: Rect, warn: f32, now: f64) {
        let t = theme(ui.ctx());
        let p = ui.painter().clone();
        let cy = r.top() + 15.0;
        let ends = [j.range.0, j.range.1].map(|x| galley(ui, format!("{}{}", fixed1(x), unit(j)), sans(11.5, 500), t.muted));
        let (a, b) = (ends[0].size().x, ends[1].size().x);
        let [lo, hi] = ends;
        put(&p, pos2(r.left() + 8.0, cy), Align2::LEFT_CENTER, lo);
        put(&p, pos2(r.right() - 8.0, cy), Align2::RIGHT_CENTER, hi);
        let sr = Rect::from_min_max(pos2(r.left() + 8.0 + a + 8.0, cy - 8.0), pos2(r.right() - 8.0 - b - 8.0, cy + 8.0));
        let at = |x: f32| (x - j.range.0) / span(j);
        let marks: Vec<(f32, f32)> = j.clashes.iter().map(|c| (at(c.from).clamp(0.0, 1.0), at(c.to).clamp(0.0, 1.0))).collect();
        let mut f = at(v).clamp(0.0, 1.0);
        let resp = range_input(ui, sr, sid(("assembly-joint", j.name)), &mut f, lerp_color(t.accent, t.warn, warn), &marks, t.warn);
        if resp.double_clicked() {
            st.start_reset(joints, Some(j.name), now);
        } else if resp.is_pointer_button_down_on() || resp.dragged() {
            st.reset = None;
            let step = step_of(j);
            let nv = j.range.0 + (f * span(j) / step).round() * step;
            st.values.insert(j.name.to_string(), nv.clamp(j.range.0.min(j.range.1), j.range.0.max(j.range.1)));
        }
    }

    /// One thing to know, in a tinted strip with its icon.
    fn note(&self, ui: &Ui, r: Rect, warn: bool, icon: &'static str, text: &str, salt: &str) {
        let t = theme(ui.ctx());
        let p = ui.painter();
        let r = Rect::from_min_max(pos2(r.left() + 6.0, r.top()), pos2(r.right() - 6.0, r.bottom() - 4.0));
        p.rect_filled(r, cr(9.0), if warn { t.warn_bg } else { t.accent_bg });
        let ink = if warn { t.warn } else { t.text2 };
        icons::paint(p, icon, pos2(r.left() + 15.0, r.center().y), 13.0, ink);
        let g = galley_elide(ui, text, sans(12.0, 540), ink, r.width() - 28.0 - 10.0);
        if g.elided {
            ui.interact(r, sid(("motion-note", salt)), Sense::hover()).on_hover_text(text);
        }
        put(p, pos2(r.left() + 28.0, r.center().y), Align2::LEFT_CENTER, g);
    }

    /// The line that folds out what moves with it. True when clicked.
    fn moves(&self, ui: &Ui, j: &Joint, r: Rect, open: f32) -> bool {
        let t = theme(ui.ctx());
        let p = ui.painter();
        let cy = r.center().y;
        let resp = ui.interact(r, sid(("motion-moves", j.name)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        let hv = widgets::hover_css(ui, &resp);
        p.rect_filled(r.shrink2(vec2(0.0, 1.0)), cr(11.0), alpha(t.accent_bg, hv));
        let n = j.moves.len();
        let g = put(p, pos2(r.left() + 12.0, cy), Align2::LEFT_CENTER, galley(ui, "Moves", sans(12.5, 560), t.text2));
        let g = put(p, pos2(g.right() + 6.0, cy), Align2::LEFT_CENTER, galley(ui, format!("{n} part{}", if n == 1 { "" } else { "s" }), sans(12.5, 500), t.muted));
        icons::paint_rotated(p, icons::CHEVRON_RIGHT, pos2(r.right() - 13.0, cy), 14.0, lerp_color(t.muted, t.text, hv), open * std::f32::consts::FRAC_PI_2);
        // The first few, while the list is folded.
        let mut ps = p.clone();
        ps.multiply_opacity(1.0 - open);
        let fit = (((r.right() - 30.0 - g.right() - 10.0) / 26.0).max(0.0) as usize).min(5).min(n);
        for (i, name) in j.moves.iter().take(fit).enumerate() {
            let x = r.right() - 30.0 - 26.0 * (fit - i) as f32;
            self.picture(&ps, name, Rect::from_min_size(pos2(x, cy - 11.0), vec2(24.0, 22.0)));
        }
        resp.clicked()
    }

    /// One moved part: its picture, its name and what it does.
    fn moved(&mut self, ui: &Ui, name: &str, does: Option<&(String, String)>, r: Rect) {
        let t = theme(ui.ctx());
        let p = ui.painter();
        let cy = r.center().y;
        let resp = ui.interact(r, sid(("motion-moved", name)), Sense::hover());
        let hv = widgets::anim_with(ui, resp.id.with("bg"), resp.hovered(), 0.15, widgets::css_ease);
        p.rect_filled(r.shrink2(vec2(0.0, 1.0)), cr(10.0), alpha(t.accent_bg, hv));
        if resp.hovered() {
            self.lit = Some(crate::real::intern(name));
        }
        self.picture(p, name, Rect::from_min_size(pos2(r.left() + 18.0, cy - 12.0), vec2(28.0, 24.0)));
        let mut end = r.right() - 12.0;
        if let Some((short, words)) = does {
            end = put(p, pos2(end, cy), Align2::RIGHT_CENTER, galley(ui, short, sans(12.0, 500), t.muted)).left() - 8.0;
            resp.on_hover_text(words);
        }
        let x = r.left() + 56.0;
        put(p, pos2(x, cy), Align2::LEFT_CENTER, galley_elide(ui, &pretty(name), sans(13.0, 540), t.text, end - x));
    }
}

/// What to say of the clashes: whom it runs into, and where if it stops.
fn warnings(j: &Joint) -> Vec<String> {
    let mut out: Vec<(String, Vec<String>)> = vec![];
    for c in &j.clashes {
        let (who, moving) = c.other.split_once(" (").map_or((c.other.as_str(), None), |(w, m)| (w, m.trim_end_matches(')').rsplit(' ').next()));
        let text = match moving {
            Some(m) => format!("{} hits {}", pretty(m), pretty(who)),
            None => format!("Hits {}", pretty(who)),
        };
        let at = format!("{} to {}{}", fixed1(c.from), fixed1(c.to), unit(j));
        match out.iter_mut().find(|o| o.0 == text) {
            Some(o) => o.1.push(at),
            None => out.push((text, vec![at])),
        }
    }
    let all = out.len();
    let mut lines: Vec<String> = out.into_iter().take(if all > 3 { 2 } else { 3 }).map(|(t, at)| if j.endless { t } else { format!("{t} from {}", at.join(", ")) }).collect();
    if all > 3 {
        lines.push(format!("{} more collisions, listed in Checks", all - 2));
    }
    lines
}

/// The card, in the parts menu's place in the model workspace `rect`, `top` below its top edge.
/// `open` while the Motion tab is up; after that it fades out. The part pointed at comes back.
pub fn show(app: &mut App, ui: &mut Ui, rect: Rect, open: bool, top: f32) -> Option<&'static str> {
    let t = theme(ui.ctx());
    let project = app.current().cloned()?;
    let joints = joints(project.model);
    let now = ui.input(|i| i.time);
    let ctx = ui.ctx().clone();
    let model = &mut app.editor.model;
    let mut draw = Draw { kind: project.model, theme: project.theme, previews: &model.previews, lit: None };
    let st = &mut model.assembly;
    if st.project.is_some_and(|p| p != project.id) {
        *st = AssemblyState { vis: st.vis, folded: st.folded, ..Default::default() };
    }
    st.project = Some(project.id);
    if !open {
        st.playing.clear();
    }
    if st.step_reset(now) | st.step_play(&joints, ctx.input(|i| i.stable_dt).min(0.1)) {
        ctx.request_repaint();
    }
    let k = tween_mount(&ctx, sid("assembly-fly"), if open { 1.0 } else { 0.0 }, 0.2, Ease::CubicOut, Some(0.0));
    st.vis = k;
    if k <= 0.0 && !open {
        return None;
    }

    // It folds as the parts menu does.
    let unfold = widgets::anim(ui, sid("motion-open"), !st.folded, 0.24);
    let title = "Motion";
    let moved = joints.iter().any(|j| st.value(j) != j.rest || st.playing.get(j.name) == Some(&true));
    let folded_w = 14.0 + 22.0 + widgets::text_width(ui, title, sans(13.5, 650)) + 6.0 + 26.0 + 8.0;
    let w = folded_w + (WIDTH.min(rect.width() - 28.0) - folded_w) * unfold;
    let head_h = HEAD_FOLDED + (HEAD - HEAD_FOLDED) * unfold;
    let room = (rect.height() - top - 14.0 - HEAD).max(60.0);
    let body_h = st.full.min(room);
    let card = Rect::from_min_size(pos2(rect.left() + 14.0, rect.top() + top - 6.0 * (1.0 - k)), vec2(w, head_h + body_h * unfold));

    let mut cui = widgets::child(ui, card.expand(40.0), "motion-card");
    cui.multiply_opacity(k);
    let sh: Vec<egui::Shadow> = t.shadow().into_iter().map(|s| egui::Shadow { color: alpha(s.color, k), ..s }).collect();
    widgets::card_blur(cui.painter(), card, 18.0, t.raised, Some(t.line), &sh, 12.0);
    // Over the 3D view: takes drags too, so the view shows no grab through it.
    cui.interact(card, sid("assembly-bg"), Sense::click_and_drag());

    // ---- top line
    let head = Rect::from_min_size(card.min, vec2(w, head_h));
    let hy = head.center().y;
    let p = cui.painter().clone();
    icons::paint(&p, icons::MOVE3D, pos2(head.left() + 21.0, hy), 14.0, t.text);
    put(&p, pos2(head.left() + 36.0, hy), Align2::LEFT_CENTER, galley(&cui, title, sans(13.5, 650), t.text));
    let hit = cui.interact(head, sid("motion-head"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    let button = |ui: &mut Ui, cx: f32, icon: &'static str, turn: f32, op: f32, on: bool, salt: &str, tip: &str| {
        let br = Rect::from_center_size(pos2(cx, hy), vec2(26.0, 26.0));
        let resp = ui.interact(br, sid(("assembly-btn", salt)), if on { Sense::click() } else { Sense::hover() });
        let hv = if on { widgets::hover_css(ui, &resp) } else { 0.0 };
        p.rect_filled(br, cr(8.0), alpha(t.accent_bg, hv * op));
        icons::paint_rotated(&p, icon, br.center(), 14.0, alpha(lerp_color(t.muted, t.text, hv), op), turn);
        on && resp.on_hover_cursor(CursorIcon::PointingHand).on_hover_text(tip).clicked()
    };
    let turn = widgets::anim(&cui, sid("motion-chevron"), !st.folded, 0.22) * std::f32::consts::FRAC_PI_2;
    let fold = button(&mut cui, head.right() - 21.0, icons::CHEVRON_RIGHT, turn, 1.0, true, "fold", if st.folded { "Unfold" } else { "Fold" });
    if fold || hit.clicked() {
        st.folded = !st.folded;
    }
    let mk = widgets::anim(&cui, sid("motion-moved-k"), moved, 0.16) * unfold;
    if mk > 0.0 && button(&mut cui, head.right() - 21.0 - 28.0, icons::ROTATE_CCW, 0.0, mk, moved, "reset", "Back to where it is built") {
        st.start_reset(&joints, None, now);
    }
    if unfold <= 0.0 {
        return None;
    }
    widgets::hline(&p, card.left() + 1.0, card.right() - 1.0, head.bottom() - 0.5, alpha(t.line, unfold));

    // ---- a card's worth for each movement, scrolling when there are many
    let body = Rect::from_min_max(pos2(card.left() + 1.0, head.bottom()), card.max - vec2(1.0, 1.0));
    let mut bui = widgets::child(&mut cui, body, "motion-rows");
    bui.multiply_opacity(unfold);
    let ui = &mut bui;
    if ui.rect_contains_pointer(body) {
        st.scroll -= ui.input(|i| i.smooth_scroll_delta.y);
    }
    st.scroll = st.scroll.clamp(0.0, (st.full - body_h).max(0.0));
    let (left, right) = (card.left() + 8.0, card.left() + WIDTH.min(rect.width() - 28.0) - 8.0);
    let start = body.top() - st.scroll;
    let mut y = start + 6.0;
    let row = |y: f32, h: f32| Rect::from_min_max(pos2(left, y), pos2(right, y + h));
    if joints.is_empty() {
        put(ui.painter(), pos2(left + 6.0, y + 18.0), Align2::LEFT_CENTER, galley(ui, "Nothing moves in this design", sans(13.0, 560), t.text));
        put(ui.painter(), pos2(left + 6.0, y + 37.0), Align2::LEFT_CENTER, galley_elide(ui, "Ask for a hinge, a slide or gears", sans(12.5, 500), t.muted, right - left - 12.0));
        y += 54.0;
    }
    for (n, j) in joints.iter().enumerate() {
        if n > 0 {
            widgets::hline(ui.painter(), left + 6.0, right - 6.0, y + SEP / 2.0, t.line);
            y += SEP;
        }
        let v = st.value(j);
        let clash = !j.endless && clash_at(j, v).is_some();
        let ck = widgets::anim(ui, sid(("assembly-clash", j.name)), clash, 0.16);
        draw.title(ui, j, v, row(y, ROW), ck);
        y += ROW;
        if j.endless {
            draw.play(ui, st, j, row(y, CONTROL));
        } else {
            draw.slider(ui, st, &joints, j, v, row(y, CONTROL), ck, now);
        }
        y += if j.endless { CONTROL } else { CONTROL - 6.0 };
        for (i, text) in warnings(j).iter().enumerate() {
            draw.note(ui, row(y, NOTE), true, icons::TRIANGLE_ALERT, text, &format!("{}-{i}", j.name));
            y += NOTE;
        }
        if let Some(s) = &j.stopped_by {
            draw.note(ui, row(y, NOTE), false, icons::LOCK, &format!("Stops where {} does", pretty(s)), &format!("{}-stop", j.name));
            y += NOTE;
        }
        if let Some(s) = &j.snap {
            draw.note(ui, row(y, NOTE), false, icons::INFO, &pretty(s), &format!("{}-snap", j.name));
            y += NOTE;
        }
        if j.moves.is_empty() {
            continue;
        }
        let on = st.unfolded.as_deref() == Some(j.name);
        let ok = widgets::anim(ui, sid(("motion-unfold", j.name)), on, 0.2);
        if draw.moves(ui, j, row(y, MOVED), ok) {
            st.unfolded = (!on).then(|| j.name.to_string());
        }
        y += MOVED;
        if ok > 0.0 {
            let key = crate::real::get(project.model).map(|b| format!("{} {}", b.revision, j.name)).unwrap_or_default();
            if on && st.does.as_ref().is_none_or(|d| d.0 != key) {
                st.does = crate::real::get(project.model).map(|b| (key.clone(), doings(&b, j.name)));
            }
            let h = MOVED * j.moves.len() as f32;
            let clip = Rect::from_min_max(pos2(left, y), pos2(right, y + h * ok));
            let mut lui = widgets::child(ui, clip, ("motion-list", j.name));
            lui.multiply_opacity(widgets::slide_opacity(ok));
            for (i, name) in j.moves.iter().enumerate() {
                let r = row(y + MOVED * i as f32, MOVED);
                if r.bottom() > body.top() && r.top() < body.bottom() {
                    draw.moved(&lui, name, st.does.as_ref().filter(|d| d.0 == key).and_then(|d| d.1.get(name)), r);
                }
            }
            y += h * ok;
        }
    }
    y += 6.0;
    if (st.full - (y - start)).abs() > 0.1 {
        st.full = y - start;
        ctx.request_repaint();
    }
    draw.lit.filter(|_| open)
}
