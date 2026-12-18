//! The exploded-view and joints card over the model (`AssemblyControls.svelte`).
//!
//! Move the design's joints and pull it apart. Each joint's track marks in red
//! where the motion check found parts colliding, and the handle turns red there.
//! Joints are dummy data shaped like the old `out/assembly.json`.

use std::collections::HashMap;

use egui::{Align2, Color32, CursorIcon, Id, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};

use crate::app::App;
use crate::data::{self, ModelKind};
use crate::icons;
use crate::params::{Ease, ease_at, slow, tween_mount, tween_on};
use crate::theme::{alpha, mono, sans};
use crate::widgets::{self, cr, galley, galley_elide, lerp_color, put, theme};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum JointKind {
    Slider,
    Revolute,
}

#[derive(Clone, Debug)]
pub struct Clash {
    pub from: f32,
    pub to: f32,
    pub part: &'static str,
    pub other: &'static str,
}

/// One `panda.joint` from the design's assembly.
#[allow(dead_code)]
#[derive(Clone, Debug)]
pub struct Joint {
    pub name: &'static str,
    pub label: &'static str,
    pub parent: &'static str,
    pub child: &'static str,
    pub kind: JointKind,
    /// Unit axis the child moves along (slider) or turns about (revolute).
    pub axis: [f32; 3],
    pub range: (f32, f32),
    pub rest: f32,
    /// A coupled joint follows this one: rest + ratio × the leader's move.
    pub follows: Option<&'static str>,
    pub ratio: f32,
    /// None when collisions were not checked.
    pub clashes: Option<Vec<Clash>>,
    /// (clearance mm, at value)
    pub min_gap: Option<(f32, f32)>,
}

/// The design's joints (dummy data).
pub fn joints(kind: ModelKind) -> Vec<Joint> {
    match kind {
        ModelKind::SensorBox => vec![Joint {
            name: "lid_slide",
            label: "Sliding door",
            parent: "box",
            child: "lid",
            kind: JointKind::Slider,
            axis: [1.0, 0.0, 0.0],
            range: (0.0, 75.0),
            rest: 0.0,
            follows: None,
            ratio: 1.0,
            clashes: Some(vec![]),
            min_gap: Some((0.2, 0.0)),
        }],
        ModelKind::Latch => vec![Joint {
            name: "bar_slide",
            label: "Latch bar",
            parent: "keeper",
            child: "bar",
            kind: JointKind::Slider,
            axis: [1.0, 0.0, 0.0],
            range: (0.0, 40.0),
            rest: 0.0,
            follows: None,
            ratio: 1.0,
            clashes: Some(vec![Clash { from: 32.0, to: 40.0, part: "bar", other: "keeper" }]),
            min_gap: None,
        }],
        ModelKind::Enclosure => vec![Joint {
            name: "lid_hinge",
            label: "Lid",
            parent: "base",
            child: "lid",
            kind: JointKind::Revolute,
            axis: [0.0, 1.0, 0.0],
            range: (0.0, 110.0),
            rest: 0.0,
            follows: None,
            ratio: 1.0,
            clashes: None,
            min_gap: None,
        }],
        _ => vec![],
    }
}

#[derive(Default)]
pub struct AssemblyState {
    /// Explode amount, 0..1.
    pub explode: f32,
    /// Joint name -> value (absent = at rest).
    pub values: HashMap<String, f32>,
    reset: Option<Reset>,
    drag: Option<&'static str>,
    /// The fly-in/out progress last drawn.
    vis: f32,
}

struct Reset {
    start: f64,
    explode: f32,
    /// (joint, value it started from)
    moving: Vec<(&'static str, f32, f32)>,
    only: Option<&'static str>,
}

impl AssemblyState {
    /// Drawn: open, or still flying out after `motion_open` turned false.
    /// model_view keeps calling `show` while this holds so the card can leave.
    #[allow(dead_code)]
    pub fn shown(&self) -> bool {
        self.vis > 0.0
    }

