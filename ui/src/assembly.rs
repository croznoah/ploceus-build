//! The Model tab's card while it is on Motion: the design's joints. (The exploded view is
//! a tool in the model's toolbar.)
//!
//! Laid out as the parts menu is, in the same card (`model_view/deck.rs`). One card for each joint nothing else moves
//! (`ploceus_eval::drive::Input`), with what moves with it: a wheel that drives gears, a cam and
//! two linkages is one card. What stops has a slider over as far as it goes; what turns round and
//! round has a play button and its speed. The parts that move with it fold out under it, each with
//! what it does. The parts are posed by `drive::Moves`, the same values the build's motion check and `--pose` use. A
//! slider marks in red where that check found parts running into each other (W0570, W0720).

use std::collections::HashMap;

use egui::{Align2, Color32, CursorIcon, Id, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use glam::{Quat, Vec3};
use ploceus_eval::motion::JointKind;

use crate::app::App;
use crate::data::ModelKind;
use crate::model_view::lent::{Pages, Sliders};
use crate::dials;
use crate::icons;
use crate::slider::{self, Home};
use crate::theme::{Theme, alpha, sans};
use crate::model_view::deck::{Mode, Slot};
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
    crate::moving::poses(&b, &crate::moving::spread(&b, given(st, &b, weight)))
}

/// The card's own values, scaled by `weight`.
pub fn given<'a>(st: &AssemblyState, b: &'a crate::real::Build, weight: f32) -> HashMap<&'a str, f64> {
    let mut given: HashMap<&str, f64> = HashMap::new();
    for i in &b.inputs {
        let v = st.values.get(i.part.as_str()).copied().unwrap_or(0.0);
        let v = if i.endless && weight < 1.0 { within_a_turn(v) } else { v };
        given.insert(i.part.as_str(), (v * weight) as f64);
    }
    given
}

