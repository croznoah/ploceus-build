//! The parts menu, in the Model tab's card (`deck.rs`): one card with two pages. The first lists
//! the design's parts, with a search. A part (clicked here or on the model) has a page of its
//! own: its size, then what is measured of it, then its features. A feature clicked there is
//! measured whole; a side clicked on the model by itself, or to another.
//!
//! Pages slide across as one goes in and back, and the card grows and shrinks to fit. Nothing
//! here changes the view: what was asked for comes back as [`Ask`]s, and what the pointer is on
//! as a [`Target`].

use std::collections::{HashMap, HashSet};

use egui::{Align2, Color32, CornerRadius, CursorIcon, Id, Pos2, Rect, Response, Sense, Stroke, StrokeKind, Ui, pos2, vec2};

use ploceus_eval::material::Made;

use super::deck::{self, BACK, Deck, Mode, Slot};
use super::measure::{Fact, Measurement, badge};
use super::traced::Show;
use super::reveal::Target;
use super::{ORANGE, PartRow, UNITS, length_text};
use crate::american::american;
use crate::cells::{self, Cell};
use crate::data::{ModelKind, Project};
use crate::icons;
use crate::real::{Build, Part};
use crate::theme::{Theme, alpha, mix, mono, sans};
use crate::viewer;
use crate::widgets::{self, cr, galley, galley_elide, lerp_color, put};

/// A part in the list, a feature found under it, and a feature on its part's page.
const ROW: f32 = 42.0;
const SUB: f32 = 28.0;
const FEATURE: f32 = 38.0;
/// The part's name and size on its page.
const INFO: f32 = 66.0;
/// What to click, while nothing is measured.
const HINT: f32 = 48.0;
/// What is measured: the line over it, its name and the second one's, a card, the link to the rest
/// of them, and the button to measure to another side.
const HEAD: f32 = 38.0;
const FACE: f32 = 32.0;
const SECOND: f32 = 44.0;
const CARD: f32 = 60.0;
const GAP: f32 = 9.0;
/// Or the line that says there is nothing to measure.
const NONE: f32 = 20.0;
const MORE: f32 = 38.0;
const COMPARE: f32 = 46.0;
/// The line that opens what the part is made from.
const LINE: f32 = 42.0;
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

