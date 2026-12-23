//! Hardware stage tab: a card per bought thing of the design (its `hardware` lines, and its
//! reference parts from the catalogue), with its picture and name. A click opens it (`detail`):
//! its sizes, where it goes, what the build found, and the thing itself to turn and measure.
//! The pictures are the catalogue's own designs, built and drawn off the UI thread (`shelf`).

use std::collections::HashMap;
use std::sync::{Arc, mpsc};

use egui::{Align2, Color32, ColorImage, CursorIcon, Rect, Sense, Stroke, StrokeKind, TextureHandle, TextureId, TextureOptions, Ui, Vec2, pos2, vec2};
use glam::{Mat3, Vec3, vec3};

use crate::app::App;
use crate::data::ModelKind;
use crate::icons;
use crate::theme::{Theme, sans};
use crate::viewer::FieldSurface;
use crate::widgets::{self, cr, theme};

pub mod detail;
pub mod shelf;
use shelf::{Load, Model};

/// The pictures of bought parts, here and in the parts menu.
#[derive(Default)]
pub struct HardwareState {
    pictures: HashMap<String, Kept>,
}

#[derive(Default)]
struct Kept {
    tex: Option<TextureHandle>,
    drawn: Option<Drawn>,
    /// One being drawn.
    wait: Option<(Drawn, mpsc::Receiver<ColorImage>)>,
    /// The pass it was last asked for.
    seen: u64,
}

/// What a picture was drawn for: device px, background and design.
type Drawn = ([usize; 2], Color32, String);

/// Pictures kept: those out of sight longest go first.
const PICTURES: usize = 120;

#[derive(Clone, Copy, PartialEq)]
pub enum Picture {
    Ready(TextureId),
    Waiting,
    /// A thing known by its name only.
    Nothing,
}

impl HardwareState {
    /// The picture of `row` at `size` points on `bg`, its shadow `shadow` times a card's.
    pub fn picture(&mut self, ctx: &egui::Context, row: &Row, size: Vec2, shadow: f32, bg: Color32) -> Picture {
        let Some(design) = &row.design else { return Picture::Nothing };
        let ppp = ctx.pixels_per_point();
        let px = [(size.x * ppp).round().max(1.0) as usize, (size.y * ppp).round().max(1.0) as usize];
        let now = ctx.cumulative_pass_nr();
        let key = format!("{}:{}", row.words, px[1]);
        if self.pictures.len() >= PICTURES && !self.pictures.contains_key(&key) {
            let mut seen: Vec<u64> = self.pictures.values().map(|p| p.seen).collect();
            seen.sort_unstable();
            let old = seen[PICTURES / 4].min(now.saturating_sub(2));
            self.pictures.retain(|_, p| p.seen > old);
        }
        let k = self.pictures.entry(key).or_default();
        k.seen = now;
        let model = match shelf::model(ctx, design, &row.look) {
            Load::Ready(m) => m,
            Load::Building => return k.tex.as_ref().map_or(Picture::Waiting, |t| Picture::Ready(t.id())),
            Load::Nothing => return Picture::Nothing,
        };
        let want: Drawn = (px, bg, design.clone());
        if let Some((what, rx)) = &k.wait
            && let Ok(img) = rx.try_recv()
        {
            match &mut k.tex {
                Some(tex) => tex.set(img, TextureOptions::LINEAR),
                None => k.tex = Some(ctx.load_texture("hardware", img, TextureOptions::LINEAR)),
            }
            k.drawn = Some(what.clone());
            k.wait = None;
        }
        if k.drawn.as_ref() != Some(&want) && k.wait.as_ref().is_none_or(|w| w.0 != want) {
            let (tx, rx) = mpsc::channel();
            let c = ctx.clone();
            shelf::later(move || {
                // (Dropped when another was asked for since.)
                let _ = tx.send(shelf::render(px, ppp * shadow, Some(&model), shelf::pose(&model), bg));
                c.request_repaint();
            });
            k.wait = Some((want, rx));
        }
        k.tex.as_ref().map_or(Picture::Waiting, |t| Picture::Ready(t.id()))
    }
}

