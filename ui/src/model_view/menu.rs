//! The parts menu, in the Model tab's card (`deck.rs`): one card with a few pages. The first lists
//! the design's parts, with a search. Those the design has in a `group` are one row there, which
//! opens a page with them, shown alone. A part (clicked here or on the model) has a page of its
//! own: its size, what it is made of, then its features. A feature clicked there shows its sizes on
//! the model, as a side clicked on the model does (what more there is to measure is the ruler's);
//! each has a menu to call it something else, copy it or delete it.
//!
//! Pages slide across as one goes in and back, and the card grows and shrinks to fit. Nothing
//! here changes the view: what was asked for comes back as [`Ask`]s, and what the pointer is on
//! as a [`Target`].

use std::collections::{HashMap, HashSet};

use egui::{Align2, Color32, CornerRadius, CursorIcon, Id, Pos2, Rect, Response, Sense, Stroke, StrokeKind, Ui, pos2, vec2};

use ploceus_eval::material::Made;

use super::deck::{self, BACK, Deck, Mode, Slot};
use super::figure;
use super::hand::scrub::Hold;
use super::reveal::Target;
use super::{GroupRow, ORANGE, PartRow, UNITS, length_text};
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
/// The line that opens what the part is made from.
const LINE: f32 = 42.0;
/// How long a page takes to slide across.
const SLIDE: f32 = 0.34;
/// The button at the foot of a part's page, as at the foot of a page of Checks.
const FOOT: f32 = 66.0;
/// What the parts, the hardware and the references are headed by.
const SEP: f32 = 34.0;
const GROUPS: &str = "Groups";
const PARTS: &str = "Parts";
const HARDWARE: &str = "Hardware";
const REFERENCES: &str = "References";
/// How many specs of a bought part its card in the chat has: all of them are under Details on its page.
const SPECS: usize = 6;

/// Where the menu is.
#[derive(Clone, Default, PartialEq, Debug)]
pub(crate) struct Place {
    /// The group whose page this is, or that the part was opened from, after those it is in.
    pub groups: Vec<&'static str>,
    /// The part whose page this is (or a page further in).
    pub part: Option<&'static str>,
    /// What is bought whose page this is, by its key, where that is no part of the design.
    pub item: Option<&'static str>,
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
        Self { part: Some(part), feature, face: Some(face), ..Default::default() }
    }

    /// A group's page, by the groups it is in and then it.
    pub fn group(path: &[&'static str]) -> Self {
        Self { groups: path.to_vec(), ..Default::default() }
    }

    /// The group it is at, or among the parts of.
    pub fn here(&self) -> Option<&'static str> {
        self.groups.last().copied()
    }

    /// The page of something bought: the part that stands for it, as of any other, or its own.
    pub fn bought(row: &crate::hardware::Row) -> Self {
        match row.parts.first() {
            Some(part) if row.one.len() < 2 => Self::part(part),
            _ => Self { item: Some(row.key), ..Default::default() },
        }
    }

    /// Whether it is among parts (the list, or a group's) or at one of them.
    pub fn depth(&self) -> usize {
        self.part.is_some() as usize
    }

    /// Which page it is: the list, a group, a part (or something bought).
    fn page(&self) -> usize {
        if self.part.is_some() || self.item.is_some() { 2 } else { !self.groups.is_empty() as usize }
    }

    /// The sheet it is on: one for the list and for each group, and one for all parts.
    fn sheet(&self) -> (usize, &'static str) {
        let d = self.page();
        (d, self.here().filter(|_| d == 1).unwrap_or(""))
    }

    /// How far in that is.
    fn level(&self) -> usize {
        self.groups.len() + (self.page() == 2) as usize
    }

    /// The page of parts it is on, or was opened from.
    fn among(&self) -> Self {
        Self::group(&self.groups)
    }

    /// The page its top line leads back to.
    fn over(&self) -> Self {
        if self.page() == 2 { self.among() } else { Self::group(&self.groups[..self.groups.len().saturating_sub(1)]) }
    }

    /// Something of the part is measured.
    fn measuring(&self) -> bool {
        self.feature.is_some() || self.face.is_some()
    }

    /// One step back out.
    pub fn back(&self) -> Self {
        match self.part {
            Some(part) if self.measuring() => Self { groups: self.groups.clone(), ..Self::part(part) },
            _ => self.over(),
        }
    }

    /// A click on the model at `hit`.
    pub fn clicked(&self, build: &Build, hit: Option<(&'static str, u32)>) -> Self {
        let Some((part, face)) = hit else { return self.back() };
        Self { groups: self.groups.clone(), ..if self.depth() == 0 { Self::part(part) } else { Self::face(build, part, face) } }
    }
}

/// What of a page is brought into view.
#[derive(Clone, Copy)]
enum Seek {
    /// The row of what is selected.
    Row,
    Made,
    Details,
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
    /// What is brought into view, and since when.
    seek: Option<(Seek, Option<f64>)>,
    /// What the part is made from is folded away.
    folded: bool,
    /// What else is known of something bought is folded out.
    details: bool,
    /// The feature that is being called something else, what, and whether that has just begun.
    pub renaming: Option<(String, String, bool)>,
    /// What the menu of what the part is made of says, one pick after another.
    pub made: Option<super::hand::made::Choices>,
    /// The feature whose menu was opened last.
    pub of: Option<(String, Pos2)>,
    /// How far each page is scrolled, and its height as last drawn.
    sheets: HashMap<(usize, &'static str), (f32, f32)>,
    /// The card's height.
    shown: f32,
    /// Where the menu was last clicked: what slides under the pointer there as the card changes is
    /// not pointed at until it moves.
    still: Option<Pos2>,
    /// The hardware line the pointer is on.
    pub line: Option<usize>,
    /// The group whose row the pointer is on.
    pub over: Option<&'static str>,
}

impl Menu {
    pub fn go(&mut self, mut to: Place, now: f64) {
        // (Another side of the part it is on: the way back is as it was.)
        if to.part.is_some() && to.part == self.at.part {
            to.groups = self.at.groups.clone();
        }
        if to == self.at {
            return;
        }
        if self.at.sheet() != to.sheet() {
            self.from = Some((self.at.clone(), now, self.shown));
            if to.level() >= self.at.level() {
                self.sheets.entry(to.sheet()).or_default().0 = 0.0;
            }
        }
        if to.feature != self.at.feature {
            self.renaming = None;
        }
        self.seek = to.measuring().then_some((Seek::Row, None));
        self.at = to;
    }

    /// As clicking "Made from". (For screenshots.)
    pub fn open_made(&mut self) {
        self.folded = !self.folded;
        self.seek = (!self.folded).then_some((Seek::Made, None));
    }

    /// As clicking "Details".
    pub fn open_details(&mut self) {
        self.details = !self.details;
        self.seek = self.details.then_some((Seek::Details, None));
    }

