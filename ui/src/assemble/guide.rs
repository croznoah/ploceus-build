//! Build guide: the design going together step by step. Each step shows what is already there and
//! its own parts sliding in from where they come from; a strip of steps with a ruler over it is
//! what one goes through them by, or drags along.

use std::collections::HashMap;

use egui::{Align2, Color32, CursorIcon, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, Ui, Vec2, pos2, vec2};
use glam::Vec3;
use ploceus_eval::guide::Stage;

use super::plan::{self, Lot, Plan, Way, kit_name};
use super::{AssembleState, Cx, EDGE, WHOLE, cover, free, pressable, row, rule};
use crate::icons;
use crate::model_view::{GLIDE, glide_at};
use crate::theme::{alpha, sans};
use crate::viewer::{Camera, RenderOpts, Target, View, thumb_rect};
use crate::widgets::{self, Pill, cr, galley, galley_elide, lerp_color, put};

/// The step card's width.
const CARD: f32 = 292.0;
/// (In a narrow window it is beside the switch at the other side.)
fn card_width(ws: Rect) -> f32 {
    CARD.min(ws.width() - 2.0 * EDGE - 218.0).max(180.0)
}

const DOCK: f32 = 212.0;
/// The dock without its strip, in a low window.
const DOCK_LOW: f32 = 60.0;
const STEP: Vec2 = vec2(148.0, 110.0);
const PITCH: f32 = STEP.x + 10.0;
/// The ruler's lines to a step.
const TICKS: usize = 10;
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
    turn: Option<(f64, Camera, Camera)>,
    /// What the view was last framed for.
    framed: Option<(usize, bool, Vec2)>,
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
            framed: None,
            cube_drag: None,
            strip: 0.0,
            strip_to: 0.0,
            head: (-100.0, 0.5),
            head_now: 0.5,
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
        self.framed = None;
    }

    /// There is more to see now than when it was framed.
    pub fn reframe(&mut self) {
        self.framed = None;
    }

    /// Pictures of the steps are to be drawn again.
    pub fn redraw(&mut self, rs: &egui_wgpu::RenderState) {
        for (_, (t, _)) in self.thumbs.drain() {
            free(rs, &t);
        }
    }

    fn go(&mut self, step: usize, now: f64) {
        self.step = step;
        self.done = false;
        self.held = None;
        self.since = Some(now);
        self.strip_to = step as f32;
        self.head = (now, self.head_now);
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
            "parts" => self.parts_open = true,
            "tuck" => self.folded = true,
            "steps" => self.menu = Some("steps"),
            "speeds" => self.menu = Some("speeds"),
            _ => {}
        }
    }
}

/// How long the parts of a step take to go in: those of each turn after those of the one before.
fn length(turns: usize) -> f32 {
    0.9 + 0.7 * turns.saturating_sub(1) as f32
}

/// The turns of a step in order.
fn turns(s: &Stage) -> Vec<usize> {
    let mut t: Vec<usize> = s.pieces.iter().map(|p| p.turn).collect();
    t.sort_unstable();
    t.dedup();
    t
}

/// How far in the parts of turn `k` of `n` are when the step is `q` through.
fn local(q: f32, k: usize, n: usize) -> f32 {
    let one = 1.0 / (1.0 + 0.75 * n.saturating_sub(1) as f32);
    ((q - 0.75 * one * k as f32) / one).clamp(0.0, 1.0)
}

fn v3(v: ploceus_geom::Vec3) -> Vec3 {
    glam::vec3(v.x as f32, v.y as f32, v.z as f32)
}

/// What is there in a step: its own parts, and those before them.
fn there(cx: &Cx, i: usize) -> Vec<&'static str> {
    let s = &cx.s.plan.guide.stages[i];
    s.before.iter().copied().chain(s.pieces.iter().map(|p| p.item)).map(|it| kit_name(&cx.s.plan, it)).collect()
}