/// The places a design's parts pass through: each joint at steps of its whole range, or of a
/// turn, with the others where `values` has them.
pub(crate) fn reach(values: &HashMap<String, f32>, kind: ModelKind) -> Vec<Vec<(&'static str, Quat, Vec3)>> {
    const STEPS: usize = 12;
    let mut st = AssemblyState { values: values.clone(), ..Default::default() };
    let mut out = vec![];
    for j in joints(kind) {
        let now = st.value(&j);
        let (lo, hi) = if j.endless { (now, now + 360.0) } else { j.range };
        for i in 0..=STEPS {
            st.values.insert(j.name.to_string(), lo + (hi - lo) * i as f32 / STEPS as f32);
            out.push(poses(&st, kind, 1.0));
        }
        st.values.insert(j.name.to_string(), now);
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
    /// Whose moved parts are folded out.
    pub unfolded: Option<String>,
    /// What each part a joint moves does, and the build that is of.
    does: HashMap<String, (String, HashMap<String, (String, String)>)>,
    /// The height all of it takes, as last drawn, and how far it is scrolled.
    full: f32,
    scroll: f32,
    /// The part whose warning is to be clicked (`PLOCEUS_ACT=hit:door`).
    pub wants_hit: Option<String>,
    /// The design the values are for: another design starts at rest.
    project: Option<u32>,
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
    /// A joint's value (its rest value when untouched), inside its range.
    pub fn value(&self, j: &Joint) -> f32 {
        if j.endless {
            return self.values.get(j.name).copied().unwrap_or(j.rest);
        }
        let (lo, hi) = (j.range.0.min(j.range.1), j.range.0.max(j.range.1));
        self.values.get(j.name).copied().unwrap_or(j.rest).clamp(lo, hi)
    }

    /// How fast `joint` turns when it plays: the nearest there is to `rpm`.
    pub fn at_speed(&mut self, joint: &str, rpm: f32) {
        let k = SPEEDS.iter().position(|s| *s >= rpm).unwrap_or(SPEEDS.len() - 1);
        self.speed.insert(joint.into(), k);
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
        let t = ((now - r.start) as f32 / 0.24).clamp(0.0, 1.0);
        let remaining = 1.0 - widgets::cubic_out(t);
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

/// It turns, and so it is turned on a dial; what slides has a slider.
fn dialled(j: &Joint) -> bool {
    j.kind != JointKind::Slide && span(j).abs() >= 8.0 && (j.endless || span(j).abs() <= 360.0)
}

/// How a joint's dial is drawn: one that turns less than half round as wide as there is room for
/// beside its name, any other as a small wheel.
struct Dialled {
    r: f32,
    round: bool,
    /// From the top of the row to it, how far down its ends are, how wide it is.
    top: f32,
    sag: f32,
    wide: f32,
}

impl Dialled {
    fn of(j: &Joint) -> Dialled {
        let span = span(j).abs();
        if j.endless || span > 180.0 {
            return Dialled { r: 23.0, round: true, top: 4.0, sag: 46.0, wide: 50.0 };
        }
        let half = (span / 2.0).to_radians();
        let r = (62.0 / half.sin()).min(46.0 / (1.0 - half.cos())).min(240.0);
        Dialled { r, round: false, top: 11.0, sag: r * (1.0 - half.cos()), wide: 2.0 * r * half.sin() }
    }
}

/// How tall a movement's row is.
fn row_height(j: &Joint) -> f32 {
    if !dialled(j) {
        return ROW;
    }
    let d = Dialled::of(j);
    if d.round { ROW } else { (d.top + (d.sag + 25.0).max(33.0)).max(ROW) }
}

/// Where a dial ends, at the right: before what folds the row out, if that is there.
fn dial_end(j: &Joint, r: Rect) -> f32 {
    r.right() - if j.moves.is_empty() { IN + 2.0 } else { FOLD + 15.0 }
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

/// The heights of a movement's rows.
const ROW: f32 = 54.0;
/// From a row's edges to what is in it, on every row: under the first of the card's modes, and as
/// far in at the right.
const IN: f32 = 7.0;
/// Where names start, past the pictures.
const NAME: f32 = 57.0;
/// The middle of what folds out, under the card's own chevron.
const FOLD: f32 = 14.0;
/// The controls under a movement's name, a warning, and a moved part.
const CONTROL: f32 = 40.0;
const NOTE: f32 = 30.0;
/// A warning that opens its check, with a line under it that says so.
const HIT: f32 = 52.0;
const MOVED: f32 = 36.0;
const SEP: f32 = 13.0;

/// One movement's card being drawn: where, and what it draws with.
struct Draw<'a> {
    kind: ModelKind,
    theme: Color32,
    previews: &'a HashMap<(ModelKind, u32, &'static str), (egui::TextureId, egui::Vec2)>,
    /// The part the pointer is on.
    lit: Option<&'static str>,
    /// What its controls are named under: the same joint may be here and in the chat.
    at: Id,
    /// Too narrow for a joint's picture beside its name and its dial.
    bare: bool,
    /// What moves with a joint can be folded out under it.
    folds: bool,
    /// Where the agent had it, in the chat.
    home: Option<&'a Home>,
}

/// A joint's rows, as drawn.
struct Laid {
    /// Where they end.
    y: f32,
    /// What moves with it is to be folded out, or away.
    flip: bool,
    /// What it runs into was clicked: which of its collisions.
    hit: Option<Option<String>>,
}

impl Draw<'_> {
    fn id(&self, salt: impl std::hash::Hash + std::fmt::Debug) -> Id {
        self.at.with(salt)
    }

    /// All there is of one joint, between `left` and `right` from `y` down: its row with what moves it,
    /// what it runs into, and (`on`) the parts that move with it.
    #[allow(clippy::too_many_arguments)]
    fn joint(&mut self, ui: &mut Ui, st: &mut AssemblyState, joints: &[Joint], j: &Joint, (left, right): (f32, f32), mut y: f32, on: bool, now: f64) -> Laid {
        let row = |y: f32, h: f32| Rect::from_min_max(pos2(left, y), pos2(right, y + h));
        let v = st.value(j);
        let clash = !j.endless && clash_at(j, v).is_some();
        let ck = widgets::anim(ui, self.id(("assembly-clash", j.name)), clash, 0.16);
        let on = on && !j.moves.is_empty();
        let ok = widgets::anim(ui, self.id(("motion-unfold", j.name)), on, 0.2);
        let tall = row_height(j);
        let flip = self.title(ui, j, v, row(y, tall), ck, ok);
        if dialled(j) {
            self.dial(ui, st, joints, j, v, row(y, tall), now);
        }
        y += tall;
        if j.endless {
            self.play(ui, st, j, row(y, CONTROL));
        } else if !dialled(j) {
            self.slider(ui, st, joints, j, v, row(y, CONTROL), now);
        }
        y += if j.endless { CONTROL } else if dialled(j) { 0.0 } else { CONTROL - 6.0 };
        let mut hit = None;
        for (i, (text, other)) in warnings(j).into_iter().enumerate() {
            let asked = st.wants_hit.take_if(|n| n == j.name).is_some();
            if self.hit(ui, row(y, HIT), &text, &format!("{}-{i}", j.name)) || asked {
                hit = Some(other);
            }
            y += HIT;
        }
        if let Some(s) = &j.stopped_by {
            self.note(ui, row(y, NOTE), icons::LOCK, &format!("Stops where {} does", pretty(s)), &format!("{}-stop", j.name));
            y += NOTE;
        }
        if let Some(s) = &j.snap {
            self.note(ui, row(y, NOTE), icons::INFO, &pretty(s), &format!("{}-snap", j.name));
            y += NOTE;
        }
        if ok > 0.0 {
            if on
                && let Some(b) = crate::real::get(self.kind)
                && st.does.get(j.name).is_none_or(|d| d.0 != b.revision)
            {
                st.does.insert(j.name.to_string(), (b.revision.to_string(), doings(&b, j.name)));
            }
            let h = MOVED * j.moves.len() as f32;
            let clip = Rect::from_min_max(pos2(left, y), pos2(right, y + h * ok));
            let mut lui = widgets::child(ui, clip, ("motion-list", j.name));
            lui.multiply_opacity(widgets::slide_opacity(ok));
            let seen = lui.clip_rect();
            for (i, name) in j.moves.iter().enumerate() {
                let r = row(y + MOVED * i as f32, MOVED);
                if r.bottom() > seen.top() && r.top() < seen.bottom() {
                    self.moved(&lui, name, st.does.get(j.name).and_then(|d| d.1.get(name)), r);
                }
            }
            y += h * ok;
        }
        Laid { y, flip, hit }
    }

    fn picture(&self, p: &egui::Painter, name: &str, r: Rect) {
        let key = (self.kind, u32::from_be_bytes(self.theme.to_array()), crate::real::intern(name));
        if let Some((tex, size)) = self.previews.get(&key) {
            p.image(*tex, crate::viewer::thumb_rect(*size, r), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        }
    }

    /// The movement: its picture, its name over how much moves with it and, for what stops, where
    /// it is. It folds out the parts that move, as far as `open`. True when clicked.
    fn title(&mut self, ui: &mut Ui, j: &Joint, v: f32, r: Rect, warn: f32, open: f32) -> bool {
        let t = theme(ui.ctx());
        let (p, cy) = (&ui.painter().clone(), r.center().y);
        let n = j.moves.len();
        let folds = n > 0 && self.folds;
        let resp = ui.interact(r, self.id(("motion-title", j.name)), if folds { Sense::click() } else { Sense::hover() });
        let resp = if folds { resp.on_hover_cursor(CursorIcon::PointingHand) } else { resp };
        let hv = if folds { widgets::hover_css(ui, &resp) } else { 0.0 };
        p.rect_filled(r.shrink2(vec2(0.0, 2.0)), cr(13.0), alpha(t.accent_bg, hv));
        if !self.bare {
            self.picture(p, j.name, Rect::from_min_size(pos2(r.left() + IN, cy - 17.0), vec2(38.0, 34.0)));
        }
        let mut end = r.right() - IN;
        if folds {
            icons::paint_rotated(p, icons::CHEVRON_RIGHT, pos2(r.right() - FOLD, cy), 14.0, lerp_color(t.muted, t.text, hv), open * std::f32::consts::FRAC_PI_2);
            end = r.right() - FOLD - 7.0 - 8.0;
        }
        if !j.endless && !dialled(j) {
            let g = galley(ui, format!("{}{}", fixed1(v).replace('-', "−"), unit(j)), sans(13.0, 600), lerp_color(t.text, t.warn, warn));
            end = put(p, pos2(end, cy), Align2::RIGHT_CENTER, g).left() - 8.0;
        }
        if dialled(j) {
            end = dial_end(j, r) - Dialled::of(j).wide - 14.0;
        }
        if let Some(h) = self.home {
            end = h.button(ui, pos2(end, cy), self.id(("motion-home", j.name))) - 8.0;
        }
        let x = r.left() + if self.bare { IN } else { NAME };
        let name = galley_elide(ui, &j.label, sans(14.0, 600), t.text, end - x);
        if n > 0 {
            put(p, pos2(x, cy - 9.0), Align2::LEFT_CENTER, name);
            put(p, pos2(x, cy + 10.0), Align2::LEFT_CENTER, galley(ui, format!("Moves {n} part{}", if n == 1 { "" } else { "s" }), sans(12.5, 480), t.muted));
        } else {
            put(p, pos2(x, cy), Align2::LEFT_CENTER, name);
        }
        if resp.hovered() {
            self.lit = Some(j.name);
        }
        let clicked = resp.clicked();
        if let Some(a) = &j.about {
            resp.on_hover_text(a);
        }
        clicked
    }

    /// Play or pause, and how fast.
    fn play(&self, ui: &mut Ui, st: &mut AssemblyState, j: &Joint, r: Rect) {
        let t = theme(ui.ctx());
        let p = ui.painter().clone();
        let r = Rect::from_min_max(pos2(r.left() + IN, r.top() + 2.0), pos2(r.right() - IN, r.bottom() - 6.0));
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
            let resp = ui.interact(b, self.id(("motion-speed", j.name, tip)), if on { Sense::click() } else { Sense::hover() });
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, on, tip));
            let hv = if on { widgets::hover_css(ui, &resp) } else { 0.0 };
            p.rect_filled(b, cr(13.0), alpha(t.bg2, hv));
            icons::paint(&p, icon, b.center(), 12.0, alpha(lerp_color(t.text2, t.text, hv), if on { 1.0 } else { 0.35 }));
            widgets::ring(&p, &resp, b, 13.0, t.accent);
            if on && resp.on_hover_cursor(CursorIcon::PointingHand).on_hover_text(tip).clicked() {
                to = next;
            }
        }
        st.speed.insert(j.name.to_string(), to);
        put(&p, s.center(), Align2::CENTER_CENTER, galley(ui, format!("{} rpm", SPEEDS[to]), sans(12.5, 560), t.text));
    }

    /// A dial as wide as the joint really turns, at the right of its row, and how far it is.
    fn dial(&self, ui: &mut Ui, st: &mut AssemblyState, joints: &[Joint], j: &Joint, v: f32, r: Rect, now: f64) {
        let t = theme(ui.ctx());
        let d = Dialled::of(j);
        let c = pos2(self::dial_end(j, r) - d.wide / 2.0, r.top() + d.top + d.r);
        let marks: Vec<(f32, f32)> = j.clashes.iter().map(|c| (c.from, c.to)).collect();
        let of = dials::Turn { range: (j.range.0.min(j.range.1), j.range.0.max(j.range.1)), endless: j.endless, step: step_of(j), marks: &marks, mark: slider::AMBER };
        let mut nv = v;
        let resp = dials::turn(ui, &t, c, d.r, self.id(("assembly-dial", j.name)), &mut nv, &of);
        resp.widget_info(|| egui::WidgetInfo::slider(true, v as f64, &j.label));
        if resp.double_clicked() {
            st.start_reset(joints, Some(j.name), now);
        } else if resp.changed() {
            st.reset = None;
            st.playing.remove(j.name);
            st.values.insert(j.name.to_string(), nv);
        }
        if let Some((h, home)) = self.home.and_then(|h| Some((h, h.at?))) {
            let (a, b) = of.across(c, d.r, home);
            let (x, y) = of.across(c, d.r, st.value(j));
            h.mark(ui, (a, b), (a + (b - a) / 2.0).distance(x + (y - x) / 2.0), self.id(("motion-home", j.name)));
        }
        let p = ui.painter();
        if d.round {
            let shown = if j.endless { v.rem_euclid(360.0) } else { v };
            // (Centred on its figures: the degree sign hangs.)
            put(p, c + vec2(1.5, 0.0), Align2::CENTER_CENTER, galley(ui, format!("{shown:.0}°").replace('-', "−"), sans(11.5, 620), t.text));
            return;
        }
        put(p, pos2(c.x + 2.0, r.top() + d.top + d.sag.max(23.0)), Align2::CENTER_CENTER, galley(ui, format!("{}°", fixed1(v)), sans(15.0, 620), t.text));
        for (x, k) in [(j.range.0, -1.0f32), (j.range.1, 1.0)] {
            put(p, pos2(c.x + k * (d.wide / 2.0 - 8.0), r.top() + d.top + d.sag + 17.0), Align2::CENTER_CENTER, galley(ui, format!("{}°", fixed1(x)), sans(10.5, 500), t.muted));
        }
    }

    /// A slider between the ends of its range.
    fn slider(&self, ui: &mut Ui, st: &mut AssemblyState, joints: &[Joint], j: &Joint, v: f32, r: Rect, now: f64) {
        let t = theme(ui.ctx());
        let p = ui.painter().clone();
        let cy = r.top() + 15.0;
        let ends = [j.range.0, j.range.1].map(|x| galley(ui, format!("{}{}", fixed1(x), unit(j)), sans(11.5, 500), t.muted));
        let (a, b) = (ends[0].size().x, ends[1].size().x);
        let [lo, hi] = ends;
        put(&p, pos2(r.left() + IN, cy), Align2::LEFT_CENTER, lo);
        put(&p, pos2(r.right() - IN, cy), Align2::RIGHT_CENTER, hi);
        let sr = Rect::from_min_max(pos2(r.left() + IN + a + 8.0, cy - 8.0), pos2(r.right() - IN - b - 8.0, cy + 8.0));
        let at = |x: f32| (x - j.range.0) / span(j);
        let marks: Vec<(f32, f32)> = j.clashes.iter().map(|c| (at(c.from).clamp(0.0, 1.0), at(c.to).clamp(0.0, 1.0))).collect();
        let mut f = at(v).clamp(0.0, 1.0);
        // (Of what runs into nothing there is nothing to tell apart.)
        let free = (!marks.is_empty()).then_some((at(j.rest).clamp(0.0, 1.0), t.ok));
        let look = slider::Look { marks: &marks, mark: slider::AMBER, free, ..Default::default() };
        let resp = slider::show(ui, sr, self.id(("assembly-joint", j.name)), &mut f, &look);
        if resp.double_clicked() {
            st.start_reset(joints, Some(j.name), now);
        } else if resp.changed() {
            st.reset = None;
            let step = step_of(j);
            let nv = j.range.0 + (f * span(j) / step).round() * step;
            st.values.insert(j.name.to_string(), nv.clamp(j.range.0.min(j.range.1), j.range.0.max(j.range.1)));
        }
        if let Some((h, home)) = self.home.and_then(|h| Some((h, h.at?))) {
            h.on_slider(ui, sr, (at(home), at(st.value(j))), self.id(("motion-home", j.name)));
        }
    }

    /// One thing to know, in a tinted strip with its icon.
    fn note(&self, ui: &Ui, r: Rect, icon: &'static str, text: &str, salt: &str) {
        let t = theme(ui.ctx());
        let p = ui.painter();
        let r = Rect::from_min_max(pos2(r.left() + IN, r.top()), pos2(r.right() - IN, r.bottom() - 4.0));
        p.rect_filled(r, cr(9.0), t.accent_bg);
        let ink = t.text2;
        icons::paint(p, icon, pos2(r.left() + 15.0, r.center().y), 13.0, ink);
        let g = galley_elide(ui, text, sans(12.0, 540), ink, r.width() - 28.0 - 10.0);
        if g.elided {
            ui.interact(r, self.id(("motion-note", salt)), Sense::hover()).on_hover_text(text);
        }
        put(p, pos2(r.left() + 28.0, r.center().y), Align2::LEFT_CENTER, g);
    }

    /// What it runs into, with the way to its page in Checks. True when clicked.
    fn hit(&self, ui: &Ui, r: Rect, text: &str, salt: &str) -> bool {
        let t = theme(ui.ctx());
        let p = ui.painter();
        let r = Rect::from_min_max(pos2(r.left() + IN, r.top()), pos2(r.right() - IN, r.bottom() - 4.0));
        let resp = ui.interact(r, self.id(("motion-hit", salt)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{text}, view details")));
        let hv = widgets::hover_css(ui, &resp);
        p.rect_filled(r, cr(11.0), t.warn_bg);
        p.rect_filled(r, cr(11.0), alpha(t.warn, 0.08 * hv));
        let (x, cy) = (r.left() + 32.0, r.center().y);
        icons::paint(p, icons::TRIANGLE_ALERT, pos2(r.left() + 17.0, cy), 14.0, t.warn);
        let end = r.right() - 15.0;
        icons::paint(p, icons::CHEVRON_RIGHT, pos2(end, cy), 14.0, alpha(t.warn, 0.7 + 0.3 * hv));
        let g = galley_elide(ui, text, sans(12.0, 560), t.warn, end - 7.0 - x);
        let elided = g.elided;
        put(p, pos2(x, cy - 8.5), Align2::LEFT_CENTER, g);
        put(p, pos2(x, cy + 8.5), Align2::LEFT_CENTER, galley(ui, "View details", sans(11.5, 480), alpha(t.warn, 0.8)));
        let clicked = resp.clicked();
        if elided {
            resp.on_hover_text(text);
        }
        clicked
    }

    /// One moved part: its picture, its name and what it does.
    fn moved(&mut self, ui: &Ui, name: &str, does: Option<&(String, String)>, r: Rect) {
        let t = theme(ui.ctx());
        let p = ui.painter();
        let cy = r.center().y;
        let resp = ui.interact(r, self.id(("motion-moved", name)), Sense::hover());
        let hv = widgets::anim_with(ui, resp.id.with("bg"), resp.hovered(), 0.15, widgets::css_ease);
        p.rect_filled(r.shrink2(vec2(0.0, 1.0)), cr(10.0), alpha(t.accent_bg, hv));
        if resp.hovered() {
            self.lit = Some(crate::real::intern(name));
        }
        self.picture(p, name, Rect::from_min_size(pos2(r.left() + IN + 5.0, cy - 12.0), vec2(28.0, 24.0)));
        let mut end = r.right() - IN;
        if let Some((short, words)) = does {
            end = put(p, pos2(end, cy), Align2::RIGHT_CENTER, galley(ui, short, sans(12.0, 500), t.muted)).left() - 8.0;
            resp.on_hover_text(words);
        }
        let x = r.left() + NAME;
        put(p, pos2(x, cy), Align2::LEFT_CENTER, galley_elide(ui, &pretty(name), sans(13.0, 540), t.text, end - x));
    }
}

/// Of `damper_rod (moving against damper_body)`: what is run into, and what runs into it where that
/// is not the joint's own part.
pub fn who_hits(other: &str) -> (&str, Option<&str>) {
    other.split_once(" (").map_or((other, None), |(w, m)| (w, m.trim_end_matches(')').rsplit(' ').next()))
}

/// What to say of the clashes: whom it runs into, and where if it stops. With each, which of the
/// joint's collisions it is of (`Collision::other`; none: of all the rest).
fn warnings(j: &Joint) -> Vec<(String, Option<String>)> {
    let mut out: Vec<(String, Vec<String>, String)> = vec![];
    for c in &j.clashes {
        let (who, moving) = who_hits(&c.other);
        let text = match moving {
            Some(m) => format!("{} hits {}", pretty(m), pretty(who)),
            None => format!("Hits {}", pretty(who)),
        };
        let at = format!("{} to {}{}", fixed1(c.from), fixed1(c.to), unit(j));
        match out.iter_mut().find(|o| o.0 == text) {
            Some(o) => o.1.push(at),
            None => out.push((text, vec![at], c.other.clone())),
        }
    }
    let all = out.len();
    let mut lines: Vec<_> = out.into_iter().take(if all > 3 { 2 } else { 3 }).map(|(t, at, other)| (if j.endless { t } else { format!("{t} from {}", at.join(", ")) }, Some(other))).collect();
    if all > 3 {
        lines.push((format!("{} more collisions", all - 2), None));
    }
    lines
}

/// The ways of all that moves, as far as `paths`, and where it runs into something: named while it does.
pub fn draw(p: &egui::Painter, t: &crate::theme::Theme, project: &dyn Fn(Vec3) -> Option<egui::Pos2>, b: &std::sync::Arc<crate::real::Build>, st: &AssemblyState, sees: (Vec3, Option<(Vec3, f32)>, &dyn Fn(&crate::real::Part) -> bool), paths: f32) {
    use crate::moving;
    let Some(traces) = moving::traced(b, p.ctx()) else { return };
    let given: HashMap<&'static str, f64> = given(st, b, 1.0).into_iter().map(|(k, v)| (crate::real::intern(k), v)).collect();
    let vals = moving::spread(b, given.iter().map(|(k, v)| (*k, *v)).collect());
    // (Checked with one thing moved at a time: with another moved that carries either part, there is no telling.)
    let holds = |h: &&moving::Hit| {
        let mut now: HashMap<&str, f64> = given.iter().map(|(k, v)| (*k, *v)).collect();
        now.insert(h.joint, h.start as f64);
        let (now, then) = (moving::spread(b, now), moving::moved(b, h.joint, h.start));
        [h.mover, h.other].iter().all(|n| {
            let ((q, a), (r, c)) = (moving::pose(b, n, &now), moving::pose(b, n, &then));
            q.abs_diff_eq(r, 1e-3) && a.distance(c) < 0.05
        })
    };
    let hits: Vec<&moving::Hit> = traces.hits.iter().flatten().filter(holds).collect();
    if paths > 0.0 {
        let front = traces.front(b, &vals, sees.0, sees.1, sees.2);
        for of in &traces.points {
            let clashes: Vec<(f32, f32)> = hits.iter().filter(|h| h.joint == of.joint && h.mover == of.part).map(|h| (h.from, h.to)).collect();
            let (q, at) = moving::pose(b, of.part, &vals);
            moving::draw_way(p, project, &moving::way(b, of, &given), &clashes, Some(q * of.at + at), &front, paths);
        }
    }
    for h in &hits {
        let Some(place) = &h.place else { continue };
        moving::draw_line(p, project, place, 1.0);
        let now = given.get(h.joint).copied().unwrap_or(0.0) as f32;
        let now = if b.inputs.iter().any(|i| i.part == h.joint && i.endless) { now.rem_euclid(360.0) } else { now };
        let k = widgets::tween(p.ctx(), sid(("hit-name", h.joint, h.mover, h.other, h.start.to_bits())), if now >= h.from - 1e-3 && now <= h.to + 1e-3 { 1.0 } else { 0.0 }, 0.16, widgets::ease);
        if k > 0.0 && let Some(at) = project(place.at) {
            let who = if h.mover == h.joint { format!("Hits {}", pretty(h.other)) } else { format!("{} hits {}", pretty(h.mover), pretty(h.other)) };
            moving::draw_name(p, t, at, &who, k);
        }
    }
}

/// Whether anything in the design moves.
pub fn moves(kind: ModelKind) -> bool {
    crate::real::get(kind).is_some_and(|b| !b.inputs.is_empty())
}

/// Turn what plays by itself on, or ease back what goes to rest: while Motion is up. Off it,
/// nothing plays, and every joint keeps its place for when it is back.
pub fn step(app: &mut App, ctx: &egui::Context, live: bool) {
    let Some((id, kind)) = app.current().map(|p| (p.id, p.model)) else { return };
    let st = &mut app.editor.model.assembly;
    if st.project.is_some_and(|p| p != id) {
        *st = AssemblyState::default();
    }
    st.project = Some(id);
    if !live {
        st.playing.clear();
    }
    if st.playing.is_empty() && st.reset.is_none() {
        return;
    }
    let (now, dt) = ctx.input(|i| (i.time, i.stable_dt));
    if st.step_reset(now) | st.step_play(&joints(kind), dt.min(0.1)) {
        ctx.request_repaint();
    }
}

/// How tall what the card says of a design with no joints is.
const STILL: f32 = 134.0;

/// What the card says while nothing in the design moves, as the ruler's does with nothing on it yet.
/// `come`: how far each of its lines is there.
fn nothing_moves(ui: &Ui, t: &Theme, card: Rect, top: f32, come: impl Fn(usize) -> f32) {
    let x = card.center().x;
    // (It turns as it comes to its size.)
    let there = widgets::spring(come(1));
    icons::paint_rotated(ui.painter(), icons::COG, pos2(x, top + 44.0), 24.0 * (0.4 + 0.6 * there), alpha(crate::model_view::ORANGE, come(1)), 1.6 * (there - 1.0));
    for (i, (at, text, font, ink)) in [(81.0, "Nothing moves yet", sans(14.0, 620), t.text), (105.0, "Ask in the chat to set its parts in motion", sans(12.5, 450), t.text2)].into_iter().enumerate() {
        let k = come(2 + i);
        put(ui.painter(), pos2(x, top + at + 16.0 * (1.0 - k)), Align2::CENTER_CENTER, galley(ui, text, font, alpha(ink, k)));
    }
}

/// The card's content, where `slot` has it. The part pointed at comes back.
pub fn show(app: &mut App, ui: &mut Ui, slot: &Slot) -> Option<&'static str> {
    let t = theme(ui.ctx());
    let Some(project) = app.current().cloned() else { return None };
    let joints = joints(project.model);
    let now = ui.input(|i| i.time);
    let ctx = ui.ctx().clone();
    let model = &mut app.editor.model;
    let mut draw = Draw { kind: project.model, theme: project.theme, previews: &model.previews, lit: None, at: Id::NULL, bare: false, folds: true, home: None };
    let (st, deck) = (&mut model.assembly, &mut model.deck);

    let moved = joints.iter().any(|j| st.value(j) != j.rest || st.playing.get(j.name) == Some(&true));
    let unfold = slot.open;
    // (While its shapes alone are there, what moves is not known yet.)
    let still = joints.is_empty() && crate::real::get(project.model).is_some_and(|b| !b.partial);
    if joints.is_empty() {
        (st.full, st.scroll) = (STILL, 0.0);
    }
    let body_h = st.full.min(slot.most());
    let card = slot.card(body_h);
    let w = card.width();
    let face = deck.face(ui, &t, Mode::Motion, slot, card);
    let mut cui = widgets::child(ui, face.clip.shrink(1.0), "motion-card");
    cui.multiply_opacity(face.opacity);

    // ---- top line
    let head = Rect::from_min_size(card.min, vec2(w, slot.head()));
    let p = cui.painter().clone();
    let mk = widgets::anim(&cui, sid("motion-moved-k"), moved, 0.16) * unfold;
    if mk > 0.0 {
        let br = Rect::from_center_size(slot.beside(head), vec2(28.0, 28.0));
        let resp = cui.interact(br, sid("motion-reset"), if moved { Sense::click() } else { Sense::hover() });
        let hv = if moved { widgets::hover_css(&cui, &resp) } else { 0.0 };
        p.rect_filled(br, cr(14.0), alpha(t.bg2, hv * mk));
        icons::paint(&p, icons::ROTATE_CCW, br.center(), 14.0, alpha(lerp_color(t.text2, t.text, hv), mk));
        widgets::ring(&p, &resp, br, 14.0, alpha(t.accent, mk));
        if moved && resp.on_hover_cursor(CursorIcon::PointingHand).on_hover_text("Back to where it is built").clicked() {
            st.start_reset(&joints, None, now);
            ctx.request_repaint();
        }
    }
    if unfold <= 0.0 {
        return None;
    }
    widgets::hline(&p, card.left() + 1.0, card.right() - 1.0, head.bottom() - 0.5, alpha(t.line, unfold));

    // ---- a card's worth for each movement, scrolling when there are many
    let body = Rect::from_min_max(pos2(card.left() + 1.0, head.bottom()), face.clip.max.min(card.max) - vec2(1.0, 1.0));
    let mut bui = widgets::child(&mut cui, body, "motion-rows");
    bui.multiply_opacity(unfold);
    let ui = &mut bui;
    if joints.is_empty() {
        if still {
            nothing_moves(ui, &t, card, head.bottom(), |i| deck.come(i));
        }
        return None;
    }
    if face.live && ui.rect_contains_pointer(body) {
        st.scroll -= ui.input(|i| i.smooth_scroll_delta.y);
    }
    st.scroll = st.scroll.clamp(0.0, (st.full - body_h).max(0.0));
    let (left, right) = (card.left() + 11.0, card.left() + slot.width - 11.0);
    let start = body.top() - st.scroll;
    let mut y = start + 6.0;
    let mut open = None;
    for (n, j) in joints.iter().enumerate() {
        if n > 0 {
            widgets::hline(ui.painter(), left + IN, right - IN, y + SEP / 2.0, t.line);
            y += SEP;
        }
        let on = st.unfolded.as_deref() == Some(j.name);
        let laid = draw.joint(ui, st, &joints, j, (left, right), y, on, now);
        if laid.flip {
            st.unfolded = (!on).then(|| j.name.to_string());
        }
        open = laid.hit.map(|other| (j.name, other)).or(open);
        y = laid.y;
    }
    y += 6.0;
    if (st.full - (y - start)).abs() > 0.1 {
        st.full = y - start;
        ctx.request_repaint();
    }
    let lit = draw.lit.filter(|_| face.live);
    if let Some((part, other)) = open {
        open_hit(app, project.id, part, other, now);
        ctx.request_repaint();
    }
    lit
}

