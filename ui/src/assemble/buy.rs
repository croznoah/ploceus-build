//! Buy: a shopping list of all the design takes that is not made, ticked off as it comes in. Each
//! thing's page opens in the browser beside the list; of one with no page yet the web is searched,
//! and a page found there can be kept as the thing's own, in the design. The tools it takes are at
//! the end, with ticks that are not counted: most have those.

use egui::{Align2, Color32, CursorIcon, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use ploceus_eval::tools::Tool;

use super::plan::{self, Lot, Way};
use super::{Ask, AssembleState, Cx, EDGE, GAP, files, look, sites};
use crate::app::App;
use crate::hardware::detail;
use crate::icons;
use crate::model_view::menu::pretty;
use crate::theme::{alpha, sans};
use crate::widgets::{self, Pill, cr, galley, galley_elide, lerp_color, put};

/// What a thing to buy is ticked off by.
pub fn tick(l: &Lot) -> String {
    format!("{} {}", l.name, l.material)
}

/// The same of a tool.
fn tool_tick(x: &Tool) -> String {
    format!("tool:{}", x.name)
}

/// What the tab is at with the web.
#[derive(Default)]
pub struct Buy {
    open: Option<Open>,
}

/// A thing whose page is open beside the list.
#[derive(Clone)]
pub struct Open {
    lot: &'static str,
    /// Its page, if it has one.
    page: Option<String>,
    url: String,
}

/// The sections of the list.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Shelf {
    Parts,
    Fasteners,
    Glue,
}

impl Shelf {
    fn of(kind: &str) -> Shelf {
        match kind {
            "adhesive" => Shelf::Glue,
            "screw" | "set_screw" | "shoulder_screw" | "wood_screw" | "bolt" | "eye_bolt" | "nut" | "flange_nut" | "square_nut" | "wing_nut" | "t_nut" | "washer" | "insert" | "rivet" | "pin" | "clip" | "rod" | "standoff" | "spacer" => Shelf::Fasteners,
            _ => Shelf::Parts,
        }
    }
    fn title(self) -> &'static str {
        match self {
            Shelf::Parts => "Parts",
            Shelf::Fasteners => "Fasteners",
            Shelf::Glue => "Glue and supplies",
        }
    }
}

fn shelf(l: &Lot) -> Shelf {
    Shelf::of(l.row.as_ref().map_or("", |r| r.kind.as_str()))
}

/// The page of a thing on the web. (What the catalogue has of a screw is its standard, which is no
/// page to buy one from, and a data sheet is not either.)
pub(super) fn link(l: &Lot) -> Option<String> {
    let row = l.row.as_ref()?;
    let of_maker = || detail::link(row).filter(|u| shelf(l) == Shelf::Parts && !u.split(['?', '#']).next().is_some_and(|u| u.to_ascii_lowercase().ends_with(".pdf")));
    row.page.clone().or_else(of_maker)
}

/// What to look for on the web: "M3 × 12 mm pan head screw".
fn words(l: &Lot) -> String {
    match shelf(l) {
        Shelf::Fasteners if l.material.starts_with(|c: char| c == 'M' || c.is_ascii_digit()) => format!("{} {}", l.material, l.name.to_lowercase()),
        // (A "sink" alone is one for a kitchen.)
        Shelf::Parts if l.material.is_empty() && l.size.min_element() > 0.0 => {
            let mut d = l.size.to_array();
            d.sort_by(|a, b| b.total_cmp(a));
            format!("{} {} mm", l.name, d.map(|v| plan::num((v as f64 * 10.0).round() / 10.0)).join(" x "))
        }
        _ => format!("{} {}", l.name, l.material).trim().to_string(),
    }
}

/// "the lid", "the lid and 2 more".
fn these(names: &[String]) -> String {
    let mut said: Vec<String> = vec![];
    for n in names.iter().map(|n| pretty(ploceus_eval::guide::stem(n).as_str()).to_lowercase()) {
        if !said.contains(&n) {
            said.push(n);
        }
    }
    match &said[..] {
        [a] => format!("the {a}"),
        [a, b] => format!("the {a} and the {b}"),
        [a, rest @ ..] => format!("the {a} and {} more", rest.len()),
        [] => String::new(),
    }
}

