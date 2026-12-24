//! The printed parts on their beds: all beds beside each other, or one to turn and look at, and
//! how they print: in their own colours or in one, on which bed, as which files.

use egui::{Align2, Color32, CursorIcon, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use glam::{Vec3, vec3};

use super::kept::Kept;
use super::plan::{self, Bed, SPOOLS, Way, color_name, num};
use super::{Ask, AssembleState, CardHead, Cx, EDGE, Press, Shown, files, lot_row, parts_word, pressable, round_button, row, sections, setup, side_card};
use crate::data::ModelKind;
use crate::icons;
use crate::model_view::{GLIDE, glide_at};
use crate::theme::{Theme, hex, sans};
use crate::viewer::{Camera, PLATE, RenderOpts, Renderer, View};
use crate::widgets::{self, SegOpt, cr, galley, galley_elide, lerp_color, put};

/// The beds as they are shown.
#[derive(Default)]
pub struct Beds {
    /// The one that is open.
    pub open: Option<usize>,
    /// Seen from above.
    pub top: bool,
    /// What `shown` was laid out for.
    of: Option<(ModelKind, [f64; 2], bool)>,
    shown: Vec<OnBed>,
    /// The open one's view: which bed, and from above.
    large: View,
    large_of: Option<(usize, bool, egui::Vec2)>,
    turn: Option<(f64, Camera, Camera)>,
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
    kept.bed.unwrap_or([s.build.machine.bed[0], s.build.machine.bed[1]])
}

/// "180 × 180 mm".
fn size_word(b: [f64; 2]) -> String {
    format!("{} × {} mm", num(b[0]), num(b[1]))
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

fn camera(top: bool) -> Camera {
    // (From straight above, the front of the bed below.)
    // From far off: near by, what is tall seems to hang over the bed's edge.
    let far = Camera { fov: 7.0, ..Camera::iso() };
    if top { Camera { yaw: -std::f32::consts::FRAC_PI_2, pitch: 1.55, ..far } } else { Camera { yaw: -1.2, pitch: 0.82, ..far } }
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
fn corners(size: [f64; 2], tall: f32, margin: f32) -> Vec<Vec3> {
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

pub fn show(ui: &mut Ui, cx: &mut Cx, st: &mut AssembleState, ws: Rect, area: Rect, asks: &mut Vec<Ask>) {
    let size = size_of(cx.s, &st.kept);
    st.beds.lay(cx, size);
    let p = st.beds.flight.step(st.beds.open, ui.ctx().cumulative_pass_nr(), ui.input(|i| i.stable_dt).min(0.05));
    if p > 0.0 && p < 1.0 {
        ui.ctx().request_repaint();
    }
    // Turning to see them from above glides, all of them together, and back from wherever it is.
    let turned = widgets::tween(ui.ctx(), ui.scope_id().with("beds-turn"), if st.beds.top { 1.0 } else { 0.0 }, GLIDE, widgets::linear);
    let from = if p < 1.0 { all(ui, cx, &mut st.beds, size, ws, area, turned, asks) } else { None };
    if p > 0.0 {
        large(ui, cx, &mut st.beds, from, size, ws, area, asks);
    }
    let ends = ends();
    let mut sel = st.beds.top as usize;
    widgets::switch(ui, pos2(area.right(), ws.top() + EDGE), Align2::RIGHT_TOP, "bed-ends", &ends, &mut sel);
    st.beds.top = sel == 1;
    match st.beds.open {
        Some(k) => bed_card(ui, cx, st, k, size, ws, asks),
        None => print_card(ui, cx, st, size, ws, asks),
    }
}

/// Seen at an angle or from the top.
fn ends() -> [SegOpt<'static>; 2] {
    [icons::BED_ANGLED, icons::BED_TOP].map(|i| SegOpt { icon: Some(i.into()), ..SegOpt::label("") })
}

/// A bed's colour, as a dot.
fn dot(ui: &Ui, t: &Theme, c: egui::Pos2, r: f32, color: Color32) {
    ui.painter().circle(c, r, color, Stroke::new(1.0, t.line2));
}

fn color_of(cx: &Cx, b: &Bed) -> Color32 {
    cx.one.or(b.color).unwrap_or(cx.s.theme)
}

/// "Bed 1 PLA", and a button to save it, under a bed.
fn label(ui: &mut Ui, cx: &Cx, b: &Bed, k: usize, c: egui::Pos2) -> bool {
    let t = &cx.t;
    let name = galley(ui, format!("Bed {}", k + 1), sans(13.0, 650), t.text);
    let more = if b.over { "Too large for this bed".to_string() } else { b.material.clone() };
    let mat = galley_elide(ui, &more, sans(12.5, 500), if b.over { t.bad } else { t.muted }, 170.0);
    let w = 18.0 + name.size().x + 6.0 + mat.size().x + 14.0 + 30.0;
    let x = c.x - w / 2.0;
    dot(ui, t, pos2(x + 5.0, c.y), 5.5, color_of(cx, b));
    let n = put(ui.painter(), pos2(x + 18.0, c.y), Align2::LEFT_CENTER, name);
    let m = put(ui.painter(), pos2(n.right() + 6.0, c.y), Align2::LEFT_CENTER, mat);
    round_button(ui, t, pos2(m.right() + 14.0 + 15.0, c.y), icons::DOWNLOAD, "Export this bed", ("save-bed", k))
}

/// The room a bed's name takes under it.
const LABEL: f32 = 46.0;

/// How far a bed is on its way to being open when the others are gone.
const OTHERS: f32 = 0.5;

/// Where a bed is among the others: how it is seen there from the whole stage, and where its name is.
struct Place {
    cam: Camera,
    name: egui::Pos2,
}

/// All of them. The one that is on its way is left out, and its place returned.
#[allow(clippy::too_many_arguments)]
fn all(ui: &mut Ui, cx: &mut Cx, st: &mut Beds, size: [f64; 2], ws: Rect, area: Rect, turned: f32, asks: &mut Vec<Ask>) -> Option<Place> {
    let n = st.shown.len();
    if n == 0 {
        return None;
    }
    let gone = (st.flight.p > 0.0).then_some(st.flight.k);
    let mut place = None;
    let cols = ((area.width() / 230.0) as usize).clamp(1, 3).min(n);
    let w = area.width() / cols as f32;
    let rows = n.div_ceil(cols);
    let h = (w * 0.92).min(420.0);
    let tall = rows as f32 * (h + LABEL + 14.0);
    let mut c = widgets::child(ui, area, "all-beds");
    c.multiply_opacity((1.0 - st.flight.p / OTHERS).max(0.0));
    egui::ScrollArea::vertical().id_salt("all-beds").auto_shrink([false, false]).show(&mut c, |ui| {
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), tall.max(area.height() - 1.0)), Sense::hover());
        let top = r.top() + ((r.height() - tall) * 0.36).max(0.0);
        let mut open = None;
        // (All framed alike, so that they stand in line.)
        let tallest = st.shown.iter().fold(0f32, |a, b| a.max(b.tall));
        for (k, b) in st.shown.iter_mut().enumerate() {
            // (The last row in the middle.)
            let in_row = if k / cols == rows - 1 { n - (rows - 1) * cols } else { cols };
            let x = area.left() + (area.width() - in_row as f32 * w) / 2.0 + (k % cols) as f32 * w;
            let cell = Rect::from_min_size(pos2(x, top + (k / cols) as f32 * (h + LABEL + 14.0)), vec2(w, h));
            let whole = cell.with_max_y(cell.bottom() + LABEL);
            if gone != Some(k) && !ui.is_rect_visible(whole) {
                continue;
            }
            let around = corners(size, tallest, 1.0);
            // How it is seen in its place, in a picture of all of `r`.
            let seen = |r: Rect| {
                let [from, to] = [false, true].map(|top| {
                    let mut cam = camera(top);
                    cam.frame(&around, r.size(), cell.translate(-r.min.to_vec2()).shrink(12.0));
                    cam
                });
                turning(&from, &to, turned)
            };
            b.view.cam = seen(cell);
            // (Its name stays close under it.)
            let foot = around.iter().filter_map(|p| b.view.cam.project(*p, cell.size())).fold(0.0, |a: f32, p| a.max(p.y));
            let name = pos2(cell.center().x, cell.top() + foot + LABEL / 2.0 + 8.0);
            if gone == Some(k) {
                place = Some(Place { cam: seen(ws), name });
                // (It may have been reached from another one, with its own place out of sight.)
                if st.open.is_none() && !ui.clip_rect().contains_rect(whole) {
                    ui.scroll_to_rect_animation(whole, None, egui::style::ScrollAnimation::none());
                }
                continue;
            }
            let still = ui.interact(Rect::NOTHING, ui.scope_id().with(("bed-still", k)), Sense::hover());
            let o = opts(cx, b, size);
            b.view.show(ui, cx.renderer, &cx.rs, cell, &still, b.kind, cx.s.theme, o);
            let resp = ui.interact(cell, ui.scope_id().with(("bed", k)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Bed {}", k + 1)));
            if resp.clicked() {
                open = Some(k);
            }
            if label(ui, cx, &b.bed, k, name) {
                asks.push(Ask::Export(files::Want::Bed(k)));
            }
        }
        if open.is_some() {
            st.open = open;
            st.large_of = None;
        }
    });
    place
}

/// One bed over the whole stage, to turn; or on its way there from its place among the others.
#[allow(clippy::too_many_arguments)]
fn large(ui: &mut Ui, cx: &mut Cx, st: &mut Beds, from: Option<Place>, size: [f64; 2], ws: Rect, area: Rect, asks: &mut Vec<Ask>) {
    let (k, p) = (st.flight.k, st.flight.p);
    let Some(b) = st.shown.get(k) else { return };
    let free = Rect::from_min_max(area.min, pos2(area.right(), area.bottom() - LABEL - 34.0));
    let now = widgets::now(ui);
    let want = (k, st.top, ws.size());
    if st.large_of != Some(want) {
        let mut cam = camera(st.top);
        let around = corners(size, b.tall, 1.0);
        cam.frame(&around, ws.size(), free.translate(-ws.min.to_vec2()).shrink(26.0));
        st.foot = around.iter().filter_map(|p| cam.project(*p, ws.size())).fold(0.0, |a, p| a.max(p.y));
        // Turning to see it from above glides; another bed or another window is there at once.
        match st.large_of {
            Some((bed, top, s)) if bed == k && top != st.top && s == ws.size() => st.turn = Some((now, st.large.cam, cam)),
            _ => {
                st.large.cam = cam;
                st.turn = None;
            }
        }
        st.large.fitted = true;
        st.large_of = Some(want);
    }
    let resp = ui.interact(ws, ui.scope_id().with("large-bed"), Sense::click_and_drag());
    if resp.dragged() {
        st.turn = None;
    }
    if let Some((at, from, to)) = st.turn {
        let p = widgets::play(ui.ctx(), at, 0.0, GLIDE, widgets::linear);
        st.large.cam = turning(&from, &to, p);
        if p >= 1.0 {
            st.turn = None;
        }
    }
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
    if label(ui, cx, &st.shown[k].bed, k, name) {
        asks.push(Ask::Export(files::Want::Bed(k)));
    }
}

// ---------------------------------------------------------------- the cards

/// A choice in a card: what it is of on the left, what it is now on the right, and a menu of what
/// it can be.
fn choice(ui: &mut Ui, t: &Theme, name: &str, shown: &str, color: Option<Color32>, add: impl FnOnce(&mut Ui)) {
    let r = row(ui, 42.0);
    let resp = pressable(ui, r.expand2(vec2(6.0, -3.0)), ("choice", name), t);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, format!("{name}: {shown}")));
    put(ui.painter(), r.left_center(), Align2::LEFT_CENTER, galley(ui, name, sans(12.5, 500), t.text2));
    icons::paint(ui.painter(), icons::CHEVRON_DOWN, pos2(r.right() - 7.0, r.center().y), 14.0, t.muted);
    let s = put(ui.painter(), pos2(r.right() - 22.0, r.center().y), Align2::RIGHT_CENTER, galley(ui, shown, sans(12.5, 560), t.text));
    if let Some(c) = color {
        dot(ui, t, pos2(s.left() - 13.0, s.center().y), 5.5, c);
    }
    egui::Popup::menu(&resp).align(egui::RectAlign::BOTTOM_END).width(196.0).gap(4.0).frame(widgets::popup_frame(t)).show(|ui| {
        ui.set_width(184.0);
        add(ui);
    });
}

fn print_card(ui: &mut Ui, cx: &mut Cx, st: &mut AssembleState, size: [f64; 2], ws: Rect, asks: &mut Vec<Ask>) {
    let t = cx.t.clone();
    let s = cx.s;
    let Some(g) = s.plan.group(Way::Printed) else { return };
    let head = CardHead { back: "All groups", title: g.way.title(), count: parts_word(g.count()) };
    let kept = &mut st.kept;
    let mut to = None;
    let wide = super::pill(ui, s.plan.guided());
    let pressed = side_card(ui, &t, ws, "prints", &mut st.folded, wide, Some(head), &[("Export", Some(icons::DOWNLOAD), None), ("All groups", None, None)], |ui| {
        ui.add_space(10.0);
        let r = row(ui, 26.0);
        put(ui.painter(), r.left_center(), Align2::LEFT_CENTER, galley(ui, "Print colors", sans(12.5, 500), t.text2));
        let r = row(ui, 40.0);
        let w = (r.width() - 8.0) / 2.0;
        let own: Vec<Color32> = g.lots.iter().filter_map(|l| l.color).fold(vec![], |mut v, c| {
            if !v.contains(&c) {
                v.push(c);
            }
            v
        });
        for (i, name) in ["By color", "Single color"].into_iter().enumerate() {
            let b = Rect::from_min_size(pos2(r.left() + i as f32 * (w + 8.0), r.top()), vec2(w, 38.0));
            let on = kept.color.is_some() == (i == 1);
            let id = ui.scope_id().with(("colors", i));
            let resp = ui.interact(b, id, Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
            resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, on, name));
            let k = widgets::anim(ui, id.with("on"), on, 0.18);
            let h = widgets::hover_css(ui, &resp);
            ui.painter().rect(b, cr(19.0), lerp_color(lerp_color(t.surface, t.bg2, 0.5 * h), t.bg2, k), Stroke::new(1.0 + 0.4 * k, lerp_color(t.line2, t.text2, k)), StrokeKind::Inside);
            let word = galley(ui, name, sans(12.5, 580), if on { t.text } else { t.text2 });
            let dots: Vec<Color32> = if i == 0 { own.iter().copied().chain([s.theme]).take(3.min(own.len().max(1))).collect() } else { vec![hex(SPOOLS[kept.color.unwrap_or(0)].1)] };
            let dw = 11.0 + (dots.len() - 1) as f32 * 7.0;
            let x = b.center().x - (dw + 8.0 + word.size().x) / 2.0;
            for (j, c) in dots.iter().enumerate() {
                dot(ui, &t, pos2(x + 5.5 + j as f32 * 7.0, b.center().y), 5.5, *c);
            }
            put(ui.painter(), pos2(x + dw + 8.0, b.center().y), Align2::LEFT_CENTER, word);
            if resp.clicked() && !on {
                kept.color = (i == 1).then_some(0);
                ui.ctx().request_repaint();
            }
        }
        ui.add_space(8.0);
        if let Some(c) = kept.color {
            let now = SPOOLS[c.min(SPOOLS.len() - 1)];
            choice(ui, &t, "Color", now.0, Some(hex(now.1)), |ui| {
                for (i, (name, color)) in SPOOLS.iter().enumerate() {
                    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::click());
                    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
                    if resp.hovered() {
                        ui.painter().rect_filled(r, 8.0, t.bg2);
                    }
                    dot(ui, &t, pos2(r.left() + 14.0, r.center().y), 5.5, hex(*color));
                    put(ui.painter(), pos2(r.left() + 28.0, r.center().y), Align2::LEFT_CENTER, galley(ui, *name, sans(13.0, if i == c { 650 } else { 500 }), t.text));
                    if i == c {
                        icons::paint(ui.painter(), icons::CHECK, r.right_center() - vec2(13.0, 0.0), 13.0, t.text);
                    }
                    if resp.clicked() {
                        kept.color = Some(i);
                    }
                }
            });
        }
        let mine = [s.build.machine.bed[0], s.build.machine.bed[1]];
        choice(ui, &t, "Bed size", &size_word(size), None, |ui| {
            for b in plan::BEDS.iter().copied().chain((!plan::BEDS.contains(&mine)).then_some(mine)) {
                if widgets::menu_item(ui, &t, &size_word(b), b == size) {
                    kept.bed = (b != mine).then_some(b);
                }
            }
        });
        choice(ui, &t, "File type", if kept.stl { "STL" } else { "3MF" }, None, |ui| {
            for (stl, name) in [(false, "3MF"), (true, "STL")] {
                if widgets::menu_item(ui, &t, name, kept.stl == stl) {
                    kept.stl = stl;
                }
            }
        });
        ui.add_space(8.0);
        let one = cx.one_of(Way::Printed);
        to = sections(ui, cx, &g.lots, one).map(|l| super::dialog::What::Part(Way::Printed, l.id()));
    });
    setup::done(pressed, Way::Printed, asks);
    asks.extend(to.map(Ask::Dialog));
}