fn hidden(cx: &Cx, seen: &[&'static str]) -> Vec<&'static str> {
    cx.s.kit.build.parts.iter().map(|p| p.name).filter(|n| !seen.contains(n)).collect()
}

fn tints(cx: &Cx) -> Vec<(&'static str, Color32, f32)> {
    cx.one.map(|c| cx.s.kit.made.iter().map(|n| (*n, c, 1.0)).collect()).unwrap_or_default()
}

/// The points to frame these parts by, seen from `dir`.
fn points(cx: &Cx, names: &[&'static str], dir: Vec3) -> Vec<Vec3> {
    names.iter().filter_map(|n| cx.s.kit.build.part(n)).flat_map(|p| plan::extremes(p, dir)).collect()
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
    }
    g.label.clone_from(&stages[g.step].label);

    let low = ws.height() < 500.0;
    let dock = Rect::from_min_max(pos2(ws.left() + EDGE, ws.bottom() - EDGE - if low { DOCK_LOW } else { DOCK }), pos2(ws.right() - EDGE, ws.bottom() - EDGE));

    // ---- how far through the step is
    let s = &stages[g.step];
    let order = turns(s);
    let secs = length(order.len()) / SPEEDS[g.speed];
    let q = match (g.done, g.held) {
        (true, _) => 1.0,
        (_, Some(h)) => h,
        _ => widgets::play(ui.ctx(), g.since.unwrap_or(now), 0.25, secs, widgets::linear),
    };

    // ---- the view
    let names = if g.done { cx.s.kit.build.parts.iter().map(|p| p.name).collect() } else { there(cx, g.step) };
    let free_r = Rect::from_min_max(pos2(ws.left() + EDGE, ws.top() + EDGE + 38.0), pos2(ws.right() - EDGE, dock.top()));
    // In the middle of the stage, or as near to it as leaves it clear of the card.
    let clear = if g.folded { free_r.right() } else { free_r.right() - card_width(ws) - 14.0 };
    let wide = (clear - free_r.left()).min(free_r.height() * 1.25);
    let mid = Rect::from_center_size(pos2(free_r.center().x.min(clear - wide / 2.0), free_r.center().y), vec2(wide, free_r.height())).shrink2(vec2(10.0, 24.0));
    let want = (g.step, g.done, ws.size());
    if g.framed != Some(want) {
        let mut cam = Camera::from_dir(v3(if g.done { stages[n - 1].view } else { s.view }));
        cam.frame(&points(cx, &names, cam.dir()), ws.size(), mid.translate(-ws.min.to_vec2()));
        match g.framed {
            Some((_, _, size)) if size == ws.size() => g.turn = Some((now, g.view.cam, cam)),
            _ => {
                g.view.cam = cam;
                g.turn = None;
            }
        }
        g.framed = Some(want);
    }
    let resp = ui.interact(ws, ui.scope_id().with("guide-view"), Sense::click_and_drag());
    if resp.dragged() || resp.hovered() && ui.input(|i| i.smooth_scroll_delta.y != 0.0) {
        g.turn = None;
    }
    if let Some((at, from, to)) = g.turn {
        let k = widgets::play(ui.ctx(), at, 0.0, GLIDE, widgets::linear);
        let mut c = glide_at(&from, &to, k);
        c.shift = from.shift + (to.shift - from.shift) * widgets::smoothstep(k);
        g.view.cam = c;
        if k >= 1.0 {
            g.turn = None;
        }
    }
    if resp.hovered() || resp.dragged() {
        ui.ctx().set_cursor_icon(if resp.dragged() { CursorIcon::Grabbing } else { CursorIcon::Grab });
    }
    let mut o = RenderOpts { background: Some(t.viewer), dark: t.dark, edges, hidden: hidden(cx, &names), tints: tints(cx), opaque_refs: true, ..Default::default() };
    if !g.done && q < 1.0 {
        let shown = names.iter().filter_map(|n| cx.s.kit.build.part(n));
        let (lo, hi) = shown.fold((Vec3::MAX, Vec3::MIN), |(lo, hi), p| (lo.min(p.lo), hi.max(p.hi)));
        let across = (hi - lo).length();
        for p in &s.pieces {
            let name = kit_name(&cx.s.plan, p.item);
            let Some(part) = cx.s.kit.build.part(name) else { continue };
            let k = local(q, order.iter().position(|t| *t == p.turn).unwrap_or(0), order.len());
            let from = v3(p.from);
            // Far enough to be clear of what it goes into, and to see it move.
            let long = (part.hi - part.lo).dot(from.abs());
            let far = (long * 1.15).max(across * 0.22);
            o.offsets.push((name, from * far * (1.0 - widgets::cubic_in_out(k))));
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
        let corner = pos2(ws.right() - EDGE - 48.0, dock.top() - 54.0);
        if let Some(face) = crate::simulation::view_cube(ui, &mut g.view.cam, corner, &t, &mut g.cube_drag, &mut g.turn) {
            let mut to = g.view.cam;
            to.face(face);
            to.frame(&points(cx, &names, to.dir()), ws.size(), mid.translate(-ws.min.to_vec2()));
            g.turn = Some((now, g.view.cam, to));
        }
    }

    step_card(ui, cx, g, ws, dock.top());
    controls(ui, cx, g, dock, low, q, now);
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

fn step_card(ui: &mut Ui, cx: &mut Cx, g: &mut GuideState, ws: Rect, bottom: f32) {
    let t = cx.t.clone();
    let s = cx.s;
    let stage = &s.plan.guide.stages[g.step];
    let title = if g.done { format!("{} assembled", s.title) } else { stage.title.clone() };
    let said = if g.done { "Rotate the model to inspect it, or replay any step." } else { &stage.text };
    let parts = if g.done { vec![] } else { used(&s.plan, stage) };
    let id = ui.scope_id().with("step-card");
    let ctx = ui.ctx().clone();
    let w = card_width(ws);
    let head = 46.0;
    // As tall as it was last drawn, going there when that changes.
    let known = ctx.data(|d| d.get_temp::<f32>(id));
    let open = widgets::tween(&ctx, id.with("open"), if g.folded { 0.0 } else { 1.0 }, 0.28, widgets::ease);
    let tall = widgets::tween(&ctx, id.with("tall"), known.unwrap_or(120.0), 0.24, widgets::ease);
    // Folded, it is only as wide as its title.
    let name = galley_elide(ui, &title, sans(15.0, 650), t.text, w - 62.0);
    let slim = name.size().x + 66.0;
    let shown = tall.min(bottom - ws.top() - 2.0 * EDGE - head - 2.0);
    let r = Rect::from_min_max(pos2(ws.right() - EDGE - (slim + (w - slim) * open), ws.top() + EDGE), pos2(ws.right() - EDGE, ws.top() + EDGE + head + (shown + 2.0) * open));
    let mut child = widgets::child(ui, r.expand(40.0), "step-card");
    let ui = &mut child;
    widgets::card_blur(ui.painter(), r, 18.0, t.raised, Some(t.line), &t.shadow(), 12.0);
    cover(ui, r, "step-card");
    let cy = r.top() + head / 2.0 + 0.5;
    put(ui.painter(), pos2(r.left() + 17.0, cy), Align2::LEFT_CENTER, name);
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
    let area = Rect::from_min_max(pos2(r.right() - w + 1.0, r.top() + head), pos2(r.right() - 1.0, r.bottom() - 1.0));
    let mut body = widgets::child(ui, area, "step-body");
    body.multiply_opacity(open);
    body.style_mut().spacing.item_spacing = Vec2::ZERO;
    body.style_mut().spacing.scroll.bar_outer_margin = 2.0;
    let out = egui::ScrollArea::vertical().id_salt(("step", g.step, g.done)).auto_shrink([false, false]).show(&mut body, |ui| {
        let top = ui.cursor().top();
        let words = widgets::galley_lh(ui, said, sans(12.5, 480), t.text2, w - 36.0, 19.0, 40);
        let r = row(ui, words.size().y + 2.0);
        ui.painter().galley(r.min + vec2(1.0, 0.0), words, t.text2);
        if let Some(why) = stage.stuck.as_ref().filter(|_| !g.done) {
            let words = widgets::galley_lh(ui, why, sans(12.5, 520), t.warn, w - 36.0, 19.0, 12);
            let r = row(ui, words.size().y + 10.0);
            ui.painter().galley(r.min + vec2(1.0, 8.0), words, t.warn);
        }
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
        let y = r.center().y;
        let word = put(ui.painter(), pos2(r.left() + 1.0, y), Align2::LEFT_CENTER, galley(ui, "Parts", sans(12.5, 580), t.text));
        let up = widgets::anim(ui, id.with("up"), g.parts_open, 0.22);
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
        if g.parts_open {
            for (hw, head) in [(false, "Made parts"), (true, "Hardware")] {
                let some: Vec<_> = parts.iter().filter(|p| (p.0 == Way::Hardware) == hw).collect();
                if some.is_empty() {
                    continue;
                }
                rule(ui, &t);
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

fn controls(ui: &mut Ui, cx: &mut Cx, g: &mut GuideState, dock: Rect, low: bool, q: f32, now: f64) {
    let t = cx.t.clone();
    let s = cx.s;
    let stages = &s.plan.guide.stages;
    let n = stages.len();
    let mut child = widgets::child(ui, dock.expand(40.0), "dock");
    let ui = &mut child;
    widgets::card_blur(ui.painter(), dock, 22.0, t.raised, Some(t.line), &t.shadow(), 12.0);
    cover(ui, dock, "dock");
    let y = dock.top() + 30.0;
    let tight = dock.width() < 700.0;

    // ---- which step, and the list of them
    let slim = dock.width() < 580.0;
    let word = match (g.done, slim) {
        (true, _) => format!("{n} steps"),
        (_, true) => format!("{} / {n}", g.step + 1),
        _ => format!("Step {} of {n}", g.step + 1),
    };
    let ico = if slim { 0.0 } else { 23.0 };
    let word = galley(ui, word, sans(13.0, 580), t.text);
    let r = Rect::from_min_size(pos2(dock.left() + 14.0, y - 17.0), vec2(word.size().x + 45.0 + ico, 34.0));
    let steps_right = r.right();
    let resp = ui.interact(r, ui.scope_id().with("steps"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, "Steps"));
    let menu = egui::Popup::menu(&resp).align(egui::RectAlign::TOP_START).width(310.0).gap(10.0).frame(widgets::popup_frame(&t));
    let lit = widgets::anim(ui, resp.id.with("lit"), resp.hovered() || menu.is_open(), 0.16);
    ui.painter().rect_filled(r, cr(17.0), alpha(t.bg2, lit));
    if !slim {
        icons::paint(ui.painter(), icons::LIST, pos2(r.left() + 20.0, y), 15.0, t.text2);
    }
    put(ui.painter(), pos2(r.left() + 13.0 + ico, y), Align2::LEFT_CENTER, word);
    icons::paint(ui.painter(), icons::CHEVRON_DOWN, pos2(r.right() - 17.0, y), 14.0, t.muted);
    if g.menu == Some("steps") {
        egui::Popup::open_id(ui.ctx(), egui::Popup::default_response_id(&resp));
        g.menu = None;
    }
    let mut to = None;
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
                resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &s.title));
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
                put(ui.painter(), pos2(r.left() + 86.0, y), Align2::LEFT_CENTER, galley_elide(ui, &s.title, sans(13.0, if on { 640 } else { 540 }), t.text, r.width() - 118.0));
                if on {
                    icons::paint(ui.painter(), icons::CHECK, pos2(r.right() - 17.0, y), 14.0, t.text);
                }
                if resp.clicked() {
                    to = Some(i);
                }
            }
        });
    });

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
    if g.menu == Some("speeds") {
        egui::Popup::open_id(ui.ctx(), egui::Popup::default_response_id(&resp));
        g.menu = None;
    }
    menu.show(|ui| {
        ui.set_width(100.0);
        for (i, v) in SPEEDS.iter().enumerate() {
            if widgets::menu_item(ui, &t, &speed(*v), i == g.speed) {
                // (What is moving goes on from where it is.)
                let secs = length(turns(&stages[g.step]).len());
                g.since = Some(now - 0.25 - (q * secs / v) as f64);
                g.speed = i;
            }
        }
    });
    let x = r.left() - 9.0;
    ui.painter().line_segment([pos2(x, y - 9.0), pos2(x, y + 9.0)], Stroke::new(1.0, t.line2));
    let word = (!tight).then(|| galley(ui, "Replay step", sans(13.0, 560), t.text));
    let w = word.as_ref().map_or(0.0, |w| w.size().x + 8.0) + 38.0;
    let r = Rect::from_min_size(pos2(x - 8.0 - w, y - 16.0), vec2(w, 32.0));
    let again_left = r.left();
    let again = pressable(ui, r, "replay", &t);
    again.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Replay step"));
    icons::paint(ui.painter(), icons::ROTATE_CCW, pos2(r.left() + 19.0, y), 14.5, t.text2);
    if let Some(w) = word {
        put(ui.painter(), pos2(r.left() + 34.0, y), Align2::LEFT_CENTER, w);
    }
    if again.clicked() {
        g.go(g.step, now);
    }

    // ---- one back, one on
    let mid = dock.center().x;
    let font = sans(13.0, 600);
    let (label, icon) = if g.done { ("Start over", icons::ROTATE_CCW) } else if g.step + 1 == n { ("Finish", icons::CHECK) } else { ("Next step", icons::ARROW_RIGHT) };
    let prev = Pill::new(if slim { "" } else if tight { "Previous" } else { "Previous step" }).icon(icons::ARROW_LEFT).height(36.0).font(font.clone()).enabled(g.step > 0 || g.done);
    let on = Pill::new(label).icon_right(icon).height(36.0).font(font).primary();
    // (The next one stays under the pointer whatever it says.)
    let wide = Pill::new("Start over").icon_right(icon).height(36.0).font(sans(13.0, 600)).width(ui).max(if slim { 0.0 } else { 120.0 });
    let both = prev.width(ui) + 9.0 + wide;
    // (In the middle, or between the others when they leave no room there.)
    let x = (mid - both / 2.0).min(again_left - 8.0 - both).max(steps_right + 6.0);
    let pw = prev.width(ui);
    if prev.show_in(ui, Rect::from_min_size(pos2(x, y - 18.0), vec2(pw, 36.0))).clicked() {
        back(g, now);
    }
    if on.show_in(ui, Rect::from_min_size(pos2(x + pw + 9.0, y - 18.0), vec2(wide, 36.0))).clicked() {
        next(g, n, now);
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

    // ---- the ruler: steps are one apart, and what is under a step's middle is it put together
    let ruler = Rect::from_min_max(pos2(view.left(), view.top()), pos2(view.right(), view.top() + 28.0));
    let resp = ui.interact(ruler, held_id, Sense::click_and_drag());
    if resp.hovered() || resp.dragged() {
        ui.ctx().set_cursor_icon(CursorIcon::ResizeHorizontal);
    }
    if let Some(p) = resp.interact_pointer_pos().filter(|_| resp.dragged() || resp.is_pointer_button_down_on()) {
        let s = (g.strip + 0.5 + (p.x - view.center().x) / PITCH).clamp(0.0, n as f32 - 1e-3);
        let i = s as usize;
        g.step = i;
        g.done = false;
        g.held = Some((s.fract() / 0.5).min(1.0));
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
    } else if let Some(h) = g.held.filter(|_| resp.drag_stopped() || resp.clicked()) {
        // Let go, what is on its way goes on in.
        let secs = length(turns(&stages[g.step]).len()) / SPEEDS[g.speed];
        g.since = Some(now - 0.25 - (h * secs) as f64);
        g.held = None;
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
        g.step as f32 + 0.5 * q
    };
    let k = if dragging { 1.0 } else { widgets::play(ui.ctx(), g.head.0, 0.0, 0.3, widgets::smoothstep) };
    g.head_now = g.head.1 + (to - g.head.1) * k;
    // Its lines are as History's: each fifth a long one, and none under the marker.
    let head = at(g.head_now, g.strip);
    for k in 0..=(n * TICKS) {
        let x = at(k as f32 / TICKS as f32, g.strip);
        if x < view.left() || x > view.right() || (x - head).abs() < widgets::MARKER.y / 2.0 + 2.0 {
            continue;
        }
        let (len, c) = if k % 5 == 0 { (13.0, t.muted) } else { (6.5, t.line2) };
        p.line_segment([pos2(x, base - len), pos2(x, base)], Stroke::new(1.0, alpha(c, fade(x))));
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
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, i == g.step, &s.title));
        let on = widgets::anim(ui, id.with("on"), i == g.step && !g.done, 0.2);
        let h = widgets::hover_css(ui, &resp);
        let line = lerp_color(t.line2, t.text, on);
        p.rect(r, cr(15.0), lerp_color(t.surface, t.bg2, 0.35 * h), Stroke::new(1.0 + on, line), StrokeKind::Inside);
        let mut c = widgets::child(ui, view, ("step-pic", i));
        c.set_clip_rect(view);
        picture(&mut c, cx, g, i, Rect::from_min_max(r.min + vec2(14.0, 9.0), r.max - vec2(14.0, 33.0)));
        let num = galley(ui, (i + 1).to_string(), sans(12.5, 560), lerp_color(t.muted, t.text, on));
        let name = galley_elide(ui, &s.label, sans(12.5, 580), lerp_color(t.text2, t.text, on), STEP.x - 24.0 - num.size().x - 8.0);
        let w = num.size().x + 8.0 + name.size().x;
        let at = put(&p, pos2(x - w / 2.0, r.bottom() - 18.0), Align2::LEFT_CENTER, num);
        put(&p, pos2(at.right() + 8.0, r.bottom() - 18.0), Align2::LEFT_CENTER, name);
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
        let cam = Camera::from_dir(v3(cx.s.plan.guide.stages[i].view));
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
    fn turns_follow_each_other_and_all_end_in_place() {
        for n in 1..6 {
            for k in 0..n {
                assert_eq!(local(0.0, k, n), 0.0);
                assert!((local(1.0, k, n) - 1.0).abs() < 1e-5, "{k} of {n}");
            }
            if n > 1 {
                assert!(local(0.2, 0, n) > local(0.2, 1, n));
            }
        }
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
        let stage = |l: &str| Stage { label: l.into(), title: l.into(), text: String::new(), pieces: vec![], before: vec![], view: ploceus_geom::v3(0.0, -1.0, 0.0), stuck: None };
        let plan = |l: &[&str]| Plan { groups: vec![], names: vec![], guide: ploceus_eval::guide::Guide { stages: l.iter().map(|l| stage(l)).collect() } };
        let mut g = GuideState { step: 1, label: "Legs".into(), ..Default::default() };
        g.rebuilt(&plan(&["Body", "Motor", "Legs"]));
        assert_eq!(g.step, 2);
        g.label = "Tail".into();
        g.rebuilt(&plan(&["Body"]));
        assert_eq!(g.step, 0);
    }
}
