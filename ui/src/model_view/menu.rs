//! The parts menu, at the top left of the Model tab: one card with two pages. The first lists
//! the design's parts, with a search. A part (clicked here or on the model) has a page of its
//! own: its size, then what is measured of it, then its features. A feature clicked there is
//! measured whole; a side clicked on the model by itself, or to another.
//!
//! Pages slide across as one goes in and back, and the card grows and shrinks to fit. Nothing
//! here changes the view: what was asked for comes back as [`Ask`]s, and what the pointer is on
//! as a [`Target`].

use std::collections::{HashMap, HashSet};

use egui::{Align2, Color32, CursorIcon, Id, Pos2, Rect, Response, Sense, Stroke, StrokeKind, Ui, pos2, vec2};

use ploceus_eval::material::Made;

use super::measure::{Measurement, badge};
use super::reveal::Target;
use super::{ORANGE, PartRow, UNITS, cover, length_text};
use crate::data::{ModelKind, Project};
use crate::icons;
use crate::real::{Build, Part};
use crate::theme::{Theme, alpha, mono, sans};
use crate::viewer;
use crate::widgets::{self, cr, galley, galley_elide, lerp_color, put};

/// The card's width, open.
const WIDTH: f32 = 300.0;
/// The top line's height, open and folded.
const HEAD: f32 = 44.0;
const HEAD_FOLDED: f32 = 36.0;
/// A part in the list, a feature found under it, and a feature on its part's page.
const ROW: f32 = 42.0;
const SUB: f32 = 28.0;
const FEATURE: f32 = 36.0;
/// The part's name and size on its page.
const INFO: f32 = 66.0;
/// What to click, while nothing is measured.
const HINT: f32 = 48.0;
/// What is measured, its value, a line of details, and the button to compare.
const FACE: f32 = 34.0;
const VALUE: f32 = 44.0;
const DETAIL: f32 = 25.0;
const COMPARE: f32 = 42.0;
/// The least of the features to leave in sight under a measurement that stays put.
const LEAST: f32 = 120.0;
/// How long a page takes to slide across.
const SLIDE: f32 = 0.34;
/// What the hardware, and the references under it, are headed by.
const SEP: f32 = 34.0;

/// Where the menu is.
#[derive(Clone, Default, PartialEq, Debug)]
pub(super) struct Place {
    /// The part whose page this is (or a page further in).
    pub part: Option<&'static str>,
    /// Its feature that is measured, or whose faces are.
    pub feature: Option<String>,
    /// The faces measured: one, or two compared.
    pub faces: Vec<(&'static str, u32)>,
    /// Waiting for the second.
    pub comparing: bool,
}

impl Place {
    pub fn part(part: &'static str) -> Self {
        Self { part: Some(part), ..Default::default() }
    }

    /// Its part's page with a face measured.
    pub fn face(build: &Build, part: &'static str, face: u32) -> Self {
        let feature = build.part(part).and_then(|p| p.faces.get(face as usize)).map(|f| f.feature.clone()).filter(|f| !f.is_empty());
        Self { part: Some(part), feature, faces: vec![(part, face)], comparing: false }
    }

    /// How many pages in: the list, a part.
    pub fn depth(&self) -> usize {
        self.part.is_some() as usize
    }

    /// Something of the part is measured.
    fn measuring(&self) -> bool {
        self.feature.is_some() || !self.faces.is_empty()
    }

    /// The parts it is about.
    pub fn parts(&self) -> Vec<&'static str> {
        let mut out: Vec<&'static str> = self.part.into_iter().collect();
        for (p, _) in &self.faces {
            if !out.contains(p) {
                out.push(p);
            }
        }
        out
    }

    /// One step back out.
    pub fn back(&self) -> Self {
        match self.part {
            Some(_) if self.comparing => Self { comparing: false, ..self.clone() },
            Some(part) if self.measuring() => Self::part(part),
            _ => Self::default(),
        }
    }

    /// A click on the model at `hit`.
    pub fn clicked(&self, build: &Build, hit: Option<(&'static str, u32)>) -> Self {
        let Some((part, face)) = hit else { return self.back() };
        match (self.depth(), self.faces.as_slice()) {
            (0, _) => Self::part(part),
            (_, [a, ..]) if self.comparing || self.faces.len() == 2 => {
                if self.faces.contains(&(part, face)) {
                    self.clone()
                } else {
                    Self { faces: vec![*a, (part, face)], comparing: false, ..self.clone() }
                }
            }
            _ => Self::face(build, part, face),
        }
    }
}

#[derive(Default)]
pub(super) struct Menu {
    pub at: Place,
    /// The page sliding away: where it was, since when, and the card's height and width then.
    from: Option<(Place, f64, f32, f32)>,
    /// Folded to its top line or not; None follows the default.
    pub open: Option<bool>,
    /// What is searched for, while the search is open.
    pub search: Option<String>,
    /// Bring the measured feature's row into view.
    seek: bool,
    scroll: [f32; 2],
    /// Where the features' room began, to keep the rows still as what is above them grows.
    rows_top: Option<f32>,
    /// Each page's height as last drawn, and the card's.
    heights: [f32; 2],
    /// How much of the part's page is what is measured.
    measured_h: f32,
    shown: (f32, f32),
    /// The card's width as last drawn, and how far it is unfolded, for what is beside it.
    pub beside: (f32, f32),
    /// What was last measured, for it to fade out.
    measured: Option<(Place, Measurement)>,
    /// What was just copied, and when.
    copied: Option<(String, f64)>,
    /// Where the menu was last clicked: what slides under the pointer there as the card changes is
    /// not pointed at until it moves.
    still: Option<Pos2>,
    /// The hardware line the pointer is on.
    pub line: Option<usize>,
}

impl Menu {
    pub fn go(&mut self, to: Place, now: f64) {
        if to == self.at {
            return;
        }
        let (was, is) = (self.at.depth(), to.depth());
        if was != is {
            self.from = Some((self.at.clone(), now, self.shown.0, self.shown.1));
            if is > was {
                self.scroll[is] = 0.0;
            }
            self.rows_top = None;
            self.seek = to.feature.is_some();
        } else if to.feature != self.at.feature {
            self.seek = to.feature.is_some();
        }
        self.at = to;
    }

    /// `Esc`: the search closes, or one step back.
    pub fn escape(&mut self, now: f64) {
        if self.at.depth() == 0 {
            self.search = None;
        } else {
            self.go(self.at.back(), now);
        }
    }
}

/// What the menu shows, besides its own state.
pub(super) struct Shown<'a> {
    pub t: &'a Theme,
    pub project: &'a Project,
    pub rows: &'a [PartRow],
    /// What the design buys, and the picture of each.
    pub hardware: &'a [(crate::hardware::Row, crate::hardware::Picture)],
    pub build: Option<&'a Build>,
    pub previews: &'a HashMap<(ModelKind, u32, &'static str), (egui::TextureId, egui::Vec2)>,
    pub hidden: &'a HashSet<&'static str>,
    /// What the pointer is on in the view: its row shows it too.
    pub lit: Option<&'a Target>,
    pub measured: Option<&'a Measurement>,
    pub unit: usize,
}

/// Something to do for the menu.
pub(super) enum Ask {
    Go(Place),
    /// Hide a part, or show it again.
    Eye(&'static str),
    /// Open what is known of a hardware line, out of its picture here.
    Details(usize, Rect),
    /// Pick the unit, from a menu here.
    Unit(Pos2),
}

/// A material's name and its grade: "Aluminium 6061-T6" is aluminium, 6061-T6.
fn grade(name: &str) -> (&str, &str) {
    let at = name.match_indices(' ').map(|(k, _)| k).find(|&k| name[k + 1..].split(' ').next().is_some_and(|w| w.contains(|c: char| c.is_ascii_digit())));
    at.map_or((name, ""), |k| (&name[..k], &name[k + 1..]))
}

/// "7.4", "103".
fn figure(x: f64) -> String {
    if x < 10.0 { format!("{x:.1}") } else { format!("{x:.0}") }
}

fn upper(s: &str) -> String {
    let mut c = s.chars();
    c.next().map_or(String::new(), |f| f.to_uppercase().chain(c).collect())
}

/// How a part is made, as a label.
pub(crate) fn made_title(m: Made) -> &'static str {
    match m {
        Made::Printed => "3D printed",
        Made::Machined => "Machined",
        Made::Sheet => "Bent sheet",
        Made::Cut => "Cut sheet",
        Made::Moulded => "Moulded",
        Made::Cast => "Cast",
    }
}