/// Between the small cards of a bed's card.
const BETWEEN: f32 = 8.0;

/// What stands at the left of a small card.
enum Mark {
    Icon(&'static str),
    Color(Color32),
}

/// Two small cards beside each other, drawn as the one at the top of Checks: a mark, what it is
/// in bold, and what that says under it.
fn fact_pair(ui: &mut Ui, t: &Theme, facts: [(Mark, &str, &str); 2]) {
    let r = row(ui, 52.0);
    let w = (r.width() - BETWEEN) / 2.0;
    for (i, (mark, what, name)) in facts.into_iter().enumerate() {
        let c = Rect::from_min_size(pos2(r.left() + i as f32 * (w + BETWEEN), r.top()), vec2(w, r.height()));
        let p = ui.painter();
        p.rect_filled(c, cr(12.0), t.bg2);
        let at = c.left_center() + vec2(20.0, 0.0);
        match mark {
            Mark::Icon(icon) => icons::paint(p, icon, at, 15.0, t.text2),
            Mark::Color(color) => dot(ui, t, at, 7.0, color),
        }
        let (x, room) = (c.left() + 37.0, w - 45.0);
        put(p, pos2(x, c.center().y - 9.0), Align2::LEFT_CENTER, galley_elide(ui, what, sans(13.0, 600), t.text, room));
        put(p, pos2(x, c.center().y + 9.0), Align2::LEFT_CENTER, galley_elide(ui, name, sans(12.5, 400), t.text2, room));
    }
}

fn bed_card(ui: &mut Ui, cx: &mut Cx, st: &mut AssembleState, k: usize, size: [f64; 2], ws: Rect, asks: &mut Vec<Ask>) {
    let t = cx.t.clone();
    let s = cx.s;
    let Some(g) = s.plan.group(Way::Printed) else { return };
    let n = st.beds.shown.len();
    let Some(bed) = st.beds.shown.get(k).map(|b| b.bed.clone()) else { return };
    let name = format!("Bed {}", k + 1);
    let head = CardHead { back: "All beds", title: &name, count: if n > 1 { format!("{} of {n}", k + 1) } else { String::new() } };
    let color = color_of(cx, &bed);
    let save = format!("Export bed · {}", if st.kept.stl { "STL" } else { "3MF" });
    let mut to = Some(k);
    let wide = super::pill(ui, s.plan.guided());
    let pressed = side_card(ui, &t, ws, "bed", &mut st.folded, wide, Some(head), &[(&save, Some(icons::DOWNLOAD), None)], |ui| {
        // ---- at a glance
        ui.add_space(14.0);
        fact_pair(ui, &t, [(Mark::Icon(icons::PACKAGE), &bed.material, "Material"), (Mark::Color(color), color_name(color), "Color")]);
        ui.add_space(BETWEEN);
        fact_pair(ui, &t, [(Mark::Icon(icons::RULER), &size_word(size), "Bed size"), (Mark::Icon(icons::BOX), &parts_word(bed.parts.len() as u32), "On this bed")]);
        if bed.over {
            ui.add_space(BETWEEN);
            let r = row(ui, 40.0);
            ui.painter().rect_filled(r, cr(12.0), t.bad_bg);
            icons::paint(ui.painter(), icons::TRIANGLE_ALERT, pos2(r.left() + 20.0, r.center().y), 15.0, t.bad);
            let said = if bed.parts.len() == 1 { "The part is larger than this bed" } else { "One part is larger than this bed" };
            put(ui.painter(), pos2(r.left() + 36.0, r.center().y), Align2::LEFT_CENTER, galley_elide(ui, said, sans(12.5, 560), t.bad, r.width() - 48.0));
        }
        // ---- what is on it
        ui.add_space(BETWEEN);
        let on: Vec<plan::Lot> = g
            .lots
            .iter()
            .filter_map(|l| {
                let qty = l.parts.iter().filter(|p| bed.parts.iter().any(|b| b.part == **p)).count() as u32;
                (qty > 0).then(|| plan::Lot { name: l.name.clone(), qty, parts: l.parts.clone(), material: l.material.clone(), thick: None, color: l.color, size: l.size, row: None })
            })
            .collect();
        let r = row(ui, on.len() as f32 * 46.0 + 8.0);
        ui.painter().rect(r, cr(12.0), egui::Color32::TRANSPARENT, Stroke::new(1.0, t.line), StrokeKind::Inside);
        // (A row keeps 15 clear at its sides: here that is 12 inside the frame.)
        let mut list = widgets::child(ui, r.expand2(vec2(3.0, -4.0)), "on-bed");
        list.spacing_mut().item_spacing = egui::Vec2::ZERO;
        for (i, l) in on.iter().enumerate() {
            if i > 0 {
                let y = r.top() + 4.0 + i as f32 * 46.0;
                widgets::hline(list.painter(), r.left() + 12.0, r.right() - 12.0, y, t.line);
            }
            lot_row(&mut list, cx, l, cx.one, false);
        }
        ui.add_space(if n > 1 { 8.0 } else { 14.0 });
        if n > 1 {
            let r = row(ui, 44.0);
            for (i, (word, icon)) in [("Previous", icons::CHEVRON_LEFT), ("Next", icons::CHEVRON_RIGHT)].into_iter().enumerate() {
                let g = galley(ui, word, sans(12.5, 580), t.text);
                let w = g.size().x + 32.0;
                let b = if i == 0 { Rect::from_min_size(pos2(r.left() - 6.0, r.top() + 6.0), vec2(w, 32.0)) } else { Rect::from_min_size(pos2(r.right() + 6.0 - w, r.top() + 6.0), vec2(w, 32.0)) };
                if pressable(ui, b, word, &t).clicked() {
                    to = Some(if i == 0 { (k + n - 1) % n } else { (k + 1) % n });
                }
                let (tx, ix, side) = if i == 0 { (b.right() - 8.0, b.left() + 12.0, Align2::RIGHT_CENTER) } else { (b.left() + 8.0, b.right() - 12.0, Align2::LEFT_CENTER) };
                put(ui.painter(), pos2(tx, b.center().y), side, g);
                icons::paint(ui.painter(), icon, pos2(ix, b.center().y), 14.0, t.muted);
            }
        }
    });
    match pressed {
        Some(Press::Back) => st.beds.open = None,
        Some(_) => asks.push(Ask::Export(files::Want::Bed(k))),
        None => st.beds.open = to,
    }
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
            let mut c = camera(false);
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