    /// `Esc`: the search closes, or one step back.
    pub fn escape(&mut self, now: f64) {
        if self.at.page() == 0 {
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
    pub groups: &'a [GroupRow],
    /// What the design buys, and the picture of each.
    pub hardware: &'a [(crate::hardware::Row, crate::hardware::Picture)],
    pub build: Option<&'a Build>,
    pub previews: &'a HashMap<(ModelKind, u32, &'static str), (egui::TextureId, egui::Vec2)>,
    pub hidden: &'a HashSet<&'static str>,
    /// What the pointer is on in the view: its row shows it too. And the hardware line.
    pub lit: Option<&'a Target>,
    pub lit_line: Option<usize>,
    /// What the part is made from can be changed here.
    pub edits: bool,
    /// The color that is being picked for the part.
    pub paint: Option<egui::Color32>,
    /// Whether each of the part's three sizes can be dragged, as far as that is known; and how full
    /// the prints are while that is.
    pub sizes: [Option<bool>; 3],
    pub full: Option<f64>,
    pub unit: usize,
    /// Whether parts can be attached to the chat now, and those that are (none: there is no chat).
    pub chat: Option<(Result<(), &'static str>, Vec<&'static str>)>,
}

/// Something to do for the menu.
pub(super) enum Ask {
    Go(Place),
    /// Hide these parts, or show them again.
    Eye(Vec<&'static str>),
    /// Open the menu of a feature, here.
    Row(String, Pos2),
    /// Open the menu of what the part is made of, or how it is printed.
    Made(super::hand::made::Of, Pos2),
    /// One of the part's three sizes is pointed at, or dragged.
    Size(usize, super::hand::scrub::Hold),
    /// How full it is is dragged, from here.
    Full(f32),
    /// Pick another color for the part, from its swatch here.
    Paint(Rect),
    /// Call a feature something else.
    Rename(String, String),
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
        out.push(if given { c.sub("Infill") } else { c.sub("Infill, assumed").tip("The design doesn't say its infill, so it is taken as 15%, as slicers print") });
    }
    out
}

/// The specs of something bought, and its sizes from the catalogue.
fn known(row: &crate::hardware::Row, unit: usize) -> Vec<Cell> {
    let mut out = detail::specs(row);
    if detail::catalogued(row) {
        out.extend(detail::sizes(row, unit));
    }
    out
}

/// What there is of something bought on the model, to be hidden by: its parts, and the places its
/// lines put it in, as its key.
pub(super) fn things(row: &crate::hardware::Row) -> Vec<&'static str> {
    row.parts.iter().copied().chain(row.placed.then_some(row.key)).collect()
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
    let k = slot.open;