/// "nuts_front" → "Nuts front".
pub(crate) fn pretty(s: &str) -> String {
    let s = s.replace('_', " ");
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

/// A face's role as words: `side(-y)` → "Side −Y", `bore` → "Bore".
fn role(r: &str) -> String {
    let (name, which) = r.split_once('(').map_or((r, ""), |(n, w)| (n, w.trim_end_matches(')')));
    let which = which.to_uppercase().replace('-', "−");
    if which.is_empty() { pretty(name) } else { format!("{} {which}", pretty(name)) }
}

/// What to call each of `faces` beside each other: its role, with its number in a pattern, and one
/// of its own where several would read the same.
fn face_labels(part: &Part, faces: &[u32]) -> Vec<String> {
    let base: Vec<String> = faces
        .iter()
        .map(|&f| match part.faces.get(f as usize) {
            Some(f) => {
                let r = role(&f.role);
                match f.instance {
                    0 => r,
                    i if r.contains(' ') => format!("{r} · {i}"),
                    i => format!("{r} {i}"),
                }
            }
            None => String::new(),
        })
        .collect();
    let mut count: HashMap<&str, usize> = HashMap::new();
    for b in &base {
        *count.entry(b).or_default() += 1;
    }
    let mut nth: HashMap<&str, usize> = HashMap::new();
    base.iter()
        .map(|b| {
            if count[b.as_str()] < 2 {
                return b.clone();
            }
            let n = nth.entry(b).or_default();
            *n += 1;
            if b.ends_with(|c: char| c.is_ascii_digit()) {
                // "Dimple 3" in three pieces: 3a, 3b, 3c.
                if *n <= 26 { format!("{b}{}", (b'a' + (*n - 1) as u8) as char) } else { format!("{b}.{n}") }
            } else {
                format!("{b} {n}")
            }
        })
        .collect()
}

/// A child of `ui` that draws, and takes the pointer, only within `clip`.
fn within(ui: &mut Ui, clip: Rect, salt: impl std::hash::Hash + std::fmt::Debug, opacity: f32) -> Ui {
    let mut c = widgets::child(ui, clip, salt);
    c.multiply_opacity(opacity);
    c
}

/// Draw the menu in the view `ws`: what the pointer is on, and what was asked for.
pub(super) fn show(ui: &mut Ui, v: &Shown, ws: Rect, menu: &mut Menu, open: bool) -> (Option<Target>, Vec<Ask>) {
    let id = ui.scope_id().with("parts-menu");
    let ctx = ui.ctx().clone();
    if let Some(m) = v.measured {
        menu.measured = Some((menu.at.clone(), m.clone()));
    }
    // Folding: width 240ms, padding and radius 200ms (`--ease`); the page's height 240ms and
    // opacity 160ms ease-out opening, 220ms and 100ms closing; the chevron 220ms.
    let k = widgets::anim(ui, id.with("open"), open, 0.24);
    let kp = widgets::anim(ui, id.with("pad"), open, 0.2);
    let on = if open { 1.0 } else { 0.0 };
    let kh = widgets::tween(&ctx, id.with("page-h"), on, if open { 0.24 } else { 0.22 }, widgets::ease);
    let ko = widgets::tween(&ctx, id.with("page-op"), on, if open { 0.16 } else { 0.1 }, widgets::ease_out);

    let place = menu.at.clone();
    let depth = place.depth();
    let slide = menu.from.as_ref().map_or(1.0, |f| widgets::play(&ctx, f.1, 0.0, SLIDE, widgets::ease));
    if slide >= 1.0 {
        menu.from = None;
    }
    // A part's page may take the view's whole height; the list keeps to two thirds of it.
    let most = if depth == 0 { ws.height() * 0.66 } else { ws.height() - 28.0 - HEAD };
    // (The measurement's part of it as it is now, for the card to grow with it, not after it.)
    if depth == 1 {
        let page = Page { v, id: id.with(("page", depth)), live: true, place: &place, fold: (k, open), target: None, asks: vec![] };
        let h = page.measured_height(ui, menu);
        menu.heights[1] += h - std::mem::replace(&mut menu.measured_h, h);
    }
    let settled = menu.heights[depth].min(most.max(120.0));
    let open_w = WIDTH.min(ws.width() - 28.0);
    let folded_w = if depth == 0 { list_head_width(ui, v).min(ws.width() - 28.0) } else { open_w };
    let (was_h, was_w) = menu.from.as_ref().map_or((settled, folded_w), |f| (f.2, f.3));
    let page_h = was_h + (settled - was_h) * slide;
    let folded_w = was_w + (folded_w - was_w) * slide;
    menu.shown = (page_h, folded_w);

    let w = folded_w + (open_w - folded_w) * k;
    let head_h = HEAD_FOLDED + (HEAD - HEAD_FOLDED) * kp;
    let h = head_h + page_h * kh;
    let r = Rect::from_min_size(ws.min + vec2(14.0, 14.0), vec2(w, h));
    menu.beside = (w, k);
    widgets::card_blur(ui.painter(), r, 18.0, v.t.raised, Some(v.t.line), &v.t.shadow(), 12.0);
    cover(ui, r, "parts-menu");
    if kh > 0.0 {
        widgets::hline(ui.painter(), r.left() + 1.0, r.right() - 1.0, r.top() + head_h - 0.5, alpha(v.t.line, ko));
    }

    let out = menu.from.as_ref().map(|f| f.0.clone());
    let (mut target, mut asks) = (None, vec![]);
    for (place, live) in out.iter().map(|p| (p, false)).chain([(&place, true)]) {
        // The page left goes the other way as the new one comes in after it, both a short way.
        let inwards = out.as_ref().is_none_or(|o| depth > o.depth());
        let (op, dx) = if live { (((slide - 0.2) / 0.8).clamp(0.0, 1.0), 36.0 * (1.0 - slide)) } else { ((1.0 - slide * 1.8).max(0.0), -36.0 * slide) };
        if op <= 0.0 && !live {
            continue;
        }
        let dx = if inwards { dx } else { -dx };
        let mut page = Page { v, id: id.with(("page", place.depth())), live, place, fold: (k, open), target: None, asks: vec![] };
        let mut pui = within(ui, r.shrink(1.0), ("page", place.depth()), op);
        pui.with_visual_transform(egui::emath::TSTransform::from_translation(vec2(dx, 0.0)), |ui| {
            let head = Rect::from_min_size(r.min, vec2(w, head_h));
            if place.depth() == 0 { page.list_head(ui, head, menu) } else { page.crumbs(ui, head, menu) }
            if kh <= 0.0 && ko <= 0.0 {
                return;
            }
            let view = Rect::from_min_size(pos2(r.left(), head.bottom()), vec2(open_w, if live { settled } else { page_h }));
            let mut bui = within(ui, Rect::from_min_max(view.min, r.max - vec2(1.0, 1.0)), "body", ko);
            let h = page.body(&mut bui, view, menu);
            let d = place.depth();
            if menu.heights[d] != h {
                menu.heights[d] = h;
                ctx.request_repaint();
            }
        });
        if live {
            (target, asks) = (page.target, page.asks);
        }
    }
    let (pointer, clicked) = ui.input(|i| (i.pointer.hover_pos(), i.pointer.primary_clicked()));
    if clicked && pointer.is_some_and(|p| r.contains(p)) {
        menu.line = None;
        menu.still = pointer;
    } else if menu.still != pointer {
        menu.still = None;
    }
    (target.filter(|_| menu.still.is_none()), asks)
}

impl Shown<'_> {
    /// A reference part that is bought: it is listed as hardware.
    fn buys(&self, row: &PartRow) -> bool {
        self.hardware.iter().any(|(h, _)| h.part == Some(row.name))
    }
}