/// A piece of the part's page.
#[derive(Clone, Copy, PartialEq)]
enum Seek {
    Measured,
    Made,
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
    /// What to bring into view: something else is measured, or there is more of it, or what the part
    /// is made from was opened. With when that began, once it has.
    seek: Option<(Seek, Option<f64>)>,
    /// What the part is made from is shown.
    made: bool,
    /// All that is measured is shown, not only what comes first.
    more: bool,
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
    /// The card the pointer is on, or was, and when it left it; the one picked, to stay on the model; and
    /// what the model shows of them, what it did before that, and since when.
    over: Option<(Show, Option<f64>)>,
    picked: Option<Show>,
    seen: (Option<Show>, Option<Show>, f64, f64),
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
        }
        self.seek = to.measuring().then_some((Seek::Measured, None));
        if to.faces != self.at.faces || to.feature != self.at.feature {
            (self.over, self.picked, self.more) = (None, None, false);
        }
        self.at = to;
    }

    /// The measurement the model shows by itself, what it showed before, since when, and how
    /// long it had shown that one.
    pub fn on_model(&mut self, now: f64) -> (Option<Show>, Option<Show>, f64, f64) {
        // (From one card to the next there is a gap to cross.)
        let to = self.over.filter(|o| o.1.is_none_or(|at| now - at < CROSS)).map(|o| o.0).or(self.picked);
        if to != self.seen.0 {
            self.seen = (to, self.seen.0, now, now - self.seen.2);
        }
        self.seen
    }

    /// As clicking the card called `name`. (For screenshots.)
    pub fn pick_card(&mut self, name: &str) {
        let all = self.measured.as_ref().map(|m| m.1.facts(0));
        self.picked = all.and_then(|(a, b)| a.into_iter().chain(b).find(|f| f.name.starts_with(name))).map(|f| f.show);
    }

    /// As clicking "Made from". (For screenshots.)
    pub fn open_made(&mut self) {
        self.made = !self.made;
        self.seek = self.made.then_some((Seek::Made, None));
    }

    /// As clicking "See more". (For screenshots.)
    pub fn open_more(&mut self) {
        (self.more, self.seek) = (true, Some((Seek::Measured, None)));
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

/// A face's role as words: `side(-y)` → "Front", `bore` → "Bore".
fn role(r: &str) -> String {
    let (name, which) = r.split_once('(').map_or((r, ""), |(n, w)| (n, w.trim_end_matches(')')));
    let which = which.to_uppercase().replace('-', "−");
    let side = match which.as_str() {
        "−Y" => "front",
        "+Y" => "back",
        "−X" => "left",
        "+X" => "right",
        "+Z" => "top",
        "−Z" => "bottom",
        "" => return pretty(name),
        _ => return format!("{} {which}", pretty(name)),
    };
    // ("Front end", but only "Front" of a side.)
    if name == "side" { pretty(side) } else { format!("{} {}", pretty(side), name.replace('_', " ")) }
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
                if deck::back(&mut lui, v.t, room, name, None, "All parts (Esc)", false, live) {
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
        let most = (menu.heights[d] - view.height()).max(0.0);
        if self.live && ui.rect_contains_pointer(view) {
            let by = ui.input(|i| i.smooth_scroll_delta.y);
            if by != 0.0 {
                menu.scroll[d] -= by;
                menu.seek = None;
            }
        }
        // (`view` is what the page will have once the card has grown to it.)
        if self.live {
            menu.scroll[d] = menu.scroll[d].clamp(0.0, most);
        }
        let mut lui = within(ui, view, "scroll", 1.0);
        let top = view.top() - menu.scroll[d];
        let tall = if d == 0 { self.list(&mut lui, view, top, menu) } else { self.part(&mut lui, view, top, menu) };
        // More of it below: what is there goes out into the card's foot.
        let below = top + tall - view.bottom();
        if below > 1.0 {
            deck::fade(&lui, view.shrink2(vec2(16.0, 0.0)), (below / 24.0).min(1.0), self.v.t);
        }
        tall
    }

    /// A part's page, from `top` down: the part, what is measured of it, and what it is made from. All
    /// of it scrolls, as a page of Checks does.
    fn part(&mut self, ui: &mut Ui, view: Rect, top: f32, menu: &mut Menu) -> f32 {
        self.info(ui, Rect::from_min_size(pos2(view.left(), top), vec2(view.width(), INFO)));
        let from = INFO + self.specs(ui, pos2(view.left(), top + INFO), view.width());
        let h = self.measured_height(ui, menu);
        menu.measured_h = h;
        self.measured(ui, Rect::from_min_size(pos2(view.left(), top + from), vec2(view.width(), h)), menu);
        let made = self.made_from(ui, view, top + from + h, menu);
        let tall = from + h + made;
        if !self.live {
            return tall;
        }
        // (What is brought into view may still be growing.)
        let now = ui.input(|i| i.time);
        // The rows pushed down by what is measured stay under the pointer, for as long as what is
        // measured stays in sight.
        let rows = from + h + LINE;
        if let Some(was) = menu.rows_top.replace(rows)
            && ui.rect_contains_pointer(view.with_min_y(top + was).intersect(view))
        {
            let at = menu.scroll[1];
            menu.scroll[1] = (at + rows - was).min(at.max(from));
        }
        if let Some((seek, at)) = &mut menu.seek {
            let (seek, since) = (*seek, now - *at.get_or_insert(now));
            let (a, b) = match seek {
                Seek::Measured => (from, from + h),
                Seek::Made => (from + h, tall),
            };
            let by = into_view(menu.scroll[1], (a, b), view.height()) - menu.scroll[1];
            menu.scroll[1] += by * 0.3;
            if by.abs() < 0.5 && since > SLIDE as f64 {
                menu.seek = None;
            } else {
                ui.ctx().request_repaint();
            }
        }
        tall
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
        let under = if row.reference { "Reference".to_string() } else { self.weight().unwrap_or_default() };
        let y = r.center().y - if under.is_empty() { 0.0 } else { 9.0 };
        put(ui.painter(), pos2(x, y), Align2::LEFT_CENTER, galley_elide(ui, &size, sans(15.0, 600), alpha(t.text, fade), w));
        if !under.is_empty() {
            put(ui.painter(), pos2(x, y + 19.0), Align2::LEFT_CENTER, galley_elide(ui, &under, sans(12.0, 500), alpha(t.text2, fade), w));
        }
        self.eye(ui, eye, &[row.name]);
        widgets::hline(ui.painter(), r.left() + 1.0, r.right() - 1.0, r.bottom() - 0.5, t.line);
    }

    /// What the part weighs: "27 g".
    fn weight(&self) -> Option<String> {
        let b = self.v.build?;
        let part = b.part(self.place.part?).filter(|p| p.ours)?;
        let print = b.prints.iter().find(|p| p.part == part.name);
        let g = print.and_then(|p| p.estimate.as_ref().map(|e| e.printed)).or(part.grams())?;
        Some(if g < 1000.0 { format!("{} g", figure(g)) } else { format!("{} kg", figure(g / 1000.0)) })
    }

    /// What the part is made of, as Checks has it, under `at`. Returns their height (none for a part that is only there for reference).
    fn specs(&mut self, ui: &mut Ui, at: Pos2, width: f32) -> f32 {
        let t = self.v.t;
        let Some((b, part)) = self.place.part.and_then(|p| self.v.build.and_then(|b| Some((b, b.part(p)?)))).filter(|(_, p)| p.ours) else { return 0.0 };
        let cells = made_of(b, part, t);
        let w = width - 32.0;
        let laid = cells::lay(ui, w, &cells);
        cells::paint(ui, at + vec2(16.0, 2.0), w, &cells, &laid, t);
        let h = laid.height + 4.0;
        widgets::hline(ui.painter(), at.x + 1.0, at.x + width - 1.0, at.y + h - 0.5, t.line);
        h
    }

    /// The part's features, under a line that opens them: one clicked is measured, one pointed at
    /// lights up on the model. Returns how tall it is.
    fn made_from(&mut self, ui: &mut Ui, view: Rect, top: f32, menu: &mut Menu) -> f32 {
        let (v, t, id) = (self.v, self.v.t, self.id);
        let Some((name, part)) = self.place.part.and_then(|p| Some((p, v.build?.part(p)?))).filter(|(_, p)| !p.features.is_empty()) else { return 0.0 };
        let (left, right) = (view.left() + 14.0, view.right() - 14.0);
        let n = part.features.len();
        let line = Rect::from_min_max(pos2(left, top), pos2(right, top + LINE));
        widgets::hline(ui.painter(), view.left() + 1.0, view.right() - 1.0, top - 0.5, t.line);
        let resp = self.press(ui, line, id.with("made"));
        let hv = widgets::hover_css(ui, &resp);
        let turn = widgets::anim(ui, id.with("made-turn"), menu.made, 0.26);
        put(ui.painter(), line.left_center(), Align2::LEFT_CENTER, galley(ui, "Made from", sans(13.0, 500), lerp_color(t.text2, t.text, hv.max(turn))));
        icons::paint_rotated(ui.painter(), icons::CHEVRON_DOWN, line.right_center() - vec2(7.0, 0.0), 14.0, lerp_color(t.text2, t.text, hv), turn * std::f32::consts::PI);
        // (One that did not build is not to be missed.)
        let bad = part.features.iter().filter(|f| f.status == "failed").count();
        if bad > 0 {
            put(ui.painter(), line.right_center() - vec2(22.0, 0.0), Align2::RIGHT_CENTER, galley(ui, format!("{bad} failed"), sans(11.5, 500), alpha(t.warn, 1.0 - turn)));
        }
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Made from"));
        if resp.clicked() {
            menu.open_made();
        }
        let open = widgets::tween(ui.ctx(), id.with("made-open"), if menu.made { 1.0 } else { 0.0 }, 0.3, widgets::ease);
        let full = 2.0 + FEATURE * n as f32 + 14.0;
        let tall = LINE + full * open;
        if open <= 0.0 {
            return tall;
        }
        let mut rui = within(ui, Rect::from_min_max(pos2(view.left(), line.bottom()), pos2(view.right(), top + tall)), "made", open);
        let ui = &mut rui;
        let mut y = line.bottom() + 2.0;
        let all = Rect::from_min_size(pos2(left, y), vec2(right - left, FEATURE * n as f32));
        ui.painter().rect_filled(all, cr(14.0), t.surface);
        for (i, f) in part.features.iter().enumerate() {
            let rr = Rect::from_min_max(pos2(left, y), pos2(right, y + FEATURE));
            let on = self.place.feature.as_ref() == Some(&f.name);
            let k = widgets::anim(ui, id.with(("on", name, i)), on, 0.2);
            let resp = self.press(ui, rr, id.with(("feature", name, i)));
            let mine = v.lit.is_some_and(|l| l.part == name && l.feature.as_ref() == Some(&f.name));
            let hv = widgets::anim_with(ui, resp.id.with("bg"), (resp.hovered() || mine) && !on, 0.15, widgets::css_ease);
            let p = ui.painter().clone();
            let (first, last) = (if i == 0 { 13 } else { 0 }, if i + 1 == n { 13 } else { 0 });
            p.rect_filled(rr.shrink2(vec2(1.0, 0.0)), CornerRadius { nw: first, ne: first, sw: last, se: last }, alpha(t.bg2, k.max(0.5 * hv)));
            if i > 0 {
                widgets::hline(&p, rr.left() + 1.0, rr.right() - 1.0, rr.top(), t.line);
            }
            if resp.hovered() {
                self.target = Some(Target { feature: Some(f.name.clone()), ..Target::part(name) });
            }
            if resp.clicked() {
                // (Again, to measure it no more; from one of its sides, to measure all of it.)
                let off = on && self.place.faces.is_empty();
                self.asks.push(Ask::Go(Place { feature: (!off).then(|| f.name.clone()), ..Place::part(name) }));
            }
            let cy = rr.center().y;
            let status = if f.status.is_empty() { None } else { Some(galley(ui, f.status.split(':').next().unwrap_or(""), sans(11.5, 500), t.warn)) };
            let sw = status.as_ref().map_or(0.0, |g| g.size().x + 8.0);
            if let Some(g) = status {
                put(&p, pos2(rr.right() - 12.0, cy), Align2::RIGHT_CENTER, g);
            }
            put(&p, pos2(rr.left() + 12.0, cy), Align2::LEFT_CENTER, galley_elide(ui, &pretty(&f.name), sans(13.0, 500), t.text, rr.width() - 24.0 - sw));
            y = rr.bottom();
        }
        ui.painter().rect_stroke(all, cr(14.0), Stroke::new(1.0, t.line), StrokeKind::Inside);
        tall
    }

    // ------------------------------------------------------------ what is measured

    /// What to call measured face `i`: its feature and itself, and its part if that is another.
    fn face_title(&self, place: &Place, i: usize) -> String {
        let Some(&(name, face)) = place.faces.get(i) else { return String::new() };
        let Some(part) = self.v.build.and_then(|b| b.part(name)) else { return String::new() };
        let Some(f) = part.faces.get(face as usize) else { return String::new() };
        let all = super::faces_of(part, &f.feature);
        let own = all.iter().position(|x| *x == face).map(|i| face_labels(part, &all).swap_remove(i)).unwrap_or_else(|| role(&f.role));
        let low = |s: &str| s.replace('_', " ");
        let of = match f.feature.as_str() {
            "" => own,
            // (The only side it has.)
            f if all.len() == 1 => pretty(f),
            f => format!("{own} of the {}", low(f)),
        };
        if Some(name) == place.part { of } else { format!("{of}, {}", low(name)) }
    }

    /// What this page has measured, or had, on its way out.
    fn last(&self, menu: &Menu) -> Option<(Place, Measurement)> {
        menu.measured.clone().filter(|(p, _)| p.part == self.place.part)
    }

    /// A card's value and how it is lined up: as large as fits half the row, or else a row of its own.
    fn fitted(&self, ui: &Ui, value: &str, wide: f32) -> (std::sync::Arc<egui::Galley>, bool) {
        let half = (wide - GAP) / 2.0 - 24.0;
        let at = |size: f32| galley(ui, value, sans(size, 600), self.v.t.text);
        let g = at(15.0);
        if g.size().x <= half {
            return (g, false);
        }
        let small = at((15.0 * half / g.size().x * 2.0).floor() / 2.0);
        if small.size().x <= half && small.size().x >= 0.8 * g.size().x { (small, false) } else { (galley_elide(ui, value, sans(15.0, 600), self.v.t.text, wide - 24.0), true) }
    }

    /// Where each card goes, from the top left of them all: two to a row, and one too long for that
    /// in a row of its own.
    fn laid(&self, ui: &Ui, facts: &[Fact], wide: f32) -> Vec<Rect> {
        let half = (wide - GAP) / 2.0;
        let (mut y, mut second) = (0.0, false);
        facts
            .iter()
            .map(|f| {
                let whole = self.fitted(ui, &f.value, wide).1;
                if whole && second {
                    (y, second) = (y + CARD + GAP, false);
                }
                let r = Rect::from_min_size(pos2(if second { half + GAP } else { 0.0 }, y), vec2(if whole { wide } else { half }, CARD));
                if whole || second {
                    y += CARD + GAP;
                }
                second = !whole && !second;
                r
            })
            .collect()
    }

    /// The cards there are of `m`, and whether there are more to see: of those the long ones come
    /// last, to leave no gaps.
    fn facts(&self, ui: &Ui, m: &Measurement, menu: &Menu, wide: f32) -> (Vec<Fact>, bool) {
        let (mut all, mut more) = m.facts(self.v.unit);
        if !menu.more {
            return (all, !more.is_empty());
        }
        more.sort_by_key(|f| self.fitted(ui, &f.value, wide).1);
        all.append(&mut more);
        (all, false)
    }

    /// How far each piece of the measurement is there: all of it, the second face, the button to
    /// compare, and the height of the cards, of the link to the rest of them.
    fn measured_parts(&self, ui: &Ui, menu: &Menu) -> Parts {
        let ctx = ui.ctx();
        let id = self.id.with(("measured", self.place.part));
        let last = self.last(menu);
        let k = widgets::anim(ui, id, self.place.measuring() && last.is_some(), 0.26);
        let Some(last) = last else { return Parts::default() };
        let (two, comparing) = (last.0.faces.len() == 2, last.0.comparing);
        let wide = self.fold.width - 28.0;
        let (facts, more) = self.facts(ui, &last.1, menu, wide);
        let tall = self.laid(ui, &facts, wide).last().map(|r| r.bottom());
        let ease = |salt: &str, to: f32| widgets::tween(ctx, id.with(salt), to, 0.24, widgets::ease);
        Parts {
            k,
            second: widgets::anim(ui, id.with("second"), two || comparing, 0.24),
            compare: widgets::anim(ui, id.with("compare"), last.0.faces.len() == 1 && !comparing, 0.24),
            cards: ease("cards", tall.unwrap_or(NONE)),
            // (Without it the cards still stand clear of what is under them.)
            more: ease("more", if more { MORE } else { 8.0 }),
        }
    }

    fn measured_height(&self, ui: &Ui, menu: &Menu) -> f32 {
        let p = self.measured_parts(ui, menu);
        let full = HEAD + FACE + SECOND * p.second + 6.0 + p.cards + p.more + COMPARE * p.compare + 8.0;
        HINT + (full - HINT) * p.k
    }

    /// What is measured, in `r` under the part: the feature or the faces, what to read first of it
    /// as cards, and all else there is to say. With nothing measured, what to click for it.
    fn measured(&mut self, ui: &mut Ui, r: Rect, menu: &mut Menu) {
        let t = self.v.t;
        let ctx = ui.ctx().clone();
        let now = ui.input(|i| i.time);
        let parts = self.measured_parts(ui, menu);
        let k = parts.k;
        let left = r.left() + 14.0;
        if k < 1.0 {
            let hint = within(ui, r, "hint", (1.0 - 2.5 * k).max(0.0));
            let cy = r.top() + HINT / 2.0;
            icons::paint(hint.painter(), icons::RULER, pos2(left + 7.5, cy), 15.0, ORANGE);
            put(hint.painter(), pos2(left + 24.0, cy), Align2::LEFT_CENTER, galley(&hint, "Click a part or side to measure", sans(13.0, 500), t.muted));
        }
        // (The unit stays, at the end of the first line of either.)
        let line = r.top() + HINT / 2.0 + (21.0 - HINT / 2.0) * k;
        if let Some(last) = self.last(menu).filter(|_| k > 0.0) {
            let mut mui = within(ui, r, "measured", ((k - 0.25) / 0.75).max(0.0));
            put(mui.painter(), pos2(left, line), Align2::LEFT_CENTER, galley(&mui, "Measured", sans(12.5, 500), t.text2));
            // (On its way out it takes no clicks.)
            let live = self.live;
            self.live &= self.place.measuring();
            self.values(&mut mui, r, &last, &parts, menu, now);
            self.live = live;
        }
        self.unit(ui, r.right() - 8.0, line);
        if self.live && self.place.comparing {
            ctx.request_repaint();
        }
    }

    fn values(&mut self, ui: &mut Ui, r: Rect, last: &(Place, Measurement), parts: &Parts, menu: &mut Menu, now: f64) {
        let (t, id) = (self.v.t, self.id);
        let (left, right) = (r.left() + 14.0, r.right() - 14.0);
        let place = &last.0;
        let y = r.top() + HEAD;
        self.titles(ui, r.with_min_y(y), place, parts.second, now);
        let mut y = y + FACE + SECOND * parts.second + 6.0;

        let (facts, more) = self.facts(ui, &last.1, menu, right - left);
        if facts.is_empty() {
            put(ui.painter(), pos2(left, y + NONE / 2.0 - 4.0), Align2::LEFT_CENTER, galley_elide(ui, "It left no side of its own", sans(12.5, 500), t.muted, right - left));
        }
        let mut cui = within(ui, Rect::from_min_max(pos2(r.left(), y), pos2(r.right(), y + parts.cards)), "cards", 1.0);
        self.cards(&mut cui, (left, right), y, &facts, menu, now);
        y += parts.cards;

        if more {
            // (As Checks has it for the rest of a list.)
            let mui = within(ui, Rect::from_min_max(pos2(r.left(), y), pos2(r.right(), y + parts.more)), "more", ((parts.more - 8.0) / (MORE - 8.0)).clamp(0.0, 1.0));
            let g = galley(&mui, "See more", sans(12.5, 600), t.text);
            let at = Rect::from_min_size(pos2(left, y + MORE / 2.0 + 1.0 - g.size().y / 2.0), g.size());
            let resp = self.press(&mui, at.expand2(vec2(6.0, 8.0)), id.with("more"));
            put(mui.painter(), at.min, Align2::LEFT_TOP, g);
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Link, true, "See more"));
            if resp.clicked() {
                menu.open_more();
            }
        }
        y += parts.more;

        if parts.compare > 0.0 {
            let mut cui = within(ui, Rect::from_min_max(pos2(r.left(), y), r.max), "compare", parts.compare);
            let r = Rect::from_min_max(pos2(left, y + 6.0), pos2(right, y + 40.0));
            let hit = widgets::Pill::new("Measure to another side").icon(icons::PLUS).show_in(&mut cui, r).clicked();
            if hit && self.live && place.faces.len() == 1 && !place.comparing {
                self.asks.push(Ask::Go(Place { comparing: true, ..place.clone() }));
            }
        }
    }

    /// What is measured by name, at the top of `r`: a feature, a side, or the two sides one under
    /// the other, with a line from number to number.
    fn titles(&mut self, ui: &mut Ui, r: Rect, place: &Place, second: f32, now: f64) {
        let (v, t) = (self.v, self.v.t);
        let (left, right) = (r.left() + 14.0, r.right() - 14.0);
        let pair = place.faces.len() == 2;
        let cy = [r.top() + FACE / 2.0, r.top() + FACE / 2.0 + SECOND];
        for i in 0..2 {
            let k = if i == 0 { 1.0 } else { second };
            if k <= 0.0 {
                continue;
            }
            let (cy, c) = (cy[i], pos2(left + 9.0, cy[i]));
            let clip = if i == 0 { r.with_max_y(r.top() + FACE) } else { Rect::from_min_max(pos2(r.left(), r.top() + FACE), pos2(r.right(), r.top() + FACE + SECOND * k)) };
            let mut rui = within(ui, clip, ("measured", i), k);
            let ui = &mut rui;
            let mut x = left + 28.0;
            let title = match (&place.feature, i) {
                (Some(f), 0) if place.faces.is_empty() => {
                    x = left;
                    pretty(f)
                }
                _ if i < place.faces.len() => {
                    badge(ui, ui.painter(), c, i, false);
                    self.face_title(place, i)
                }
                _ if place.comparing => {
                    // Its number, waiting: a ring that breathes.
                    let beat = (now as f32 * 3.0).sin() * 0.5 + 0.5;
                    ui.painter().circle(c, 8.5, alpha(ORANGE, 0.08 + 0.14 * beat), Stroke::new(1.2, ORANGE));
                    put(ui.painter(), c, Align2::CENTER_CENTER, galley(ui, "2", sans(10.5, 700), ORANGE));
                    put(ui.painter(), pos2(x, cy), Align2::LEFT_CENTER, galley(ui, "Click another side", sans(13.0, 500), t.muted));
                    String::new()
                }
                // (Dropped, and sliding shut.)
                _ => continue,
            };
            let cross = right - 7.0;
            put(ui.painter(), pos2(x, cy), Align2::LEFT_CENTER, galley_elide(ui, &title, sans(13.5, 600), t.text, cross - 13.0 - 6.0 - x));
            let tip = if i == 0 && !pair { "Clear (Esc)" } else if pair { "Drop this side" } else { "Cancel (Esc)" };
            if self.button(ui, pos2(cross, cy), ("drop", i), icons::X, 13.0, 0.0, tip) {
                let to = match (i, place.faces.as_slice()) {
                    (0, [_, b]) => v.build.map(|build| Place::face(build, b.0, b.1)).unwrap_or_default(),
                    (1, [a, ..]) => Place { faces: vec![*a], comparing: false, ..place.clone() },
                    _ => Place { comparing: false, ..place.clone() }.back(),
                };
                self.asks.push(Ask::Go(to));
            }
        }
        // From one number to the other, touching neither.
        let (a, b) = (cy[0] + 14.0, cy[1] - 14.0);
        let b = a + (b - a) * second;
        if b > a + 1.0 {
            let line = Rect::from_min_max(pos2(left + 8.0, a), pos2(left + 10.0, b));
            ui.painter().rect_filled(line, cr(1.0), alpha(ORANGE, 0.55 * second));
        }
    }

    /// Measurements as cards, from `top` down: a number has a button to copy it.
    fn cards(&mut self, ui: &mut Ui, (left, right): (f32, f32), top: f32, facts: &[Fact], menu: &mut Menu, now: f64) {
        let t = self.v.t;
        let wide = right - left;
        for (i, (f, r)) in facts.iter().zip(self.laid(ui, facts, wide)).enumerate() {
            let r = r.translate(vec2(left, top));
            // (Pointed at, the model shows it; clicked, it stays.)
            let resp = self.press(ui, r, self.id.with(("card", f.show)));
            let hv = widgets::hover_css(ui, &resp);
            let on = widgets::anim(ui, resp.id.with("on"), menu.picked == Some(f.show), 0.2);
            if self.live && ui.rect_contains_pointer(r) && resp.contains_pointer() {
                menu.over = Some((f.show, None));
            } else if menu.over == Some((f.show, None)) {
                menu.over = Some((f.show, Some(now)));
                ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64(CROSS + 0.01));
            }
            if resp.clicked() {
                menu.picked = if menu.picked == Some(f.show) { None } else { Some(f.show) };
            }
            let line = lerp_color(lerp_color(t.line, mix(t.muted, 0.6, t.line2), hv), t.text, on);
            ui.painter().rect(r, cr(14.0), t.surface, Stroke::new(1.0 + 0.75 * on, line), StrokeKind::Inside);
            resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, menu.picked == Some(f.show), format!("{}: {}", f.name, f.value)));
            put(ui.painter(), pos2(r.left() + 12.0, r.top() + 19.0), Align2::LEFT_CENTER, galley_elide(ui, f.name, sans(13.0, 500), t.text2, r.width() - 24.0 - if f.number { 20.0 } else { 0.0 }));
            // (It fades in as it changes.)
            let fresh = widgets::appeared(ui.ctx(), self.id.with(("value", i, &f.value)), true).map_or(1.0, |at| widgets::play(ui.ctx(), at, 0.0, 0.18, widgets::ease));
            let mut p = ui.painter().clone();
            p.multiply_opacity(fresh);
            put(&p, pos2(r.left() + 12.0, r.top() + 40.0), Align2::LEFT_CENTER, self.fitted(ui, &f.value, wide).0);
            if f.number && self.copy_button(ui, pos2(r.right() - 18.0, r.top() + 19.0), i, menu, &f.value, now) {
                menu.copied = Some((f.value.clone(), now));
            }
        }
    }

    /// Copy `text`; the icon is a tick for a moment after.
    fn copy_button(&self, ui: &mut Ui, c: Pos2, salt: impl std::hash::Hash + std::fmt::Debug, menu: &Menu, text: &str, now: f64) -> bool {
        let since = menu.copied.as_ref().filter(|x| x.0 == text).map(|x| now - x.1).filter(|s| *s < COPIED);
        if let Some(s) = since {
            ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64(COPIED - s));
        }
        let hit = self.button(ui, c, ("copy", salt), if since.is_some() { icons::CHECK } else { icons::COPY }, 13.0, 0.0, "Copy");
        if hit {
            ui.ctx().copy_text(text.to_string());
        }
        hit
    }
}