/// What `part` runs into, in Checks.
fn open_hit(app: &mut App, design: u32, part: &'static str, other: Option<String>, now: f64) {
    app.editor.go("simulation");
    app.editor.model.deck.unfold();
    app.editor.simulation.open_hit(design, part, other, now);
}

// ---------------------------------------------------------------- in the chat

/// The Motion card's state while the chat is drawn, which has cards of its joints: what is moved in
/// the one is moved in the other.
pub(crate) struct Lent {
    design: u32,
    pub kind: ModelKind,
    theme: Color32,
    st: AssemblyState,
    previews: HashMap<(ModelKind, u32, &'static str), (egui::TextureId, egui::Vec2)>,
    pub joints: Vec<Joint>,
    /// The section, the same, the exploded view, the pages of the parts it has, and the numbers of
    /// the design.
    pub cut: crate::model_view::Opened,
    pub apart: crate::model_view::Pulled,
    pub pages: Option<Pages>,
    pub sliders: Option<Sliders>,
    /// A joint was moved: the model is to show it.
    moved: bool,
    hit: Option<(&'static str, Option<String>)>,
}

impl Lent {
    /// `parts`: those it has a card of. `numbers`: it has some of the design's.
    pub fn take(app: &mut App, parts: &[&str], numbers: bool, now: f64) -> Option<Lent> {
        let p = app.current()?;
        let (design, kind, theme) = (p.id, p.model, p.theme);
        let seen = app.editor.tab == "model";
        let (cut, apart) = (app.editor.model.lend_cut(design, kind, seen), app.editor.model.lend_apart(seen));
        let pages = if parts.is_empty() { None } else { Pages::take(app, parts) };
        let sliders = if numbers { Sliders::take(app, now) } else { None };
        let m = &mut app.editor.model;
        Some(Lent { design, kind, theme, cut, apart, pages, sliders, st: std::mem::take(&mut m.assembly), previews: std::mem::take(&mut m.previews), joints: joints(kind), moved: false, hit: None })
    }

    /// Back to the model, with what was done to it. Whether anything was.
    pub fn give_back(self, app: &mut App, ctx: &egui::Context, now: f64) -> bool {
        let m = &mut app.editor.model;
        (m.assembly, m.previews) = (self.st, self.previews);
        if self.moved {
            app.editor.go("motion");
        }
        if self.cut.moved && let Some(s) = self.cut.open {
            app.editor.go("model");
            app.editor.model.cut_at(s, self.design, now);
        }
        if self.apart.moved && let Some(a) = self.apart.open {
            app.editor.go("model");
            app.editor.model.pull_apart(a, now);
        }
        let mut used = self.moved || self.cut.moved || self.apart.moved || self.hit.is_some();
        used |= self.pages.is_some_and(|p| p.give_back(app, ctx, now));
        used |= self.sliders.is_some_and(|s| s.give_back(app, now));
        if let Some((part, other)) = self.hit {
            open_hit(app, self.design, part, other, now);
        }
        used
    }

    /// The top of a part's page at `at`. How tall that is.
    pub fn page(&mut self, ui: &mut Ui, t: &Theme, part: &'static str, at: egui::Pos2, w: f32) -> f32 {
        self.pages.as_mut().map_or(0.0, |p| p.show(ui, t, &self.previews, part, at, w))
    }

    /// The picture of a part.
    pub fn preview(&self, part: &'static str) -> Option<(egui::TextureId, egui::Vec2)> {
        self.previews.get(&(self.kind, u32::from_be_bytes(self.theme.to_array()), part)).copied()
    }

    /// The `n`th joint's rows, in the chat: all but what moves with it, which the model's own card
    /// has. `asked`: where the agent had it. Where they end, and whether the way back to that was taken.
    pub fn joint(&mut self, ui: &mut Ui, at: Id, n: usize, (left, right): (f32, f32), y: f32, asked: Option<f32>, now: f64) -> (f32, bool) {
        let home = asked.map(|v| {
            let j = &self.joints[n];
            Home::new(Some(v), (within(j, self.st.value(j)) - v).abs() > 0.25, place_text(j, v))
        });
        let mut draw = Draw { kind: self.kind, theme: self.theme, previews: &self.previews, lit: None, at, bare: right - left < 320.0, folds: false, home: home.as_ref() };
        let was = (self.st.values.clone(), self.st.playing.clone(), self.st.reset.is_some());
        let j = &self.joints[n];
        let laid = draw.joint(ui, &mut self.st, &self.joints, j, (left, right), y, false, now);
        self.moved |= was != (self.st.values.clone(), self.st.playing.clone(), self.st.reset.is_some());
        self.hit = laid.hit.map(|other| (j.name, other)).or(self.hit.take());
        (laid.y, home.is_some_and(|h| h.back.get()))
    }
}

/// The joint called `asked`: by its part, by what the card calls it, or by a part it moves.
pub(crate) fn joint_named<'a>(joints: &'a [Joint], asked: &str) -> Option<&'a Joint> {
    use crate::shows::same;
    let by = |f: &dyn Fn(&Joint) -> bool| joints.iter().find(|j| f(j));
    by(&|j| same(j.name, asked)).or_else(|| by(&|j| same(&j.label, asked))).or_else(|| by(&|j| j.moves.iter().any(|m| same(m, asked))))
}