/// The list's title, "48 Parts", and what folded it says of those hidden.
fn list_title(v: &Shown) -> (String, String) {
    let count = |n: usize, what: &str| format!("{n} {what}{}", if n == 1 { "" } else { "s" });
    // (The hardware and the references are counted where they are listed.)
    let title = count(v.rows.iter().filter(|r| !r.reference).count(), "Part");
    let hidden = v.rows.iter().map(|r| r.name).chain(v.hardware.iter().map(|(h, _)| h.key)).filter(|n| v.hidden.contains(n)).count();
    (title, if hidden > 0 { format!(" · {hidden} hidden") } else { String::new() })
}

/// The card folded to the list's title.
fn list_head_width(ui: &Ui, v: &Shown) -> f32 {
    let (title, hidden) = list_title(v);
    14.0 + 14.0 + 8.0 + widgets::text_width(ui, &(title + &hidden), sans(13.5, 650)) + 6.0 + 26.0 + 8.0
}

/// One page of the card, drawn once a frame (twice while two slide past each other).
struct Page<'a> {
    v: &'a Shown<'a>,
    id: Id,
    /// Takes the pointer: not the one sliding away.
    live: bool,
    place: &'a Place,
    /// How far the card is unfolded, and whether it is to be.
    fold: (f32, bool),
    target: Option<Target>,
    asks: Vec<Ask>,
}