/// `PLOCEUS_ACT`: `part-details:1` opens that line's details, `pick:f3+e0` measures a face and an
/// edge there, `locate:2` shows a line on the model.
pub fn act(app: &mut App, ctx: &egui::Context, name: &str, arg: &str) {
    match name {
        "part-details" => {
            let rows = app.current().map(|p| p.model).and_then(crate::real::get).map(|b| rows(&b)).unwrap_or_default();
            if let Some(r) = rows.into_iter().nth(arg.parse().unwrap_or(0)) {
                let at = Rect::from_center_size(ctx.content_rect().center(), vec2(260.0, 220.0));
                detail::open(app, ctx, r, at, at);
            }
        }
        "pick" => detail::pick_by_name(app, arg),
        _ => locate(app, arg.parse().unwrap_or(0)),
    }
}

/// Whether the design buys anything.
pub fn has_rows(kind: ModelKind) -> bool {
    crate::real::get(kind).is_some_and(|b| !b.hardware.is_empty())
}

// ---------------------------------------------------------------- in the 3D view

/// The design's bought parts as last put together for the 3D view.
#[derive(Default)]
pub struct Bought {
    kind: Option<ModelKind>,
    /// By line, and None until its model is there.
    lines: Vec<Option<Vec<(&'static str, FieldSurface)>>>,
    lit: Option<(usize, Vec<(&'static str, FieldSurface)>)>,
}

/// Whether anything bought has a place to be drawn at.
pub fn has_placed(b: &crate::real::Build) -> bool {
    b.hardware.iter().any(|h| h.line.design.is_some() && !h.line.placed.is_empty())
}

impl Bought {
    /// Each line's things where they go, by the part they are in; one line's `lit`, some hidden.
    /// Those still being built join when they are ready.
    pub fn surfaces(&mut self, device: &egui_wgpu::wgpu::Device, ctx: &egui::Context, kind: ModelKind, b: &crate::real::Build, lit: Option<(usize, Color32)>, hidden: impl Fn(usize) -> bool) -> Vec<(&'static str, FieldSurface)> {
        if self.kind != Some(kind) {
            *self = Bought { kind: Some(kind), lines: b.hardware.iter().map(|h| h.line.placed.is_empty().then(Vec::new)).collect(), lit: None };
        }
        let model = |i: usize| b.hardware[i].line.design.as_deref().map_or(Load::Nothing, |d| shelf::model(ctx, d, &b.hardware[i].line.look));
        // (All there: the usual frame does no more than this.)
        for i in 0..self.lines.len() {
            if self.lines[i].is_none() {
                match model(i) {
                    Load::Ready(m) => self.lines[i] = Some(placed(device, &b.hardware[i].line, &m, None)),
                    Load::Building => {}
                    Load::Nothing => self.lines[i] = Some(vec![]),
                }
            }
        }
        if self.lit.as_ref().map(|l| l.0) != lit.map(|l| l.0) {
            self.lit = lit.and_then(|(i, c)| match model(i) {
                Load::Ready(m) => Some((i, placed(device, &b.hardware[i].line, &m, Some(c)))),
                _ => None,
            });
        }
        let lines = self.lines.iter().enumerate().filter(|(i, _)| !hidden(*i) || lit.is_some_and(|l| l.0 == *i));
        lines
            .flat_map(|(i, s)| match &self.lit {
                Some((l, s)) if *l == i => s.as_slice(),
                _ => s.as_deref().unwrap_or_default(),
            })
            .cloned()
            .collect()
    }
}

/// A line's things in place, all of them in `color` if there is one.
fn placed(device: &egui_wgpu::wgpu::Device, l: &ploceus_eval::hardware::Line, m: &Arc<Model>, color: Option<Color32>) -> Vec<(&'static str, FieldSurface)> {
    let v = |p: ploceus_geom::Vec3| vec3(p.x as f32, p.y as f32, p.z as f32);
    let mut by_part: Vec<(&'static str, Vec<(Vec3, Vec3, Color32)>)> = vec![];
    for (part, f) in &l.placed {
        let name = crate::real::intern(part);
        let at = by_part.iter().position(|p| p.0 == name).unwrap_or_else(|| {
            by_part.push((name, vec![]));
            by_part.len() - 1
        });
        let (o, r) = (v(f.origin), Mat3::from_cols(v(f.x), v(f.y), v(f.z)));
        for t in &m.tris {
            by_part[at].1.extend((0..3).map(|k| (o + r * t.p[k], r * t.n[k], color.unwrap_or(m.mats[t.m].srgb))));
        }
    }
    by_part.into_iter().map(|(n, v)| (n, FieldSurface::new(device, v.into_iter()))).collect()
}

/// Where a line's things are, as a box: their places, and how far each reaches.
pub fn bounds(b: &crate::real::Build, line: usize) -> Option<(Vec3, Vec3)> {
    let l = &b.hardware.get(line)?.line;
    let reach = l.dims.iter().filter(|d| ploceus_eval::catalog::unit(&d.0) == "mm").map(|d| d.1 as f32).fold(4.0, f32::max).min(200.0);
    l.placed.iter().map(|(_, f)| vec3(f.origin.x as f32, f.origin.y as f32, f.origin.z as f32)).map(|p| (p - reach, p + reach)).reduce(|(a, b), (c, d)| (a.min(c), b.max(d)))
}

/// Show a line's things in the 3D view, the parts round them faint.
fn locate(app: &mut App, line: usize) {
    app.editor.tab = "model";
    app.editor.model.spot(Some(line));
}

// ---------------------------------------------------------------- rows

/// A bought thing of the design, as the cards, the parts menu and its details show it.
#[derive(Clone)]
pub struct Row {
    /// Which `hardware` line it is.
    pub line: usize,
    /// The same from one build to the next, as far as the line is.
    pub key: &'static str,
    pub words: String,
    pub name: String,
    pub qty: u32,
    design: Option<String>,
    look: Vec<(String, String)>,
    dims: Vec<(String, f64)>,
    /// The reference part that stands for it, and the holes it goes in.
    pub part: Option<&'static str>,
    at: Vec<(String, String)>,
    note: Option<String>,
    /// Its words did not say which kind.
    assumed: bool,
    /// What the build says of it.
    found: Option<String>,
    source: Option<String>,
    /// Problems on its line: error, message and fix.
    problems: Vec<(bool, String, Option<String>)>,
    /// It can be shown where it goes.
    pub placed: bool,
}

pub fn rows(b: &crate::real::Build) -> Vec<Row> {
    let mut nth: HashMap<&str, usize> = HashMap::new();
    b.hardware
        .iter()
        .enumerate()
        .map(|(i, h)| {
            let l = &h.line;
            let n = nth.entry(&l.words).or_default();
            *n += 1;
            Row {
                line: i,
                key: crate::real::intern(&format!("hardware:{}:{n}", l.words)),
                words: l.words.clone(),
                name: l.title.clone().unwrap_or_else(|| crate::model_view::pretty(&l.words)),
                qty: l.count,
                design: l.design.clone(),
                look: l.look.clone(),
                dims: l.dims.clone(),
                part: l.part.as_deref().map(crate::real::intern),
                at: l.at.clone(),
                note: l.note.clone(),
                assumed: l.title.is_some() && l.assumed,
                found: l.found.clone(),
                source: l.source.clone(),
                problems: h.diags.iter().filter_map(|&k| b.diags.get(k)).map(|d| (d.error, d.message.clone(), d.fix.clone())).collect(),
                placed: l.design.is_some() && !l.placed.is_empty(),
            }
        })
        .collect()
}

// ---------------------------------------------------------------- the cards

const GAP: f32 = 16.0;
const TITLE: f32 = 50.0;

pub fn show(app: &mut App, ui: &mut Ui, rect: Rect) {
    let t = theme(ui.ctx());
    let build = app.current().map(|p| p.model).and_then(crate::real::get);
    let rows = build.as_ref().map(|b| rows(b)).unwrap_or_default();
    ui.painter().rect_filled(rect, 0.0, t.bg1);
    let pad = (ui.ctx().content_rect().width() * 0.03).clamp(16.0, 36.0);
    let section_w = rect.width().min(1240.0);
    let left = rect.center().x - section_w / 2.0 + pad;
    let inner_w = section_w - pad * 2.0;
    let mut c = widgets::child(ui, rect, "hardware");
    c.style_mut().spacing.scroll.bar_outer_margin = 3.0;
    // grid-template-columns: repeat(auto-fill, minmax(min(220px, 100%), 1fr)); gap 16px
    let cols = (((inner_w + GAP) / (220f32.min(inner_w) + GAP)).floor() as usize).max(1);
    let w = (inner_w - GAP * (cols - 1) as f32) / cols as f32;
    let h = (w * 0.68).round() + TITLE;
    let mut open = None;
    egui::ScrollArea::vertical().id_salt("hardware-scroll").auto_shrink([false, false]).show_viewport(&mut c, |ui, _| {
        let top = ui.max_rect().top() + pad.min(24.0);
        let avail = ui.available_width();
        if rows.is_empty() {
            let msg = if build.is_some() { "This design uses no hardware." } else { "The design has not built yet." };
            widgets::text(ui, ui.painter(), pos2(left, top + 14.0), Align2::LEFT_CENTER, msg, sans(13.0, 400), t.muted);
        }
        for (i, row) in rows.iter().enumerate() {
            let card = Rect::from_min_size(pos2(left + (i % cols) as f32 * (w + GAP), top + (i / cols) as f32 * (h + GAP)), vec2(w, h));
            // What is open comes out of its card, and goes back to it.
            let out = app.details.as_mut().filter(|d| d.is(row)).map(|d| d.home(card, picture_rect(card))).is_some();
            if !out && ui.is_rect_visible(card.expand(12.0)) && card_ui(ui, &mut app.editor.hardware, card, row, &t) {
                open = Some((row.clone(), card));
            }
        }
        let lines = rows.len().div_ceil(cols) as f32;
        ui.allocate_exact_size(vec2(avail, top + lines * (h + GAP) - GAP + pad - ui.max_rect().top()), Sense::hover());
    });
    if let Some((row, card)) = open {
        detail::open(app, ui.ctx(), row, card, picture_rect(card));
    }
}

fn picture_rect(card: Rect) -> Rect {
    card.with_max_y(card.bottom() - TITLE)
}

/// A card: what it looks like and what it is called. True when clicked.
fn card_ui(ui: &mut Ui, st: &mut HardwareState, card: Rect, row: &Row, t: &Theme) -> bool {
    let id = ui.scope_id().with(("hw-card", row.key));
    let resp = ui.interact(card, id, Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    let hv = widgets::anim(ui, id.with("hover"), resp.hovered(), 0.22);
    let down = widgets::anim(ui, id.with("press"), resp.is_pointer_button_down_on(), 0.16);
    widgets::scaled(ui, card.center(), 1.0 + 0.012 * hv - 0.03 * down, |ui| {
        let p = ui.painter().clone();
        widgets::shadows(&p, card, cr(16.0), &t.shadow_sm());
        p.rect_filled(card, cr(16.0), t.surface);
        let r = picture_rect(card);
        let pic = st.picture(ui.ctx(), row, r.size(), 1.0, Color32::TRANSPARENT);
        p.rect_filled(r, egui::CornerRadius { nw: 16, ne: 16, sw: 0, se: 0 }, t.viewer);
        paint_picture(ui, pic, r, t);
        let g = widgets::galley_elide(ui, &row.name, sans(14.5, 600), t.text, card.width() - 32.0);
        let cut = g.elided;
        widgets::put(&p, pos2(card.left() + 16.0, card.bottom() - TITLE / 2.0), Align2::LEFT_CENTER, g);
        p.rect_stroke(card, cr(16.0), Stroke::new(1.0, widgets::lerp_color(t.line, t.line2, hv)), StrokeKind::Inside);
        if cut {
            resp.clone().on_hover_text(&row.name);
        }
    });
    resp.clicked()
}

/// A picture in `r`, or what stands for it.
fn paint_picture(ui: &Ui, pic: Picture, r: Rect, t: &Theme) {
    let p = ui.painter();
    match pic {
        Picture::Ready(tex) => {
            p.image(tex, r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        }
        Picture::Waiting => widgets::spinner(ui, r.center(), 20.0, t.muted),
        Picture::Nothing => icons::paint(p, icons::icon(icons::PACKAGE).stroke(1.2), r.center(), 40f32.min(r.height() * 0.7), t.muted),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ploceus_eval::catalog::{self, Item};

    #[test]
    fn a_model_is_coloured_by_what_it_is_made_of() {
        let ctx = egui::Context::default();
        let e = catalog::named("lock_nut").unwrap();
        let it = Item::shown(e, None).unwrap();
        let m = loop {
            match shelf::model(&ctx, &it.design(), &e.look()) {
                Load::Ready(m) => break m,
                Load::Building => std::thread::sleep(std::time::Duration::from_millis(5)),
                Load::Nothing => panic!("no model"),
            }
        };
        assert_eq!(m.mats.len(), 2, "steel and nylon");
        let img = shelf::render([200, 120], 1.0, Some(&m), shelf::pose(&m), Color32::TRANSPARENT);
        assert!(img.pixels().iter().any(|p| p.a() == 255) && img.pixels()[0] == Color32::TRANSPARENT, "the part, on nothing");
    }
}
