//! The printed parts on their beds: all beds beside each other, or one to turn and look at.

use egui::{Align2, Color32, CursorIcon, Pos2, Rect, Sense, Stroke, Ui, pos2, vec2};
use glam::{Vec3, vec3};

use super::kept::Kept;
use super::plan::{self, Bed, Lot, Way, plain_color};
use super::{Ask, Cx, EDGE, GAP, Shown, files, look, make, pressable, round_button, sheet};
use crate::data::ModelKind;
use crate::icons;
use crate::model_view::{GLIDE, glide_at};
use crate::theme::{Theme, sans};
use crate::viewer::{Camera, PLATE, RenderOpts, Renderer, View};
use crate::widgets::{self, galley, galley_elide, put};

/// The beds as they are shown.
#[derive(Default)]
pub struct Beds {
    /// The one that is open.
    pub open: Option<usize>,
    /// What `shown` was laid out for.
    of: Option<(ModelKind, [f64; 2], bool)>,
    shown: Vec<OnBed>,
    /// The open one's view, and of which bed.
    large: View,
    large_of: Option<(usize, egui::Vec2)>,
    /// How far down the stage it reaches as it was framed.
    foot: f32,
    flight: Flight,
}

/// A bed on its way from its place among the others to the whole stage, or back.
#[derive(Default)]
struct Flight {
    /// The one that is open, or was last.
    k: usize,
    /// How far it is: 0 among the others, 1 open.
    p: f32,
    /// When it was last drawn.
    pass: u64,
    /// Kept at this far (screenshot scenes).
    held: Option<f32>,
}

impl Flight {
    fn step(&mut self, open: Option<usize>, pass: u64, dt: f32) -> f32 {
        self.k = open.unwrap_or(self.k);
        let to = if open.is_some() { 1.0 } else { 0.0 };
        // (On coming back to this page it is where it is to be at once.)
        let away = pass > self.pass + 3;
        self.pass = pass;
        self.p = match self.held {
            Some(p) => p,
            None if away => to,
            None => (self.p + (to - self.p).clamp(-dt / GLIDE, dt / GLIDE)).clamp(0.0, 1.0),
        };
        self.p
    }
}

struct OnBed {
    bed: Bed,
    kind: ModelKind,
    names: Vec<&'static str>,
    /// The corners of what is on it, to frame it by.
    tall: f32,
    view: View,
}

/// The bed's size: the one chosen, or that of the design's printer.
pub fn size_of(s: &Shown, kept: &Kept) -> [f64; 2] {
    bed_of(&s.build, kept)
}

pub fn bed_of(b: &crate::real::Build, kept: &Kept) -> [f64; 2] {
    kept.bed.unwrap_or([b.machine.bed[0], b.machine.bed[1]])
}

impl Beds {
    /// Stop on the way to a bed (screenshot scenes).
    pub fn hold(&mut self, p: f32) {
        self.flight.held = Some(p.clamp(0.0, 1.0));
    }

    pub fn clear(&mut self, rs: &egui_wgpu::RenderState, renderer: &mut Renderer) {
        for b in self.shown.drain(..) {
            renderer.forget(b.kind);
            crate::real::Doc::forget(b.kind);
            if let Some(t) = &b.view.target {
                super::free(rs, t);
            }
        }
        self.of = None;
    }

    fn lay(&mut self, cx: &mut Cx, size: [f64; 2]) {
        let want = (cx.s.of, size, cx.one.is_some());
        if self.of == Some(want) {
            return;
        }
        self.clear(&cx.rs.clone(), cx.renderer);
        let b = &cx.s.build;
        self.shown = plan::beds(b, &cx.s.plan, size, cx.one.is_some())
            .into_iter()
            .map(|bed| {
                let on = plan::on_bed(b, &bed);
                let names = on.parts.iter().map(|p| p.name).collect();
                let tall = on.parts.iter().fold(0f32, |a, p| a.max(p.hi.z));
                OnBed { bed, names, tall, kind: crate::real::register(on), view: View::aimed(false) }
            })
            .collect();
        self.of = Some(want);
        self.large_of = None;
        if self.open.is_some_and(|k| k >= self.shown.len()) {
            self.open = None;
        }
    }
}