impl Page<'_> {
    fn press(&self, ui: &Ui, r: Rect, id: Id) -> Response {
        let resp = ui.interact(r, id, if self.live { Sense::click() } else { Sense::hover() });
        if self.live { resp.on_hover_cursor(CursorIcon::PointingHand) } else { resp }
    }

    /// A round 26px button with an icon, `turn` radians round. True when clicked.
    #[allow(clippy::too_many_arguments)]
    fn button(&self, ui: &mut Ui, c: Pos2, salt: impl std::hash::Hash + std::fmt::Debug, icon: &'static str, size: f32, turn: f32, tip: &str) -> bool {
        let r = Rect::from_center_size(c, vec2(26.0, 26.0));
        let id = self.id.with(salt);
        let mut resp = self.press(ui, r, id);
        if !tip.is_empty() {
            resp = resp.on_hover_text(tip);
        }
        let hv = widgets::hover_css(ui, &resp);
        let down = widgets::anim(ui, id.with("press"), resp.is_pointer_button_down_on(), 0.16);
        widgets::scaled(ui, c, 1.0 - 0.1 * down, |ui| {
            ui.painter().rect_filled(r, cr(8.0), alpha(self.v.t.accent_bg, hv));
            icons::paint_rotated(ui.painter(), icon, c, size, lerp_color(self.v.t.muted, self.v.t.text, hv), turn);
        });
        resp.clicked()
    }

    /// The chevron that folds the card, at the right of every page's top line.
    fn fold_button(&self, ui: &mut Ui, head: Rect, menu: &mut Menu) {
        let turn = widgets::anim(ui, ui.scope_id().with("menu-chevron"), self.fold.1, 0.22);
        let c = pos2(head.right() - 8.0 - 13.0, head.center().y);
        if self.button(ui, c, "fold", icons::CHEVRON_RIGHT, 14.0, turn * std::f32::consts::FRAC_PI_2, "") {
            menu.open = Some(!self.fold.1);
        }
    }

    // ------------------------------------------------------------ top lines

    /// How many parts, and the search, whose field opens over them.
    fn list_head(&mut self, ui: &mut Ui, head: Rect, menu: &mut Menu) {
        let t = self.v.t;
        let ctx = ui.ctx().clone();
        let cy = head.center().y;
        let searching = menu.search.is_some() && self.fold.1;
        let ks = widgets::anim(ui, self.id.with("search-k"), searching, 0.26);
        let x = head.left() + 14.0;
        if !searching {
            let resp = self.press(ui, head, self.id.with("head"));
            if resp.clicked() {
                menu.open = Some(!self.fold.1);
            }
        }
        let mut p = ui.painter().clone();
        p.multiply_opacity(1.0 - ks);
        let (title, hidden) = list_title(self.v);
        icons::paint(&p, icons::LAYERS, pos2(x + 7.0, cy), 14.0, t.text);
        let g = put(&p, pos2(x + 22.0, cy), Align2::LEFT_CENTER, galley(ui, title, sans(13.5, 650), t.text));
        // (Unfolded, the rows show which are hidden.)
        p.multiply_opacity(1.0 - self.fold.0);
        put(&p, pos2(g.right(), cy), Align2::LEFT_CENTER, galley(ui, hidden, sans(13.5, 650), t.muted));

        // The magnifier slides to the left end as the field opens; a cross takes its place.
        let right = head.right() - 8.0 - 26.0 - 2.0 - 13.0;
        if self.v.rows.len() + self.v.hardware.len() > 1 && self.fold.0 > 0.0 {
            let mut sui = within(ui, head, "search", self.fold.0);
            let at = pos2(right + (x + 7.0 - right) * ks, cy);
            if searching {
                icons::paint(sui.painter(), icons::SEARCH, at, 14.0, t.muted);
            } else if self.button(&mut sui, at, "search", icons::SEARCH, 14.0, 0.0, "Search parts and features") {
                menu.search = Some(String::new());
                menu.open = Some(true);
                ctx.memory_mut(|m| m.request_focus(self.id.with("search-field")));
            }
            if let Some(text) = menu.search.as_mut().filter(|_| searching) {
                sui.multiply_opacity(ks);
                let field = Rect::from_min_max(pos2(x + 22.0, head.top() + 4.0), pos2(right - 17.0, head.bottom() - 4.0));
                let edit = egui::TextEdit::singleline(text)
                    .id(self.id.with("search-field"))
                    .frame(egui::Frame::NONE)
                    .font(sans(13.0, 500))
                    .text_color(t.text)
                    .hint_text(egui::RichText::new("Search parts and features").color(t.muted).font(sans(13.0, 500)))
                    .align(Align2::LEFT_CENTER)
                    .margin(egui::Margin::ZERO);
                sui.put(field, edit);
                if self.button(&mut sui, pos2(right, cy), "search-x", icons::X, 14.0, 0.0, "Clear (Esc)") {
                    menu.search = None;
                }
            }
        }
        self.fold_button(ui, head, menu);
    }

    /// The way back to the list.
    fn crumbs(&mut self, ui: &mut Ui, head: Rect, menu: &mut Menu) {
        let t = self.v.t;
        let cy = head.center().y;
        self.fold_button(ui, head, menu);
        // The way back.
        let x = head.left() + 8.0;
        let g = galley(ui, "Parts", sans(13.0, 600), t.text);
        let br = Rect::from_min_size(pos2(x, cy - 14.0), vec2(g.size().x + 32.0, 28.0));
        let resp = self.press(ui, br, self.id.with("back")).on_hover_text("All parts (Esc)");
        let hv = widgets::hover_css(ui, &resp);
        ui.painter().rect_filled(br, cr(9.0), alpha(t.accent_bg, hv));
        icons::paint(ui.painter(), icons::CHEVRON_LEFT, pos2(x + 12.0 - 1.5 * hv, cy), 14.0, t.text);
        put(ui.painter(), pos2(x + 22.0, cy), Align2::LEFT_CENTER, g);
        if resp.clicked() {
            self.asks.push(Ask::Go(Place::default()));
        }
    }

    /// How wide the unit is, with its chevron.
    fn unit_width(&self, ui: &Ui) -> f32 {
        widgets::text_width(ui, UNITS[self.v.unit].0, sans(12.5, 560)) + 30.0
    }

    /// The unit, which opens the others: its right end at `right`.
    fn unit(&mut self, ui: &mut Ui, right: f32, cy: f32) {
        let t = self.v.t;
        let w = self.unit_width(ui);
        let r = Rect::from_min_size(pos2(right - w, cy - 13.0), vec2(w, 26.0));
        let resp = self.press(ui, r, self.id.with("unit")).on_hover_text("Units");
        let hv = widgets::hover_css(ui, &resp);
        ui.painter().rect_filled(r, cr(8.0), alpha(t.accent_bg, hv));
        put(ui.painter(), pos2(r.left() + 8.0, cy), Align2::LEFT_CENTER, galley(ui, UNITS[self.v.unit].0, sans(12.5, 560), t.text2));
        icons::paint(ui.painter(), icons::CHEVRON_DOWN, pos2(r.right() - 13.0, cy), 12.0, t.muted);
        if resp.clicked() {
            self.asks.push(Ask::Unit(pos2(r.left(), r.bottom() + 6.0)));
        }
    }

    // ------------------------------------------------------------ pages

    /// The page under the top line: its whole height, of which `view` shows a part.
    fn body(&mut self, ui: &mut Ui, view: Rect, menu: &mut Menu) -> f32 {
        let d = self.place.depth();
        // The part's name, and what is measured of it, stay as its features scroll under them
        // (in a low window only the name does).
        let mut fixed = 0.0;
        let mut above = 0.0;
        if d == 1 {
            self.info(ui, Rect::from_min_size(view.min, vec2(view.width(), INFO)));
            let top = INFO + self.specs(ui, pos2(view.left(), view.top() + INFO), view.width());
            fixed = top;
            let h = self.measured_height(ui, menu);
            menu.measured_h = h;
            if view.height() - top - h >= LEAST.min(menu.heights[1] - top - h) {
                let r = Rect::from_min_size(pos2(view.left(), view.top() + top), vec2(view.width(), h));
                self.measured(ui, r, menu);
                fixed += h;
            } else {
                above = h;
            }
        }
        let list = Rect::from_min_max(pos2(view.left(), view.top() + fixed), view.max);
        let full = menu.heights[d] - fixed;
        if self.live && d == 1 {
            // Rows pushed down by the measurement stay where they are, scrolled as far.
            let top = list.top() + above;
            if let Some(was) = menu.rows_top.replace(top) {
                menu.scroll[1] += top - was;
            }
        }
        if self.live && ui.rect_contains_pointer(list) {
            let by = ui.input(|i| i.smooth_scroll_delta.y);
            if by != 0.0 {
                menu.scroll[d] -= by;
                menu.seek = false;
            }
        }
        // (`view` is what the page will have once the card has grown to it.)
        if self.live {
            menu.scroll[d] = menu.scroll[d].clamp(0.0, (full - list.height()).max(0.0));
        }
        let mut lui = within(ui, list, "scroll", 1.0);
        let top = list.top() - menu.scroll[d];
        if above > 0.0 {
            let r = Rect::from_min_size(pos2(view.left(), top), vec2(view.width(), above));
            self.measured(&mut lui, r, menu);
        }
        fixed + above + if d == 0 { self.list(&mut lui, list, top, menu) } else { self.part(&mut lui, list, top + above, menu) }
    }

    /// The part's own picture.
    fn preview(&self, p: &egui::Painter, name: &'static str, r: Rect, opacity: f32) {
        let key = (self.v.project.model, u32::from_be_bytes(self.v.project.theme.to_array()), name);
        if let Some((tex, size)) = self.v.previews.get(&key) {
            p.image(*tex, viewer::thumb_rect(*size, r), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE.gamma_multiply(opacity));
        }
    }

    fn eye(&mut self, ui: &mut Ui, c: Pos2, name: &'static str) {
        let off = self.v.hidden.contains(name);
        if self.button(ui, c, ("eye", name), if off { icons::EYE_OFF } else { icons::EYE }, 14.0, 0.0, if off { "Show part" } else { "Hide part" }) {
            self.asks.push(Ask::Eye(name));
        }
    }

    /// What a part of the list is, over it, `k` of it there.
    fn heading(&self, ui: &Ui, (left, right): (f32, f32), y: f32, what: &str, n: usize, k: f32) -> f32 {
        let (p, t) = (ui.painter(), self.v.t);
        p.hline(left + 6.0..=right - 6.0, y + 5.0 * k, Stroke::new(1.0, alpha(t.line2, k)));
        let g = put(p, pos2(left + 6.0, y + SEP * k - 12.0), Align2::LEFT_CENTER, galley(ui, what, sans(12.0, 620), alpha(t.text2, k)));
        put(p, pos2(g.right() + 6.0, y + SEP * k - 12.0), Align2::LEFT_CENTER, galley(ui, n.to_string(), sans(12.0, 500), alpha(t.muted, k)));
        y + SEP * k
    }

    /// What the design buys: pointed at it lights up on the model, clicked it opens.
    fn hardware(&mut self, ui: &mut Ui, (left, right): (f32, f32), mut y: f32, kept: &[bool], menu: &mut Menu) -> f32 {
        let (v, t, id) = (self.v, self.v.t, self.id);
        let ctx = ui.ctx().clone();
        let Some(k) = widgets::transition_local(&ctx, id.with("hardware"), kept.contains(&true), 0.2, widgets::cubic_out) else { return y };
        y = self.heading(ui, (left, right), y, "Hardware", v.hardware.len(), k);
        for ((row, pic), keep) in v.hardware.iter().zip(kept) {
            let Some(rk) = widgets::transition_local(&ctx, id.with(("row", row.key)), *keep, 0.2, widgets::cubic_out) else { continue };
            let clip = Rect::from_min_max(pos2(left, y), pos2(right, y + ROW * rk));
            let mut rui = within(ui, clip, ("row", row.key), widgets::slide_opacity(rk) * rk);
            let ui = &mut rui;
            let rr = Rect::from_min_size(clip.min, vec2(clip.width(), ROW));
            let cy = rr.center().y;
            // (One that is a reference part is hidden and lit as that.)
            let name = row.part.unwrap_or(row.key);
            let off = v.hidden.contains(name);
            let resp = self.press(ui, rr, id.with(("part", row.key)));
            let mine = row.part.is_some() && v.lit.is_some_and(|l| Some(l.part) == row.part);
            let hv = widgets::anim_with(ui, resp.id.with("bg"), resp.hovered() || mine, 0.15, widgets::css_ease);
            ui.painter().rect_filled(rr.shrink2(vec2(0.0, 1.0)), cr(11.0), alpha(t.accent_bg, hv));
            if resp.hovered() && !off {
                match row.part {
                    Some(p) => self.target = Some(Target::part(p)),
                    None => menu.line = Some(row.line).filter(|_| row.placed && menu.still.is_none()),
                }
            }
            let thumb = Rect::from_min_size(pos2(rr.left() + 6.0, cy - 15.0), vec2(34.0, 30.0));
            if resp.clicked() {
                self.asks.push(Ask::Details(row.line, thumb));
            }
            let fade = 1.0 - 0.55 * widgets::anim_with(ui, id.with(("off", row.key)), off, 0.2, widgets::css_ease);
            match pic {
                crate::hardware::Picture::Ready(tex) => {
                    let r = Rect::from_center_size(thumb.center(), super::THUMB);
                    ui.painter().image(*tex, r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE.gamma_multiply(fade));
                }
                _ => icons::paint(ui.painter(), icons::icon(icons::PACKAGE).stroke(1.6), thumb.center(), 18.0, alpha(t.muted, fade)),
            }
            let chevron = pos2(rr.right() - 13.0, cy);
            let mut end = chevron.x - 28.0 - 13.0;
            if row.placed || row.part.is_some() {
                self.eye(ui, pos2(chevron.x - 28.0, cy), name);
            }
            if row.qty > 1 {
                end = put(ui.painter(), pos2(end - 4.0, cy), Align2::RIGHT_CENTER, galley(ui, format!("×{}", row.qty), sans(12.5, 520), alpha(t.muted, fade))).left();
            }
            let x = rr.left() + 52.0;
            let g = galley_elide(ui, &row.name, sans(13.5, 560), alpha(t.text, fade), end - 6.0 - x);
            if g.elided {
                resp.on_hover_text(&row.name);
            }
            put(ui.painter(), pos2(x, cy), Align2::LEFT_CENTER, g);
            icons::paint(ui.painter(), icons::CHEVRON_RIGHT, chevron, 14.0, lerp_color(t.muted, t.text, hv));
            y += ROW * rk;
        }
        y
    }

    /// Every part, the printed ones first, then what is bought, then the references, with the features a search finds under them.
    fn list(&mut self, ui: &mut Ui, view: Rect, top: f32, menu: &mut Menu) -> f32 {
        let (v, t, id) = (self.v, self.v.t, self.id);
        let ctx = ui.ctx().clone();
        let query = menu.search.as_deref().unwrap_or("").trim().to_lowercase();
        let hit = |s: &str| s.to_lowercase().contains(&query);
        let (left, right) = (view.left() + 8.0, view.right() - 8.0);
        let mut y = top + 6.0;
        let rows: Vec<&PartRow> = v.rows.iter().filter(|r| !r.reference).chain(v.rows.iter().filter(|r| r.reference && !v.buys(r))).collect();
        // What the search leaves, by part and by feature.
        let found: Vec<(bool, Vec<bool>)> = rows.iter().map(|r| (hit(&r.label), r.features.iter().map(|f| hit(&pretty(f))).collect())).collect();
        let kept: Vec<bool> = found.iter().map(|(part, features)| *part || features.contains(&true)).collect();
        let bought: Vec<bool> = v.hardware.iter().map(|(h, _)| hit(&h.name) || hit(&h.words)).collect();
        let refs = rows.iter().filter(|r| r.reference).count();
        let any_ref = rows.iter().zip(&kept).any(|(r, k)| *k && r.reference);
        let rule = widgets::transition_local(&ctx, id.with("rule"), any_ref, 0.2, widgets::cubic_out).unwrap_or(0.0);
        let mut ruled = false;
        menu.line = None;
        if self.live && !query.is_empty() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
            // Enter opens the first one found, at the feature if it is that.
            if let Some(i) = kept.iter().position(|k| *k) {
                let feature = if found[i].0 { None } else { found[i].1.iter().position(|f| *f).map(|f| rows[i].features[f].clone()) };
                self.asks.push(Ask::Go(Place { feature, ..Place::part(rows[i].name) }));
            } else if let Some(i) = bought.iter().position(|b| *b) {
                self.asks.push(Ask::Details(v.hardware[i].0.line, Rect::from_center_size(pos2(view.center().x, y + SEP), vec2(34.0, 30.0))));
            }
        }
        for ((row, (by_name, hits)), keep) in rows.iter().zip(&found).zip(&kept) {
            if row.reference && !ruled {
                y = self.hardware(ui, (left, right), y, &bought, menu);
                y = self.heading(ui, (left, right), y, "References", refs, rule);
                ruled = true;
            }
            // Rows slide shut as the search leaves them out, and open again.
            let Some(rk) = widgets::transition_local(&ctx, id.with(("row", row.name)), *keep, 0.2, widgets::cubic_out) else { continue };
            let rr = Rect::from_min_max(pos2(left, y), pos2(right, y + ROW * rk));
            let mut rui = within(ui, rr, ("row", row.name), widgets::slide_opacity(rk) * rk);
            let ui_ = &mut rui;
            let rr = Rect::from_min_size(rr.min, vec2(rr.width(), ROW));
            let (off, cy) = (v.hidden.contains(row.name), rr.center().y);
            let resp = self.press(ui_, rr, id.with(("part", row.name)));
            let unfolded = !query.is_empty() && !by_name && hits.contains(&true);
            let mine = v.lit.is_some_and(|l| l.part == row.name && (l.feature.is_none() || !unfolded));
            let hv = widgets::anim_with(ui_, resp.id.with("bg"), resp.hovered() || mine, 0.15, widgets::css_ease);
            ui_.painter().rect_filled(rr.shrink2(vec2(0.0, 1.0)), cr(11.0), alpha(t.accent_bg, hv));
            if resp.hovered() && !off {
                self.target = Some(Target::part(row.name));
            }
            if resp.clicked() {
                self.asks.push(Ask::Go(Place::part(row.name)));
            }
            let fade = 1.0 - 0.55 * widgets::anim_with(ui_, id.with(("off", row.name)), off, 0.2, widgets::css_ease);
            self.preview(ui_.painter(), row.name, Rect::from_min_size(pos2(rr.left() + 6.0, cy - 15.0), vec2(34.0, 30.0)), fade);
            // (Under the top line's own two buttons.)
            let chevron = pos2(rr.right() - 13.0, cy);
            let eye = pos2(chevron.x - 28.0, cy);
            let x = rr.left() + 52.0;
            let g = galley_elide(ui_, &row.label, sans(13.5, 560), alpha(t.text, fade), eye.x - 13.0 - 6.0 - x);
            put(ui_.painter(), pos2(x, cy), Align2::LEFT_CENTER, g);
            self.eye(ui_, eye, row.name);
            icons::paint(ui_.painter(), icons::CHEVRON_RIGHT, chevron, 14.0, lerp_color(t.muted, t.text, hv));
            y += ROW * rk;

            // Its features found (`ul.features { transition:slide 180ms cubicOut }`).
            let Some(fk) = widgets::transition_local(&ctx, id.with(("features", row.name)), unfolded && *keep, 0.18, widgets::cubic_out) else { continue };
            let shown: Vec<f32> = hits.iter().enumerate().map(|(i, h)| widgets::transition_local(&ctx, id.with(("feature", row.name, i)), *h || *by_name, 0.2, widgets::cubic_out).unwrap_or(0.0)).collect();
            let full = shown.iter().sum::<f32>() * SUB + 6.0;
            let clip = Rect::from_min_max(pos2(left, y), pos2(right, y + full * fk));
            let mut fui = within(ui, clip, ("features", row.name), widgets::slide_opacity(fk));
            fui.painter().line_segment([pos2(left + 23.0, y + 3.0), pos2(left + 23.0, y + full - 7.0)], Stroke::new(1.0, t.line2));
            let mut fy = y;
            for ((i, f), k) in row.features.iter().enumerate().zip(shown).filter(|(_, k)| *k > 0.0) {
                let fr = Rect::from_min_max(pos2(left + 38.0, fy), pos2(right, fy + SUB * k));
                let one = within(&mut fui, fr, ("feature", i), k);
                let fr = Rect::from_min_size(fr.min, vec2(fr.width(), SUB));
                let resp = self.press(&one, fr, id.with(("sub", row.name, i)));
                if resp.hovered() && !off {
                    self.target = Some(Target { feature: Some(f.clone()), ..Target::part(row.name) });
                }
                if resp.clicked() {
                    self.asks.push(Ask::Go(Place { feature: Some(f.clone()), ..Place::part(row.name) }));
                }
                let mine = v.lit.is_some_and(|l| l.part == row.name && l.feature.as_ref() == Some(f));
                let hv = widgets::anim_with(&one, resp.id.with("bg"), resp.hovered() || mine, 0.15, widgets::css_ease);
                let p = one.painter().clone();
                p.rect_filled(fr, cr(9.0), alpha(t.accent_bg, hv));
                widgets::text(&one, &p, pos2(fr.left() + 22.0, fr.center().y), Align2::RIGHT_CENTER, &(i + 1).to_string(), mono(10.5, 500), t.muted);
                let g = galley_elide(&one, &pretty(f), sans(12.5, 500), lerp_color(t.text2, t.text, hv), fr.width() - 44.0);
                put(&p, pos2(fr.left() + 34.0, fr.center().y), Align2::LEFT_CENTER, g);
                fy += SUB * k;
            }
            y += full * fk;
        }
        if !ruled {
            y = self.hardware(ui, (left, right), y, &bought, menu);
        }
        if let Some(k) = widgets::transition_local(&ctx, id.with("none"), !kept.contains(&true) && !bought.contains(&true), 0.2, widgets::cubic_out) {
            let g = galley_elide(ui, "No part or feature matches", sans(12.5, 500), alpha(t.muted, k), right - left - 16.0);
            put(ui.painter(), pos2(view.center().x, y + 20.0 * k), Align2::CENTER_CENTER, g);
            y += 40.0 * k;
        }
        y + 6.0 - top
    }

    /// The part: its picture, name and size.
    fn info(&mut self, ui: &mut Ui, r: Rect) {
        let t = self.v.t;
        let Some(row) = self.v.rows.iter().find(|x| Some(x.name) == self.place.part) else { return };
        let off = self.v.hidden.contains(row.name);
        let fade = 1.0 - 0.55 * widgets::anim_with(ui, self.id.with(("off", row.name)), off, 0.2, widgets::css_ease);
        self.preview(ui.painter(), row.name, Rect::from_min_size(pos2(r.left() + 14.0, r.center().y - 20.0), vec2(44.0, 40.0)), fade);
        let eye = pos2(r.right() - 8.0 - 13.0, r.center().y);
        let (x, w) = (r.left() + 72.0, eye.x - 13.0 - 6.0 - r.left() - 72.0);
        put(ui.painter(), pos2(x, r.center().y - 9.0), Align2::LEFT_CENTER, galley_elide(ui, &row.label, sans(15.0, 650), alpha(t.text, fade), w));
        let size = row.dims.map(|d| if self.v.unit == 0 { super::fmt(d).trim_end_matches(".0").to_string() } else { length_text(d, self.v.unit) }).join(" × ");
        let size = format!("{size} {}{}", UNITS[self.v.unit].0, if row.reference { " · reference" } else { "" });
        put(ui.painter(), pos2(x, r.center().y + 10.5), Align2::LEFT_CENTER, galley_elide(ui, &size, sans(12.0, 500), alpha(t.muted, fade), w));
        self.eye(ui, eye, row.name);
        widgets::hline(ui.painter(), r.left() + 1.0, r.right() - 1.0, r.bottom() - 0.5, t.line);
    }

    /// What the part is made of and how, side by side under `at` like the readings on a check's
    /// page. Returns their height (none for a part that is only there for reference).
    fn specs(&mut self, ui: &mut Ui, at: Pos2, width: f32) -> f32 {
        const H: f32 = 90.0;
        let t = self.v.t;
        let Some((b, part)) = self.place.part.and_then(|p| self.v.build.and_then(|b| Some((b, b.part(p)?)))).filter(|(_, p)| p.ours) else { return 0.0 };
        let row = part.of.map(|of| of.row);
        // "Aluminium", and its grade under it: "6061-T6". (The temper, "(cold drawn)", on hover.)
        let whole = row.map(|m| if m.name.contains('_') { pretty(m.name) } else { m.name.to_string() });
        let (name, grade) = whole.as_deref().map(|n| grade(n.split(" (").next().unwrap_or(n))).unzip();
        let print = b.prints.iter().find(|p| p.part == part.name);
        let grams = print.and_then(|p| p.estimate.as_ref().map(|e| e.printed)).or(part.grams());
        let weight = grams.map(|g| if g < 1000.0 { format!("{} g", figure(g)) } else { format!("{} kg", figure(g / 1000.0)) });
        let of = [grade.unwrap_or_default().to_string(), weight.unwrap_or_default()].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · ");
        let made = part.made.or(part.of.map(|of| of.made));
        let how = match (b.makings.iter().find(|m| m.part == part.name), print) {
            (Some(m), _) if m.made == Made::Machined && !m.setups.is_empty() => format!("{} setup{}", m.setups.len(), if m.setups.len() == 1 { "" } else { "s" }),
            (Some(m), _) => m.takes.split(',').next().unwrap_or_default().into(),
            (None, Some(_)) if made.is_none() => String::new(),
            (None, Some(_)) if b.machine.infill > 0.999 => "Solid".into(),
            (None, Some(_)) => format!("{:.0}% infill", b.machine.infill * 100.0),
            _ => String::new(),
        };
        let half = width / 2.0;
        for (i, (what, value, sub)) in [("Material", name, of), ("Made", made.map(made_title), how)].into_iter().enumerate() {
            let (x, room) = (at.x + 16.0 + i as f32 * half, half - 24.0);
            let p = ui.painter().clone();
            if i > 0 {
                p.vline(x - 16.0, at.y + 15.0..=at.y + H - 15.0, Stroke::new(1.0, t.line));
            }
            put(&p, pos2(x, at.y + 14.0), Align2::LEFT_TOP, galley(ui, what, sans(12.5, 500), t.text2));
            let (word, ink) = value.map_or(("Not set", ORANGE), |v| (v, t.text));
            let large = galley(ui, word, sans(19.0, 600), ink);
            let g = if large.size().x <= room { large } else { widgets::galley_elide(ui, word, sans(15.0, 600), ink, room) };
            put(&p, pos2(x, at.y + 46.0), Align2::LEFT_CENTER, g);
            put(&p, pos2(x, at.y + H - 13.0), Align2::LEFT_BOTTOM, widgets::galley_elide(ui, &upper(&sub), sans(12.0, 500), t.text2, room));
        }
        if let Some(n) = whole {
            ui.interact(Rect::from_min_size(at, vec2(half, H)), self.id.with(("spec", part.name)), Sense::hover()).on_hover_text(n);
        }
        widgets::hline(ui.painter(), at.x + 1.0, at.x + width - 1.0, at.y + H - 0.5, t.line);
        H
    }

    /// The part's features: one clicked is measured, one pointed at lights up on the model.
    fn part(&mut self, ui: &mut Ui, view: Rect, top: f32, menu: &mut Menu) -> f32 {
        let (v, t, id) = (self.v, self.v.t, self.id);
        let (Some(name), Some(part)) = (self.place.part, self.place.part.and_then(|p| v.build?.part(p))) else { return 12.0 };
        let (left, right) = (view.left() + 8.0, view.right() - 8.0);
        let mut y = top + 8.0;
        if part.features.is_empty() {
            put(ui.painter(), pos2(left + 10.0, y + 14.0), Align2::LEFT_CENTER, galley(ui, "One solid, with no features of its own", sans(12.5, 500), t.muted));
            y += 28.0;
        }
        for (i, f) in part.features.iter().enumerate() {
            let rr = Rect::from_min_max(pos2(left, y), pos2(right, y + FEATURE));
            let on = self.place.feature.as_ref() == Some(&f.name);
            let k = widgets::anim(ui, id.with(("on", name, i)), on, 0.2);
            let resp = self.press(ui, rr, id.with(("feature", name, i)));
            let mine = v.lit.is_some_and(|l| l.part == name && l.feature.as_ref() == Some(&f.name));
            let hv = widgets::anim_with(ui, resp.id.with("bg"), (resp.hovered() || mine) && !on, 0.15, widgets::css_ease);
            let p = ui.painter().clone();
            p.rect_filled(rr, cr(12.0), alpha(t.accent_bg, hv));
            p.rect_filled(rr, cr(12.0), alpha(ORANGE, if t.dark { 0.17 } else { 0.12 } * k));
            if resp.hovered() {
                self.target = Some(Target { feature: Some(f.name.clone()), ..Target::part(name) });
            }
            if resp.clicked() {
                // (Again, to measure it no more; from one of its sides, to measure all of it.)
                let off = on && self.place.faces.is_empty();
                self.asks.push(Ask::Go(Place { feature: (!off).then(|| f.name.clone()), ..Place::part(name) }));
            }
            let cy = rr.center().y;
            widgets::text(ui, &p, pos2(rr.left() + 24.0, cy), Align2::RIGHT_CENTER, &(i + 1).to_string(), mono(11.0, 500), lerp_color(t.muted, ORANGE, k));
            let status = if f.status.is_empty() { None } else { Some(galley(ui, f.status.split(':').next().unwrap_or(""), sans(11.5, 500), t.warn)) };
            let sw = status.as_ref().map_or(0.0, |g| g.size().x + 8.0);
            if let Some(g) = status {
                put(&p, pos2(rr.right() - 12.0, cy), Align2::RIGHT_CENTER, g);
            }
            put(&p, pos2(rr.left() + 38.0, cy), Align2::LEFT_CENTER, galley_elide(ui, &pretty(&f.name), sans(13.5, 560), t.text, rr.width() - 38.0 - 12.0 - sw));
            if on && self.live && menu.seek {
                // Measured from elsewhere, or under the measurement: bring it into view.
                let (above, below) = (view.top() + 6.0 - rr.top(), rr.bottom() + 6.0 - view.bottom());
                let by = if above > 0.0 { -above } else { below.max(0.0) };
                menu.scroll[1] += by * 0.3;
                if by.abs() < 0.5 && menu.from.is_none() && k >= 1.0 {
                    menu.seek = false;
                } else {
                    ui.ctx().request_repaint();
                }
            }
            y = rr.bottom() + 2.0;
        }
        y + 6.0 - top
    }

    // ------------------------------------------------------------ what is measured

    /// What to call measured face `i`: its feature and itself, and its part if that is another.
    fn face_title(&self, place: &Place, i: usize) -> String {
        let Some(&(name, face)) = place.faces.get(i) else { return String::new() };
        let Some(part) = self.v.build.and_then(|b| b.part(name)) else { return String::new() };
        let Some(f) = part.faces.get(face as usize) else { return String::new() };
        let all = super::faces_of(part, &f.feature);
        let own = all.iter().position(|x| *x == face).map(|i| face_labels(part, &all).swap_remove(i)).unwrap_or_else(|| role(&f.role));
        let mut out = vec![];
        if Some(name) != place.part {
            out.push(pretty(name));
        }
        if !f.feature.is_empty() {
            out.push(pretty(&f.feature));
        }
        out.push(own);
        out.join(" › ")
    }

    /// What this page has measured, or had, on its way out.
    fn last(&self, menu: &Menu) -> Option<(Place, Measurement)> {
        menu.measured.clone().filter(|(p, _)| p.part == self.place.part)
    }

    /// The lines under the value: what else was measured, and what the language calls the face
    /// (what an edit or a message to the agent would).
    fn lines(&self, (place, m): &(Place, Measurement)) -> Vec<(&'static str, String)> {
        let mut out = m.details(self.v.unit);
        if let [(part, face)] = place.faces[..]
            && let Some(p) = self.v.build.and_then(|b| b.part(part)).filter(|p| (face as usize) < p.faces.len())
        {
            out.push(("Name", p.face_name(face)));
        }
        out
    }

    /// How far each piece of the measurement is there: all of it, the second face, the button to
    /// compare, and the height of the lines.
    fn measured_parts(&self, ui: &Ui, menu: &Menu) -> (f32, f32, f32, f32) {
        let ctx = ui.ctx();
        let id = self.id.with(("measured", self.place.part));
        let last = self.last(menu);
        let k = widgets::anim(ui, id, self.place.measuring() && last.is_some(), 0.26);
        let Some(last) = last else { return (0.0, 0.0, 0.0, 0.0) };
        let (two, comparing) = (last.0.faces.len() == 2, last.0.comparing);
        let second = widgets::anim(ui, id.with("second"), two || comparing, 0.24);
        let compare = widgets::anim(ui, id.with("compare"), last.0.faces.len() == 1 && !comparing, 0.24);
        let lines = widgets::tween(ctx, id.with("lines"), self.lines(&last).len() as f32 * DETAIL, 0.24, widgets::ease);
        (k, second, compare, lines)
    }

    fn measured_height(&self, ui: &Ui, menu: &Menu) -> f32 {
        let (k, second, compare, lines) = self.measured_parts(ui, menu);
        let full = 6.0 + FACE * (1.0 + second) + VALUE + lines + 8.0 + COMPARE * compare;
        HINT + (full - HINT) * k
    }

    /// What is measured, in `r` under the part: the feature or the faces, the one value, and all
    /// else there is to say. With nothing measured, what to click for it.
    fn measured(&mut self, ui: &mut Ui, r: Rect, menu: &mut Menu) {
        let t = self.v.t;
        let ctx = ui.ctx().clone();
        let now = ui.input(|i| i.time);
        let (k, second, compare, lines_h) = self.measured_parts(ui, menu);
        let left = r.left() + 14.0;
        if k < 1.0 {
            let hint = within(ui, r, "hint", (1.0 - 2.5 * k).max(0.0));
            let cy = r.top() + HINT / 2.0;
            icons::paint(hint.painter(), icons::RULER, pos2(left + 10.0, cy), 15.0, ORANGE);
            put(hint.painter(), pos2(left + 28.0, cy), Align2::LEFT_CENTER, galley(&hint, "Click a part or side to measure", sans(13.0, 500), t.muted));
        }
        if let Some(last) = self.last(menu).filter(|_| k > 0.0) {
            let mut mui = within(ui, r, "measured", ((k - 0.25) / 0.75).max(0.0));
            // (On its way out it takes no clicks.)
            let live = self.live;
            self.live &= self.place.measuring();
            self.values(&mut mui, r, &last, (second, compare, lines_h), menu, now);
            self.live = live;
        }
        // The unit stays, at the end of the first line of either.
        self.unit(ui, r.right() - 8.0, r.top() + HINT / 2.0 + (6.0 + FACE / 2.0 - HINT / 2.0) * k);
        widgets::hline(ui.painter(), r.left() + 1.0, r.right() - 1.0, r.bottom() - 0.5, t.line);
        if self.live && self.place.comparing {
            ctx.request_repaint();
        }
    }

    fn values(&mut self, ui: &mut Ui, r: Rect, last: &(Place, Measurement), (second, compare, lines_h): (f32, f32, f32), menu: &mut Menu, now: f64) {
        let (v, t, id) = (self.v, self.v.t, self.id);
        let ctx = ui.ctx().clone();
        let (left, right) = (r.left() + 14.0, r.right() - 14.0);
        let (place, m) = last;
        let pair = place.faces.len() == 2;
        // The crosses, left of the unit.
        let cross = r.right() - 8.0 - self.unit_width(ui) - 2.0 - 13.0;
        let mut y = r.top() + 6.0;
        for i in 0..2 {
            let k = if i == 0 { 1.0 } else { second };
            if k <= 0.0 {
                continue;
            }
            let mut rui = within(ui, Rect::from_min_max(pos2(r.left(), y), pos2(r.right(), y + FACE * k)), ("measured", i), k);
            let ui_ = &mut rui;
            let cy = y + FACE / 2.0;
            let c = pos2(left + 9.0, cy);
            let x = left + 28.0;
            y += FACE * k;
            let title = match (&place.feature, i) {
                (Some(f), 0) if place.faces.is_empty() => {
                    icons::paint(ui_.painter(), icons::RULER, pos2(left + 10.0, cy), 15.0, ORANGE);
                    pretty(f)
                }
                _ if i < place.faces.len() => {
                    badge(ui_, ui_.painter(), c, i, false);
                    self.face_title(place, i)
                }
                _ if place.comparing => {
                    // Its number, waiting: a ring that breathes.
                    let beat = (now as f32 * 3.0).sin() * 0.5 + 0.5;
                    ui_.painter().circle(c, 8.5, alpha(ORANGE, 0.08 + 0.14 * beat), Stroke::new(1.2, ORANGE));
                    put(ui_.painter(), c, Align2::CENTER_CENTER, galley(ui_, "2", sans(10.5, 700), ORANGE));
                    put(ui_.painter(), pos2(x, cy), Align2::LEFT_CENTER, galley(ui_, "Click another side", sans(13.0, 500), t.muted));
                    String::new()
                }
                // (Dropped, and sliding shut.)
                _ => continue,
            };
            put(ui_.painter(), pos2(x, cy), Align2::LEFT_CENTER, galley_elide(ui_, &title, sans(13.5, 600), t.text, cross - 13.0 - 6.0 - x));
            let tip = if i == 0 && !pair { "Clear (Esc)" } else if pair { "Drop this side" } else { "Stop comparing (Esc)" };
            if self.button(ui_, pos2(cross, cy), ("drop", i), icons::X, 13.0, 0.0, tip) {
                let to = match (i, place.faces.as_slice()) {
                    (0, [_, b]) => v.build.map(|build| Place::face(build, b.0, b.1)).unwrap_or_default(),
                    (1, [a, ..]) => Place { faces: vec![*a], comparing: false, ..place.clone() },
                    _ => Place { comparing: false, ..place.clone() }.back(),
                };
                self.asks.push(Ask::Go(to));
            }
        }

        // The value, as large as fits. It fades in as it changes.
        if let Some((what, number, sign)) = m.headline(v.unit) {
            let fresh = widgets::appeared(&ctx, id.with(("value", what, &number, &sign)), true).map_or(1.0, |at| widgets::play(&ctx, at, 0.0, 0.18, widgets::ease));
            let mut p = ui.painter().clone();
            p.multiply_opacity(fresh);
            let base = y + 32.0;
            let sign_g = galley(ui, &sign, sans(14.5, 500), t.text2);
            let what_g = galley(ui, what, sans(12.0, 500), t.muted);
            let room = right - 26.0 - left - sign_g.size().x - what_g.size().x - 20.0;
            let mut size = 27.0;
            let mut g = galley(ui, &number, sans(size, 650), t.text);
            if g.size().x > room {
                size = (size * room / g.size().x).floor().max(13.0);
                g = galley(ui, &number, sans(size, 650), t.text);
            }
            let n = put(&p, pos2(left - 1.0, base + size * 0.23), Align2::LEFT_BOTTOM, g);
            let u = put(&p, pos2(n.right() + 5.0, base + 2.0), Align2::LEFT_BOTTOM, sign_g);
            put(&p, pos2(u.right() + 9.0, base + 1.0), Align2::LEFT_BOTTOM, what_g);
            let text = format!("{number} {sign}");
            if self.copy_button(ui, pos2(right - 7.0, y + 21.0), menu, &text, now) {
                menu.copied = Some((text, now));
            }
        } else {
            put(ui.painter(), pos2(left, y + VALUE / 2.0 - 2.0), Align2::LEFT_CENTER, galley_elide(ui, "It left no side of its own", sans(12.5, 500), t.muted, right - left));
        }
        y += VALUE;

        let mut dui = within(ui, Rect::from_min_max(pos2(r.left(), y), pos2(r.right(), y + lines_h)), "lines", 1.0);
        self.details(&mut dui, (left, right), y, self.lines(last), menu, now);
        y += lines_h + 8.0;

        if compare > 0.0 {
            let mut cui = within(ui, Rect::from_min_max(pos2(r.left(), y - 4.0), r.max), "compare", compare);
            let r = Rect::from_min_max(pos2(left, y - 2.0), pos2(right, y + 30.0));
            let resp = self.press(&cui, r, id.with("compare"));
            let hv = widgets::hover_css(&cui, &resp);
            let down = widgets::anim(&cui, id.with("compare-press"), resp.is_pointer_button_down_on(), 0.16);
            widgets::scaled(&mut cui, r.center(), 1.0 - 0.02 * down, |ui| {
                let p = ui.painter();
                widgets::shadows(p, r, cr(10.0), &t.shadow_sm());
                p.rect(r, cr(10.0), lerp_color(t.surface, t.bg2, hv), Stroke::new(1.0, t.line2), StrokeKind::Inside);
                let g = galley(ui, "Compare to another side", sans(12.5, 600), t.text);
                let x = r.center().x - (g.size().x + 19.0) / 2.0;
                icons::paint(p, icons::PLUS, pos2(x + 6.5, r.center().y), 13.0, t.text);
                put(p, pos2(x + 19.0, r.center().y), Align2::LEFT_CENTER, g);
            });
            if resp.clicked() && place.faces.len() == 1 && !place.comparing {
                self.asks.push(Ask::Go(Place { comparing: true, ..place.clone() }));
            }
        }
    }

    /// Lines of a label and a value, from `y` down. A value clicked is copied.
    fn details(&mut self, ui: &mut Ui, (left, right): (f32, f32), mut y: f32, lines: Vec<(&'static str, String)>, menu: &mut Menu, now: f64) {
        let t = self.v.t;
        for (i, (label, value)) in lines.into_iter().enumerate() {
            let cy = y + DETAIL / 2.0;
            let l = put(ui.painter(), pos2(left, cy), Align2::LEFT_CENTER, galley(ui, label, sans(12.0, 500), t.muted));
            let done = menu.copied.as_ref().is_some_and(|c| c.0 == value && now - c.1 < COPIED);
            let g = galley_elide(ui, if done { "Copied" } else { &value }, mono(11.5, 500), if done { t.ok } else { t.text }, right - l.right() - 12.0);
            let vr = Rect::from_min_size(pos2(right - g.size().x, cy - g.size().y / 2.0), g.size());
            let resp = self.press(ui, vr.expand2(vec2(5.0, 4.0)), self.id.with(("detail", i))).on_hover_text("Copy");
            let hv = widgets::hover_css(ui, &resp);
            ui.painter().rect_filled(vr.expand2(vec2(5.0, 3.0)), cr(6.0), alpha(t.accent_bg, hv));
            put(ui.painter(), vr.min, Align2::LEFT_TOP, g);
            if resp.clicked() {
                ui.ctx().copy_text(value.clone());
                menu.copied = Some((value, now));
            }
            y += DETAIL;
        }
    }

    /// Copy `text`; the icon is a tick for a moment after.
    fn copy_button(&self, ui: &mut Ui, c: Pos2, menu: &Menu, text: &str, now: f64) -> bool {
        let since = menu.copied.as_ref().filter(|x| x.0 == text).map(|x| now - x.1).filter(|s| *s < COPIED);
        if let Some(s) = since {
            ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64(COPIED - s));
        }
        let hit = self.button(ui, c, "copy", if since.is_some() { icons::CHECK } else { icons::COPY }, 14.0, 0.0, "Copy");
        if hit {
            ui.ctx().copy_text(text.to_string());
        }
        hit
    }
}

