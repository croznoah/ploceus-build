//! The parts menu, in the Model tab's card (`deck.rs`): one card with two pages. The first lists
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

use super::deck::{self, BACK, Deck, Mode, Slot};
use super::measure::{Measurement, badge};
use super::reveal::Target;
use super::{ORANGE, PartRow, UNITS, length_text};
use crate::american::american;
use crate::cells::{self, Cell};
use crate::data::{ModelKind, Project};
use crate::icons;
use crate::real::{Build, Part};
use crate::theme::{Theme, alpha, mono, sans};
use crate::viewer;
use crate::widgets::{self, cr, galley, galley_elide, lerp_color, put};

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
/// What the parts, the hardware and the references are headed by.
const SEP: f32 = 34.0;
const PARTS: &str = "Parts";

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
    /// The page sliding away: where it was, since when, and the card's height then.
    from: Option<(Place, f64, f32)>,
    /// What is searched for, while the search is open.
    pub search: Option<String>,
    /// How far its field is open.
    pub searching: f32,
    /// Bring the measured feature's row into view.
    seek: bool,
    scroll: [f32; 2],
    /// Where the features' room began, to keep the rows still as what is above them grows.
    rows_top: Option<f32>,
    /// Each page's height as last drawn, and the card's.
    heights: [f32; 2],
    /// How much of the part's page is what is measured.
    measured_h: f32,
    shown: f32,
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
            self.from = Some((self.at.clone(), now, self.shown));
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
    /// Hide these parts, or show them again.
    Eye(Vec<&'static str>),
    /// Open what is known of something bought, by its key.
    Details(&'static str),
    /// Pick the unit, from a menu here.
    Unit(Pos2),
    /// Unfold the card.
    Open,
}

/// A material's name and its grade: "Aluminum 6061-T6" is aluminum, 6061-T6.
pub(crate) fn grade(name: &str) -> (&str, &str) {
    let at = name.match_indices(' ').map(|(k, _)| k).find(|&k| name[k + 1..].split(' ').next().is_some_and(|w| w.contains(|c: char| c.is_ascii_digit())));
    at.map_or((name, ""), |k| (&name[..k], &name[k + 1..]))
}

/// "7.4", "103".
fn figure(x: f64) -> String {
    if x < 10.0 { format!("{x:.1}") } else { format!("{x:.0}") }
}

/// How a part is made, as a label.
pub(crate) fn made_title(m: Made) -> &'static str {
    match m {
        Made::Printed => "3D printed",
        Made::Machined => "Machined",
        Made::Sheet => "Bent sheet",
        Made::Cut => "Cut sheet",
        Made::Moulded => "Molded",
        Made::Cast => "Cast",
    }
}