pub(crate) fn camera() -> Camera {
    // (From far off: near by, what is tall seems to hang over the bed's edge.)
    Camera { fov: 7.0, yaw: -1.2, pitch: 0.82, ..Camera::iso() }
}

/// Straight down on it, its front at the bottom.
fn above() -> Camera {
    Camera { yaw: -std::f32::consts::FRAC_PI_2, pitch: 1.55, ..camera() }
}

/// Part of the way from one view of a bed to another.
fn turning(from: &Camera, to: &Camera, p: f32) -> Camera {
    Camera { shift: from.shift + (to.shift - from.shift) * widgets::smoothstep(p), ..glide_at(from, to, p) }
}

/// Part of the way from a bed among the others to the same one open: it grows evenly.
fn flying(from: &Camera, to: &Camera, p: f32) -> Camera {
    let e = widgets::smoothstep(p);
    Camera { dist: 1.0 / (1.0 / from.dist + (1.0 / to.dist - 1.0 / from.dist) * e), ..turning(from, to, p) }
}

/// What a view of a bed has to have in it.
pub(crate) fn corners(size: [f64; 2], tall: f32, margin: f32) -> Vec<Vec3> {
    let (x, y) = (size[0] as f32 / 2.0 * margin, size[1] as f32 / 2.0 * margin);
    let mut v: Vec<Vec3> = [(-x, -y), (x, -y), (x, y), (-x, y)].map(|(x, y)| vec3(x, y, 0.0)).into();
    v.extend([(-x, -y), (x, -y)].map(|(x, y)| vec3(x, y, -PLATE)));
    // (What stands on it is in from its edge.)
    v.extend([(-x, -y), (x, -y), (x, y), (-x, y)].map(|(x, y)| vec3(x * 0.7, y * 0.7, tall)));
    v
}

fn opts(cx: &Cx, b: &OnBed, size: [f64; 2]) -> RenderOpts {
    RenderOpts {
        background: Some(cx.t.viewer),
        dark: cx.t.dark,
        plate: Some(size.map(|v| v as f32)),
        tints: cx.one.map(|c| b.names.iter().map(|n| (*n, c, 1.0)).collect()).unwrap_or_default(),
        ..Default::default()
    }
}

pub(super) fn show(ui: &mut Ui, cx: &mut Cx, st: &mut Beds, size: [f64; 2], ws: Rect, area: Rect, asks: &mut Vec<Ask>) {
    st.lay(cx, size);
    let p = st.flight.step(st.open, ui.ctx().cumulative_pass_nr(), ui.input(|i| i.stable_dt).min(0.05));
    if p > 0.0 && p < 1.0 {
        ui.ctx().request_repaint();
    }
    let from = if p < 1.0 { all(ui, cx, st, size, ws, area, asks) } else { None };
    if p > 0.0 {
        large(ui, cx, st, from, size, ws, area, asks);
    }
}

const PAGER: f32 = 30.0;

/// How wide the open bed's buttons are.
pub(super) fn tools_width(ui: &Ui, st: &Beds) -> f32 {
    let n = st.shown.len();
    make::bed_pills().iter().map(|p| p.width(ui) + 10.0).sum::<f32>() + if n > 1 { widgets::text_width(ui, &format!("{n} / {n}"), sans(12.5, 560)).ceil() + 2.0 * PAGER } else { -10.0 }
}