/// How long a copied value says so.
const COPIED: f64 = 1.2;

#[cfg(test)]
mod tests {
    use super::*;

    fn build(src: &str) -> Build {
        let b = crate::real::build(src, std::path::Path::new("menu.weave"));
        assert_eq!(b.errors, 0, "{}", b.digest);
        b
    }

    const TWO: &str = "part plate material PLA {\n  body = box(40, 20, h: 5)\n  holes = cut hole(d: 4) on body.top at [{x: -10}, {x: 10}] through\n}\npart block material PLA { body = box(10, 10, h: 10) }\n";

    #[test]
    fn roles_read_as_words() {
        assert_eq!(role("side(-y)"), "Side −Y");
        assert_eq!(role("corner(+x-y)"), "Corner +X−Y");
        assert_eq!(role("side(3)"), "Side 3");
        assert_eq!(role("bore"), "Bore");
        assert_eq!(pretty("nuts_front"), "Nuts front");
    }

    #[test]
    fn clicks_on_the_model_go_in_and_esc_comes_back() {
        let b = build("part plate material PLA { body = box(40, 20, h: 5) }\npart block material PLA { body = box(10, 10, h: 10) }\n");
        let list = Place::default();
        assert_eq!(list.clicked(&b, None), list);
        let part = list.clicked(&b, Some(("plate", 3)));
        assert_eq!(part, Place::part("plate"));
        let face = part.clicked(&b, Some(("plate", 3)));
        assert_eq!((face.depth(), face.feature.as_deref(), face.faces.len()), (1, Some("body"), 1));
        // Another face takes its place, until comparing.
        assert_eq!(face.clicked(&b, Some(("plate", 4))).faces, [("plate", 4)]);
        let comparing = Place { comparing: true, ..face.clone() };
        assert_eq!(comparing.clicked(&b, None), face);
        assert_eq!(comparing.clicked(&b, Some(("plate", 3))), comparing);
        let two = comparing.clicked(&b, Some(("block", 0)));
        assert_eq!((two.faces.as_slice(), two.comparing), (&[("plate", 3), ("block", 0)][..], false));
        assert_eq!(two.parts(), ["plate", "block"]);
        // Then the second is the one to change.
        assert_eq!(two.clicked(&b, Some(("block", 2))).faces, [("plate", 3), ("block", 2)]);
        // Back: the part with nothing measured, then the list.
        assert_eq!(face.back(), part);
        assert_eq!(Place { feature: Some("body".into()), ..part.clone() }.back(), part);
        assert_eq!(part.back(), list);
    }

    #[test]
    fn faces_of_a_feature_all_read_differently() {
        let b = build(TWO);
        let part = b.part("plate").unwrap();
        for f in &part.features {
            let faces = super::super::faces_of(part, &f.name);
            assert!(!faces.is_empty());
            let labels = face_labels(part, &faces);
            let unique: HashSet<&String> = labels.iter().collect();
            assert_eq!(unique.len(), labels.len(), "{labels:?}");
        }
        let holes = super::super::faces_of(part, "holes");
        assert_eq!(face_labels(part, &holes), ["Bore 1", "Bore 2"]);
    }
}