/// What a thing is for: "holds the lid", "heatsink to the main chip".
pub(super) fn for_what(b: &crate::real::Build, l: &Lot) -> Option<String> {
    let row = l.row.as_ref()?;
    let hosts: Vec<String> = row.at.iter().map(|a| a.0.clone()).collect();
    match shelf(l) {
        Shelf::Glue => {
            let m = b.model.as_ref()?;
            let pairs: Vec<&(String, String)> = m.glues.iter().chain(&m.pastes).filter(|g| g.with.as_ref().is_some_and(|w| w.name.eq_ignore_ascii_case(&l.name))).map(|g| &g.names).collect();
            let (a, b) = pairs.first()?;
            let more = if pairs.len() > 1 { format!(", and {} more", pairs.len() - 1) } else { String::new() };
            Some(format!("{} to {}{more}", pretty(a), these(&[b.clone()])))
        }
        _ if hosts.is_empty() => None,
        Shelf::Fasteners if !matches!(row.kind.as_str(), "insert" | "pin") => Some(format!("holds {}", these(&hosts))),
        _ => Some(format!("in {}", these(&hosts))),
    }
}

impl Buy {
    /// Open a thing's page, or look for one.
    pub(super) fn go(&mut self, l: &Lot) -> Ask {
        let page = link(l);
        let url = page.clone().unwrap_or_else(|| crate::browser::search(&words(l)));
        self.open = Some(Open { lot: l.id(), page, url: url.clone() });
        Ask::Open(url)
    }

    /// The thing whose page is open.
    pub(super) fn on(&self) -> Option<&'static str> {
        self.open.as_ref().map(|o| o.lot)
    }

    /// The page that is open is now the thing's own. (The design says so once it is built.)
    pub fn linked(&mut self, url: &str) {
        if let Some(o) = &mut self.open {
            o.page = Some(url.to_string());
        }
    }

    /// The browser, in `r`.
    pub(super) fn browse(&mut self, app: &mut App, ui: &mut Ui, r: Rect, o: Open) -> Option<Ask> {
        let t = widgets::theme(ui.ctx());
        widgets::card(ui.painter(), r, 18.0, t.surface, Some(t.line), &t.shadow_sm());
        let mut c = widgets::child(ui, r, "buy-browser");
        match crate::browser::show_for(app, &mut c, r.shrink(1.0), Some(crate::browser::Side { page: o.page.as_deref(), url: &o.url }))? {
            crate::browser::Pressed::Close => {
                self.open = None;
                ui.ctx().request_repaint();
                None
            }
            // No browser to be had here: the person's own shows it.
            crate::browser::Pressed::Outside => {
                self.open = None;
                ui.ctx().open_url(egui::OpenUrl::new_tab(o.url));
                None
            }
            crate::browser::Pressed::Use(url) => Some(Ask::Link(o.lot, url)),
        }
    }
}

const ROW: f32 = 66.0;
/// The list by itself, and beside a page.
const WIDE: f32 = 800.0;
const SLIM: f32 = 388.0;