/// The open bed's buttons, from `right` to the left.
pub(super) fn tools(ui: &mut Ui, st: &mut Beds, usb: Option<make::Usb>, right: Pos2, asks: &mut Vec<Ask>) {
    let Some(k) = st.open else { return };
    let t = widgets::theme(ui.ctx());
    let [back, save] = make::bed_pills();
    let save = save.show_at(ui, right, Align2::RIGHT_CENTER);
    if save.clicked() {
        asks.push(Ask::Export(files::Want::Bed(k)));
    }
    let left = make::usb(ui, usb, save.rect, files::Want::Bed(k), asks);
    let back = back.show_at(ui, pos2(left - 10.0, right.y), Align2::RIGHT_CENTER);
    if back.clicked() {
        st.open = None;
    }
    if let Some(to) = sheet::pager(ui, pos2(back.rect.left() - 10.0, right.y - PAGER / 2.0), k, st.shown.len(), PAGER, t.bg2, ("Previous bed", "Next bed"), &t) {
        st.open = Some(to);
    }
}

/// A bed's colour, as a dot.
pub(super) fn dot(ui: &Ui, t: &Theme, c: egui::Pos2, r: f32, color: Color32) {
    ui.painter().circle(c, r, color, Stroke::new(1.0, t.line2));
}

fn color_of(cx: &Cx, b: &Bed) -> Color32 {
    cx.one.or(b.color).unwrap_or(crate::models::DEFAULT_COLOR)
}

/// What a bed is printed in, or what is wrong with it.
fn of_what(ui: &Ui, cx: &Cx, b: &Bed, w: f32) -> std::sync::Arc<egui::Galley> {
    let more = match cx.one.or(b.color) {
        _ if b.over && b.parts.len() == 1 => "The part is larger than this bed".to_string(),
        _ if b.over => "One part is larger than this bed".to_string(),
        Some(c) => format!("{} {}", plain_color(c), b.material),
        None => b.material.clone(),
    };
    galley_elide(ui, &more, sans(12.5, if b.over { 500 } else { 480 }), if b.over { cx.t.bad } else { cx.t.muted }, w)
}

/// "Bed 1 Pink PLA", under the open bed.
fn label(ui: &Ui, cx: &Cx, b: &Bed, k: usize, c: egui::Pos2) {
    let t = &cx.t;
    let name = galley(ui, format!("Bed {}", k + 1), sans(13.0, 650), t.text);
    let mat = of_what(ui, cx, b, 210.0);
    let x = c.x - (18.0 + name.size().x + 7.0 + mat.size().x) / 2.0;
    dot(ui, t, pos2(x + 5.0, c.y), 5.5, color_of(cx, b));
    let n = put(ui.painter(), pos2(x + 18.0, c.y), Align2::LEFT_CENTER, name);
    put(ui.painter(), pos2(n.right() + 7.0, c.y), Align2::LEFT_CENTER, mat);
}

/// The room a bed's name takes under it.
const LABEL: f32 = 46.0;

/// From a card's edge to the bed on it.
const IN: f32 = 14.0;

/// How far a bed is on its way to being open when the others are gone.
const OTHERS: f32 = 0.5;

/// Where a bed is among the others: how it is seen there from the whole stage, and where its name is.
struct Place {
    cam: Camera,
    name: egui::Pos2,
}