    /// A joint's value (its rest value when untouched).
    pub fn value(&self, j: &Joint) -> f32 {
        self.values.get(j.name).copied().unwrap_or(j.rest)
    }

    /// `resetMotion`: ease joints (all, or `only` one) and the explode back to
    /// rest over 240ms with cubicOut, as the old requestAnimationFrame loop did.
    fn start_reset(&mut self, joints: &[Joint], only: Option<&'static str>, now: f64) {
        let moving = joints
            .iter()
            .filter(|j| j.follows.is_none() && only.is_none_or(|o| o == j.name) && self.value(j) != j.rest)
            .map(|j| (j.name, self.value(j), j.rest))
            .collect();
        self.reset = Some(Reset { start: now, explode: self.explode, moving, only });
    }

    fn step_reset(&mut self, now: f64) -> bool {
        let Some(r) = &self.reset else { return false };
        let t = ((now - r.start) as f32 / (0.24 * slow())).clamp(0.0, 1.0);
        let remaining = 1.0 - ease_at(Ease::CubicOut, t);
        if r.only.is_none() {
            self.explode = r.explode * remaining;
        }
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
    if j.kind == JointKind::Revolute { "°" } else { " mm" }
}

fn span(j: &Joint) -> f32 {
    let s = j.range.1 - j.range.0;
    if s == 0.0 { 1.0 } else { s }
}

/// Whole degrees; sliders in steps that suit their travel.
fn step_of(j: &Joint) -> f32 {
    let s = span(j);
    match j.kind {
        JointKind::Revolute => {
            if s > 20.0 {
                1.0
            } else {
                0.5
            }
        }
        JointKind::Slider => {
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
    if s == "-0" { "0".into() } else { s }
}

fn clash_at(j: &Joint, v: f32) -> Option<&Clash> {
    j.clashes.as_ref()?.iter().find(|c| v >= c.from - 1e-6 && v <= c.to + 1e-6)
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

/// The card, positioned inside the model workspace `rect`. Returns whether it
/// asked to close.
pub fn show(app: &mut App, ui: &mut Ui, rect: Rect) -> bool {
    let t = theme(ui.ctx());
    let Some(project) = app.current().cloned() else { return false };
    let joints = joints(project.model);
    let parts = data::parts(project.model);
    let name = |n: &str| parts.iter().find(|p| p.name == n).map(|p| p.label.to_string()).unwrap_or_else(|| n.to_string());
    let now = ui.input(|i| i.time);
    let ctx = ui.ctx().clone();
    let open = app.editor.model.motion_open;
    let st = &mut app.editor.model.assembly;
    if st.step_reset(now) {
        ctx.request_repaint();
    }

    // `transition:fly={{ y: -6, duration: 200, easing: cubicOut }}`, in and out:
    // translateY((1 - t) * -6px) and opacity t.
    let k = tween_mount(&ctx, sid("assembly-fly"), if open { 1.0 } else { 0.0 }, 0.2, Ease::CubicOut, Some(0.0));
    st.vis = k;
    if k <= 0.0 && !open {
        return false;
    }

    // `.assembly`: top 60, left 14, width min(280px, 100% - 28px); narrower
    // workspaces (container max-width 570) push it down under the toolbar.
    let narrow = rect.width() <= 570.0;
    let (top, below) = if narrow { (108.0, 270.0) } else { (60.0, 190.0) };
    let w = 280.0f32.min(rect.width() - 28.0);
    let x0 = rect.left() + 14.0;
    let y0 = rect.top() + top - 6.0 * (1.0 - k);
    let max_h = (rect.height() - below).max(60.0);

    // Measure the rows first.
    let inner_w = w - 2.0 - 12.0;
    let row_w = inner_w - 16.0;
    let top_h = galley(ui, "Ag", sans(13.0, 550), t.text).size().y;
    let small_h = galley(ui, "Ag", sans(11.0, 400), t.text).size().y;
    let leaders: Vec<&Joint> = joints.iter().filter(|j| j.follows.is_none()).collect();
    // (warn, text, which `{#if}` branch drew it: a new branch is a new element)
    let notes_of = |st: &AssemblyState, j: &Joint| -> Vec<(bool, String, u8)> {
        let v = st.value(j);
        let mut out = vec![];
        if let Some(c) = clash_at(j, v) {
            out.push((true, format!("{} hits {} here", name(c.part), name(c.other)), 0));
        } else if j.clashes.is_none() {
            out.push((false, "Collisions not checked".to_string(), 1));
        } else if let Some((mm, at)) = j.min_gap {
            out.push((false, format!("Minimum clearance {mm:.2} mm at {}{}", fixed1(at), unit(j)), 2));
        }
        let driven: Vec<String> = joints
            .iter()
            .filter(|k| k.follows == Some(j.name))
            .map(|k| {
                let label = if k.label.is_empty() { name(k.child) } else { k.label.to_string() };
                if k.ratio != 1.0 { format!("{label} (×{})", format!("{:.3}", k.ratio).trim_end_matches('0').trim_end_matches('.')) } else { label }
            })
            .collect();
        if !driven.is_empty() {
            out.push((false, format!("Also moves {}", driven.join(", ")), 3));
        }
        out
    };
    let explode_h = 10.0 + top_h + 4.0 + 16.0 + 10.0;
    let joint_h = |st: &AssemblyState, j: &Joint| 10.0 + top_h + 4.0 + 16.0 + 4.0 + small_h + notes_of(st, j).len() as f32 * (4.0 + small_h) + 10.0;
    let content_h = 34.0 + explode_h + leaders.iter().map(|j| 1.0 + joint_h(st, j)).sum::<f32>();
    let h = (1.0 + 6.0 + content_h + 8.0 + 1.0).min(max_h);
    let card = Rect::from_min_size(pos2(x0, y0), vec2(w, h));

    let mut cui = ui.new_child(egui::UiBuilder::new().max_rect(card).id_salt("assembly-card"));
    cui.set_clip_rect(card.intersect(ui.clip_rect()));
    cui.set_opacity(k);
    let sh: Vec<egui::Shadow> = t
        .shadow()
        .into_iter()
        .map(|mut s| {
            s.color = alpha(s.color, k);
            s
        })
        .collect();
    widgets::shadows(ui.painter(), card, cr(16.0), &sh);
    let p = cui.painter().clone();
    // `.assembly { background: var(--raised); backdrop-filter: blur(14px) }`.
    widgets::backdrop_blur(&p, card, 16.0, 14.0);
    p.rect_filled(card, cr(16.0), t.raised);
    // Over the 3D view: takes drags too, so the view shows no grab through it.
    cui.interact(card, sid("assembly-bg"), Sense::click_and_drag());

    let mut close = false;
    let l = card.left() + 1.0 + 6.0;
    let r = card.right() - 1.0 - 6.0;

    // ---- header: padding 4 2 4 8, 26px buttons
    let hy = card.top() + 1.0 + 6.0 + 4.0 + 13.0;
    icons::paint(&p, icons::MOVE3D, pos2(l + 8.0 + 7.0, hy), 14.0, t.text);
    let title = put(&p, pos2(l + 8.0 + 14.0 + 7.0, hy), Align2::LEFT_CENTER, galley(&cui, "Motion", sans(13.0, 650), t.text));
    if !joints.is_empty() {
        let n = joints.len();
        put(&p, pos2(title.right() + 7.0, hy), Align2::LEFT_CENTER, galley(&cui, format!("{n} joint{}", if n == 1 { "" } else { "s" }), sans(11.5, 400), t.muted));
    }
    let moved = st.explode > 0.0 || joints.iter().any(|j| st.value(j) != j.rest);
    let xc = r - 2.0 - 13.0;
    let btn = |ui: &mut Ui, cx: f32, icon: &'static str, size: f32, enabled: bool, salt: &str| {
        let br = Rect::from_center_size(pos2(cx, hy), vec2(26.0, 26.0));
        let id = sid(("assembly-btn", salt));
        let resp = ui.interact(br, id, if enabled { Sense::click() } else { Sense::hover() });
        // `.icon`: colour, background and opacity over 160ms (`ease`); `:disabled { opacity: .35 }`
        let hk = tween_on(ui, id.with("h"), enabled && resp.hovered(), 0.16, Ease::Css);
        let en = 0.35 + 0.65 * tween_on(ui, id.with("en"), enabled, 0.16, Ease::Css);
        if hk > 0.0 {
            p.rect_filled(br, cr(8.0), alpha(t.bg2, hk * en));
        }
        let fg = lerp_color(t.muted, t.text, hk);
        icons::paint(&p, icon, br.center(), size, alpha(fg, en));
        enabled && resp.on_hover_cursor(CursorIcon::PointingHand).clicked()
    };
    if btn(&mut cui, xc, icons::X, 14.0, true, "close") {
        close = true;
    }
    if btn(&mut cui, xc - 26.0 - 7.0, icons::ROTATE_CCW, 13.0, moved, "reset") {
        st.start_reset(&joints, None, now);
    }

    // ---- rows, scrolling when the card hits its max height
    let body = Rect::from_min_max(pos2(card.left() + 1.0, card.top() + 1.0 + 6.0 + 34.0), pos2(card.right() - 1.0, card.bottom() - 1.0 - 8.0));
    let mut bui = widgets::child(&mut cui, body, "assembly-rows");
    let st_ptr: &mut AssemblyState = st;
    egui::ScrollArea::vertical().id_salt("assembly-scroll").auto_shrink([false, false]).show(&mut bui, |ui| {
        let p = ui.painter().clone();
        let mut y = ui.max_rect().top();
        let row_rect = |y: f32, h: f32| Rect::from_min_max(pos2(l, y), pos2(r, y + h));
        let hover_bg = |ui: &Ui, rr: Rect, salt: &str| {
            let hov = ui.rect_contains_pointer(rr);
            // `.row:hover { background: var(--accent-bg) }`, 160ms `ease`
            let hk = tween_on(ui, sid(("assembly-row-h", salt)), hov, 0.16, Ease::Css);
            if hk > 0.0 {
                p.rect_filled(rr, cr(10.0), alpha(t.accent_bg, hk));
            }
        };

        // Exploded view.
        let rr = row_rect(y, explode_h);
        hover_bg(ui, rr, "explode");
        let ty = rr.top() + 10.0 + top_h / 2.0;
        let vg = galley(ui, format!("{}%", (st_ptr.explode * 100.0).round()), mono(11.5, 400), t.muted);
        let vw = vg.size().x;
        put(&p, pos2(rr.right() - 8.0, ty), Align2::RIGHT_CENTER, vg);
        put(&p, pos2(rr.left() + 8.0, ty), Align2::LEFT_CENTER, galley_elide(ui, "Exploded view", sans(13.0, 550), t.text, row_w - vw - 8.0));
        let sr = Rect::from_min_size(pos2(rr.left() + 8.0, rr.top() + 10.0 + top_h + 4.0), vec2(row_w, 16.0));
        let mut f = st_ptr.explode;
        let resp = range_input(ui, sr, sid("assembly-explode"), &mut f, t.accent, &[], t.warn);
        if resp.is_pointer_button_down_on() || resp.dragged() {
            st_ptr.reset = None;
            st_ptr.explode = (f * 100.0).round() / 100.0;
        }
        y = rr.bottom();

        // Joints.
        for j in &leaders {
            widgets::hline(&p, l, r, y + 0.5, t.line);
            y += 1.0;
            let hgt = joint_h(st_ptr, j);
            let rr = row_rect(y, hgt);
            hover_bg(ui, rr, j.name);
            let v = st_ptr.value(j);
            let clash = clash_at(j, v).is_some();
            // `.clash .val` and the range's `accent-color` turn warn over 160ms.
            let ck = tween_on(ui, sid(("assembly-clash", j.name)), clash, 0.16, Ease::Css);
            let ty = rr.top() + 10.0 + top_h / 2.0;
            let vg = galley(ui, format!("{}{}", fixed1(v), unit(j)), mono(11.5, 400), lerp_color(t.muted, t.warn, ck));
            let vw = vg.size().x;
            put(&p, pos2(rr.right() - 8.0, ty), Align2::RIGHT_CENTER, vg);
            let label = if j.label.is_empty() { j.name } else { j.label };
            put(&p, pos2(rr.left() + 8.0, ty), Align2::LEFT_CENTER, galley_elide(ui, label, sans(13.0, 550), t.text, row_w - vw - 8.0));
            let sr = Rect::from_min_size(pos2(rr.left() + 8.0, rr.top() + 10.0 + top_h + 4.0), vec2(row_w, 16.0));
            let at = |x: f32| (x - j.range.0) / span(j);
            let marks: Vec<(f32, f32)> = j.clashes.iter().flatten().map(|c| (at(c.from), at(c.to))).collect();
            let mut f = at(v).clamp(0.0, 1.0);
            let id = sid(("assembly-joint", j.name));
            let resp = range_input(ui, sr, id, &mut f, lerp_color(t.accent, t.warn, ck), &marks, t.warn);
            if resp.double_clicked() {
                st_ptr.start_reset(&joints, Some(j.name), now);
            } else if resp.is_pointer_button_down_on() || resp.dragged() {
                st_ptr.reset = None;
                st_ptr.drag = Some(j.name);
                let step = step_of(j);
                let nv = (j.range.0 + f * span(j) - j.range.0) / step;
                let nv = (j.range.0 + nv.round() * step).clamp(j.range.0, j.range.1);
                st_ptr.values.insert(j.name.to_string(), nv);
            }
            let mut ny = sr.bottom() + 4.0;
            // `.bounds`
            let small = sans(11.0, 400);
            put(&p, pos2(sr.left(), ny), Align2::LEFT_TOP, galley(ui, format!("{}{}", fixed1(j.range.0), unit(j)), small.clone(), t.muted));
            put(&p, pos2(sr.right(), ny), Align2::RIGHT_TOP, galley(ui, format!("{}{}", fixed1(j.range.1), unit(j)), small.clone(), t.muted));
            ny += small_h;
            for (warn, text, branch) in notes_of(st_ptr, j) {
                ny += 4.0;
                let mut x = sr.left();
                // `.note { animation: fade 150ms var(--ease) }` whenever a note element mounts.
                let fade = tween_mount(ui.ctx(), sid(("assembly-note", j.name, branch)), 1.0, 0.15, Ease::Var, Some(0.0));
                let color = alpha(if warn { t.warn } else { t.text2 }, fade);
                if warn {
                    icons::paint(&p, icons::CIRCLE_ALERT, pos2(x + 5.5, ny + small_h / 2.0), 11.0, color);
                    x += 11.0 + 4.0;
                }
                put(&p, pos2(x, ny), Align2::LEFT_TOP, galley_elide(ui, &text, small.clone(), color, sr.right() - x));
                ny += small_h;
            }
            y = rr.bottom();
        }
        ui.allocate_rect(Rect::from_min_max(pos2(l, ui.max_rect().top()), pos2(r, y)), Sense::hover());
    });

    cui.painter().rect_stroke(card, cr(16.0), Stroke::new(1.0, t.line), StrokeKind::Inside);
    close && open
}