/// Returns where the browser goes, and for what.
pub(super) fn show(ui: &mut Ui, cx: &mut Cx, st: &mut AssembleState, ws: Rect, asks: &mut Vec<Ask>) -> Option<(Rect, Open)> {
    let s = cx.s;
    let t = cx.t.clone();
    let g = s.plan.group(Way::Hardware)?;
    if st.buy.open.as_ref().is_some_and(|o| !g.lots.iter().any(|l| l.id() == o.lot)) {
        st.buy.open = None;
    }
    let open = st.buy.open.clone();
    let y = ws.top() + EDGE + widgets::SWITCH / 2.0;
    let area = Rect::from_min_max(pos2(ws.left() + EDGE, ws.top() + EDGE + widgets::SWITCH + 8.0), pos2(ws.right() - EDGE, ws.bottom()));
    if open.is_none() && Pill::new("Export list").icon(icons::DOWNLOAD).height(widgets::SWITCH).pad(16.0).show_at(ui, pos2(ws.right() - EDGE, y), Align2::RIGHT_CENTER).clicked() {
        asks.push(Ask::Export(files::Want::Group(Way::Hardware)));
    }
    // ---- the page beside it, or over it where there is no room for both
    let both = area.width() > SLIM + 360.0;
    let beside = open.clone().map(|o| {
        let r = area.with_max_y(ws.bottom() - EDGE);
        // (Beside it, as tall as the stage: only the list is under the switch.)
        (if both { Rect::from_min_max(pos2(r.left() + SLIM + GAP + 6.0, ws.top() + EDGE), r.max) } else { r }, o)
    });
    if beside.is_some() && !both {
        return beside;
    }
    let w = if beside.is_some() { SLIM } else { area.width().min(WIDE) };
    let left = if beside.is_some() { area.left() } else { area.center().x - w / 2.0 };
    let col = Rect::from_min_max(pos2(left, area.top()), pos2(left + w, area.bottom()));
    // (Room for the shadows of the cards at the edge.)
    let all = if beside.is_some() { col.expand2(vec2(12.0, 0.0)) } else { Rect::from_x_y_ranges(ws.left() + 12.0..=ws.right() - 12.0, col.y_range()) };
    let mut c = widgets::child(ui, all, "shopping-list");
    c.style_mut().spacing.item_spacing = egui::Vec2::ZERO;
    c.style_mut().spacing.scroll.bar_outer_margin = 0.0;
    egui::ScrollArea::vertical().id_salt("shopping-list").auto_shrink([false, false]).show(&mut c, |ui| {
        let slim = beside.is_some();
        for sh in [Shelf::Parts, Shelf::Fasteners, Shelf::Glue] {
            let lots: Vec<&Lot> = g.lots.iter().filter(|l| shelf(l) == sh).collect();
            if lots.is_empty() {
                continue;
            }
            section(ui, &t, col, sh.title(), lots.len(), |ui, i, r| {
                let l = lots[i];
                let on = open.as_ref().is_some_and(|o| o.lot == l.id());
                thing(ui, cx, st, r, l, slim, on, asks);
            });
        }
        if !s.plan.tools.is_empty() {
            section(ui, &t, col, "Tools", s.plan.tools.len(), |ui, i, r| {
                let x = &s.plan.tools[i];
                let k = ticked(ui, cx, &mut st.kept.ready, r, tool_tick(x), x.name);
                ui.scope(|ui| {
                    ui.multiply_opacity(1.0 - 0.5 * k);
                    mark(ui, r, icons::WRENCH, t.bg2, t.text2);
                    lines(ui, cx, r, r.right() - 18.0, x.name, &x.size);
                });
            });
        }
        ui.add_space(EDGE);
    });
    beside
}

/// A card of rows, with what they are over it.
fn section(ui: &mut Ui, t: &crate::theme::Theme, col: Rect, title: &str, n: usize, mut each: impl FnMut(&mut Ui, usize, Rect)) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 46.0), Sense::hover());
    put(ui.painter(), pos2(col.left() + 4.0, r.top() + 27.0), Align2::LEFT_CENTER, galley(ui, title, sans(13.0, 620), t.text));
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), n as f32 * ROW), Sense::hover());
    let card = Rect::from_x_y_ranges(col.x_range(), r.y_range());
    widgets::card(ui.painter(), card, 18.0, t.surface, Some(t.line), &t.shadow_sm());
    for i in 0..n {
        let row = Rect::from_min_size(pos2(card.left(), card.top() + i as f32 * ROW), vec2(card.width(), ROW));
        if ui.is_rect_visible(row) {
            each(ui, i, row);
        }
        if i > 0 {
            widgets::hline(ui.painter(), card.left() + 1.0, card.right() - 1.0, row.top(), t.line);
        }
    }
}

