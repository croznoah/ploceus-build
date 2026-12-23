//! The parts menu, at the lower left of the Model tab: one card with three pages. The first lists
//! the design's parts, with a search and each part's features under its chevron. A part (clicked
//! here or on the model) has a page of its own: its size, and its features with the faces each
//! made. A face has one too: what it measures, and the distance to another.
//!
//! Pages slide across as one goes in and back, and the card grows and shrinks to fit. Nothing
//! here changes the view: what was asked for comes back as [`Ask`]s, and what the pointer is on
//! as a [`Target`].

use std::collections::{HashMap, HashSet};

use egui::{Align2, Color32, CursorIcon, Id, Pos2, Rect, Response, Sense, Stroke, StrokeKind, Ui, pos2, vec2};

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
/// A part in the list, a feature under it, and a feature on its part's page.
const ROW: f32 = 42.0;
const SUB: f32 = 28.0;
const FEATURE: f32 = 36.0;
/// The part's name and size on its page.
const INFO: f32 = 66.0;
/// A measured face, a line of details, and a face's button with the gap after it.
const FACE: f32 = 34.0;
const DETAIL: f32 = 26.0;
const CHIP: f32 = 30.0;
const CHIP_GAP: f32 = 6.0;
/// Faces shown of a feature before the rest are asked for.
const CHIPS: usize = 16;
/// How long a page takes to slide across.
const SLIDE: f32 = 0.34;
/// The gap holding the rule between the printed parts and the references.
const SEP: f32 = 13.0;

/// Where the menu is.
#[derive(Clone, Default, PartialEq, Debug)]
pub(super) struct Place {
    /// The part whose page this is (or a page further in).
    pub part: Option<&'static str>,
    /// Its feature that is open.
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

    /// The page of a face, with its feature the one open when going back.
    pub fn face(build: &Build, part: &'static str, face: u32) -> Self {
        let feature = build.part(part).and_then(|p| p.faces.get(face as usize)).map(|f| f.feature.clone()).filter(|f| !f.is_empty());
        Self { part: Some(part), feature, faces: vec![(part, face)], comparing: false }
    }

    /// How many pages in: the list, a part, a face.
    pub fn depth(&self) -> usize {
        if !self.faces.is_empty() { 2 } else { self.part.is_some() as usize }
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
        match self.depth() {
            2 if self.comparing => Self { comparing: false, ..self.clone() },
            2 => Self { faces: vec![], ..self.clone() },
            _ => Self::default(),
        }
    }