/// Each joint of a design, and three quarters of the way it goes (for a screenshot's chat).
pub(crate) fn most_of_the_way(kind: ModelKind) -> Vec<(&'static str, f32)> {
    joints(kind).iter().map(|j| (j.name, j.range.0 + 0.75 * (j.range.1 - j.range.0))).collect()
}

/// How far it is, as the card says it: "90°", "12.5 mm".
pub(crate) fn place_text(j: &Joint, v: f32) -> String {
    format!("{}{}", fixed1(v), unit(j))
}

/// `v` as far as the joint goes, and as its card would have it.
pub(crate) fn within(j: &Joint, v: f32) -> f32 {
    if j.endless { within_a_turn(v) } else { v.clamp(j.range.0.min(j.range.1), j.range.0.max(j.range.1)) }
}

/// Show a joint on the model (none: all of them as they are): at `value`, or turning by itself.
pub(crate) fn show_joint(st: &mut AssemblyState, kind: ModelKind, asked: Option<&str>, value: Option<f32>, play: bool, now: f64) {
    let joints = joints(kind);
    let Some(j) = asked.and_then(|a| joint_named(&joints, a)) else { return };
    if let Some(v) = value {
        let from = if j.endless { within_a_turn(st.value(j)) } else { st.value(j) };
        st.playing.remove(j.name);
        st.reset = Some(Reset { start: now, moving: vec![(j.name, from, within(j, v))], only: Some(j.name) });
    } else if play && j.endless {
        st.reset = None;
        st.playing.insert(j.name.to_string(), true);
    }
}