/// The box that ticks it off, and how far that is.
fn ticked(ui: &mut Ui, cx: &Cx, ready: &mut super::Ticks, r: Rect, key: String, name: &str) -> f32 {
    let t = &cx.t;
    let b = Rect::from_center_size(pos2(r.left() + 25.0, r.center().y), vec2(19.0, 19.0));
    let on = ready.contains(&key);
    let resp = ui.interact(Rect::from_center_size(b.center(), vec2(40.0, ROW - 8.0)), ui.scope_id().with(("tick", &key)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, on, name));
    let k = widgets::anim(ui, resp.id.with("on"), on, 0.18);
    let edge = lerp_color(t.muted, t.text, widgets::hover_css(ui, &resp));
    ui.painter().rect(b, cr(6.0), lerp_color(t.surface, t.accent, k), Stroke::new(1.4, lerp_color(edge, t.accent, k)), StrokeKind::Inside);
    if k > 0.0 {
        icons::paint(ui.painter(), icons::icon(icons::CHECK).stroke(3.0), b.center(), 12.0, alpha(t.on_accent, k));
    }
    widgets::ring(ui.painter(), &resp, b, 6.0, t.accent);
    if resp.clicked() && !ready.remove(&key) {
        ready.insert(key);
    }
    k
}

const PICTURE: f32 = 73.0;
const WORDS: f32 = 112.0;

/// An icon for what there is no picture of.
fn mark(ui: &Ui, r: Rect, icon: &'static str, ground: Color32, ink: Color32) {
    let b = Rect::from_center_size(pos2(r.left() + PICTURE, r.center().y), vec2(38.0, 38.0));
    ui.painter().rect_filled(b, cr(10.0), ground);
    icons::paint(ui.painter(), icon, b.center(), 17.0, ink);
}

fn lines(ui: &Ui, cx: &Cx, r: Rect, right: f32, name: &str, below: &str) {
    let (x, y, w) = (r.left() + WORDS, r.center().y, right - r.left() - WORDS);
    let up = if below.is_empty() { 0.0 } else { 9.0 };
    put(ui.painter(), pos2(x, y - up), Align2::LEFT_CENTER, galley_elide(ui, name, sans(13.5, 600), cx.t.text, w));
    if !below.is_empty() {
        put(ui.painter(), pos2(x, y + up), Align2::LEFT_CENTER, galley_elide(ui, below, sans(12.5, 480), cx.t.muted, w));
    }
}