/// All of them. The one that is on its way is left out, and its place returned.
#[allow(clippy::too_many_arguments)]
fn all(ui: &mut Ui, cx: &mut Cx, st: &mut Beds, size: [f64; 2], ws: Rect, area: Rect, asks: &mut Vec<Ask>) -> Option<Place> {
    let n = st.shown.len();
    if n == 0 {
        return None;
    }
    let gone = (st.flight.p > 0.0).then_some(st.flight.k);
    let mut place = None;
    let more = cx.s.plan.groups.iter().filter(|g| g.way != Way::Hardware).count() > 1;
    let mut c = widgets::child(ui, area, "all-beds");
    c.multiply_opacity((1.0 - st.flight.p / OTHERS).max(0.0));
    egui::ScrollArea::vertical().id_salt("all-beds").auto_shrink([false, false]).show(&mut c, |ui| {
        if more && make::heading(ui, cx, Way::Printed) {
            asks.push(Ask::Export(files::Want::Group(Way::Printed)));
        }
        // (In line with the cards of what is made another way, where there are any under them.)
        let full = ui.available_width() - 2.0;
        let fit = make::columns(full);
        let cols = if more { fit } else { fit.min(n.max(2)) };
        let flat = (size[1] / size[0]) as f32;
        let w = (full - GAP * (cols - 1) as f32) / cols as f32;
        let w = if more { w } else { w.min(440.0 / flat + 2.0 * IN) };
        let high = (w - 2.0 * IN) * flat;
        // (A few by themselves stand in the middle.)
        let row = n.min(cols) as f32;
        let left = if more { 1.0 } else { ((full - row * w - (row - 1.0) * GAP) / 2.0).max(1.0) };
        let h = IN + high + make::WORDS;
        let tall = n.div_ceil(cols) as f32 * (h + GAP) + 4.0;
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), tall), Sense::hover());
        let mut open = None;
        // (All framed alike, so that they stand in line.)
        let tallest = st.shown.iter().fold(0f32, |a, b| a.max(b.tall));
        for (k, b) in st.shown.iter_mut().enumerate() {
            let at = pos2(r.left() + left + (k % cols) as f32 * (w + GAP), r.top() + 2.0 + (k / cols) as f32 * (h + GAP));
            let whole = Rect::from_min_size(at, vec2(w, h));
            let bed = Rect::from_min_size(at + vec2(IN, IN), vec2(w - 2.0 * IN, high));
            // (Its shadow reaches past it.)
            let cell = bed.expand(8.0);
            if gone != Some(k) && !ui.is_rect_visible(whole) {
                continue;
            }
            let id = ui.scope_id().with(("bed", k));
            let resp = ui.interact(whole, id, Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Bed {}", k + 1)));
            make::paper(ui.painter(), &cx.t, whole, widgets::anim(ui, id.with("hover"), resp.hovered(), 0.22));
            let around = corners(size, tallest, 1.0);
            // How it is seen in its place, in a picture of all of `r`.
            let seen = |r: Rect| {
                let mut cam = above();
                cam.frame(&around, r.size(), bed.translate(-r.min.to_vec2()).shrink(3.0));
                cam
            };
            b.view.cam = seen(cell);
            let (x, y) = (whole.left() + 16.0, whole.bottom());
            let name = pos2(whole.center().x, y - 31.0);
            if gone == Some(k) {
                place = Some(Place { cam: seen(ws), name });
                // (It may have been reached from another one, with its own place out of sight.)
                if st.open.is_none() && !ui.clip_rect().contains_rect(whole) {
                    ui.scroll_to_rect_animation(whole, None, egui::style::ScrollAnimation::none());
                }
                continue;
            }
            let still = ui.interact(Rect::NOTHING, ui.scope_id().with(("bed-still", k)), Sense::hover());
            let o = RenderOpts { background: Some(cx.t.surface), ..opts(cx, b, size) };
            b.view.show(ui, cx.renderer, &cx.rs, cell, &still, b.kind, cx.s.theme, o);
            if resp.clicked() {
                open = Some(k);
            }
            dot(ui, &cx.t, pos2(x + 5.5, y - 41.0), 5.5, color_of(cx, &b.bed));
            put(ui.painter(), pos2(x + 18.0, y - 41.0), Align2::LEFT_CENTER, galley(ui, format!("Bed {}", k + 1), sans(13.5, 620), cx.t.text));
            put(ui.painter(), pos2(x, y - 21.0), Align2::LEFT_CENTER, of_what(ui, cx, &b.bed, w - 32.0 - 38.0));
            if round_button(ui, &cx.t, pos2(whole.right() - 14.0 - 15.0, y - 31.0), icons::DOWNLOAD, "Export this bed", ("save-bed", k)) {
                asks.push(Ask::Export(files::Want::Bed(k)));
            }
        }
        if open.is_some() {
            st.open = open;
            st.large_of = None;
        }
        if more {
            make::others(ui, cx, asks);
        } else {
            ui.add_space(EDGE);
        }
    });
    place
}