    // (Its tab picked again: back to the list.)
    if deck.mode == Mode::Parts && std::mem::take(&mut deck.first) {
        menu.go(Place::default(), ui.input(|i| i.time));
    }
    menu.over = None;
    let place = menu.at.clone();
    let depth = place.page();
    let slide = menu.from.as_ref().map_or(1.0, |f| widgets::play(&ctx, f.1, 0.0, SLIDE, widgets::ease));
    if slide >= 1.0 {
        menu.from = None;
    }
    let most = slot.most();
    // (A page within has the way back over it.)
    let over = |d: usize| if d > 0 { BACK } else { 0.0 };
    // (And its button under it.)
    let foot = |d: usize| if d == 2 && v.chat.is_some() && place.part.is_some() { FOOT } else { 0.0 };
    let settled = (menu.sheets.get(&place.sheet()).map_or(0.0, |s| s.1) + over(depth) + foot(depth)).min(most.max(120.0));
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
        let inwards = out.as_ref().is_none_or(|o| menu.at.level() >= o.level());
        let (op, dx) = if live { (((slide - 0.2) / 0.8).clamp(0.0, 1.0), 36.0 * (1.0 - slide)) } else { ((1.0 - slide * 1.8).max(0.0), -36.0 * slide) };
        if op <= 0.0 && !live {
            continue;
        }
        let dx = if inwards { dx } else { -dx };
        let mut page = Page { v, id: id.with(("page", place.sheet())), live, place, fold: slot, ends: false, target: None, asks: vec![] };
        let mut pui = within(ui, face.clip.shrink(1.0), ("page", place.sheet()), op * face.opacity);
        pui.with_visual_transform(egui::emath::TSTransform::from_translation(vec2(dx, 0.0)), |ui| {
            let head = Rect::from_min_size(r.min, vec2(w, head_h));
            if place.page() == 0 {
                page.list_head(ui, head, menu);
            }
            if k <= 0.0 {
                return;
            }
            let (up, low) = (over(place.page()), foot(place.page()));
            let view = Rect::from_min_size(pos2(r.left(), head.bottom() + up), vec2(open_w, if live { settled } else { page_h } - up - low));
            if up > 0.0 {
                let mut lui = within(ui, face.clip.shrink(1.0), "back", k);
                let line = Rect::from_min_size(pos2(r.left(), head.bottom()), vec2(open_w, up));
                // (One of several that are the same goes by their name, and leads to the others.)
                let lot = place.part.and_then(|p| v.rows.iter().find(|x| x.same.len() > 1 && x.same.contains(&p)).map(|x| (x, x.same.iter().position(|s| *s == p).unwrap_or(0))));
                let named = |p: &Place| p.here().and_then(|g| v.groups.iter().find(|x| x.name == g)).map_or("All parts", |g| g.label.as_str());
                let item = place.item.and_then(|k| v.hardware.iter().find(|h| h.0.key == k));
                let name = match lot {
                    _ if item.is_some() => item.map_or("", |h| h.0.short.as_str()),
                    Some((row, _)) => row.lot.as_str(),
                    None => place.part.map_or_else(|| named(place), |p| v.rows.iter().find(|x| x.name == p).map_or(p, |x| x.label.as_str())),
                };
                let room = line.with_max_x(line.right() - if lot.is_some() { 90.0 } else { 0.0 });
                let to = place.over();
                let tip = format!("{} (Esc)", named(&to));
                if deck::back(&mut lui, v.t, room, name, None, &tip, false, live) {
                    page.asks.push(Ask::Go(to));
                }
                if let Some((row, k)) = lot {
                    let corner = pos2(line.right() - 14.0, line.center().y - 14.0);
                    let to = crate::assemble::sheet::pager(&mut lui, corner, k, row.same.len(), 28.0, v.t.bg2, ("Previous", "Next"), v.t);
                    if let Some(to) = to.filter(|_| live) {
                        page.asks.push(Ask::Go(Place { groups: place.groups.clone(), ..Place::part(row.same[to]) }));
                    }
                }
            }
            let mut bui = within(ui, Rect::from_min_max(view.min, face.clip.max - vec2(1.0, 1.0 + low)), "body", k);
            let h = page.body(&mut bui, view, menu);
            let tall = &mut menu.sheets.entry(place.sheet()).or_default().1;
            if *tall != h {
                *tall = h;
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

/// What a part's page has at its top, for the chat: its color and size, and what it is made of or
/// which product it is. How tall that is, and what was asked for.
pub(super) fn one(ui: &mut Ui, v: &Shown, part: &'static str, at: Pos2, w: f32) -> (f32, Vec<Ask>) {
    let (place, fold) = (Place::part(part), Slot::open_at(at, w));
    let mut page = Page { v, id: ui.scope_id().with("part-card"), live: true, place: &place, fold: &fold, ends: true, target: None, asks: vec![] };
    page.info(ui, Rect::from_min_size(at, vec2(w, INFO)));
    let mut tall = INFO + page.specs(ui, at + vec2(0.0, INFO), w);
    tall += page.product(ui, at + vec2(0.0, tall), w);
    if tall > INFO {
        widgets::hline(ui.painter(), at.x + 1.0, at.x + w - 1.0, at.y + INFO - 0.5, v.t.line);
    }
    (tall, page.asks)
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
    /// It is a card in the chat, which ends where this does: there is no line under the last of it.
    ends: bool,
    target: Option<Target>,
    asks: Vec<Ask>,
}

impl<'a> Page<'a> {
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

    // ------------------------------------------------------------ pages

    /// The page under the top line: its whole height, of which `view` shows a part.
    fn body(&mut self, ui: &mut Ui, view: Rect, menu: &mut Menu) -> f32 {
        let d = self.place.page();
        let sheet = menu.sheets.entry(self.place.sheet()).or_default();
        let most = (sheet.1 - view.height()).max(0.0);
        if self.live && ui.rect_contains_pointer(view) {
            let by = ui.input(|i| i.smooth_scroll_delta.y);
            if by != 0.0 {
                sheet.0 -= by;
                menu.seek = None;
            }
        }
        // (`view` is what the page will have once the card has grown to it.)
        if self.live {
            sheet.0 = sheet.0.clamp(0.0, most);
        }
        let mut lui = within(ui, view, "scroll", 1.0);
        let top = view.top() - sheet.0;
        let tall = match d {
            0 => self.list(&mut lui, view, top, menu),
            1 => self.group(&mut lui, view, top, menu),
            _ if self.place.item.is_some() => self.item(&mut lui, view, top, menu),
            _ => self.part(&mut lui, view, top, menu),
        };
        // More of it below: what is there goes out into the card's foot.
        let below = top + tall - view.bottom();
        if below > 1.0 {
            deck::fade(&lui, view.shrink2(vec2(16.0, 0.0)), (below / 24.0).min(1.0), self.v.t);
        }
        tall
    }

    /// A part's page, from `top` down: the part, what it is made of, and what it is made from. All
    /// of it scrolls, as a page of Checks does.
    fn part(&mut self, ui: &mut Ui, view: Rect, top: f32, menu: &mut Menu) -> f32 {
        self.info(ui, Rect::from_min_size(pos2(view.left(), top), vec2(view.width(), INFO)));
        let from = INFO + self.specs(ui, pos2(view.left(), top + INFO), view.width());
        let at = pos2(view.left(), top + from);
        // (A card in the chat has nothing to fold away.)
        let from = from + if self.ends { self.product(ui, at, view.width()) } else { self.problems(ui, at, view.width()) };
        let made = from + self.made_from(ui, view, top + from, menu);
        let tall = made + if self.ends { 0.0 } else { self.details(ui, view, top + made, menu) };
        self.seek(ui, menu, view, tall, (from, made), (made, tall));
        tall
    }

    /// Scroll to what is to be seen of a page that is `tall`: what it is made from, or its details,
    /// each from where to where.
    fn seek(&self, ui: &Ui, menu: &mut Menu, view: Rect, tall: f32, made: (f32, f32), details: (f32, f32)) {
        if !self.live {
            return;
        }
        // (What is brought into view may still be growing.)
        let now = ui.input(|i| i.time);
        // (Not before it is known how tall it is, and how much of it there is room for.)
        let sheet = menu.sheets.entry(self.place.sheet()).or_default();
        if sheet.1 != tall {
            ui.ctx().request_repaint();
        } else if let Some((what, at)) = &mut menu.seek {
            let (what, since) = (*what, now - *at.get_or_insert(now));
            let row = self.place.part.and_then(|p| self.v.build?.part(p)?.features.iter().position(|f| Some(&f.name) == self.place.feature.as_ref()));
            let (a, b) = match (what, row) {
                (Seek::Row, Some(i)) if !menu.folded => (made.0 + LINE + FEATURE * i as f32, made.0 + LINE + FEATURE * (i + 1) as f32 + 14.0),
                (Seek::Row, _) => (sheet.0, sheet.0),
                (Seek::Made, _) => made,
                (Seek::Details, _) => details,
            };
            let by = into_view(sheet.0, (a, b), view.height()) - sheet.0;
            sheet.0 += by * 0.3;
            if by.abs() < 0.5 && since > SLIDE as f64 {
                menu.seek = None;
            } else {
                ui.ctx().request_repaint();
            }
        }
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

    /// `key`: of the row it is in.
    fn eye(&mut self, ui: &mut Ui, c: Pos2, key: &'static str, parts: &[&'static str], n: usize) {
        let off = self.off(parts);
        let tip = match (off, n) {
            (true, 1) => "Show part".to_string(),
            (true, n) => format!("Show all {n}"),
            (_, 1) => "Hide part".into(),
            (_, n) => format!("Hide all {n}"),
        };
        if self.button(ui, c, ("eye", key), if off { icons::EYE_OFF } else { icons::EYE }, 14.0, &tip) {
            self.asks.push(Ask::Eye(parts.to_vec()));
        }
    }

    /// What a part of the list is and how many pieces that is, over it, `k` of it there. A line
    /// sets it off from what is over it (not the `first`).
    fn heading(&self, ui: &Ui, (left, right): (f32, f32), y: f32, what: &str, n: usize, k: f32, first: bool) -> f32 {
        let (p, t) = (ui.painter(), self.v.t);
        if !first {
            p.hline(left + 6.0..=right - 6.0, y + 5.0 * k, Stroke::new(1.0, alpha(t.line2, k)));
        }
        let g = put(p, pos2(left + 6.0, y + SEP * k - 12.0), Align2::LEFT_CENTER, galley(ui, what, sans(12.0, 620), alpha(t.text2, k)));
        put(p, pos2(g.right() + 6.0, y + SEP * k - 12.0), Align2::LEFT_CENTER, galley(ui, n.to_string(), sans(12.0, 500), alpha(t.muted, k)));
        y + SEP * k
    }

    /// The page of something bought that is no part: as a part's, with what is known of it.
    fn item(&mut self, ui: &mut Ui, view: Rect, top: f32, menu: &mut Menu) -> f32 {
        let (v, t) = (self.v, self.v.t);
        let Some((row, pic)) = v.hardware.iter().find(|h| Some(h.0.key) == self.place.item) else { return 0.0 };
        let r = Rect::from_min_size(pos2(view.left(), top), vec2(view.width(), INFO));
        let things = things(row);
        let off = !things.is_empty() && self.off(&things);
        let fade = 1.0 - 0.55 * widgets::anim_with(ui, self.id.with(("off", row.key)), off, 0.2, widgets::css_ease);
        self.pictured(ui, pos2(r.left() + 36.0, r.center().y), pic, fade);
        let eye = pos2(r.right() - 8.0 - 13.0, r.center().y);
        let (x, w) = (r.left() + 72.0, eye.x - 13.0 - 6.0 - r.left() - 72.0);
        let pieces = format!("{} piece{}", row.qty, if row.qty == 1 { "" } else { "s" });
        let (head, under) = if row.spec.is_empty() { (pieces, "Bought".to_string()) } else { (row.spec.clone(), format!("Bought · {pieces}")) };
        put(ui.painter(), pos2(x, r.center().y - 9.0), Align2::LEFT_CENTER, galley_elide(ui, &head, sans(15.0, 600), alpha(t.text, fade), w));
        put(ui.painter(), pos2(x, r.center().y + 10.0), Align2::LEFT_CENTER, galley_elide(ui, &under, sans(12.0, 500), alpha(t.text2, fade), w));
        if !things.is_empty() {
            self.eye(ui, eye, row.key, &things, row.qty as usize);
        }
        widgets::hline(ui.painter(), r.left() + 1.0, r.right() - 1.0, r.bottom() - 0.5, t.line);
        let from = INFO + self.problems(ui, pos2(view.left(), top + INFO), view.width());
        let tall = from + self.details(ui, view, top + from, menu);
        self.seek(ui, menu, view, tall, (from, from), (from, tall));
        tall
    }

    /// The picture of something bought, its middle at `c`.
    fn pictured(&self, ui: &Ui, c: Pos2, pic: &crate::hardware::Picture, fade: f32) {
        match pic {
            crate::hardware::Picture::Ready(tex) => {
                let r = Rect::from_center_size(c, super::THUMB);
                ui.painter().image(*tex, r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE.gamma_multiply(fade));
            }
            _ => icons::paint(ui.painter(), icons::icon(icons::PACKAGE).stroke(1.6), c, 18.0, alpha(self.v.t.muted, fade)),
        }
    }

    /// What the design buys, how many of each (none: it is not for here): pointed at it lights up on
    /// the model, clicked it opens its page. `first`: there is nothing over it.
    fn hardware(&mut self, ui: &mut Ui, (left, right): (f32, f32), mut y: f32, (all, counts): (usize, &[usize]), first: bool, menu: &mut Menu) -> f32 {
        let (v, t, id) = (self.v, self.v.t, self.id);
        let ctx = ui.ctx().clone();
        let Some(k) = widgets::transition_local(&ctx, id.with("hardware"), counts.iter().any(|n| *n > 0), 0.2, widgets::cubic_out) else { return y };
        y = self.heading(ui, (left, right), if first { y - 9.0 * k } else { y }, HARDWARE, all, k, first);
        for ((row, pic), n) in v.hardware.iter().zip(counts) {
            let Some(rk) = widgets::transition_local(&ctx, id.with(("row", row.key)), *n > 0, 0.2, widgets::cubic_out) else { continue };
            let clip = Rect::from_min_max(pos2(left, y), pos2(right, y + ROW * rk));
            let mut rui = within(ui, clip, ("row", row.key), widgets::slide_opacity(rk) * rk);
            let ui = &mut rui;
            let rr = Rect::from_min_size(clip.min, vec2(clip.width(), ROW));
            let cy = rr.center().y;
            let resp = self.press(ui, rr, id.with(("part", row.key)));
            let mine = v.lit.is_some_and(|l| row.parts.contains(&l.part)) || !row.nut && v.lit_line.is_some_and(|l| row.lines.contains(&l));
            let things = things(row);
            let off = !things.is_empty() && self.off(&things);
            let fade = 1.0 - 0.55 * widgets::anim_with(ui, id.with(("off", row.key)), off, 0.2, widgets::css_ease);
            let hv = widgets::anim_with(ui, resp.id.with("bg"), resp.hovered() || mine, 0.15, widgets::css_ease);
            ui.painter().rect_filled(rr.shrink2(vec2(0.0, 1.0)), cr(11.0), alpha(t.accent_bg, hv));
            // (One that is a reference part is lit as that.)
            if resp.hovered() && !off {
                match row.part {
                    Some(p) => self.target = Some(Target::part(p)),
                    None => menu.line = Some(row.line).filter(|_| row.placed && menu.still.is_none()),
                }
            }
            let thumb = Rect::from_min_size(pos2(rr.left() + 6.0, cy - 15.0), vec2(34.0, 30.0));
            if resp.clicked() {
                self.asks.push(Ask::Go(Place { groups: self.place.groups.clone(), ..Place::bought(row) }));
            }
            self.pictured(ui, thumb.center(), pic, fade);
            let chevron = pos2(rr.right() - 13.0, cy);
            let eye = pos2(chevron.x - 28.0, cy);
            let mut end = eye.x - 13.0;
            if *n > 1 {
                end = self.times(ui, end, cy, *n, fade);
            }
            // (What is not on the model is not there to hide.)
            if !things.is_empty() {
                self.eye(ui, eye, row.key, &things, row.qty as usize);
            }
            // Its name, and its size under it, as in Assembly.
            let x = rr.left() + 52.0;
            let (up, room) = (if row.spec.is_empty() { 0.0 } else { 8.0 }, end - 6.0 - x);
            let g = galley_elide(ui, &row.short, sans(13.5, 560), alpha(t.text, fade), room);
            let size = galley_elide(ui, &row.spec, sans(12.0, 480), alpha(t.muted, fade), room);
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

    /// The row of a part, or of several that are the same. `hits`: of its features, those a search
    /// (`all`) finds; `by_name`: it finds the part itself.
    #[allow(clippy::too_many_arguments)]
    fn row(&mut self, ui: &mut Ui, (left, right): (f32, f32), mut y: f32, row: &PartRow, (by_name, hits): (bool, &[bool]), keep: bool, all: bool) -> f32 {
        let (v, t, id) = (self.v, self.v.t, self.id);
        let ctx = ui.ctx().clone();
        // Rows slide shut as the search leaves them out, and open again.
        let Some(rk) = widgets::transition_local(&ctx, id.with(("row", row.name)), keep, 0.2, widgets::cubic_out) else { return y };
        let rr = Rect::from_min_max(pos2(left, y), pos2(right, y + ROW * rk));
        let mut rui = within(ui, rr, ("row", row.name), widgets::slide_opacity(rk) * rk);
        let ui_ = &mut rui;
        let rr = Rect::from_min_size(rr.min, vec2(rr.width(), ROW));
        let (off, cy) = (self.off(&row.same), rr.center().y);
        let resp = self.press(ui_, rr, id.with(("part", row.name)));
        let unfolded = all && !by_name && hits.contains(&true);
        let mine = v.lit.is_some_and(|l| row.same.contains(&l.part) && (l.feature.is_none() || !unfolded));
        let hv = widgets::anim_with(ui_, resp.id.with("bg"), resp.hovered() || mine, 0.15, widgets::css_ease);
        ui_.painter().rect_filled(rr.shrink2(vec2(0.0, 1.0)), cr(11.0), alpha(t.accent_bg, hv));
        if resp.hovered() && !off {
            self.target = Some(Target::part(row.name));
        }
        if resp.clicked() {
            self.asks.push(Ask::Go(Place { groups: self.place.groups.clone(), ..Place::part(row.name) }));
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
        // (Found by a search, it says which group it is in.)
        let group = row.group.filter(|_| all).and_then(|g| v.groups.iter().find(|x| x.name == g));
        put(ui_.painter(), pos2(x, cy - if group.is_some() { 8.0 } else { 0.0 }), Align2::LEFT_CENTER, galley_elide(ui_, &row.lot, sans(13.5, 560), alpha(t.text, fade), end - 6.0 - x));
        if let Some(g) = group {
            put(ui_.painter(), pos2(x, cy + 9.0), Align2::LEFT_CENTER, galley_elide(ui_, &g.label, sans(12.0, 480), alpha(t.muted, fade), end - 6.0 - x));
        }
        self.eye(ui_, eye, row.name, &row.same, row.same.len());
        icons::paint(ui_.painter(), icons::CHEVRON_RIGHT, chevron, 14.0, lerp_color(t.muted, t.text, hv));
        y += ROW * rk;

        // Its features found (`ul.features { transition:slide 180ms cubicOut }`).
        let Some(fk) = widgets::transition_local(&ctx, id.with(("features", row.name)), unfolded && keep, 0.18, widgets::cubic_out) else { return y };
        let shown: Vec<f32> = hits.iter().enumerate().map(|(i, h)| widgets::transition_local(&ctx, id.with(("feature", row.name, i)), *h || by_name, 0.2, widgets::cubic_out).unwrap_or(0.0)).collect();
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
                self.asks.push(Ask::Go(Place { feature: Some(f.clone()), groups: self.place.groups.clone(), ..Place::part(row.name) }));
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
        y
    }

    /// A group's own page: the groups inside it, then its other parts, what it has that is bought and
    /// its references among them.
    fn group(&mut self, ui: &mut Ui, view: Rect, top: f32, menu: &mut Menu) -> f32 {
        let (v, sides) = (self.v, (view.left() + 8.0, view.right() - 8.0));
        let mut y = top + 6.0;
        let inside: Vec<&GroupRow> = v.groups.iter().filter(|g| g.inside() == self.place.here()).collect();
        if !inside.is_empty() {
            y = self.heading(ui, sides, y - 9.0, GROUPS, inside.len(), 1.0, true);
            for g in &inside {
                y = self.group_row(ui, sides, y, g, true, menu);
            }
        }
        // (Headed as the list is.)
        let here: Vec<&PartRow> = v.rows.iter().filter(|r| r.group == self.place.here()).collect();
        let names: Vec<&str> = here.iter().map(|r| r.name).collect();
        let bought: Vec<usize> = v.hardware.iter().map(|(h, _)| h.among(v.build, &names)).collect();
        menu.line = None;
        let mut first = inside.is_empty();
        for (what, refs) in [(PARTS, false), (REFERENCES, true)] {
            if refs && bought.iter().any(|n| *n > 0) {
                y = self.hardware(ui, sides, y, (bought.iter().sum(), &bought), first, menu);
                first = false;
            }
            let rows: Vec<&PartRow> = here.iter().copied().filter(|r| !r.same.is_empty() && r.reference == refs && (refs || !r.bought)).collect();
            if rows.is_empty() {
                continue;
            }
            y = self.heading(ui, sides, if first { y - 9.0 } else { y }, what, rows.iter().map(|r| r.same.len()).sum(), 1.0, first);
            first = false;
            for row in rows {
                y = self.row(ui, sides, y, row, (true, &[]), true, false);
            }
        }
        y + 6.0 - top
    }

    /// The row of a group, whose parts light up on the model while it is pointed at.
    fn group_row(&mut self, ui: &mut Ui, (left, right): (f32, f32), y: f32, g: &GroupRow, keep: bool, menu: &mut Menu) -> f32 {
        let (v, t, id) = (self.v, self.v.t, self.id);
        let Some(rk) = widgets::transition_local(ui.ctx(), id.with(("row", g.key)), keep, 0.2, widgets::cubic_out) else { return y };
        let clip = Rect::from_min_max(pos2(left, y), pos2(right, y + ROW * rk));
        let mut rui = within(ui, clip, ("row", g.key), widgets::slide_opacity(rk) * rk);
        let ui = &mut rui;
        let rr = Rect::from_min_size(clip.min, vec2(clip.width(), ROW));
        let (off, cy) = (self.off(&g.parts), rr.center().y);
        let resp = self.press(ui, rr, id.with(("part", g.key)));
        let mine = v.lit.is_some_and(|l| g.parts.contains(&l.part));
        let hv = widgets::anim_with(ui, resp.id.with("bg"), resp.hovered() || mine, 0.15, widgets::css_ease);
        ui.painter().rect_filled(rr.shrink2(vec2(0.0, 1.0)), cr(11.0), alpha(t.accent_bg, hv));
        if self.live && resp.hovered() && menu.still.is_none() && let Some(p) = g.parts.iter().find(|p| !v.hidden.contains(*p)) {
            self.target = Some(Target::part(p));
            menu.over = Some(g.name);
        }
        if resp.clicked() {
            self.asks.push(Ask::Go(Place::group(&g.path)));
        }
        let fade = 1.0 - 0.55 * widgets::anim_with(ui, id.with(("off", g.key)), off, 0.2, widgets::css_ease);
        self.preview(ui.painter(), g.key, Rect::from_min_size(pos2(rr.left() + 6.0, cy - 15.0), vec2(34.0, 30.0)), fade);
        let chevron = pos2(rr.right() - 13.0, cy);
        let eye = pos2(chevron.x - 28.0, cy);
        let x = rr.left() + 52.0;
        let n = g.parts.len();
        put(ui.painter(), pos2(x, cy - 8.0), Align2::LEFT_CENTER, galley_elide(ui, &g.label, sans(13.5, 560), alpha(t.text, fade), eye.x - 19.0 - x));
        put(ui.painter(), pos2(x, cy + 9.0), Align2::LEFT_CENTER, galley(ui, format!("{n} part{}", if n == 1 { "" } else { "s" }), sans(12.0, 480), alpha(t.muted, fade)));
        self.eye(ui, eye, g.key, &g.parts, n);
        icons::paint(ui.painter(), icons::CHEVRON_RIGHT, chevron, 14.0, lerp_color(t.muted, t.text, hv));
        y + ROW * rk
    }

    /// The groups, then every part that is in none, those that are the same as one row, the printed ones first, then what is bought, then the references. A search is of all the parts, with the features it finds under them.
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
        // (What is in a group is on its page, but where a search is for all of them.)
        let all = !query.is_empty();
        let kept: Vec<bool> = rows.iter().zip(kept).map(|(r, k)| k && (all || r.group.is_none())).collect();
        let groups: Vec<bool> = v.groups.iter().map(|g| if all { hit(&g.label) } else { g.inside().is_none() }).collect();
        let pieces = |refs: bool| rows.iter().filter(|r| r.reference == refs && (all || r.group.is_none())).map(|r| r.same.len()).sum::<usize>();
        let (refs, made) = (pieces(true), pieces(false));
        let any_ref = rows.iter().zip(&kept).any(|(r, k)| *k && r.reference);
        let rule = widgets::transition_local(&ctx, id.with("rule"), any_ref, 0.2, widgets::cubic_out).unwrap_or(0.0);
        let mut ruled = false;
        let counts: Vec<usize> = v.hardware.iter().zip(&bought).map(|((h, _), k)| if *k { h.qty.max(1) as usize } else { 0 }).collect();
        let pieces_bought = v.hardware.iter().map(|(h, _)| h.qty as usize).sum();
        menu.line = None;
        if self.live && !query.is_empty() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
            // Enter opens the first one found, at the feature if it is that.
            if let Some(i) = groups.iter().position(|k| *k) {
                self.asks.push(Ask::Go(Place::group(&v.groups[i].path)));
            } else if let Some(i) = kept.iter().position(|k| *k) {
                let feature = if found[i].0 { None } else { found[i].1.iter().position(|f| *f).map(|f| rows[i].features[f].clone()) };
                self.asks.push(Ask::Go(Place { feature, ..Place::part(rows[i].name) }));
            } else if let Some(i) = bought.iter().position(|b| *b) {
                self.asks.push(Ask::Go(Place::bought(&v.hardware[i].0)));
            }
        }
        let grouped = widgets::transition_local(&ctx, id.with("groups"), groups.contains(&true), 0.2, widgets::cubic_out).unwrap_or(0.0);
        if grouped > 0.0 {
            y = self.heading(ui, (left, right), y - 9.0 * grouped, GROUPS, groups.iter().filter(|k| **k).count(), grouped, true);
        }
        for (g, keep) in v.groups.iter().zip(groups.iter().copied()) {
            y = self.group_row(ui, (left, right), y, g, keep, menu);
        }
        // (One part needs no counting, but it is set off from the groups.)
        if (made > 1 || !v.groups.is_empty()) && let Some(k) = widgets::transition_local(&ctx, id.with("made"), rows.iter().zip(&kept).any(|(r, k)| *k && !r.reference), 0.2, widgets::cubic_out) {
            y = self.heading(ui, (left, right), y - 9.0 * k * (1.0 - grouped), PARTS, made, k, grouped <= 0.0);
        }
        for ((row, (by_name, hits)), keep) in rows.iter().zip(&found).zip(&kept) {
            if row.reference && !ruled {
                y = self.hardware(ui, (left, right), y, (pieces_bought, &counts), false, menu);
                y = self.heading(ui, (left, right), y, REFERENCES, refs, rule, false);
                ruled = true;
            }
            y = self.row(ui, (left, right), y, row, (*by_name, hits), *keep, all);
        }
        if !ruled {
            y = self.hardware(ui, (left, right), y, (pieces_bought, &counts), false, menu);
        }
        if let Some(k) = widgets::transition_local(&ctx, id.with("none"), !kept.contains(&true) && !groups.contains(&true) && !bought.contains(&true), 0.2, widgets::cubic_out) {
            let g = galley_elide(ui, "No part or feature matches", sans(12.5, 500), alpha(t.muted, k), right - left - 16.0);
            put(ui.painter(), pos2(view.center().x, y + 20.0 * k), Align2::CENTER_CENTER, g);
            y += 40.0 * k;
        }
        y + 6.0 - top
    }

    /// The part: its color and its size, under the line with its name. (What is bought or only there
    /// for reference has its picture: its color is not for picking.)
    fn info(&mut self, ui: &mut Ui, r: Rect) {
        let t = self.v.t;
        let Some(row) = self.v.rows.iter().find(|x| Some(x.name) == self.place.part) else { return };
        let off = self.v.hidden.contains(row.name);
        let fade = 1.0 - 0.55 * widgets::anim_with(ui, self.id.with(("off", row.name)), off, 0.2, widgets::css_ease);
        let at = Rect::from_center_size(pos2(r.left() + 36.0, r.center().y), vec2(40.0, 40.0));
        match self.v.build.and_then(|b| b.part(row.name)).filter(|p| p.ours) {
            None => self.preview(ui.painter(), row.name, at.expand2(vec2(2.0, 0.0)), fade),
            Some(p) => {
                let color = self.v.paint.or(p.color).unwrap_or(crate::models::DEFAULT_COLOR);
                let can = (self.v.edits && self.live).then(|| self.press(ui, at, self.id.with("color")));
                let hv = can.as_ref().map(|c| widgets::hover_css(ui, c).max(f32::from(self.v.paint.is_some())));
                super::hand::paint::swatch(ui, at, color, hv, fade);
                if let Some(resp) = can {
                    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Change its color"));
                    if resp.on_hover_text("Color").clicked() {
                        self.asks.push(Ask::Paint(at));
                    }
                }
            }
        }
        let eye = pos2(r.right() - 8.0 - 13.0, r.center().y);
        let (x, w) = (r.left() + 72.0, eye.x - 13.0 - 6.0 - r.left() - 72.0);
        let each = row.dims.map(|d| if self.v.unit == 0 { super::fmt(d).trim_end_matches(".0").to_string() } else { length_text(d, self.v.unit) });
        let size = format!("{} {}", each.join(" × "), UNITS[self.v.unit].0);
        let under = if row.reference { "Reference".to_string() } else if row.bought { ["Bought".to_string()].into_iter().chain(self.weight()).collect::<Vec<_>>().join(" · ") } else { self.weight().unwrap_or_default() };
        let y = r.center().y - if under.is_empty() { 0.0 } else { 9.0 };
        let line = galley_elide(ui, &size, sans(15.0, 600), alpha(t.text, fade), w);
        let whole = widgets::text_width(ui, &size, sans(15.0, 600)) <= w;
        let under_it = ui.painter().add(egui::Shape::Noop);
        put(ui.painter(), pos2(x, y), Align2::LEFT_CENTER, line);
        // Each of the three is dragged by itself.
        if whole && self.live && self.v.edits && !row.reference && !row.bought {
            let mut before = String::new();
            for (axis, n) in each.iter().enumerate() {
                let from = x + widgets::text_width(ui, &before, sans(15.0, 600));
                before += n;
                let to = x + widgets::text_width(ui, &before, sans(15.0, 600));
                before += " × ";
                let r = Rect::from_min_max(pos2(from, y - 10.0), pos2(to, y + 10.0)).expand2(vec2(4.0, 1.0));
                let resp = ui.interact(r, self.id.with(("size", axis)), Sense::drag());
                let can = self.v.sizes[axis];
                if resp.hovered() && can.is_none() {
                    self.asks.push(Ask::Size(axis, Hold::Over));
                }
                if can == Some(false) {
                    continue;
                }
                resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Slider, true, ["Width", "Length", "Height"][axis]));
                if resp.drag_started() && let Some(at) = ui.input(|i| i.pointer.press_origin()) {
                    self.asks.push(Ask::Size(axis, Hold::Taken(at)));
                }
                let k = widgets::anim(ui, resp.id.with("over"), resp.hovered() || resp.dragged(), 0.14);
                if k > 0.0 {
                    ui.painter().set(under_it, egui::Shape::rect_filled(r, cr(7.0), alpha(t.bg2, k)));
                }
                resp.on_hover_cursor(CursorIcon::ResizeHorizontal);
            }
        }
        if !under.is_empty() {
            put(ui.painter(), pos2(x, y + 19.0), Align2::LEFT_CENTER, galley_elide(ui, &under, sans(12.0, 500), alpha(t.text2, fade), w));
        }
        self.eye(ui, eye, row.name, &[row.name], 1);
        if self.ends {
            return;
        }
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
        let mut cells = made_of(b, part, t);
        // (As it is dragged, before all of it is built with that.)
        if let Some(full) = self.v.full && cells.len() > 1 {
            cells[1] = Cell::new(format!("{full}")).unit("%").icon(icons::INFILL).sub("Infill");
        }
        let w = width - 32.0;
        let laid = cells::lay(ui, w, &cells);
        // (Each opens the menu to change it.)
        let of = [super::hand::made::Of::Part, super::hand::made::Of::Print];
        let can = self.v.edits && self.live;
        let under = ui.painter().add(egui::Shape::Noop);
        let rects = cells::paint(ui, at + vec2(16.0, 2.0), w, &cells, &laid, t);
        let mut lit = vec![];
        for (r, of) in rects.into_iter().zip(of).filter(|_| can) {
            let r = r.expand2(vec2(9.0, -3.0));
            let mut resp = self.press(ui, r, self.id.with(("made", of as usize)));
            // (How full it is is a number: it is dragged too.)
            if of == super::hand::made::Of::Print {
                resp = resp.interact(Sense::click_and_drag()).on_hover_cursor(CursorIcon::ResizeHorizontal);
                if resp.drag_started() && let Some(at) = ui.input(|i| i.pointer.press_origin()) {
                    self.asks.push(Ask::Full(at.x));
                }
            }
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, if of == super::hand::made::Of::Part { "Change what it's made of" } else { "Change the infill" }));
            let hv = widgets::hover_css(ui, &resp);
            lit.push(egui::Shape::rect_filled(r, cr(10.0), alpha(t.bg2, hv)));
            icons::paint(ui.painter(), icons::CHEVRON_DOWN, pos2(r.right() - 12.0, r.center().y), 12.0, alpha(t.muted, 0.55 + 0.45 * hv));
            if resp.clicked() {
                self.asks.push(Ask::Made(of, pos2(r.left(), r.bottom() + 4.0)));
            }
        }
        ui.painter().set(under, egui::Shape::Vec(lit));
        let h = laid.height + 4.0;
        if self.ends {
            return h;
        }
        widgets::hline(ui.painter(), at.x + 1.0, at.x + width - 1.0, at.y + h - 0.5, t.line);
        h
    }

    /// What is bought whose page this is, or that the part stands for.
    fn bought(&self) -> Option<&'a crate::hardware::Row> {
        let (part, item) = (self.place.part, self.place.item);
        self.v.hardware.iter().map(|(r, _)| r).find(|r| part.map_or(item == Some(r.key), |p| r.parts.contains(&p)))
    }