/// A thing to buy. `slim`: a page is open beside it. `on`: its own.
#[allow(clippy::too_many_arguments)]
fn thing(ui: &mut Ui, cx: &mut Cx, st: &mut AssembleState, r: Rect, l: &Lot, slim: bool, on: bool, asks: &mut Vec<Ask>) {
    let t = cx.t.clone();
    let glue = shelf(l) == Shelf::Glue;
    let p = ui.painter().clone();
    // (Glue has nothing to look at more closely.)
    if glue {
        if on {
            p.rect_filled(r.shrink2(vec2(5.0, 4.0)), cr(13.0), t.bg2);
        }
    } else {
        let resp = ui.interact(r.with_min_x(r.left() + 46.0), ui.scope_id().with(("thing", l.id())), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &l.name));
        let h = widgets::hover_css(ui, &resp);
        p.rect_filled(r.shrink2(vec2(5.0, 4.0)), cr(13.0), if on { t.bg2 } else { alpha(t.bg2, 0.5 * h) });
        widgets::ring(&p, &resp, r.shrink2(vec2(5.0, 4.0)), 13.0, t.accent);
        if resp.clicked() {
            asks.push(Ask::Dialog(look(Way::Hardware, l)));
        }
    }
    let k = ticked(ui, cx, &mut st.kept.ready, r, tick(l), &l.name);
    // ---- from the right: its page, whose that is, and how many
    let url = link(l);
    let mut x = r.right() - 15.0;
    if !on {
        let word = if url.is_some() { "Open" } else { "Find" };
        let w = 74.0;
        let b = Rect::from_min_size(pos2(x - w, r.center().y - 15.0), vec2(w, 30.0));
        let mut pill = Pill::new(word).height(30.0).font(sans(12.5, 580)).icon_size(14.0);
        pill.icon = url.is_none().then(|| icons::SEARCH.into());
        pill.pad = ((w - (pill.width(ui) - 2.0 * pill.pad)) / 2.0).max(4.0);
        let hit = pill.show_in(ui, b).on_hover_text(url.clone().unwrap_or_else(|| format!("Search the web for “{}”", words(l))));
        if hit.clicked() {
            asks.push(st.buy.go(l));
        }
        x = b.left() - 14.0;
    }
    if !slim {
        if let Some(u) = &url {
            let site = sites::of(ui.ctx(), u);
            let name = put(&p, pos2(x, r.center().y), Align2::RIGHT_CENTER, galley_elide(ui, &site.name, sans(12.5, 500), t.text2, 130.0));
            let c = pos2(name.left() - 15.0, r.center().y);
            match &site.icon {
                Some(tex) => {
                    let size = tex.resolution_vec2();
                    let b = Rect::from_center_size(c, size * (16.0 / size.max_elem()));
                    p.image(tex.id(), b, super::WHOLE, Color32::WHITE);
                }
                None => icons::paint(&p, icons::GLOBE, c, 14.0, t.muted),
            }
        }
        // (In a line down the list, whatever the sites are called.)
        x = r.right() - 250.0;
    }
    let n = put(&p, pos2(x, r.center().y), Align2::RIGHT_CENTER, galley(ui, format!("×{}", l.qty), sans(13.0, 540), t.text2));
    let what = if slim { None } else { for_what(&cx.s.build, l) };
    let volts = l.row.as_ref().and_then(|r| r.specs.first()).filter(|_| shelf(l) == Shelf::Parts).map(|s| s.1.clone());
    let mut below = [Some(l.material.clone()).filter(|m| !m.is_empty()), volts, what].into_iter().flatten().collect::<Vec<_>>().join(" · ");
    if let Some(c) = below.chars().next() {
        below.replace_range(..c.len_utf8(), &c.to_uppercase().to_string());
    }
    ui.scope(|ui| {
        ui.multiply_opacity(1.0 - 0.5 * k);
        if glue {
            mark(ui, r, icons::DROPLET, t.warn_bg, t.warn);
        } else {
            cx.picture(ui, l, Rect::from_center_size(pos2(r.left() + PICTURE, r.center().y), vec2(50.0, 46.0)), false, None);
        }
        lines(ui, cx, r, n.left() - 14.0, &l.name, &below);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_to_buy_has_its_shelf_its_page_and_words_to_find_it_by() {
        let b = crate::real::build(
            "part wall material PLA { b = box(60, 60, h: 6)\n holes = cut hole(M3 clearance) on b.top at [{x: -10}, {x: 10}] through }\npart plate material PLA { b = box(20, 10, h: 3) at {x: 8, y: 20, z: 6} }\nglue plate to wall with \"Titebond III\" @\"https://www.titebond.com/product/1\"\nhardware M3x12 pan x2 at wall.holes\npart sink bought { b = box(26, 20, h: 10) at {x: -40, y: 50} }\n",
            std::path::Path::new("s.weave"),
        );
        assert_eq!(b.errors, 0, "{}", b.digest);
        let p = super::super::plan::make(&b).unwrap();
        let lots = &p.group(Way::Hardware).unwrap().lots;
        let of = |s: Shelf| lots.iter().find(|l| shelf(l) == s).unwrap();
        let (screw, glue) = (of(Shelf::Fasteners), of(Shelf::Glue));
        // (Its standard is not where to buy it.)
        assert_eq!(link(screw), None);
        assert_eq!(words(screw), "M3 × 12 mm pan head screw");
        assert_eq!(words(of(Shelf::Parts)), "Sink 26 x 20 x 10 mm");
        assert_eq!(link(glue).as_deref(), Some("https://www.titebond.com/product/1"));
        assert_eq!(glue.name, "Titebond III");
        assert!(p.tools.iter().any(|t| t.name == "Clamps"), "{:?}", p.tools);
        assert_eq!(these(&["leg_1".into(), "leg_2".into()]), "the leg");
        assert_eq!(these(&["lid".into(), "base".into(), "fan".into()]), "the lid and 2 more");
    }
}