/// One bed over the whole stage, to turn; or on its way there from its place among the others.
#[allow(clippy::too_many_arguments)]
fn large(ui: &mut Ui, cx: &mut Cx, st: &mut Beds, from: Option<Place>, size: [f64; 2], ws: Rect, area: Rect, asks: &mut Vec<Ask>) {
    let (k, p) = (st.flight.k, st.flight.p);
    let Some(b) = st.shown.get(k) else { return };
    let free = Rect::from_min_max(area.min, pos2(area.right(), area.bottom() - LABEL - ON_IT - EDGE));
    let want = (k, ws.size());
    if st.large_of != Some(want) {
        let mut cam = camera();
        let around = corners(size, b.tall, 1.0);
        cam.frame(&around, ws.size(), free.translate(-ws.min.to_vec2()).shrink(20.0));
        st.foot = around.iter().filter_map(|p| cam.project(*p, ws.size())).fold(0.0, |a, p| a.max(p.y));
        st.large.cam = cam;
        st.large.fitted = true;
        st.large_of = Some(want);
    }
    let resp = ui.interact(ws, ui.scope_id().with("large-bed"), Sense::click_and_drag());
    let mut o = opts(cx, b, size);
    let kind = b.kind;
    let mut name = pos2(free.center().x, (ws.top() + st.foot + 38.0).min(free.bottom() + LABEL / 2.0));
    if let Some(from) = from {
        // The others show around it until they are gone; it can be turned once it is there.
        if p < OTHERS {
            o.background = None;
        }
        let e = widgets::smoothstep(p);
        name = from.name.lerp(name, e);
        let still = ui.interact(Rect::NOTHING, ui.scope_id().with("large-still"), Sense::hover());
        let clip = Rect::from_min_max(area.min.lerp(ws.min, e), area.max.lerp(ws.max, e));
        let mut c = widgets::child(ui, clip, "flying");
        let there = st.large.cam;
        st.large.cam = flying(&from.cam, &there, p);
        st.large.stop_tween();
        st.large.show(&mut c, cx.renderer, &cx.rs, ws, &still, kind, cx.s.theme, o);
        st.large.cam = there;
    } else {
        if resp.hovered() || resp.dragged() {
            ui.ctx().set_cursor_icon(if resp.dragged() { CursorIcon::Grabbing } else { CursorIcon::Grab });
        }
        st.large.show(ui, cx.renderer, &cx.rs, ws, &resp, kind, cx.s.theme, o);
    }
    ui.scope(|ui| {
        ui.multiply_opacity(p);
        label(ui, cx, &st.shown[k].bed, k, name);
    });
    if p >= 1.0 {
        on_it(ui, cx, &st.shown[k].bed, area, asks);
    }
}

/// The room what is on an open bed takes at the foot of the stage.
const ON_IT: f32 = 62.0;