    /// A card in the chat of one that is bought, under `at`: the first of its specs, or of its sizes
    /// from the catalogue, and the product. Returns their height.
    fn product(&mut self, ui: &mut Ui, at: Pos2, width: f32) -> f32 {
        let (v, t) = (self.v, self.v.t);
        let Some(row) = self.bought() else { return 0.0 };
        let mut cells = known(row, v.unit);
        let more = cells.len() > SPECS;
        cells.truncate(SPECS);
        let mut y = at.y + self.cells(ui, at, width, &cells);
        if more {
            let g = galley(ui, "See more", sans(12.5, 600), t.text);
            let r = Rect::from_min_size(pos2(at.x + 14.0, y + 2.0), g.size());
            let resp = self.press(ui, r.expand2(vec2(6.0, 8.0)), self.id.with("all-specs"));
            put(ui.painter(), r.min, Align2::LEFT_TOP, g);
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Link, true, "See more"));
            if let Some(part) = self.place.part.filter(|_| resp.clicked()) {
                self.asks.push(Ask::Go(Place::part(part)));
            }
            y = r.bottom() + 14.0;
        }
        if let Some((cell, url)) = detail::product(row) {
            if y > at.y {
                widgets::hline(ui.painter(), at.x + 1.0, at.x + width - 1.0, y - 0.5, t.line);
            }
            y += self.source(ui, pos2(at.x, y), width, cell, url);
        }
        y - at.y
    }

    /// `cells` under `at`. Returns their height.
    fn cells(&self, ui: &mut Ui, at: Pos2, width: f32, cells: &[Cell]) -> f32 {
        if cells.is_empty() {
            return 0.0;
        }
        let laid = cells::lay(ui, width - 32.0, cells);
        cells::paint(ui, pos2(at.x + 16.0, at.y + 2.0), width - 32.0, cells, &laid, self.v.t);
        laid.height + 4.0
    }

    /// Where what is known of it is from, which opens that page. Returns its height.
    fn source(&mut self, ui: &mut Ui, at: Pos2, width: f32, cell: Cell, url: Option<String>) -> f32 {
        let t = self.v.t;
        let room = width - 32.0 - if url.is_some() { 24.0 } else { 0.0 };
        let laid = cells::lay(ui, room, std::slice::from_ref(&cell));
        let card = Rect::from_min_size(at, vec2(width, laid.height + 4.0));
        let resp = url.map(|u| (self.press(ui, card, self.id.with("product")), u));
        let hv = resp.as_ref().map_or(0.0, |(r, _)| widgets::hover_css(ui, r));
        ui.painter().rect_filled(card.shrink2(vec2(6.0, 4.0)), cr(11.0), alpha(t.accent_bg, hv));
        cells::paint(ui, pos2(at.x + 16.0, at.y + 2.0), room, std::slice::from_ref(&cell), &laid, t);
        if let Some((resp, u)) = resp {
            icons::paint(ui.painter(), icons::ARROW_UP_RIGHT, pos2(card.right() - 21.0, card.center().y), 14.0, lerp_color(t.muted, t.text, hv));
            if resp.on_hover_text(&u).clicked() {
                ui.ctx().open_url(egui::OpenUrl::new_tab(u));
            }
        }
        card.height()
    }

    /// What is wrong with the line of one that is bought, which is not to be missed. Returns its height.
    fn problems(&self, ui: &mut Ui, at: Pos2, width: f32) -> f32 {
        let t = self.v.t;
        let cells: Vec<Cell> = self.bought().map(detail::problems).unwrap_or_default().into_iter().map(|(error, what, fix)| Cell::new(what).icon(icons::TRIANGLE_ALERT).ink(if error { t.bad } else { t.warn }).sub(fix)).collect();
        self.cells(ui, at, width, &cells)
    }

    /// The rest of what is known of one that is bought, under a line that folds it out: its sizes,
    /// where it goes, and where that is from. Returns how tall it is.
    fn details(&mut self, ui: &mut Ui, view: Rect, top: f32, menu: &mut Menu) -> f32 {
        let (v, t) = (self.v, self.v.t);
        let Some(row) = self.bought() else { return 0.0 };
        let part = self.place.part.is_some();
        let cells: Vec<Cell> = known(row, v.unit).into_iter().chain(detail::where_to(row, part)).collect();
        // (The page of a screw says what that is already: here is whose numbers they are.)
        let from = if part { detail::product(row) } else { detail::from(row) };
        if cells.is_empty() && from.is_none() {
            return 0.0;
        }
        let (resp, _) = self.fold(ui, view, top, "details", "Details", menu.details);
        if resp.clicked() {
            menu.open_details();
        }
        let open = widgets::tween(ui.ctx(), self.id.with("details-open"), if menu.details { 1.0 } else { 0.0 }, 0.3, widgets::ease);
        if open <= 0.0 {
            return LINE;
        }
        let key = self.id.with(("details-tall", row.key));
        let full = ui.data(|d| d.get_temp::<f32>(key)).unwrap_or(0.0);
        let at = pos2(view.left(), top + LINE);
        let mut dui = within(ui, Rect::from_min_size(at, vec2(view.width(), full * open)), "details", open);
        let mut h = self.cells(&mut dui, at, view.width(), &cells);
        if let Some((cell, url)) = from {
            if h > 0.0 {
                widgets::hline(dui.painter(), at.x + 16.0, at.x + view.width() - 16.0, at.y + h - 0.5, t.line);
            }
            h += self.source(&mut dui, at + vec2(0.0, h), view.width(), cell, url);
        }
        if h != full {
            ui.data_mut(|d| d.insert_temp(key, h));
            ui.ctx().request_repaint();
        }
        LINE + full * open
    }

    /// The line that folds something of a page away, from `top` down. Returns it, and how far its
    /// arrow is turned.
    fn fold(&mut self, ui: &mut Ui, view: Rect, top: f32, key: &'static str, label: &str, open: bool) -> (Response, f32) {
        let t = self.v.t;
        let line = Rect::from_min_max(pos2(view.left() + 14.0, top), pos2(view.right() - 14.0, top + LINE));
        widgets::hline(ui.painter(), view.left() + 1.0, view.right() - 1.0, top - 0.5, t.line);
        let resp = self.press(ui, line, self.id.with(key));
        let hv = widgets::hover_css(ui, &resp);
        let turn = widgets::anim(ui, self.id.with((key, "turn")), open, 0.26);
        put(ui.painter(), line.left_center(), Align2::LEFT_CENTER, galley(ui, label, sans(13.0, 500), lerp_color(t.text2, t.text, hv.max(turn))));
        icons::paint_rotated(ui.painter(), icons::CHEVRON_DOWN, line.right_center() - vec2(7.0, 0.0), 14.0, lerp_color(t.text2, t.text, hv), turn * std::f32::consts::PI);
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
        (resp, turn)
    }

    /// The part's features, under a line that folds them away: one clicked is selected, one pointed at
    /// lights up on the model, and each has a menu. Returns how tall it is.
    fn made_from(&mut self, ui: &mut Ui, view: Rect, top: f32, menu: &mut Menu) -> f32 {
        let (v, t, id) = (self.v, self.v.t, self.id);
        let Some((name, part)) = self.place.part.and_then(|p| Some((p, v.build?.part(p)?))).filter(|(_, p)| !p.features.is_empty()) else { return 0.0 };
        let (left, right) = (view.left() + 14.0, view.right() - 14.0);
        let n = part.features.len();
        let line = Rect::from_min_max(pos2(left, top), pos2(right, top + LINE));
        let (resp, turn) = self.fold(ui, view, top, "made", "Made from", !menu.folded);
        // (One that did not build is not to be missed.)
        let bad = part.features.iter().filter(|f| f.status == "failed").count();
        if bad > 0 {
            put(ui.painter(), line.right_center() - vec2(22.0, 0.0), Align2::RIGHT_CENTER, galley(ui, format!("{bad} failed"), sans(11.5, 500), alpha(t.warn, 1.0 - turn)));
        }
        if resp.clicked() {
            menu.open_made();
        }
        let open = widgets::tween(ui.ctx(), id.with("made-open"), if menu.folded { 0.0 } else { 1.0 }, 0.3, widgets::ease);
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
                // (Again, to let go of it; from one of its sides, to have all of it.)
                let off = on && self.place.face.is_none();
                self.asks.push(Ask::Go(Place { feature: (!off).then(|| f.name.clone()), ..Place::part(name) }));
            }
            let cy = rr.center().y;
            let status = if f.status.is_empty() { None } else { Some(galley(ui, f.status.split(':').next().unwrap_or(""), sans(11.5, 500), t.warn)) };
            let sw = status.as_ref().map_or(0.0, |g| g.size().x + 8.0);
            if let Some(g) = status {
                put(&p, pos2(rr.right() - 12.0, cy), Align2::RIGHT_CENTER, g);
            }
            if menu.renaming.as_ref().is_some_and(|r| r.0 == f.name) && self.live {
                self.rename(ui, rr, menu);
                y = rr.bottom();
                continue;
            }
            // Its menu, once it is pointed at or selected.
            let more = v.edits && self.live;
            let dots = pos2(rr.right() - 19.0 - sw, cy);
            let near = more && (ui.rect_contains_pointer(rr) || on);
            let mk = widgets::anim(ui, id.with(("more", name, i)), near, 0.15);
            if mk > 0.0 {
                let mut mui = within(ui, rr, ("more", i), mk);
                if figure::button(&mut mui, t, dots, id.with(("dots", name, i)), icons::ELLIPSIS, 15.0, near, "Rename, copy or delete") {
                    self.asks.push(Ask::Row(f.name.clone(), pos2(dots.x - 13.0, dots.y + 17.0)));
                }
            }
            put(&p, pos2(rr.left() + 12.0, cy), Align2::LEFT_CENTER, galley_elide(ui, &pretty(&f.name), sans(13.0, 500), t.text, rr.width() - 24.0 - sw - 26.0 * mk));
            y = rr.bottom();
        }
        ui.painter().rect_stroke(all, cr(14.0), Stroke::new(1.0, t.line), StrokeKind::Inside);
        tall
    }

    /// The name of a feature, being typed over in its row.
    fn rename(&mut self, ui: &mut Ui, rr: Rect, menu: &mut Menu) {
        let t = self.v.t;
        let Some((feature, text, fresh)) = &mut menu.renaming else { return };
        let id = self.id.with("rename");
        let r = rr.shrink2(vec2(5.0, 4.0));
        ui.painter().rect(r, cr(9.0), t.surface, Stroke::new(1.5, ORANGE), StrokeKind::Inside);
        let new = std::mem::take(fresh);
        if new {
            let mut st = egui::TextEdit::load_state(ui.ctx(), id).unwrap_or_default();
            st.cursor.set_char_range(Some(egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(text.chars().count()))));
            st.store(ui.ctx(), id);
            ui.ctx().memory_mut(|m| m.request_focus(id));
        }
        let edit = egui::TextEdit::singleline(text).id(id).frame(egui::Frame::NONE).font(sans(13.0, 500)).text_color(t.text).align(Align2::LEFT_CENTER).margin(egui::Margin::ZERO);
        let resp = ui.put(r.shrink2(vec2(7.0, 1.0)), edit);
        if new {
            // (The click that asked for it was beside it, and took the keys away again.)
            ui.ctx().memory_mut(|m| m.request_focus(id));
            return;
        }
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            menu.renaming = None;
        } else if resp.lost_focus() {
            self.asks.push(Ask::Rename(feature.clone(), text.clone()));
            menu.renaming = None;
        }
    }
}