/// How far to scroll from `at` for `a` to `b` to show in a view `tall` high: no further than that
/// takes, and with its start in sight if there is not the room for all of it.
fn into_view(at: f32, (a, b): (f32, f32), tall: f32) -> f32 {
    at.max(b - tall).min(a).max(0.0)
}

/// How long the model keeps to a card the pointer has left, on its way to the next.
const CROSS: f64 = 0.12;

/// How far each piece of what is measured is there, and how tall.
#[derive(Clone, Copy, Default)]
struct Parts {
    k: f32,
    second: f32,
    compare: f32,
    cards: f32,
    more: f32,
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
        assert_eq!((role("side(-y)"), role("end(+x)")), ("Front".into(), "Right end".into()));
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
    fn a_page_scrolls_no_further_than_it_takes() {
        // In sight already: it stays. Under the foot, over the top, and taller than the view.
        assert_eq!(into_view(50.0, (100.0, 200.0), 400.0), 50.0);
        assert_eq!(into_view(0.0, (350.0, 500.0), 400.0), 100.0);
        assert_eq!(into_view(300.0, (100.0, 200.0), 400.0), 100.0);
        assert_eq!(into_view(0.0, (150.0, 700.0), 400.0), 150.0);
        // What it is made from is folded away until it is asked for.
        assert!(!Menu::default().made);
    }

    #[test]
    fn the_model_shows_the_card_pointed_at_then_the_one_picked() {
        let mut m = Menu { picked: Some(Show::Area), ..Menu::default() };
        assert_eq!(m.on_model(1.0).0, Some(Show::Area));
        m.over = Some((Show::Size, None));
        assert_eq!(m.on_model(2.0), (Some(Show::Size), Some(Show::Area), 2.0, 1.0));
        // For as long as the pointer rests there, and on its way to the next.
        assert_eq!(m.on_model(9.0).0, Some(Show::Size));
        m.over = Some((Show::Size, Some(9.0)));
        assert_eq!(m.on_model(9.05).0, Some(Show::Size));
        assert_eq!(m.on_model(9.2).0, Some(Show::Area));
        // Another feature begins with nothing picked.
        m.go(Place { feature: Some("body".into()), ..Place::part("plate") }, 10.0);
        assert_eq!(m.on_model(10.0).0, None);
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
