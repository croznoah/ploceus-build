//! The motion card over the model: the design's joints and the exploded view.
//!
//! The joints are the design's own (`assembly` lines, `ploceus_eval::motion`): dragging one
//! poses its part, the parts it carries, the joints mounted on it and the joints that follow
//! it, through `motion::world_pose`. Each track marks in red the ranges where the build's
//! motion check found the part running into another (its W0570 warnings).

use std::collections::HashMap;

use egui::{Align2, Color32, CursorIcon, Id, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use glam::{Mat3, Quat, Vec3};
use ploceus_eval::motion::JointKind;

use crate::app::App;
use crate::data::ModelKind;
use crate::icons;
use crate::params::{Ease, ease_at, slow, tween_mount, tween_on};
use crate::theme::{alpha, mono, sans};
use crate::widgets::{self, cr, galley, galley_elide, lerp_color, put, theme};

#[derive(Clone, Debug)]
pub struct Clash {
    pub from: f32,
    pub to: f32,
    pub other: String,
}

/// A joint the card drives: one that does not follow another.
#[derive(Clone, Debug)]
pub struct Joint {
    /// The moving part (joints are named by it).
    pub name: &'static str,
    pub label: String,
    pub kind: JointKind,
    pub range: (f32, f32),
    /// Parts are built at the joint's 0 (or the nearest end of its range).
    pub rest: f32,
    /// Joints that follow this one: part and ratio.
    pub followers: Vec<(String, f64)>,
    pub carries: Vec<String>,
    pub parent: Option<String>,
    pub clashes: Vec<Clash>,
    /// The motion check's note when it found a snap past another part.
    pub snap: Option<String>,
}

/// The joints the card drives, from the design's last good build.
fn joints(kind: ModelKind) -> Vec<Joint> {
    let Some(b) = crate::real::get(kind) else { return vec![] };
    b.joints
        .iter()
        .filter(|j| j.follows.is_none())
        .map(|j| {
            let range = (j.range.0 as f32, j.range.1 as f32);
            let prefix = format!("motion: {}", j.describe());
            Joint {
                name: crate::real::intern(&j.part),
                label: j.label.clone().unwrap_or_else(|| j.part.clone()),
                kind: j.kind.clone(),
                range,
                rest: 0f32.clamp(range.0.min(range.1), range.0.max(range.1)),
                followers: b.joints.iter().filter_map(|f| f.follows.as_ref().filter(|(l, _)| *l == j.part).map(|(_, r)| (f.part.clone(), *r))).collect(),
                carries: j.carries.clone(),
                parent: j.parent.clone(),
                clashes: b.collisions.iter().filter(|c| c.joint == j.part).map(|c| Clash { from: c.from as f32, to: c.to as f32, other: c.other.clone() }).collect(),
                snap: b.notes.iter().find(|n| n.starts_with(&prefix) && n.contains("snaps past")).map(|n| {
                    let i = n.find("snaps past").unwrap_or(0);
                    let s = &n[i..];
                    s.split(':').next().unwrap_or(s).replace('`', "")
                }),
            }
        })
        .collect()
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
    // Driven joints take the card's values; followers their leader's times the ratio.
    let mut vals: HashMap<&str, f64> = HashMap::new();
    for j in b.joints.iter().filter(|j| j.follows.is_none()) {
        let v = st.values.get(j.part.as_str()).copied().unwrap_or(0.0) as f64;
        vals.insert(j.part.as_str(), v * weight as f64);
    }
    for _ in 0..b.joints.len() {
        for j in &b.joints {
            if let Some((leader, ratio)) = &j.follows
                && let Some(&lv) = vals.get(leader.as_str())
            {
                vals.insert(j.part.as_str(), lv * ratio);
            }
        }
    }
    // Closed loops: the joints the card moved, solved through the loop by ploceus_eval (the same
    // solver as `ploceus render --pose`); the rest of the loop follows. Cached per pose.
    let mut solved: HashMap<String, f64> = HashMap::new();
    if let Some(m) = &b.loops {
        let mut given: Vec<(String, f64)> = vals.iter().filter(|(_, v)| v.abs() > 1e-9).map(|(k, v)| (k.to_string(), *v)).collect();
        given.sort_by(|a, b| a.0.cmp(&b.0));
        let key = format!("{kind:?} {given:?}");
        solved = LOOP_CACHE.with(|c| {
            let mut c = c.borrow_mut();
            if c.0 != key {
                // A pose the loop cannot reach (it locks, or two joints disagree) keeps the last one.
                if let Ok(p) = ploceus_eval::loops::pose(m, &given) {
                    *c = (key, p);
                }
            }
            c.1.clone()
        });
    }
    for (k, v) in &solved {
        if let Some(j) = b.joints.iter().find(|j| &j.part == k) {
            vals.insert(j.part.as_str(), *v);
        }
    }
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

thread_local! {
    static LOOP_CACHE: std::cell::RefCell<(String, HashMap<String, f64>)> = Default::default();
}

#[derive(Default)]
pub struct AssemblyState {
    /// Explode amount, 0..1.
    pub explode: f32,
    /// Joint (its part) -> value (absent = at rest).
    pub values: HashMap<String, f32>,
    reset: Option<Reset>,
    drag: Option<&'static str>,
    /// The design the values are for: another design starts at rest.
    project: Option<u32>,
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

    /// A joint's value (its rest value when untouched), inside its range.
    pub fn value(&self, j: &Joint) -> f32 {
        let (lo, hi) = (j.range.0.min(j.range.1), j.range.0.max(j.range.1));
        self.values.get(j.name).copied().unwrap_or(j.rest).clamp(lo, hi)
    }

    /// `resetMotion`: ease joints (all, or `only` one) and the explode back to
    /// rest over 240ms with cubicOut, as the old requestAnimationFrame loop did.
    fn start_reset(&mut self, joints: &[Joint], only: Option<&'static str>, now: f64) {
        let moving = joints
            .iter()
            .filter(|j| only.is_none_or(|o| o == j.name) && self.value(j) != j.rest)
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
    if s == "-0" { "0".into() } else { s }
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

/// The card, positioned inside the model workspace `rect`. Returns whether it
/// asked to close.
pub fn show(app: &mut App, ui: &mut Ui, rect: Rect) -> bool {
    let t = theme(ui.ctx());
    let Some(project) = app.current().cloned() else { return false };
    let joints = joints(project.model);
    let printed = crate::data::parts(project.model).iter().filter(|p| !p.reference).count();
    let now = ui.input(|i| i.time);
    let ctx = ui.ctx().clone();
    let open = app.editor.model.motion_open;
    let st = &mut app.editor.model.assembly;
    if st.project.is_some_and(|p| p != project.id) {
        st.values.clear();
        st.reset = None;
    }
    st.project = Some(project.id);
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
    let leaders: Vec<&Joint> = joints.iter().collect();
    // (warn, text, which `{#if}` branch drew it: a new branch is a new element)
    let notes_of = |st: &AssemblyState, j: &Joint| -> Vec<(bool, String, u8)> {
        let v = st.value(j);
        let mut out = vec![];
        if let Some(c) = clash_at(j, v) {
            out.push((true, format!("{} runs into {} here", j.name, c.other), 0));
        } else if !j.clashes.is_empty() {
            let at: Vec<String> = j.clashes.iter().map(|c| format!("{} at {} to {}{}", c.other, fixed1(c.from), fixed1(c.to), unit(j))).collect();
            out.push((true, format!("Runs into {}", at.join(", ")), 1));
        } else {
            out.push((false, "Hits nothing over its range".to_string(), 2));
        }
        if let Some(s) = &j.snap {
            out.push((false, format!("S{}", &s[1..]), 4));
        }
        if !j.followers.is_empty() {
            let driven: Vec<String> = j
                .followers
                .iter()
                .map(|(p, r)| if *r != 1.0 { format!("{p} (×{})", format!("{r:.3}").trim_end_matches('0').trim_end_matches('.')) } else { p.clone() })
                .collect();
            out.push((false, format!("Also moves {}", driven.join(", ")), 3));
        }
        if !j.carries.is_empty() {
            out.push((false, format!("Carries {}", j.carries.join(", ")), 5));
        }
        if let Some(p) = &j.parent {
            out.push((false, format!("Mounted on {p}"), 6));
        }
        // On a closed loop moved from another of its joints: where the loop puts it.
        if v.abs() < 1e-6
            && let Some(x) = LOOP_CACHE.with(|c| c.borrow().1.get(j.name).copied())
            && x.abs() > 1e-6
        {
            out.push((false, format!("The closed loop puts it at {}{}", fixed1(x as f32), unit(j)), 7));
        }
        out
    };
    let explode_h = if printed > 1 { 10.0 + top_h + 4.0 + 16.0 + 10.0 } else { 0.0 };
    let empty_h = if joints.is_empty() { 10.0 + small_h * 2.0 + 4.0 + 10.0 } else { 0.0 };
    let joint_h = |st: &AssemblyState, j: &Joint| 10.0 + top_h + 4.0 + 16.0 + 4.0 + small_h + notes_of(st, j).len() as f32 * (4.0 + small_h) + 10.0;
    let content_h = 34.0 + explode_h + empty_h + leaders.iter().map(|j| 1.0 + joint_h(st, j)).sum::<f32>();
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

        // Exploded view (with more than one printed part).
        if explode_h > 0.0 {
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
        }

        // No joints: say how to add them.
        if empty_h > 0.0 {
            if explode_h > 0.0 {
                widgets::hline(&p, l, r, y + 0.5, t.line);
                y += 1.0;
            }
            let small = sans(11.0, 400);
            put(&p, pos2(l + 8.0, y + 10.0), Align2::LEFT_TOP, galley(ui, "No joints in this design.", small.clone(), t.text2));
            put(&p, pos2(l + 8.0, y + 10.0 + small_h + 4.0), Align2::LEFT_TOP, galley_elide(ui, "An assembly block makes parts move.", small, t.muted, row_w));
            y += empty_h;
        }

        // Joints.
        for (ji, j) in leaders.iter().enumerate() {
            if ji > 0 || explode_h > 0.0 {
                widgets::hline(&p, l, r, y + 0.5, t.line);
                y += 1.0;
            }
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
            put(&p, pos2(rr.left() + 8.0, ty), Align2::LEFT_CENTER, galley_elide(ui, &j.label, sans(13.0, 550), t.text, row_w - vw - 8.0));
            let sr = Rect::from_min_size(pos2(rr.left() + 8.0, rr.top() + 10.0 + top_h + 4.0), vec2(row_w, 16.0));
            let at = |x: f32| (x - j.range.0) / span(j);
            let marks: Vec<(f32, f32)> = j.clashes.iter().map(|c| (at(c.from), at(c.to))).collect();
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
                let nv = (j.range.0 + nv.round() * step).clamp(j.range.0.min(j.range.1), j.range.0.max(j.range.1));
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