/// What to call what is measured: the feature, or the face and what it is a side of.
pub(super) fn title(build: Option<&Build>, place: &Place) -> String {
    let Some(face) = place.face else { return place.feature.as_deref().map(pretty).unwrap_or_default() };
    let Some(part) = place.part.and_then(|p| build?.part(p)) else { return String::new() };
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

/// How far to scroll from `at` for `a` to `b` to show in a view `tall` high: no further than that
/// takes, and with its start in sight if there is not the room for all of it.
fn into_view(at: f32, (a, b): (f32, f32), tall: f32) -> f32 {
    at.max(b - tall).min(a).max(0.0)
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
    fn a_part_opened_from_a_group_goes_back_to_it() {
        let b = build(TWO);
        let mut m = Menu::default();
        m.go(Place::group(&["body", "frame"]), 0.0);
        m.go(m.at.clicked(&b, Some(("plate", 3))), 1.0);
        assert_eq!((m.at.here(), m.at.part, m.at.page()), (Some("frame"), Some("plate"), 2));
        // (A side measured, by whoever asks for it, is not another way in.)
        m.go(Place::face(&b, "plate", 3), 2.0);
        assert_eq!(m.at.here(), Some("frame"));
        m.escape(3.0);
        assert_eq!((m.at.part, m.at.face), (Some("plate"), None));
        m.escape(4.0);
        assert_eq!(m.at, Place::group(&["body", "frame"]));
        m.escape(4.5);
        assert_eq!(m.at, Place::group(&["body"]));
        m.escape(5.0);
        assert_eq!(m.at, Place::default());
        // Clicked on the model among all of them, a part is its own way back.
        m.go(m.at.clicked(&b, Some(("plate", 3))), 6.0);
        m.escape(7.0);
        assert_eq!(m.at, Place::default());
    }

    #[test]
    fn the_groups_of_a_design_are_rows_with_their_parts() {
        let b = build(&format!("{TWO}group frame \"The frame\" {{ plate }}\ngroup loose_bits {{ block }}\n"));
        let g: Vec<_> = super::super::groups(&b).into_iter().map(|g| (g.label, g.parts)).collect();
        assert_eq!(g, [("The frame".to_string(), vec!["plate"]), ("Loose bits".to_string(), vec!["block"])]);
        assert!(super::super::groups(&build(TWO)).is_empty());
        // One inside another has its parts in both.
        let b = build(&format!("{TWO}group frame {{ plate, group bits {{ block }} }}\n"));
        let g: Vec<_> = super::super::groups(&b).into_iter().map(|g| (g.path, g.parts)).collect();
        assert_eq!(g, [(vec!["frame"], vec!["plate", "block"]), (vec!["frame", "bits"], vec!["block"])]);
    }

    #[test]
    fn a_page_scrolls_no_further_than_it_takes() {
        // In sight already: it stays. Under the foot, over the top, and taller than the view.
        assert_eq!(into_view(50.0, (100.0, 200.0), 400.0), 50.0);
        assert_eq!(into_view(0.0, (350.0, 500.0), 400.0), 100.0);
        assert_eq!(into_view(300.0, (100.0, 200.0), 400.0), 100.0);
        assert_eq!(into_view(0.0, (150.0, 700.0), 400.0), 150.0);
        // What it is made from is there from the first.
        assert!(!Menu::default().folded);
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
