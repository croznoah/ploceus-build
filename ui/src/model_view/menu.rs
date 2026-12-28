//! The parts menu, in the Model tab's card (`deck.rs`): one card with two pages. The first lists
//! the design's parts, with a search. A part (clicked here or on the model) has a page of its
//! own: its size, then what is measured of it, then its features. A feature clicked there is
//! measured whole; a side clicked on the model by itself.
//!
//! Pages slide across as one goes in and back, and the card grows and shrinks to fit. Nothing
//! here changes the view: what was asked for comes back as [`Ask`]s, and what the pointer is on
//! as a [`Target`].

use std::collections::{HashMap, HashSet};

use egui::{Align2, Color32, CornerRadius, CursorIcon, Id, Pos2, Rect, Response, Sense, Stroke, StrokeKind, Ui, pos2, vec2};

use ploceus_eval::material::Made;

use super::deck::{self, BACK, Deck, Mode, Slot};
use super::figure::{self, Figure, GAP, Shows};
use super::measure::{Fact, Measurement};
use super::traced::Show;
use super::reveal::Target;
use super::{ORANGE, PartRow, UNITS, length_text};
use crate::american::american;
use crate::cells::{self, Cell};
use crate::data::{ModelKind, Project};
use crate::hardware::detail;
use crate::icons;
use crate::real::{Build, Part};
use crate::theme::{Theme, alpha, mono, sans};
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
/// What is measured: the line over it, the card with its name and what is under that, then a card
/// for each figure, and the link to the rest of them.
const HEAD: f32 = 38.0;
const NAME: f32 = 40.0;
/// Or the line that says there is nothing to measure.
const NONE: f32 = 20.0;
const MORE: f32 = 38.0;
/// The line that opens what the part is made from.
const LINE: f32 = 42.0;
/// How long a page takes to slide across.
const SLIDE: f32 = 0.34;
/// The button at the foot of a part's page, as at the foot of a page of Checks.
const FOOT: f32 = 66.0;
/// What the parts, the hardware and the references are headed by.
const SEP: f32 = 34.0;
const PARTS: &str = "Parts";
/// How many specs of a bought part its page has: all of them are in its window.
const SPECS: usize = 6;

/// Where the menu is.
#[derive(Clone, Default, PartialEq, Debug)]
pub(super) struct Place {
    /// The part whose page this is (or a page further in).
    pub part: Option<&'static str>,
    /// Its feature that is measured, or whose faces are.
    pub feature: Option<String>,
    /// Its face that is, by itself.
    pub face: Option<u32>,
}

impl Place {
    pub fn part(part: &'static str) -> Self {
        Self { part: Some(part), ..Default::default() }
    }

    /// Its part's page with a face measured.
    pub fn face(build: &Build, part: &'static str, face: u32) -> Self {
        let feature = build.part(part).and_then(|p| p.faces.get(face as usize)).map(|f| f.feature.clone()).filter(|f| !f.is_empty());
        Self { part: Some(part), feature, face: Some(face) }
    }

    /// How many pages in: the list, a part.
    pub fn depth(&self) -> usize {
        self.part.is_some() as usize
    }

    /// Something of the part is measured.
    fn measuring(&self) -> bool {
        self.feature.is_some() || self.face.is_some()
    }

    /// One step back out.
    pub fn back(&self) -> Self {
        match self.part {
            Some(part) if self.measuring() => Self::part(part),
            _ => Self::default(),
        }
    }