    /// A click on the model at `hit`.
    pub fn clicked(&self, build: &Build, hit: Option<(&'static str, u32)>) -> Self {
        let Some((part, face)) = hit else { return self.back() };
        match (self.depth(), self.faces.as_slice()) {
            (0, _) => Self::part(part),
            (2, [a, ..]) if self.comparing || self.faces.len() == 2 => {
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
    /// Parts whose features are listed under them.
    pub unfolded: HashSet<&'static str>,
    /// What is searched for, while the search is open.
    pub search: Option<String>,
    /// The face page's details are open.
    pub details: bool,
    /// Which measured face has the others of its feature listed under it.
    choosing: Option<usize>,
    /// Features with every face shown.
    all: HashSet<(&'static str, String)>,
    /// Bring the open feature into view.
    seek: bool,
    scroll: [f32; 3],
    /// Each page's height as last drawn, and the card's.
    heights: [f32; 3],
    shown: (f32, f32),
    /// What was last measured, for the face page on its way out.
    measured: Option<Measurement>,
    /// What was just copied, and when.
    copied: Option<(String, f64)>,
    /// Where the menu was last clicked: what slides under the pointer there as the card changes is
    /// not pointed at until it moves.
    still: Option<Pos2>,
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
            self.seek = to.feature.is_some();
        } else if to.feature != self.at.feature {
            self.seek = to.feature.is_some();
        }
        if to.faces != self.at.faces || to.comparing {
            self.choosing = None;
        }
        self.at = to;
    }

    /// `Esc`: the search closes, or one page back.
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
    /// Pick the unit, from a menu here.
    Unit(Pos2),
}

/// "nuts_front" → "Nuts front".
pub(super) fn pretty(s: &str) -> String {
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
        menu.measured = Some(m.clone());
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
    // The page may take what is under the toolbar; the list keeps to two thirds of the view.
    let most = if depth == 0 { ws.height() * 0.66 } else { ws.height() - 14.0 - 60.0 - HEAD - 8.0 };
    let settled = menu.heights[depth].min(most.max(120.0));
    let open_w = WIDTH.min(ws.width() - 28.0);
    let folded_w = if depth == 0 { list_head_width(ui, v).min(open_w) } else { open_w };
    let (was_h, was_w) = menu.from.as_ref().map_or((settled, folded_w), |f| (f.2, f.3));
    let page_h = was_h + (settled - was_h) * slide;
    let folded_w = was_w + (folded_w - was_w) * slide;
    menu.shown = (page_h, folded_w);

    let w = folded_w + (open_w - folded_w) * k;
    let head_h = HEAD_FOLDED + (HEAD - HEAD_FOLDED) * kp;
    let h = head_h + page_h * kh;
    let r = Rect::from_min_size(pos2(ws.left() + 14.0, ws.bottom() - 14.0 - h), vec2(w, h));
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
        menu.still = pointer;
    } else if menu.still != pointer {
        menu.still = None;
    }
    (target.filter(|_| menu.still.is_none()), asks)
}

/// The list's name and count.
fn list_title(v: &Shown) -> (&'static str, String) {
    let printed = v.rows.iter().filter(|r| !r.reference).count();
    let refs = v.rows.len() - printed;
    let refs = if refs > 0 { format!(" · {refs} reference{}", if refs == 1 { "" } else { "s" }) } else { String::new() };
    ("Parts", format!("{printed}{refs}"))
}

/// The card folded to the list's title.
fn list_head_width(ui: &Ui, v: &Shown) -> f32 {
    let (title, count) = list_title(v);
    14.0 + 14.0 + 8.0 + widgets::text_width(ui, title, sans(13.5, 650)) + 7.0 + widgets::text_width(ui, &count, sans(12.5, 500)) + 6.0 + 26.0 + 8.0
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

    /// Parts, how many, and the search, whose field opens over them.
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
        let (title, count) = list_title(self.v);
        icons::paint(&p, icons::LAYERS, pos2(x + 7.0, cy), 14.0, t.text);
        let g = put(&p, pos2(x + 22.0, cy), Align2::LEFT_CENTER, galley(ui, title, sans(13.5, 650), t.text));
        put(&p, pos2(g.right() + 7.0, cy + 0.5), Align2::LEFT_CENTER, galley(ui, count, sans(12.5, 500), t.muted));

        // The magnifier slides to the left end as the field opens; a cross takes its place.
        let right = head.right() - 8.0 - 26.0 - 2.0 - 13.0;
        if self.v.rows.len() > 1 && self.fold.0 > 0.0 {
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

    /// Where one is, which goes back; and the unit.
    fn crumbs(&mut self, ui: &mut Ui, head: Rect, menu: &mut Menu) {
        let t = self.v.t;
        let cy = head.center().y;
        self.fold_button(ui, head, menu);
        // The unit.
        let g = galley(ui, UNITS[self.v.unit].0, sans(12.5, 560), t.text2);
        let gw = g.size().x;
        let ur = Rect::from_min_size(pos2(head.right() - 8.0 - 26.0 - 4.0 - gw - 30.0, cy - 13.0), vec2(gw + 30.0, 26.0));
        let resp = self.press(ui, ur, self.id.with("unit")).on_hover_text("Units");
        let hv = widgets::hover_css(ui, &resp);
        ui.painter().rect_filled(ur, cr(8.0), alpha(t.accent_bg, hv));
        put(ui.painter(), pos2(ur.left() + 8.0, cy), Align2::LEFT_CENTER, g);
        icons::paint(ui.painter(), icons::CHEVRON_DOWN, pos2(ur.right() - 13.0, cy), 12.0, t.muted);
        if resp.clicked() {
            self.asks.push(Ask::Unit(pos2(ur.left(), ur.bottom() + 6.0)));
        }
        // The way back.
        let text = match (self.place.depth(), self.place.part, &self.place.feature) {
            (2, Some(p), Some(f)) => format!("{} › {}", pretty(p), pretty(f)),
            (2, Some(p), None) => pretty(p),
            _ => "Parts".to_string(),
        };
        let x = head.left() + 8.0;
        let g = galley_elide(ui, &text, sans(13.0, 600), t.text, ur.left() - 8.0 - x - 32.0);
        let br = Rect::from_min_size(pos2(x, cy - 14.0), vec2(g.size().x + 32.0, 28.0));
        let resp = self.press(ui, br, self.id.with("back")).on_hover_text(if self.place.depth() == 2 { "Back to the part (Esc)" } else { "All parts (Esc)" });
        let hv = widgets::hover_css(ui, &resp);
        ui.painter().rect_filled(br, cr(9.0), alpha(t.accent_bg, hv));
        icons::paint(ui.painter(), icons::CHEVRON_LEFT, pos2(x + 12.0 - 1.5 * hv, cy), 14.0, t.text);
        put(ui.painter(), pos2(x + 22.0, cy), Align2::LEFT_CENTER, g);
        if resp.clicked() {
            self.asks.push(Ask::Go(Place { comparing: false, ..self.place.clone() }.back()));
        }
    }

    // ------------------------------------------------------------ pages

    /// The page under the top line: its whole height, of which `view` shows a part.
    fn body(&mut self, ui: &mut Ui, view: Rect, menu: &mut Menu) -> f32 {
        let d = self.place.depth();
        // The part's name stays as its features scroll under it.
        let fixed = if d == 1 { INFO } else { 0.0 };
        if d == 1 {
            self.info(ui, Rect::from_min_size(view.min, vec2(view.width(), INFO)));
        }
        let list = Rect::from_min_max(pos2(view.left(), view.top() + fixed), view.max);
        let full = menu.heights[d] - fixed;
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
        fixed
            + match d {
                0 => self.list(&mut lui, list, top, menu),
                1 => self.part(&mut lui, list, top, menu),
                _ => self.face(&mut lui, list, top, menu),
            }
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

    /// Every part, the printed ones first, each with its features under it when unfolded.
    fn list(&mut self, ui: &mut Ui, view: Rect, top: f32, menu: &mut Menu) -> f32 {
        let (v, t, id) = (self.v, self.v.t, self.id);
        let ctx = ui.ctx().clone();
        let query = menu.search.as_deref().unwrap_or("").trim().to_lowercase();
        let hit = |s: &str| s.to_lowercase().contains(&query);
        let (left, right) = (view.left() + 8.0, view.right() - 8.0);
        let mut y = top + 6.0;
        let rows: Vec<&PartRow> = v.rows.iter().filter(|r| !r.reference).chain(v.rows.iter().filter(|r| r.reference)).collect();
        // What the search leaves, by part and by feature.
        let found: Vec<(bool, Vec<bool>)> = rows.iter().map(|r| (hit(&r.label), r.features.iter().map(|f| hit(&pretty(f))).collect())).collect();
        let kept: Vec<bool> = found.iter().map(|(part, features)| *part || features.contains(&true)).collect();
        let any = |reference: bool| rows.iter().zip(&kept).any(|(r, k)| *k && r.reference == reference);
        let rule = widgets::transition_local(&ctx, id.with("rule"), any(false) && any(true), 0.2, widgets::cubic_out).unwrap_or(0.0);
        let mut ruled = rule <= 0.0;
        if self.live && !query.is_empty() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
            // Enter opens the first one found, at the feature if it is that.
            if let Some(i) = kept.iter().position(|k| *k) {
                let feature = if found[i].0 { None } else { found[i].1.iter().position(|f| *f).map(|f| rows[i].features[f].clone()) };
                self.asks.push(Ask::Go(Place { feature, ..Place::part(rows[i].name) }));
            }
        }
        for ((row, (by_name, hits)), keep) in rows.iter().zip(&found).zip(&kept) {
            if row.reference && !ruled {
                ui.painter().hline(left + 6.0..=right - 6.0, y + SEP * rule / 2.0, Stroke::new(1.0, alpha(t.line2, rule)));
                y += SEP * rule;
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
            let unfolded = !row.features.is_empty() && (menu.unfolded.contains(row.name) || (!query.is_empty() && !by_name && hits.contains(&true)));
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
            let chevron = pos2(rr.right() - 4.0 - 13.0, cy);
            let eye = pos2(chevron.x - 27.0, cy);
            let x = rr.left() + 52.0;
            let g = galley_elide(ui_, &row.label, sans(13.5, 560), alpha(t.text, fade), eye.x - 13.0 - 6.0 - x);
            put(ui_.painter(), pos2(x, cy), Align2::LEFT_CENTER, g);
            self.eye(ui_, eye, row.name);
            if !row.features.is_empty() {
                let turn = widgets::anim(ui_, id.with(("turn", row.name)), unfolded, 0.2);
                if self.button(ui_, chevron, ("unfold", row.name), icons::CHEVRON_RIGHT, 13.0, turn * std::f32::consts::FRAC_PI_2, "") && !menu.unfolded.remove(row.name) {
                    menu.unfolded.insert(row.name);
                }
            }
            y += ROW * rk;

            // Its features (`ul.features { transition:slide 180ms cubicOut }`).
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
        if let Some(k) = widgets::transition_local(&ctx, id.with("none"), !kept.contains(&true), 0.2, widgets::cubic_out) {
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

    /// The part's features; the open one shows the faces it made.
    fn part(&mut self, ui: &mut Ui, view: Rect, top: f32, menu: &mut Menu) -> f32 {
        let (v, t, id) = (self.v, self.v.t, self.id);
        let ctx = ui.ctx().clone();
        let (Some(name), Some(part)) = (self.place.part, self.place.part.and_then(|p| v.build?.part(p))) else { return 12.0 };
        let (left, right) = (view.left() + 8.0, view.right() - 8.0);
        let mut y = top + 8.0;
        if part.features.is_empty() {
            put(ui.painter(), pos2(left + 10.0, y + 14.0), Align2::LEFT_CENTER, galley(ui, "One solid, with no features of its own", sans(12.5, 500), t.muted));
            y += 28.0;
        }
        for (i, f) in part.features.iter().enumerate() {
            let open = self.place.feature.as_ref() == Some(&f.name);
            let ok = widgets::transition_local(&ctx, id.with(("open", name, i)), open, 0.24, widgets::ease);
            let k = ok.unwrap_or(0.0);
            // Its faces, measured to fit before they are drawn over the open row's own colour.
            let faces = if ok.is_some() { super::faces_of(part, &f.name) } else { vec![] };
            let inner = Rect::from_min_max(pos2(left + 38.0, y + FEATURE), pos2(right - 10.0, y + FEATURE));
            let more = match ok {
                None => 0.0,
                Some(_) if faces.is_empty() => 26.0,
                Some(_) => self.chips(ui, menu, part, (&f.name, &faces), &[], inner, None) + 10.0,
            };
            let whole = Rect::from_min_max(pos2(left, y), pos2(right, y + FEATURE + more * k));
            let rr = Rect::from_min_size(whole.min, vec2(whole.width(), FEATURE));
            let resp = self.press(ui, rr, id.with(("feature", name, i)));
            let mine = v.lit.is_some_and(|l| l.part == name && l.feature.as_ref() == Some(&f.name));
            let hv = widgets::anim_with(ui, resp.id.with("bg"), (resp.hovered() || mine) && !open, 0.15, widgets::css_ease);
            let p = ui.painter().clone();
            p.rect_filled(whole, cr(12.0), alpha(t.accent_bg, hv));
            p.rect_filled(whole, cr(12.0), alpha(ORANGE, if t.dark { 0.17 } else { 0.12 } * k));
            if resp.hovered() {
                self.target = Some(Target { feature: Some(f.name.clone()), ..Target::part(name) });
            }
            if resp.clicked() {
                self.asks.push(Ask::Go(Place { feature: (!open).then(|| f.name.clone()), ..Place::part(name) }));
            }
            let cy = rr.center().y;
            widgets::text(ui, &p, pos2(rr.left() + 24.0, cy), Align2::RIGHT_CENTER, &(i + 1).to_string(), mono(11.0, 500), lerp_color(t.muted, ORANGE, k));
            let status = if f.status.is_empty() { None } else { Some(galley(ui, f.status.split(':').next().unwrap_or(""), sans(11.5, 500), t.warn)) };
            let sw = status.as_ref().map_or(0.0, |g| g.size().x + 8.0);
            if let Some(g) = status {
                put(&p, pos2(rr.right() - 32.0, cy), Align2::RIGHT_CENTER, g);
            }
            put(&p, pos2(rr.left() + 38.0, cy), Align2::LEFT_CENTER, galley_elide(ui, &pretty(&f.name), sans(13.5, 560), t.text, rr.width() - 38.0 - 34.0 - sw));
            icons::paint_rotated(&p, icons::CHEVRON_RIGHT, pos2(rr.right() - 18.0, cy), 13.0, lerp_color(t.muted, t.text, hv), k * std::f32::consts::FRAC_PI_2);
            if ok.is_some() {
                let mut cui = within(ui, whole, ("faces", i), k);
                if faces.is_empty() {
                    put(cui.painter(), pos2(inner.left(), inner.top() + 8.0), Align2::LEFT_CENTER, galley_elide(&cui, "It left no face of its own", sans(12.0, 500), t.muted, inner.width()));
                } else {
                    self.chips(&mut cui, menu, part, (&f.name, &faces), &[], inner, Some(name));
                }
            }
            if open && self.live && menu.seek {
                // Opened from elsewhere, or near the foot: bring it all into view.
                let (above, below) = (view.top() + 6.0 - whole.top(), whole.bottom() + 6.0 - view.bottom());
                let by = if above > 0.0 { -above } else { below.max(0.0).min(-above).max(0.0) };
                menu.scroll[1] += by * 0.3;
                if k >= 1.0 && by.abs() < 0.5 && menu.from.is_none() {
                    menu.seek = false;
                } else {
                    ctx.request_repaint();
                }
            }
            y = whole.bottom() + 2.0;
        }
        y + 6.0 - top
    }

    /// The faces of a feature as buttons, wrapped from `at`'s top: the height they take. Only
    /// drawn, and only clicked, with `part`; `on` are those measured now.
    #[allow(clippy::too_many_arguments)]
    fn chips(&mut self, ui: &mut Ui, menu: &mut Menu, of: &Part, (feature, faces): (&str, &[u32]), on: &[(&'static str, u32)], at: Rect, part: Option<&'static str>) -> f32 {
        let t = self.v.t;
        let key = (of.name, feature.to_string());
        let labels = face_labels(of, faces);
        // (One more is not worth hiding.)
        let most = if menu.all.contains(&key) || faces.len() <= CHIPS + 1 { faces.len() } else { CHIPS };
        let more = (most < faces.len()).then(|| format!("{} more", faces.len() - most));
        let (mut x, mut y) = (at.left(), at.top());
        for (i, label) in labels.iter().take(most).chain(&more).enumerate() {
            let face = (i < most).then(|| faces[i]);
            let icon_w = if face.is_some() { 19.0 } else { 0.0 };
            let g = galley_elide(ui, label, sans(12.5, 560), if face.is_some() { t.text } else { t.text2 }, at.width() - 22.0 - icon_w);
            let w = g.size().x + 22.0 + icon_w;
            if x > at.left() && x + w > at.right() {
                (x, y) = (at.left(), y + CHIP + CHIP_GAP);
            }
            let r = Rect::from_min_size(pos2(x, y), vec2(w, CHIP));
            x += w + CHIP_GAP;
            let Some(part) = part.filter(|_| r.intersects(ui.clip_rect())) else { continue };
            let id = self.id.with(("chip", part, feature, i));
            let resp = self.press(ui, r, id);
            let hv = widgets::hover_css(ui, &resp);
            let down = widgets::anim(ui, id.with("press"), resp.is_pointer_button_down_on(), 0.16);
            let picked = face.is_some_and(|f| on.contains(&(part, f)));
            let pk = widgets::anim(ui, id.with("picked"), picked, 0.18);
            widgets::scaled(ui, r.center(), 1.0 - 0.03 * down, |ui| {
                let p = ui.painter();
                widgets::shadows(p, r, cr(10.0), &t.shadow_sm());
                p.rect(r, cr(10.0), t.surface, Stroke::new(1.0, lerp_color(lerp_color(t.line, t.line2, hv), ORANGE, pk.max(hv * 0.6))), StrokeKind::Inside);
                if face.is_some() {
                    icons::paint(p, icons::RULER, pos2(r.left() + 11.0 + 6.5, r.center().y), 13.0, ORANGE);
                }
                put(p, pos2(r.left() + 11.0 + icon_w, r.center().y), Align2::LEFT_CENTER, g);
            });
            match face {
                Some(f) => {
                    if resp.hovered() {
                        self.target = Some(Target { part, feature: Some(feature.to_string()), face: Some(f) });
                    }
                    if resp.clicked() {
                        let feature = Some(feature.to_string());
                        // On a face's page, another for the one these were opened under.
                        let mut faces = self.place.faces.clone();
                        match menu.choosing.filter(|_| self.place.depth() == 2) {
                            Some(i) if faces.len() > i => faces[i] = (part, f),
                            _ => faces = vec![(part, f)],
                        }
                        let place = if faces[0].0 == part && menu.choosing != Some(1) { Place { part: Some(part), feature, ..self.place.clone() } } else { self.place.clone() };
                        self.asks.push(Ask::Go(Place { faces, ..place }));
                    }
                }
                None => {
                    if resp.clicked() {
                        menu.all.insert(key.clone());
                    }
                }
            }
        }
        y + CHIP - at.top()
    }

    /// What to call measured face `i` here: as much as the top line does not say already.
    fn face_title(&self, i: usize) -> String {
        let Some(&(name, face)) = self.place.faces.get(i) else { return String::new() };
        let Some(part) = self.v.build.and_then(|b| b.part(name)) else { return String::new() };
        let Some(f) = part.faces.get(face as usize) else { return String::new() };
        let all = super::faces_of(part, &f.feature);
        let own = all.iter().position(|x| *x == face).map(|i| face_labels(part, &all).swap_remove(i)).unwrap_or_else(|| role(&f.role));
        let mut out = vec![];
        if Some(name) != self.place.part {
            out.push(pretty(name));
        }
        if !f.feature.is_empty() && (Some(name) != self.place.part || Some(&f.feature) != self.place.feature.as_ref()) {
            out.push(pretty(&f.feature));
        }
        out.push(own);
        out.join(" › ")
    }

    /// What was measured: the face or the two, the one value, and the rest under Details.
    fn face(&mut self, ui: &mut Ui, view: Rect, top: f32, menu: &mut Menu) -> f32 {
        let (v, t, id) = (self.v, self.v.t, self.id);
        let ctx = ui.ctx().clone();
        let now = ui.input(|i| i.time);
        let (left, right) = (view.left() + 14.0, view.right() - 14.0);
        let mut y = top + 8.0;
        let pair = self.place.faces.len() == 2;
        // The second line slides in, for a face yet to be picked or the one that was.
        let second = widgets::transition_local(&ctx, id.with("second"), pair || self.place.comparing, 0.24, widgets::ease);
        for i in 0..2 {
            let k = if i == 0 { 1.0 } else { second.unwrap_or(0.0) };
            if k <= 0.0 {
                continue;
            }
            let mut rui = within(ui, Rect::from_min_max(pos2(view.left(), y), pos2(view.right(), y + FACE * k)), ("face", i), k);
            let ui_ = &mut rui;
            let cy = y + FACE / 2.0;
            let c = pos2(left + 9.0, cy);
            let x = left + 28.0;
            if i < self.place.faces.len() {
                badge(ui_, ui_.painter(), c, i, false);
                let g = galley_elide(ui_, &self.face_title(i), sans(13.5, 560), t.text, right - 26.0 - 24.0 - x);
                let nr = Rect::from_min_size(pos2(x - 7.0, cy - 13.0), vec2(g.size().x + 32.0, 26.0));
                let resp = self.press(ui_, nr, id.with(("choose", i))).on_hover_text("Other faces of this feature");
                let choosing = menu.choosing == Some(i);
                let hv = widgets::anim_with(ui_, resp.id.with("bg"), resp.hovered() || choosing, 0.15, widgets::css_ease);
                let turn = widgets::anim(ui_, resp.id.with("turn"), choosing, 0.2);
                ui_.painter().rect_filled(nr, cr(8.0), alpha(t.accent_bg, hv));
                icons::paint_rotated(ui_.painter(), icons::CHEVRON_DOWN, pos2(nr.right() - 12.0, cy), 12.0, t.muted, turn * std::f32::consts::PI);
                put(ui_.painter(), pos2(x, cy), Align2::LEFT_CENTER, g);
                if resp.clicked() {
                    menu.choosing = if choosing { None } else { Some(i) };
                }
            } else {
                // Its number, waiting: a ring that breathes.
                let beat = ((now as f32 * 3.0).sin() * 0.5 + 0.5) * if self.live { 1.0 } else { 0.0 };
                ui_.painter().circle(c, 8.5, alpha(ORANGE, 0.08 + 0.14 * beat), Stroke::new(1.2, ORANGE));
                put(ui_.painter(), c, Align2::CENTER_CENTER, galley(ui_, "2", sans(10.5, 700), ORANGE));
                put(ui_.painter(), pos2(x, cy), Align2::LEFT_CENTER, galley(ui_, "Click another face", sans(13.0, 500), t.muted));
                if self.live && second.is_some() && self.place.comparing {
                    ctx.request_repaint();
                }
            }
            let tip = if i == 0 && !pair { "Clear (Esc)" } else if i < self.place.faces.len() { "Drop this face" } else { "Stop comparing (Esc)" };
            if self.button(ui_, pos2(right - 7.0, cy), ("drop", i), icons::X, 13.0, 0.0, tip) {
                let to = match (i, self.place.faces.as_slice()) {
                    (0, [_, b]) => v.build.map(|build| Place::face(build, b.0, b.1)).unwrap_or_default(),
                    (1, [a, ..]) => Place { faces: vec![*a], comparing: false, ..self.place.clone() },
                    _ => Place { comparing: false, ..self.place.clone() }.back(),
                };
                self.asks.push(Ask::Go(to));
            }
            y += FACE * k;

            // The feature's other faces, to change to one.
            let ck = widgets::transition_local(&ctx, id.with(("choosing", i)), menu.choosing == Some(i), 0.22, widgets::ease);
            if let (Some(k), Some(&(name, face))) = (ck, self.place.faces.get(i))
                && let Some(part) = v.build.and_then(|b| b.part(name))
                && let Some(f) = part.faces.get(face as usize)
            {
                let faces = super::faces_of(part, &f.feature);
                let at = Rect::from_min_max(pos2(x - 7.0, y + 4.0), pos2(right, y + 4.0));
                let h = self.chips(ui, menu, part, (&f.feature, &faces), &[], at, None) + 12.0;
                let mut cui = within(ui, Rect::from_min_max(pos2(view.left(), y), pos2(view.right(), y + h * k)), ("choose", i), k);
                let on = self.place.faces.clone();
                self.chips(&mut cui, menu, part, (&f.feature, &faces), &on, at, Some(name));
                y += h * k;
            }
        }

        // The value. It fades in as it changes.
        let measured = if self.live { v.measured.or(menu.measured.as_ref()) } else { menu.measured.as_ref() }.cloned();
        let unit = v.unit;
        if let Some((what, number, sign)) = measured.as_ref().and_then(|m| m.headline(unit)) {
            let fresh = widgets::appeared(&ctx, id.with(("value", what, &number, &sign)), true).map_or(1.0, |at| widgets::play(&ctx, at, 0.0, 0.18, widgets::ease));
            let mut p = ui.painter().clone();
            p.multiply_opacity(fresh);
            let base = y + 34.0;
            let n = put(&p, pos2(left - 1.0, base + 6.5), Align2::LEFT_BOTTOM, galley(ui, &number, sans(28.0, 650), t.text));
            let u = put(&p, pos2(n.right() + 5.0, base + 2.0), Align2::LEFT_BOTTOM, galley(ui, &sign, sans(14.5, 500), t.text2));
            let g = galley_elide(ui, what, sans(12.0, 500), t.muted, right - 26.0 - u.right() - 10.0);
            put(&p, pos2(u.right() + 9.0, base + 1.0), Align2::LEFT_BOTTOM, g);
            let text = format!("{number} {sign}");
            if self.copy_button(ui, pos2(right - 7.0, y + 22.0), menu, &text, now) {
                menu.copied = Some((text, now));
            }
        }
        y += 50.0;
        widgets::hline(ui.painter(), view.left() + 1.0, view.right() - 1.0, y + 0.5, t.line);
        y += 1.0;

        // Details, and Compare.
        let foot = Rect::from_min_max(pos2(view.left(), y), pos2(view.right(), y + 50.0));
        let g = galley(ui, "Details", sans(12.5, 560), t.text2);
        let dr = Rect::from_min_size(pos2(left - 8.0, foot.center().y - 14.0), vec2(g.size().x + 34.0, 28.0));
        let resp = self.press(ui, dr, id.with("details"));
        let hv = widgets::hover_css(ui, &resp);
        let turn = widgets::anim(ui, id.with("details-turn"), menu.details, 0.22);
        ui.painter().rect_filled(dr, cr(9.0), alpha(t.accent_bg, hv));
        put(ui.painter(), pos2(dr.left() + 8.0, dr.center().y), Align2::LEFT_CENTER, g);
        icons::paint_rotated(ui.painter(), icons::CHEVRON_DOWN, pos2(dr.right() - 14.0, dr.center().y), 12.0, t.muted, turn * std::f32::consts::PI);
        if resp.clicked() {
            menu.details = !menu.details;
        }
        let ck = widgets::anim(ui, id.with("compare-k"), !pair && !self.place.comparing, 0.2);
        if ck > 0.0 {
            let mut cui = within(ui, foot, "compare", ck);
            let g = galley(&cui, "Compare", sans(12.5, 600), t.text);
            let w = g.size().x + 42.0;
            let r = Rect::from_min_size(pos2(right - w + 4.0, foot.center().y - 15.0), vec2(w, 30.0));
            let resp = self.press(&cui, r, id.with("compare")).on_hover_text("Measure to another face");
            let hv = widgets::hover_css(&cui, &resp);
            let down = widgets::anim(&cui, id.with("compare-press"), resp.is_pointer_button_down_on(), 0.16);
            widgets::scaled(&mut cui, r.center(), 1.0 - 0.03 * down, |ui| {
                let p = ui.painter();
                widgets::shadows(p, r, cr(10.0), &t.shadow_sm());
                p.rect(r, cr(10.0), lerp_color(t.surface, t.bg2, hv), Stroke::new(1.0, t.line2), StrokeKind::Inside);
                icons::paint(p, icons::PLUS, pos2(r.left() + 18.0, r.center().y), 13.0, t.text);
                put(p, pos2(r.left() + 30.0, r.center().y), Align2::LEFT_CENTER, g);
            });
            if resp.clicked() && !pair && !self.place.comparing {
                self.asks.push(Ask::Go(Place { comparing: true, ..self.place.clone() }));
            }
        }
        y = foot.bottom();

        if let (Some(k), Some(m)) = (widgets::transition_local(&ctx, id.with("details-k"), menu.details, 0.24, widgets::ease), measured) {
            y += self.details(ui, view, y, k, &m, menu, now);
        }
        y - top
    }

    /// The lines under Details, slid `k` open from `y`: the height they take of it.
    #[allow(clippy::too_many_arguments)]
    fn details(&mut self, ui: &mut Ui, view: Rect, y: f32, k: f32, m: &Measurement, menu: &mut Menu, now: f64) -> f32 {
        let (v, t) = (self.v, self.v.t);
        let (left, right) = (view.left() + 14.0, view.right() - 14.0);
        let mut lines = m.details(v.unit);
        let mut made = None;
        let face = |&(name, face): &(&'static str, u32)| {
            let part = v.build?.part(name)?;
            Some((part, part.faces.get(face as usize)?, part.face_name(face)))
        };
        match self.place.faces.as_slice() {
            [one] => {
                if let Some((part, f, name)) = face(one) {
                    if f.instance > 0 {
                        let n = part.faces.iter().filter(|g| g.feature == f.feature && g.role == f.role).map(|g| g.instance).max().unwrap_or(f.instance);
                        lines.push(("Instance", format!("{} of {n}", f.instance)));
                    }
                    // (What an edit or a message to the agent would call it.)
                    lines.push(("Name", name));
                    if !f.merged.is_empty() {
                        lines.push(("Also", f.merged.join(", ")));
                    }
                    made = part.feature(&f.feature).map(|x| if x.status.is_empty() { x.summary.clone() } else { format!("{} ({})", x.summary, x.status) }).filter(|s| !s.is_empty());
                }
            }
            [a, b] => {
                for (label, f) in [("Face 1", a), ("Face 2", b)] {
                    if let Some((_, _, name)) = face(f) {
                        lines.push((label, name));
                    }
                }
            }
            _ => {}
        }
        let made = made.map(|s| widgets::galley_lh(ui, &s, mono(11.0, 400), t.text2, right - left, 16.0, 3));
        let full = lines.len() as f32 * DETAIL + made.as_ref().map_or(0.0, |g| g.size().y + DETAIL) + 8.0;
        let mut dui = within(ui, Rect::from_min_max(pos2(view.left(), y - 4.0), pos2(view.right(), y - 4.0 + full * k)), "details", k);
        let ui = &mut dui;
        let mut y = y - 4.0;
        for (i, (label, value)) in lines.into_iter().enumerate() {
            let cy = y + DETAIL / 2.0;
            let l = put(ui.painter(), pos2(left, cy), Align2::LEFT_CENTER, galley(ui, label, sans(12.0, 500), t.muted));
            let done = menu.copied.as_ref().is_some_and(|c| c.0 == value && now - c.1 < COPIED);
            let g = galley_elide(ui, if done { "Copied" } else { &value }, mono(11.5, 500), if done { t.ok } else { t.text }, right - l.right() - 12.0);
            let vr = Rect::from_min_size(pos2(right - g.size().x, cy - g.size().y / 2.0), g.size());
            // Click a value to copy it.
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
        if let Some(g) = made {
            put(ui.painter(), pos2(left, y + DETAIL / 2.0), Align2::LEFT_CENTER, galley(ui, "Made by", sans(12.0, 500), t.muted));
            put(ui.painter(), pos2(left, y + DETAIL), Align2::LEFT_TOP, g);
        }
        (full - 4.0) * k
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

    const TWO: &str = "part plate {\n  body = box(40, 20, h: 5)\n  holes = cut hole(d: 4) on body.top at [{x: -10}, {x: 10}] through\n}\npart block { body = box(10, 10, h: 10) }\n";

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
        let b = build("part plate { body = box(40, 20, h: 5) }\npart block { body = box(10, 10, h: 10) }\n");
        let list = Place::default();
        assert_eq!(list.clicked(&b, None), list);
        let part = list.clicked(&b, Some(("plate", 3)));
        assert_eq!(part, Place::part("plate"));
        let face = part.clicked(&b, Some(("plate", 3)));
        assert_eq!((face.depth(), face.feature.as_deref()), (2, Some("body")));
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
        // Back: the part with the feature still open, then the list.
        let back = face.back();
        assert_eq!((back.depth(), back.feature.as_deref()), (1, Some("body")));
        assert_eq!(back.back(), list);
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