/// A picture of each part on a bed, to look at it closely.
fn on_it(ui: &mut Ui, cx: &mut Cx, bed: &Bed, area: Rect, asks: &mut Vec<Ask>) {
    let t = cx.t.clone();
    let s = cx.s;
    let Some(g) = s.plan.group(Way::Printed) else { return };
    let on: Vec<(&Lot, usize)> = g.lots.iter().map(|l| (l, l.parts.iter().filter(|p| bed.parts.iter().any(|b| b.part == **p)).count())).filter(|l| l.1 > 0).collect();
    let words: Vec<_> = on.iter().map(|(_, n)| galley(ui, format!("×{n}"), sans(12.0, 500), t.text2)).collect();
    let wide = |i: usize| 12.0 + 40.0 + 5.0 + words[i].size().x + 12.0;
    let all: f32 = (0..on.len()).map(wide).sum();
    let r = Rect::from_center_size(pos2(area.center().x, area.bottom() - EDGE - ON_IT / 2.0), vec2((all + 12.0).min(area.width()), ON_IT - 6.0));
    widgets::card(ui.painter(), r, 18.0, t.surface, Some(t.line), &t.shadow_sm());
    super::cover(ui, r, "on-bed");
    let mut c = widgets::child(ui, r.shrink2(vec2(6.0, 0.0)), "on-bed");
    egui::ScrollArea::horizontal().id_salt("on-bed").scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden).show(&mut c, |ui| {
        let (row, _) = ui.allocate_exact_size(vec2(all, r.height()), Sense::hover());
        let mut x = row.left();
        for (i, (l, _)) in on.iter().enumerate() {
            let b = Rect::from_min_size(pos2(x, row.top() + 5.0), vec2(wide(i), row.height() - 10.0));
            x = b.right();
            let resp = pressable(ui, b, ("on-bed", l.id()), &t).on_hover_text(&l.name);
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &l.name));
            cx.picture(ui, l, Rect::from_center_size(pos2(b.left() + 32.0, b.center().y), vec2(40.0, 38.0)), false, cx.one);
            put(ui.painter(), pos2(b.left() + 57.0, b.center().y), Align2::LEFT_CENTER, words[i].clone());
            if resp.clicked() {
                asks.push(Ask::Dialog(look(Way::Printed, l)));
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bed_glides_open_and_back_and_is_there_at_once_on_coming_back_to_the_page() {
        let mut f = Flight::default();
        let (mut pass, dt) = (100, 1.0 / 60.0);
        let mut step = |f: &mut Flight, open, more| {
            pass += more;
            f.step(open, pass, dt)
        };
        assert_eq!(step(&mut f, None, 1), 0.0);
        let first = step(&mut f, Some(2), 1);
        assert!(first > 0.0 && first < 0.1);
        let frames = (0..).take_while(|_| step(&mut f, Some(2), 1) < 1.0).count();
        assert!((frames as f32 * dt - GLIDE).abs() < 0.05, "{frames} frames");
        // Left half way back, and opened again: it turns round where it is.
        let back = (0..10).map(|_| step(&mut f, None, 1)).last().unwrap();
        assert!(back < 1.0 && back > 0.5 && f.k == 2);
        assert!(step(&mut f, Some(2), 1) > back);
        // The page was left meanwhile.
        assert_eq!(step(&mut f, None, 50), 0.0);
        assert_eq!(step(&mut f, Some(1), 50), 1.0);
    }

    #[test]
    fn a_bed_starts_where_it_was_and_ends_where_it_is_to_be() {
        let ws = egui::vec2(1140.0, 850.0);
        let around = corners([180.0, 180.0], 40.0, 1.0);
        let cam = |r: Rect| {
            let mut c = camera();
            c.frame(&around, ws, r);
            c
        };
        let (a, b) = (cam(Rect::from_min_size(pos2(800.0, 400.0), vec2(200.0, 180.0))), cam(Rect::from_min_size(pos2(380.0, 90.0), vec2(700.0, 650.0))));
        let wide = |c: &Camera| {
            let x: Vec<f32> = around.iter().filter_map(|p| c.project(*p, ws)).map(|p| p.x).collect();
            x.iter().fold(f32::MIN, |a, b| a.max(*b)) - x.iter().fold(f32::MAX, |a, b| a.min(*b))
        };
        for (p, of) in [(0.0, &a), (1.0, &b)] {
            let c = flying(&a, &b, p);
            for q in &around {
                assert!((c.project(*q, ws).unwrap() - of.project(*q, ws).unwrap()).length() < 0.5);
            }
        }
        // (Half way it is half way in size too.)
        let mid = wide(&flying(&a, &b, 0.5));
        assert!((mid - (wide(&a) + wide(&b)) / 2.0).abs() < 25.0, "{mid} of {} and {}", wide(&a), wide(&b));
    }
}