    /// A click on the model at `hit`.
    pub fn clicked(&self, build: &Build, hit: Option<(&'static str, u32)>) -> Self {
        let Some((part, face)) = hit else { return self.back() };
        if self.depth() == 0 { Self::part(part) } else { Self::face(build, part, face) }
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
    /// The figure the model shows, of the cards.
    pub cards: Shows<Show>,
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
        if (to.face, &to.feature) != (self.at.face, &self.at.feature) {
            self.cards.clear();
            self.more = false;
        }
        self.at = to;
    }

    /// As clicking the card called `name`. (For screenshots.)
    pub fn pick_card(&mut self, name: &str) {
        let all = self.measured.as_ref().map(|m| m.1.facts(0));
        self.cards.picked = all.and_then(|(a, b)| a.into_iter().chain(b).find(|f| f.name.starts_with(name))).map(|f| f.show);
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
    /// Whether parts can be attached to the chat now, and those that are (none: there is no chat).
    pub chat: Option<(Result<(), &'static str>, Vec<&'static str>)>,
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
    /// Attach this part to the chat, or take it off again.
    Attach(&'static str),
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

/// The unit lengths are in: its right end at `right`. Clicked, where the menu of the others goes.
pub(super) fn unit(ui: &mut Ui, t: &Theme, id: Id, unit: usize, right: f32, cy: f32, live: bool) -> Option<Pos2> {
    let g = galley(ui, UNITS[unit].0, sans(12.5, 560), t.text2);
    let w = g.size().x + 30.0;
    let r = Rect::from_min_size(pos2(right - w, cy - 13.0), vec2(w, 26.0));
    let mut resp = ui.interact(r, id, if live { Sense::click() } else { Sense::hover() }).on_hover_text("Units");
    if live {
        resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    }
    let hv = widgets::hover_css(ui, &resp);
    ui.painter().rect_filled(r, cr(8.0), alpha(t.accent_bg, hv));
    put(ui.painter(), pos2(r.left() + 8.0, cy), Align2::LEFT_CENTER, g);
    icons::paint(ui.painter(), icons::CHEVRON_DOWN, pos2(r.right() - 13.0, cy), 12.0, t.muted);
    widgets::ring(ui.painter(), &resp, r, 8.0, t.accent);
    resp.clicked().then(|| pos2(r.left(), r.bottom() + 6.0))
}

/// A child of `ui` that draws, and takes the pointer, only within `clip`.
pub(super) fn within(ui: &mut Ui, clip: Rect, salt: impl std::hash::Hash + std::fmt::Debug, opacity: f32) -> Ui {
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
    // (And its button under it.)
    let foot = |d: usize| if d > 0 && v.chat.is_some() { FOOT } else { 0.0 };
    let settled = (menu.heights[depth] + over(depth) + foot(depth)).min(most.max(120.0));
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
            let (up, low) = (over(place.depth()), foot(place.depth()));
            let view = Rect::from_min_size(pos2(r.left(), head.bottom() + up), vec2(open_w, if live { settled } else { page_h } - up - low));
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
            let mut bui = within(ui, Rect::from_min_max(view.min, face.clip.max - vec2(1.0, 1.0 + low)), "body", k);
            let h = page.body(&mut bui, view, menu);
            let d = place.depth();
            if menu.heights[d] != h {
                menu.heights[d] = h;
                ctx.request_repaint();
            }
            if low > 0.0 {
                let mut fui = within(ui, face.clip.shrink(1.0), "foot", k);
                page.attach(&mut fui, Rect::from_min_max(pos2(r.left(), r.bottom() - low), r.max));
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

    /// A round 26px button with an icon. True when clicked.
    fn button(&self, ui: &mut Ui, c: Pos2, salt: impl std::hash::Hash + std::fmt::Debug, icon: &'static str, size: f32, tip: &str) -> bool {
        figure::button(ui, self.v.t, c, self.id.with(salt), icon, size, self.live, tip)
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
                // (A circle, as the chevron beside it is.)
                let id = self.id.with("search");
                if figure::button_of(&mut gui, self.v.t, pos2(right, cy), id, icons::SEARCH, 14.0, self.live, "Search parts and features", 28.0, 14.0) && !searching {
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

    /// The unit, which opens the others: its right end at `right`.
    fn unit(&mut self, ui: &mut Ui, right: f32, cy: f32) {
        self.asks.extend(unit(ui, self.v.t, self.id.with("unit"), self.v.unit, right, cy, self.live).map(Ask::Unit));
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
        let from = from + self.product(ui, pos2(view.left(), top + from), view.width());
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

    /// The button that attaches the part to the chat, and takes it off again, in the card's foot.
    fn attach(&mut self, ui: &mut Ui, foot: Rect) {
        let (Some(part), Some((can, held))) = (self.place.part, &self.v.chat) else { return };
        widgets::hline(ui.painter(), foot.left() + 1.0, foot.right() - 1.0, foot.top() + 0.5, self.v.t.line);
        let on = held.contains(&part);
        let row = Rect::from_center_size(foot.center(), vec2(foot.width() - 36.0, 36.0));
        let (word, icon) = if on { ("Attached to chat", icons::CHECK) } else { ("Attach to chat", icons::MESSAGE_SQUARE) };
        // (What is attached can be taken off at any time.)
        let resp = widgets::Pill::new(word).icon(icon).height(36.0).on(on).enabled(self.live && (on || can.is_ok())).show_in(ui, row);
        if resp.clicked() {
            self.asks.push(Ask::Attach(part));
        }
        match can {
            _ if on => _ = resp.on_hover_text("Click to remove it"),
            Err(why) => _ = resp.on_hover_text(*why),
            Ok(()) => {}
        }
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
        if self.button(ui, c, ("eye", parts[0]), if off { icons::EYE_OFF } else { icons::EYE }, 14.0, &tip) {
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
        let rows: Vec<&PartRow> = v.rows.iter().filter(|r| !r.reference && !r.bought).chain(v.rows.iter().filter(|r| r.reference)).filter(|r| !r.same.is_empty()).collect();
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
        let under = if row.reference { "Reference".to_string() } else if row.bought { ["Bought".to_string()].into_iter().chain(self.weight()).collect::<Vec<_>>().join(" · ") } else { self.weight().unwrap_or_default() };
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
        let part = b.part(self.place.part?).filter(|p| p.ours || p.bought)?;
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

    /// What is known of one that is bought, under `at`: its specs, or its sizes from the
    /// catalogue, and the product, which opens its page. Returns their height.
    fn product(&mut self, ui: &mut Ui, at: Pos2, width: f32) -> f32 {
        let (v, t) = (self.v, self.v.t);
        let Some(row) = self.place.part.and_then(|p| v.hardware.iter().map(|(r, _)| r).find(|r| r.parts.contains(&p))) else { return 0.0 };
        let mut cells = detail::specs(row);
        // (The longest list is the catalogue's: the rest of it is in its window.)
        let sizes = if detail::catalogued(row) { detail::sizes(row, v.unit) } else { vec![] };
        let more = cells.len() + sizes.len() > SPECS;
        cells.extend(sizes);
        cells.truncate(SPECS);
        let (x, w) = (at.x + 16.0, width - 32.0);
        let mut y = at.y;
        if !cells.is_empty() {
            let laid = cells::lay(ui, w, &cells);
            cells::paint(ui, pos2(x, y + 2.0), w, &cells, &laid, t);
            y += laid.height + 4.0;
        }
        if more {
            let g = galley(ui, "See more", sans(12.5, 600), t.text);
            let r = Rect::from_min_size(pos2(at.x + 14.0, y + 2.0), g.size());
            let resp = self.press(ui, r.expand2(vec2(6.0, 8.0)), self.id.with("all-specs"));
            put(ui.painter(), r.min, Align2::LEFT_TOP, g);
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Link, true, "See more"));
            if resp.clicked() {
                self.asks.push(Ask::Details(row.key));
            }
            y = r.bottom() + 14.0;
        }
        if let Some((cell, url)) = detail::product(row) {
            if y > at.y {
                widgets::hline(ui.painter(), at.x + 1.0, at.x + width - 1.0, y - 0.5, t.line);
            }
            let room = if url.is_some() { w - 24.0 } else { w };
            let laid = cells::lay(ui, room, std::slice::from_ref(&cell));
            let card = Rect::from_min_size(pos2(at.x, y), vec2(width, laid.height + 4.0));
            let resp = url.map(|u| (self.press(ui, card, self.id.with("product")), u));
            let hv = resp.as_ref().map_or(0.0, |(r, _)| widgets::hover_css(ui, r));
            ui.painter().rect_filled(card.shrink2(vec2(6.0, 4.0)), cr(11.0), alpha(t.accent_bg, hv));
            cells::paint(ui, pos2(x, y + 2.0), room, std::slice::from_ref(&cell), &laid, t);
            if let Some((resp, u)) = resp {
                icons::paint(ui.painter(), icons::ARROW_UP_RIGHT, pos2(at.x + width - 21.0, card.center().y), 14.0, lerp_color(t.muted, t.text, hv));
                if resp.on_hover_text(&u).clicked() {
                    ui.ctx().open_url(egui::OpenUrl::new_tab(u));
                }
            }
            y = card.bottom();
        }
        if y > at.y {
            widgets::hline(ui.painter(), at.x + 1.0, at.x + width - 1.0, y - 0.5, t.line);
        }
        y - at.y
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
                let off = on && self.place.face.is_none();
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

    /// What to call what is measured: the feature, or the face and what it is a side of.
    fn title(&self, place: &Place) -> String {
        let Some(face) = place.face else { return place.feature.as_deref().map(pretty).unwrap_or_default() };
        let Some(part) = place.part.and_then(|p| self.v.build?.part(p)) else { return String::new() };
        let Some(f) = part.faces.get(face as usize) else { return String::new() };
        let all = super::faces_of(part, &f.feature);
        let own = all.iter().position(|x| *x == face).map(|i| face_labels(part, &all).swap_remove(i)).unwrap_or_else(|| role(&f.role));
        match f.feature.as_str() {
            "" => own,
            // (The only side it has.)
            f if all.len() == 1 => pretty(f),
            f => format!("{own} of the {}", f.replace('_', " ")),
        }
    }

    /// What this page has measured, or had, on its way out.
    fn last(&self, menu: &Menu) -> Option<(Place, Measurement)> {
        menu.measured.clone().filter(|(p, _)| p.part == self.place.part)
    }

    /// Where each card goes, from the top left of them all.
    fn laid(&self, ui: &Ui, facts: &[Fact], wide: f32) -> Vec<Rect> {
        figure::laid(facts.iter().map(|f| figure::fitted(ui, self.v.t, &f.value, wide).1), wide)
    }

    /// The cards there are of `m`, and whether there are more to see: of those the long ones come
    /// last, to leave no gaps.
    fn facts(&self, ui: &Ui, m: &Measurement, menu: &Menu, wide: f32) -> (Vec<Fact>, bool) {
        let (mut all, mut more) = m.facts(self.v.unit);
        if !menu.more {
            return (all, !more.is_empty());
        }
        more.sort_by_key(|f| figure::fitted(ui, self.v.t, &f.value, wide).1);
        all.append(&mut more);
        (all, false)
    }

    /// How far the measurement is there, and the height of its cards and of the link to the rest
    /// of them.
    fn measured_parts(&self, ui: &Ui, menu: &Menu) -> Parts {
        let ctx = ui.ctx();
        let id = self.id.with(("measured", self.place.part));
        let last = self.last(menu);
        let k = widgets::anim(ui, id, self.place.measuring() && last.is_some(), 0.26);
        let Some(last) = last else { return Parts::default() };
        let wide = self.fold.width - 28.0;
        let (facts, more) = self.facts(ui, &last.1, menu, wide);
        let tall = self.laid(ui, &facts, wide).last().map(|r| r.bottom());
        let ease = |salt: &str, to: f32| widgets::tween(ctx, id.with(salt), to, 0.24, widgets::ease);
        Parts {
            k,
            cards: ease("cards", tall.unwrap_or(NONE)),
            // (Without it the cards still stand clear of what is under them.)
            more: ease("more", if more { MORE } else { 8.0 }),
        }
    }

    fn measured_height(&self, ui: &Ui, menu: &Menu) -> f32 {
        let p = self.measured_parts(ui, menu);
        let full = HEAD + NAME + GAP + p.cards + p.more + 8.0;
        HINT + (full - HINT) * p.k
    }

    /// What is measured, in `r` under the part: the feature or the face, what to read first of it
    /// as cards, and all else there is to say. With nothing measured, what to click for it.
    fn measured(&mut self, ui: &mut Ui, r: Rect, menu: &mut Menu) {
        let t = self.v.t;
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
    }

    fn values(&mut self, ui: &mut Ui, r: Rect, last: &(Place, Measurement), parts: &Parts, menu: &mut Menu, now: f64) {
        let (t, id) = (self.v.t, self.id);
        let (left, right) = (r.left() + 14.0, r.right() - 14.0);
        let place = &last.0;
        // What it is, on a card as those it is one of are listed on.
        let card = Rect::from_min_max(pos2(left, r.top() + HEAD), pos2(right, r.top() + HEAD + NAME));
        ui.painter().rect(card, cr(14.0), t.surface, Stroke::new(1.0, t.line), StrokeKind::Inside);
        let cross = pos2(card.right() - 19.0, card.center().y);
        let title = galley_elide(ui, &self.title(place), sans(13.0, 500), t.text, cross.x - 19.0 - card.left() - 12.0);
        put(ui.painter(), pos2(card.left() + 12.0, card.center().y), Align2::LEFT_CENTER, title);
        if self.button(ui, cross, "drop", icons::X, 13.0, "Clear (Esc)") {
            self.asks.push(Ask::Go(place.back()));
        }
        let mut y = card.bottom() + GAP;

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
    }

    /// Measurements as cards, from `top` down: a number has a button to copy it.
    fn cards(&mut self, ui: &mut Ui, (left, right): (f32, f32), top: f32, facts: &[Fact], menu: &mut Menu, now: f64) {
        let t = self.v.t;
        let wide = right - left;
        for (i, (f, r)) in facts.iter().zip(self.laid(ui, facts, wide)).enumerate() {
            let r = r.translate(vec2(left, top));
            // (Pointed at, the model shows it; clicked, it stays. The value fades in as it changes.)
            let fresh = widgets::appeared(ui.ctx(), self.id.with(("value", i, &f.value)), true).map_or(1.0, |at| widgets::play(ui.ctx(), at, 0.0, 0.18, widgets::ease));
            let value = figure::fitted(ui, t, &f.value, wide).0;
            let card = Figure { name: f.name, icon: None, text: &f.value, value, number: f.number, shows: true, picked: menu.cards.picked == Some(f.show), live: self.live, pad: 12.0, fresh };
            let did = figure::figure(ui, t, r, self.id.with(("card", f.show)), &card);
            if self.live {
                menu.cards.did(ui.ctx(), f.show, did, now);
            }
        }
    }
}

/// How far to scroll from `at` for `a` to `b` to show in a view `tall` high: no further than that
/// takes, and with its start in sight if there is not the room for all of it.
fn into_view(at: f32, (a, b): (f32, f32), tall: f32) -> f32 {
    at.max(b - tall).min(a).max(0.0)
}

/// How far each piece of what is measured is there, and how tall.
#[derive(Clone, Copy, Default)]
struct Parts {
    k: f32,
    cards: f32,
    more: f32,
}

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
        assert_eq!((face.depth(), face.feature.as_deref(), face.face), (1, Some("body"), Some(3)));
        // Another face takes its place, of another part too.
        assert_eq!(face.clicked(&b, Some(("plate", 4))).face, Some(4));
        assert_eq!(face.clicked(&b, Some(("block", 0))), Place::face(&b, "block", 0));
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
    fn another_feature_begins_with_nothing_picked() {
        let mut m = Menu::default();
        m.cards.picked = Some(Show::Area);
        assert_eq!(m.cards.at(1.0).0, Some(Show::Area));
        m.go(Place { feature: Some("body".into()), ..Place::part("plate") }, 10.0);
        assert_eq!(m.cards.at(10.0).0, None);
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