/// What a part is made of: its material with how it lies on the bed or is made, and of a printed
/// one how full it is. (The same on its page here and under what a check assumes.)
pub(crate) fn made_of(b: &Build, part: &Part, t: &Theme) -> Vec<Cell> {
    let Some(of) = part.of else { return vec![Cell::new("Not set").icon(icons::LAYERS).sub("Material").ink(t.warn)] };
    // "Aluminum 6061-T6". (The temper, "(cold drawn)", on hover.)
    let whole = if of.row.name.contains('_') { pretty(of.row.name) } else { american(of.row.name).into_owned() };
    let name = whole.split(" (").next().unwrap_or(&whole);
    let print = b.prints.iter().find(|p| p.part == part.name);
    let making = b.makings.iter().find(|m| m.part == part.name);
    let made = made_title(part.made.unwrap_or(of.made));
    let takes = match making {
        Some(m) if m.made == Made::Machined && !m.setups.is_empty() => format!("{} setup{}", m.setups.len(), if m.setups.len() == 1 { "" } else { "s" }),
        Some(m) => american(m.takes.split(',').next().unwrap_or_default()).into_owned(),
        None => String::new(),
    };
    let how = if takes.is_empty() { made.to_string() } else { format!("{made}, {takes}") };
    let lies = print.map(|p| pretty(crate::simulation::lies(p)));
    let mut out = vec![Cell::new(name).icon(icons::LAYERS).sub(lies.unwrap_or(made.into())).tip(format!("Material: {whole}\n{how}"))];
    // (Not of one with a lattice of its own.)
    let lattice = b.model.as_ref().is_some_and(|m| m.parts.iter().any(|p| p.name == part.name && ploceus_eval::infill::has_core(p)));
    if print.is_some() && !lattice {
        let c = Cell::new(format!("{}", (b.machine.infill * 1000.0).round() / 10.0)).unit("%").icon(icons::INFILL);
        let given = b.machine.given.contains(&"infill");
        out.push(if given { c.sub("Infill") } else { c.sub("Infill, assumed").tip("The design doesn't say its infill, so it is taken as solid") });
    }
    out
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

/// Draw the menu where `slot` has it: what the pointer is on, and what was asked for.
pub(super) fn show(ui: &mut Ui, v: &Shown, slot: &Slot, deck: &mut Deck, menu: &mut Menu) -> (Option<Target>, Vec<Ask>) {
    let id = ui.scope_id().with("parts-menu");
    let ctx = ui.ctx().clone();
    if let Some(m) = v.measured {
        menu.measured = Some((menu.at.clone(), m.clone()));
    }
    let k = slot.open;

    // (Its tab picked again: back to the list.)
    if deck.mode == Mode::Parts && std::mem::take(&mut deck.first) {
        menu.go(Place::default(), ui.input(|i| i.time));
    }
    let place = menu.at.clone();
    let depth = place.depth();
    let slide = menu.from.as_ref().map_or(1.0, |f| widgets::play(&ctx, f.1, 0.0, SLIDE, widgets::ease));
    if slide >= 1.0 {
        menu.from = None;
    }
    let most = slot.most();
    // (The measurement's part of it as it is now, for the card to grow with it, not after it.)
    if depth == 1 {
        let page = Page { v, id: id.with(("page", depth)), live: true, place: &place, fold: slot, target: None, asks: vec![] };
        let h = page.measured_height(ui, menu);
        menu.heights[1] += h - std::mem::replace(&mut menu.measured_h, h);
    }
    // (A page within has the way back over it.)
    let over = |d: usize| if d > 0 { BACK } else { 0.0 };
    let settled = (menu.heights[depth] + over(depth)).min(most.max(120.0));
    let open_w = slot.width;
    let was_h = menu.from.as_ref().map_or(settled, |f| f.2);
    let page_h = was_h + (settled - was_h) * slide;
    menu.shown = page_h;

    let r = slot.card(page_h);
    let (w, head_h) = (r.width(), slot.head());
    let face = deck.face(ui, v.t, Mode::Parts, slot, r);
    if k > 0.0 {
        widgets::hline(ui.painter(), r.left() + 1.0, r.right() - 1.0, r.top() + head_h - 0.5, alpha(v.t.line, k * face.opacity));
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
        let mut page = Page { v, id: id.with(("page", place.depth())), live, place, fold: slot, target: None, asks: vec![] };
        let mut pui = within(ui, face.clip.shrink(1.0), ("page", place.depth()), op * face.opacity);
        pui.with_visual_transform(egui::emath::TSTransform::from_translation(vec2(dx, 0.0)), |ui| {
            let head = Rect::from_min_size(r.min, vec2(w, head_h));
            if place.depth() == 0 {
                page.list_head(ui, head, menu);
            }
            if k <= 0.0 {
                return;
            }
            let up = over(place.depth());
            let view = Rect::from_min_size(pos2(r.left(), head.bottom() + up), vec2(open_w, if live { settled } else { page_h } - up));
            if up > 0.0 {
                let mut lui = within(ui, face.clip.shrink(1.0), "back", k);
                let line = Rect::from_min_size(pos2(r.left(), head.bottom()), vec2(open_w, up));
                // (One of several that are the same goes by their name, and leads to the others.)
                let lot = place.part.and_then(|p| v.rows.iter().find(|x| x.same.len() > 1 && x.same.contains(&p)).map(|x| (x, x.same.iter().position(|s| *s == p).unwrap_or(0))));
                let name = match lot {
                    Some((row, _)) => row.lot.as_str(),
                    None => place.part.map_or("All parts", |p| v.rows.iter().find(|x| x.name == p).map_or(p, |x| x.label.as_str())),
                };
                let room = line.with_max_x(line.right() - if lot.is_some() { 90.0 } else { 0.0 });
                if deck::back(&mut lui, v.t, room, name, "All parts (Esc)", false, live) {
                    page.asks.push(Ask::Go(Place::default()));
                }
                if let Some((row, k)) = lot {
                    let corner = pos2(line.right() - 14.0, line.center().y - 14.0);
                    let to = crate::assemble::sheet::pager(&mut lui, corner, k, row.same.len(), 28.0, v.t.bg2, ("Previous", "Next"), v.t);
                    if let Some(to) = to.filter(|_| live) {
                        page.asks.push(Ask::Go(Place::part(row.same[to])));
                    }
                }
            }
            let mut bui = within(ui, Rect::from_min_max(view.min, face.clip.max - vec2(1.0, 1.0)), "body", k);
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
        self.hardware.iter().any(|(h, _)| h.parts.contains(&row.name))
    }
}

/// One page of the card, drawn once a frame (twice while two slide past each other).
struct Page<'a> {
    v: &'a Shown<'a>,
    id: Id,
    /// Takes the pointer: not the one sliding away.
    live: bool,
    place: &'a Place,
    /// The card's place: how far it is unfolded, and whether it is to be.
    fold: &'a Slot,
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

    // ------------------------------------------------------------ top lines

    /// The search, whose field opens over the modes.
    fn list_head(&mut self, ui: &mut Ui, head: Rect, menu: &mut Menu) {
        let ctx = ui.ctx().clone();
        let cy = head.center().y;
        let searching = menu.search.is_some() && self.fold.on;
        let ks = widgets::anim(ui, self.id.with("search-k"), searching, 0.26);
        menu.searching = ks;

        // The magnifier slides to the left end as the field opens; a cross takes its place.
        let right = self.fold.beside(head).x;
        if self.v.rows.len() + self.v.hardware.len() > 1 && self.fold.open > 0.0 {
            let mut sui = within(ui, head, "search", self.fold.open);
            if ks < 1.0 {
                let mut gui = within(&mut sui, head, "search-glass", 1.0 - ks);
                if self.button(&mut gui, pos2(right, cy), "search", icons::SEARCH, 14.0, 0.0, "Search parts and features") && !searching {
                    menu.search = Some(String::new());
                    self.asks.push(Ask::Open);
                    ctx.memory_mut(|m| m.request_focus(self.id.with("search-field")));
                }
            }
            if let Some(text) = menu.search.as_mut().filter(|_| searching) {
                sui.multiply_opacity(ks);
                // (From where its button was, up to the chevron.)
                let field = Rect::from_min_max(pos2(head.left() + (right - 23.0 - head.left()) * (1.0 - ks), head.top()), pos2(right + 24.0, head.bottom()));
                if widgets::search(&mut sui, field, self.id.with("search-field"), text, "Search parts and features", true).close {
                    menu.search = None;
                }
            }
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
        let tall = if d == 0 { self.list(&mut lui, list, top, menu) } else { self.part(&mut lui, list, top + above, menu) };
        // More of it below: what is there goes out into the card's foot.
        let below = top + above + tall - list.bottom();
        if below > 1.0 {
            deck::fade(&lui, list.shrink2(vec2(16.0, 0.0)), (below / 24.0).min(1.0), self.v.t);
        }
        fixed + above + tall
    }

    /// The part's own picture.
    fn preview(&self, p: &egui::Painter, name: &'static str, r: Rect, opacity: f32) {
        let key = (self.v.project.model, u32::from_be_bytes(self.v.project.theme.to_array()), name);
        if let Some((tex, size)) = self.v.previews.get(&key) {
            p.image(*tex, viewer::thumb_rect(*size, r), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE.gamma_multiply(opacity));
        }
    }

    /// Whether all of these are hidden.
    fn off(&self, parts: &[&'static str]) -> bool {
        parts.iter().all(|p| self.v.hidden.contains(p))
    }

    fn eye(&mut self, ui: &mut Ui, c: Pos2, parts: &[&'static str]) {
        let off = self.off(parts);
        let tip = match (off, parts.len()) {
            (true, 1) => "Show part".to_string(),
            (true, n) => format!("Show all {n}"),
            (_, 1) => "Hide part".into(),
            (_, n) => format!("Hide all {n}"),
        };
        if self.button(ui, c, ("eye", parts[0]), if off { icons::EYE_OFF } else { icons::EYE }, 14.0, 0.0, &tip) {
            self.asks.push(Ask::Eye(parts.to_vec()));
        }
    }

    /// What a part of the list is and how many pieces that is, over it, `k` of it there. A line
    /// sets it off from what is over it.
    fn heading(&self, ui: &Ui, (left, right): (f32, f32), y: f32, what: &str, n: usize, k: f32) -> f32 {
        let (p, t) = (ui.painter(), self.v.t);
        if what != PARTS {
            p.hline(left + 6.0..=right - 6.0, y + 5.0 * k, Stroke::new(1.0, alpha(t.line2, k)));
        }
        let g = put(p, pos2(left + 6.0, y + SEP * k - 12.0), Align2::LEFT_CENTER, galley(ui, what, sans(12.0, 620), alpha(t.text2, k)));
        put(p, pos2(g.right() + 6.0, y + SEP * k - 12.0), Align2::LEFT_CENTER, galley(ui, n.to_string(), sans(12.0, 500), alpha(t.muted, k)));
        y + SEP * k
    }

    /// What the design buys: pointed at it lights up on the model, clicked it opens.
    fn hardware(&mut self, ui: &mut Ui, (left, right): (f32, f32), mut y: f32, kept: &[bool], menu: &mut Menu) -> f32 {
        let (v, t, id) = (self.v, self.v.t, self.id);
        let ctx = ui.ctx().clone();
        let Some(k) = widgets::transition_local(&ctx, id.with("hardware"), kept.contains(&true), 0.2, widgets::cubic_out) else { return y };
        y = self.heading(ui, (left, right), y, "Hardware", v.hardware.iter().map(|(r, _)| r.qty as usize).sum(), k);
        for ((row, pic), keep) in v.hardware.iter().zip(kept) {
            let Some(rk) = widgets::transition_local(&ctx, id.with(("row", row.key)), *keep, 0.2, widgets::cubic_out) else { continue };
            let clip = Rect::from_min_max(pos2(left, y), pos2(right, y + ROW * rk));
            let mut rui = within(ui, clip, ("row", row.key), widgets::slide_opacity(rk) * rk);
            let ui = &mut rui;
            let rr = Rect::from_min_size(clip.min, vec2(clip.width(), ROW));
            let cy = rr.center().y;
            let resp = self.press(ui, rr, id.with(("part", row.key)));
            let mine = v.lit.is_some_and(|l| row.parts.contains(&l.part));
            let hv = widgets::anim_with(ui, resp.id.with("bg"), resp.hovered() || mine, 0.15, widgets::css_ease);
            ui.painter().rect_filled(rr.shrink2(vec2(0.0, 1.0)), cr(11.0), alpha(t.accent_bg, hv));
            // (One that is a reference part is lit as that.)
            if resp.hovered() {
                match row.part {
                    Some(p) => self.target = Some(Target::part(p)),
                    None => menu.line = Some(row.line).filter(|_| row.placed && menu.still.is_none()),
                }
            }
            let thumb = Rect::from_min_size(pos2(rr.left() + 6.0, cy - 15.0), vec2(34.0, 30.0));
            if resp.clicked() {
                self.asks.push(Ask::Details(row.key));
            }
            match pic {
                crate::hardware::Picture::Ready(tex) => {
                    let r = Rect::from_center_size(thumb.center(), super::THUMB);
                    ui.painter().image(*tex, r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                }
                _ => icons::paint(ui.painter(), icons::icon(icons::PACKAGE).stroke(1.6), thumb.center(), 18.0, t.muted),
            }
            let chevron = pos2(rr.right() - 13.0, cy);
            // (Under the counts of the parts, which have an eye beside them.)
            let mut end = chevron.x - 28.0 - 13.0;
            if row.qty > 1 {
                end = self.times(ui, end, cy, row.qty as usize, 1.0);
            }
            // Its name, and its size under it, as in Assembly.
            let x = rr.left() + 52.0;
            let (up, room) = (if row.spec.is_empty() { 0.0 } else { 8.0 }, end - 6.0 - x);
            let g = galley_elide(ui, &row.short, sans(13.5, 560), t.text, room);
            let size = galley_elide(ui, &row.spec, sans(12.0, 480), t.muted, room);
            if g.elided || size.elided {
                resp.on_hover_text(&row.name);
            }
            put(ui.painter(), pos2(x, cy - up), Align2::LEFT_CENTER, g);
            put(ui.painter(), pos2(x, cy + 9.0), Align2::LEFT_CENTER, size);
            icons::paint(ui.painter(), icons::CHEVRON_RIGHT, chevron, 14.0, lerp_color(t.muted, t.text, hv));
            y += ROW * rk;
        }
        y
    }

    /// How many there are, ending at `right`. Returns where it starts.
    fn times(&self, ui: &Ui, right: f32, cy: f32, n: usize, fade: f32) -> f32 {
        put(ui.painter(), pos2(right - 4.0, cy), Align2::RIGHT_CENTER, galley(ui, format!("×{n}"), sans(12.5, 520), alpha(self.v.t.muted, fade))).left()
    }

    /// Every part, those that are the same as one row, the printed ones first, then what is bought, then the references, with the features a search finds under them.
    fn list(&mut self, ui: &mut Ui, view: Rect, top: f32, menu: &mut Menu) -> f32 {
        let (v, t, id) = (self.v, self.v.t, self.id);
        let ctx = ui.ctx().clone();
        let query = menu.search.as_deref().unwrap_or("").trim().to_lowercase();
        let hit = |s: &str| s.to_lowercase().contains(&query);
        let (left, right) = (view.left() + 8.0, view.right() - 8.0);
        let mut y = top + 6.0;
        let rows: Vec<&PartRow> = v.rows.iter().filter(|r| !r.reference).chain(v.rows.iter().filter(|r| r.reference && !v.buys(r))).filter(|r| !r.same.is_empty()).collect();
        // What the search leaves, by part and by feature.
        let found: Vec<(bool, Vec<bool>)> = rows.iter().map(|r| (hit(&r.lot) || r.same.iter().any(|p| hit(&pretty(p))), r.features.iter().map(|f| hit(&pretty(f))).collect())).collect();
        let kept: Vec<bool> = found.iter().map(|(part, features)| *part || features.contains(&true)).collect();
        let bought: Vec<bool> = v.hardware.iter().map(|(h, _)| hit(&h.name) || hit(&h.words)).collect();
        let pieces = |refs: bool| rows.iter().filter(|r| r.reference == refs).map(|r| r.same.len()).sum::<usize>();
        let (refs, made) = (pieces(true), pieces(false));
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
                self.asks.push(Ask::Details(v.hardware[i].0.key));
            }
        }
        // (One part needs no counting.)
        if made > 1 && let Some(k) = widgets::transition_local(&ctx, id.with("made"), rows.iter().zip(&kept).any(|(r, k)| *k && !r.reference), 0.2, widgets::cubic_out) {
            y = self.heading(ui, (left, right), y - 9.0 * k, PARTS, made, k);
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
            let (off, cy) = (self.off(&row.same), rr.center().y);
            let resp = self.press(ui_, rr, id.with(("part", row.name)));
            let unfolded = !query.is_empty() && !by_name && hits.contains(&true);
            let mine = v.lit.is_some_and(|l| row.same.contains(&l.part) && (l.feature.is_none() || !unfolded));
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
            let mut end = eye.x - 13.0;
            if row.same.len() > 1 {
                end = self.times(ui_, end, cy, row.same.len(), fade);
            }
            let g = galley_elide(ui_, &row.lot, sans(13.5, 560), alpha(t.text, fade), end - 6.0 - x);
            put(ui_.painter(), pos2(x, cy), Align2::LEFT_CENTER, g);
            self.eye(ui_, eye, &row.same);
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

    /// The part: its picture and its size, under the line with its name.
    fn info(&mut self, ui: &mut Ui, r: Rect) {
        let t = self.v.t;
        let Some(row) = self.v.rows.iter().find(|x| Some(x.name) == self.place.part) else { return };
        let off = self.v.hidden.contains(row.name);
        let fade = 1.0 - 0.55 * widgets::anim_with(ui, self.id.with(("off", row.name)), off, 0.2, widgets::css_ease);
        self.preview(ui.painter(), row.name, Rect::from_min_size(pos2(r.left() + 14.0, r.center().y - 20.0), vec2(44.0, 40.0)), fade);
        let eye = pos2(r.right() - 8.0 - 13.0, r.center().y);
        let (x, w) = (r.left() + 72.0, eye.x - 13.0 - 6.0 - r.left() - 72.0);
        let size = row.dims.map(|d| if self.v.unit == 0 { super::fmt(d).trim_end_matches(".0").to_string() } else { length_text(d, self.v.unit) }).join(" × ");
        let size = format!("{size} {}", UNITS[self.v.unit].0);
        let y = r.center().y - if row.reference { 9.0 } else { 0.0 };
        put(ui.painter(), pos2(x, y), Align2::LEFT_CENTER, galley_elide(ui, &size, sans(15.0, 600), alpha(t.text, fade), w));
        if row.reference {
            put(ui.painter(), pos2(x, y + 19.0), Align2::LEFT_CENTER, galley_elide(ui, "Reference", sans(12.0, 500), alpha(t.text2, fade), w));
        }
        self.eye(ui, eye, &[row.name]);
        widgets::hline(ui.painter(), r.left() + 1.0, r.right() - 1.0, r.bottom() - 0.5, t.line);
    }

    /// What the part is made of, as Checks has it, and its weight, under `at`. Returns their height (none for a part that is only there for reference).
    fn specs(&mut self, ui: &mut Ui, at: Pos2, width: f32) -> f32 {
        let t = self.v.t;
        let Some((b, part)) = self.place.part.and_then(|p| self.v.build.and_then(|b| Some((b, b.part(p)?)))).filter(|(_, p)| p.ours) else { return 0.0 };
        let mut cells = made_of(b, part, t);
        let print = b.prints.iter().find(|p| p.part == part.name);
        if let Some(g) = print.and_then(|p| p.estimate.as_ref().map(|e| e.printed)).or(part.grams()) {
            let (n, unit) = if g < 1000.0 { (g, "g") } else { (g / 1000.0, "kg") };
            cells.push(Cell::new(figure(n)).unit(unit).icon(icons::WEIGHT).sub("Weight"));
        }
        let w = width - 32.0;
        let laid = cells::lay(ui, w, &cells);
        cells::paint(ui, at + vec2(16.0, 2.0), w, &cells, &laid, t);
        let h = laid.height + 4.0;
        widgets::hline(ui.painter(), at.x + 1.0, at.x + width - 1.0, at.y + h - 0.5, t.line);
        h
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

    #[test]
    fn a_part_says_what_it_is_made_of_and_how_full_it_is() {
        let of = |printer: &str, material: &str| {
            let src = format!("printer {{ nozzle: 0.4 mm{printer} }}\npart block{material} {{\n  b = box(20, 20, h: 40)\n}}\n");
            let b = crate::real::build(&src, std::path::Path::new("design.weave"));
            made_of(&b, b.part("block").unwrap(), &Theme::light()).iter().map(|c| format!("{} | {}", c.value(), c.under())).collect::<Vec<_>>()
        };
        assert_eq!(of(", infill: 20, walls: 3", " material PETG"), ["PETG | As modeled", "20 | Infill"]);
        assert_eq!(of("", " material PETG"), ["PETG | As modeled", "100 | Infill, assumed"]);
        assert_eq!(of(", infill: 100", " material PETG"), ["PETG | As modeled", "100 | Infill"]);
        assert_eq!(of("", " material al6061"), ["Aluminum 6061-T6 | Machined"]);
    }
}
