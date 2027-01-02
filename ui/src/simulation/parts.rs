//! Checks in three steps: the list, each check with how many parts it passed and failed; a check's
//! page, its parts in pictures; and one part's, what was found of it against what it is held to.
use super::answers::{self, Answer, Group};
use super::panel::*;
use super::tested::{self, Bar, Block, Found, How, Pick, Row, Tested};
use super::*;
use crate::dials;
use crate::model_view::figure::{self, Figure};
use crate::theme::alpha;
use crate::viewer::{self, Target};
use egui::{CornerRadius, StrokeKind};

/// The list, in an order that stays whatever is found.
const SECTIONS: [(&str, &[Group]); 4] = [
    ("Simulations", &tested::SIMULATIONS),
    ("Making it", &[Group::Making, Group::Printability, Group::Fit]),
    ("Your limits", &[Group::Other]),
    ("Measurements", &[Group::Size]),
];

/// How far a result is in from the page's edge, to be under the name in the way back.
const IN: f32 = 19.;

// ---------------------------------------------------------------- colours and words

const ORANGE: Color32 = hex(0xe8862e);
const YELLOW: Color32 = crate::slider::AMBER;

pub(super) fn hue(t: &Theme, how: How) -> Color32 {
    match how {
        How::Fails => t.bad,
        How::ToFix => ORANGE,
        How::Close => YELLOW,
        How::Passes => t.ok,
        How::Unproven | How::Unsolved | How::Untested => t.line2,
        How::Plain => t.muted,
    }
}

/// The same to read as text. (Orange and yellow are light: they take more of the text's own.)
pub(super) fn said(t: &Theme, how: How) -> Color32 {
    match how {
        How::Fails | How::Passes => ink(t, hue(t, how)),
        How::ToFix if !t.dark => mix(ORANGE, 0.6, t.text),
        How::Close if !t.dark => mix(YELLOW, 0.5, t.text),
        How::ToFix | How::Close => ink(t, hue(t, how)),
        How::Unproven | How::Unsolved | How::Untested => t.text2,
        How::Plain => t.text,
    }
}

fn icon(how: How) -> &'static str {
    match how {
        How::Fails => icons::CIRCLE_X,
        How::ToFix | How::Close => icons::TRIANGLE_ALERT,
        How::Passes => icons::CIRCLE_CHECK,
        How::Unproven | How::Unsolved | How::Untested | How::Plain => icons::CIRCLE_HELP,
    }
}

/// "1 failed", "3 passed": a check's counts in their colours, in the order of its bar.
fn counts(f: &Found, solving: bool) -> Vec<(String, How)> {
    counted(&f.counts(), solving)
}

pub(super) fn counted(all: &[(How, usize)], solving: bool) -> Vec<(String, How)> {
    let n = |h: How| all.iter().find(|c| c.0 == h).map_or(0, |c| c.1);
    let late = if solving { "solving" } else { "not solved" };
    [(n(How::Fails), "failed", How::Fails), (n(How::ToFix), "to fix", How::ToFix), (n(How::Unproven), "not proven", How::Unproven), (n(How::Unsolved), late, How::Unsolved), (n(How::Close), "close", How::Close), (n(How::Passes), "passed", How::Passes), (n(How::Untested), "not tested", How::Untested)]
        .into_iter()
        .filter(|c| c.0 > 0)
        .map(|(n, word, how)| (format!("{n} {word}"), how))
        .collect()
}

/// How a check's parts did as one bar, each kind as long as there are of it.
fn strip(p: &egui::Painter, t: &Theme, r: Rect, all: &[(How, usize)]) {
    const GAP: f32 = 3.;
    const LEAST: f32 = 5.;
    let total: usize = all.iter().map(|c| c.1).sum();
    let free = r.width() - GAP * (all.len() - 1) as f32 - LEAST * all.len() as f32;
    let mut x = r.left();
    for (how, n) in all {
        let w = LEAST + free * *n as f32 / total as f32;
        p.rect_filled(Rect::from_min_size(pos2(x, r.top()), vec2(w, r.height())), r.height() / 2., hue(t, *how));
        x += w + GAP;
    }
}

/// A figure as a length, with a tick where its limit is.
fn gauge(p: &egui::Painter, t: &Theme, r: Rect, b: &Bar, how: How, k: f32) {
    let has = if b.has > 0. { (b.has / b.scale.max(1e-12)).clamp(0.02, 1.) as f32 } else { 0. };
    gauge_in(p, t, r, b, fill(t, how), has * k);
}

/// A result's place on a dial: a safety factor's by how much stress it leaves, others evenly.
fn shares(row: &Row, has: f64) -> dials::Shares {
    row.bar.map_or(dials::Shares { has: 0., need: None }, |b| shares_of(&b, has))
}

fn shares_of(b: &Bar, has: f64) -> dials::Shares {
    match b.need {
        Some(need) if b.ratio => dials::Shares { has: dials::factor(has, need), need: Some(0.5) },
        need => dials::Shares { has: (has / b.scale.max(1e-12)).clamp(0., 1.) as f32, need: need.map(|n| (n / b.scale.max(1e-12)) as f32) },
    }
}

/// What the page of a check is about: the load picked, read off a dial, with the others it can be
/// picked from beside it. `rings` are the speeds it rings at, which then are the dial.
fn dial(ui: &mut Ui, t: &Theme, all: &[Row], on: usize, rings: Option<&Rings>) -> Option<Pick> {
    const LINE: f32 = 26.;
    let row = &all[on];
    let one = all.len() == 1;
    let how = figure(row);
    let says = !row.says.is_empty();
    let tall = (if one { 80. } else { (12. + LINE * all.len() as f32).max(76.) }) + if says { 18. } else { 0. };
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), tall), Sense::hover());
    let id = ui.scope_id().with("dial");
    let p = ui.painter().clone();
    p.rect(r, 14., t.surface, Stroke::new(1., t.line), StrokeKind::Inside);
    let face = r.with_max_y(r.bottom() - if says { 18. } else { 0. });
    // (One with nothing to hold it to, or that is only estimated, is neither right nor wrong.)
    let told = |how: How| matches!(how, How::Fails | How::ToFix | How::Close | How::Passes);
    let hue = widgets::tween_color(ui.ctx(), id.with("hue"), if told(how) { hue(t, how) } else { t.text }, 0.3, widgets::ease);
    let ink = |r: &Row| if told(figure(r)) { said(t, figure(r)) } else { t.text };
    let share = |r: &Row| r.bar.map(|b| shares(r, b.has).has);
    let wide = if rings.is_none() { dials::ARC.x } else if one { 164. } else { 122. };
    let on_dial = Rect::from_center_size(pos2(r.right() - 12. - wide / 2., face.center().y), vec2(wide, dials::ARC.y));
    if let Some(x) = rings {
        dials::rings(ui, &p, t, on_dial, &x.at, x.need, hue, self::hue(t, How::Fails));
    } else if let Some(b) = &row.bar {
        let has = widgets::tween(ui.ctx(), id.with("has"), b.has as f32, 0.5, widgets::ease) as f64;
        let lim = row.words.trim_start_matches("At least ").trim_start_matches("At most ");
        let others: Vec<(f32, Color32)> = all.iter().enumerate().filter(|(i, _)| *i != on).filter_map(|(_, r)| Some((share(r)?, if told(figure(r)) { self::hue(t, figure(r)) } else { t.muted }))).collect();
        dials::arc(ui, &p, t, on_dial, shares(row, has), hue, lim, &others);
    }
    let end = on_dial.left() - 10.;
    let mut out = None;
    if one {
        let left = r.left() + 13.;
        let room = end - left;
        let mark = if how == How::Plain { 0. } else { 19. };
        let name = widgets::put(&p, pos2(left, r.top() + 17.), Align2::LEFT_CENTER, widgets::galley_elide(ui, &row.name, sans(13., 600), t.text, room - mark));
        let mut x = name.right();
        if mark > 0. {
            icons::paint(&p, icon(how), pos2(x + 12., r.top() + 17.), 13., said(t, how));
            x += mark;
        }
        if !row.more.is_empty() && how != How::Untested && end - x > 30. {
            widgets::put(&p, pos2(x + 7., r.top() + 17.), Align2::LEFT_CENTER, widgets::galley_elide(ui, &row.more, sans(12.5, 450), t.text2, end - x - 7.));
        }
        // As large as there is room for.
        let size = (27. * (room / widgets::text_width(ui, &row.value, sans(27., 580)).max(1.)).min(1.)).max(14.);
        let value = widgets::counted(ui.ctx(), id.with("value"), &row.value);
        widgets::put(&p, pos2(left, r.top() + 42.), Align2::LEFT_CENTER, widgets::galley_elide(ui, &value, sans(size, 580), ink(row), room));
        widgets::put(&p, pos2(left, r.top() + 65.), Align2::LEFT_CENTER, widgets::galley_elide(ui, &row.words, sans(12., 450), t.text2, room));
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, format!("{}, {}: {}. {}", row.name, row.more, row.value, row.words)));
    } else {
        let top = face.center().y - LINE * all.len() as f32 / 2.;
        // (Their marks are in a column, however wide the figures.)
        let most = 0.45 * (end - r.left() - 6.);
        let widest = all.iter().map(|r| widgets::text_width(ui, &r.value, sans(13., 620))).fold(0., f32::max).min(most);
        for (i, row) in all.iter().enumerate() {
            let line = Rect::from_min_max(pos2(r.left() + 6., top + LINE * i as f32), pos2(end, top + LINE * (i + 1) as f32));
            let resp = ui.interact(line, id.with(i), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
            let lit = widgets::hover_css(ui, &resp);
            let k = widgets::anim(ui, resp.id.with("on"), i == on, 0.2);
            p.rect_filled(line.shrink2(vec2(0., 1.)), 8., alpha(t.bg3, k.max(0.5 * lit)));
            let (x, y) = (line.left() + 8., line.center().y);
            let v = widgets::put(&p, pos2(line.right() - 8., y), Align2::RIGHT_CENTER, widgets::galley_elide(ui, &row.value, sans(13., 620), ink(row), most));
            let mut to = v.left() - 6.;
            if told(figure(row)) {
                to = line.right() - 8. - widest - 6.;
                icons::paint(&p, icon(figure(row)), pos2(to - 6., y), 12., ink(row));
                to -= 18.;
            }
            let name = widgets::put(&p, pos2(x, y), Align2::LEFT_CENTER, widgets::galley_elide(ui, &row.name, sans(13., if i == on { 600 } else { 500 }), t.text, to - x));
            if !row.more.is_empty() && row.how != How::Untested && to - name.right() > 34. {
                widgets::put(&p, pos2(name.right() + 6., y), Align2::LEFT_CENTER, widgets::galley_elide(ui, &row.more, sans(12., 450), t.muted, to - name.right() - 6.));
            }
            resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, i == on, format!("{}, {}: {}", row.name, row.more, row.value)));
            if resp.clicked() {
                out = Some(row.pick);
            }
            resp.on_hover_text([row.name.as_str(), &row.more, &row.words].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join(", "));
        }
    }
    if says {
        let ink = said(t, if row.says == tested::NEARLY { How::Close } else if row.how == How::ToFix { row.how } else { How::Fails });
        widgets::put(&p, pos2(r.left() + 13., r.bottom() - 16.), Align2::LEFT_CENTER, widgets::galley_elide(ui, &row.says, sans(12., 600), ink, r.width() - 26.));
    }
    out
}

/// The speeds something rings at, and the one it is held to: whether it must be under that.
pub(super) struct Rings {
    pub at: Vec<f64>,
    pub need: Option<(f64, bool)>,
}

fn fill(t: &Theme, how: How) -> Color32 {
    if how == How::Plain { mix(t.muted, 0.7, t.bg3) } else { hue(t, how) }
}

fn gauge_in(p: &egui::Painter, t: &Theme, r: Rect, b: &Bar, fill: Color32, share: f32) {
    p.rect_filled(r, r.height() / 2., t.bg3);
    p.rect_filled(r.with_max_x(r.left() + r.width() * share), r.height() / 2., fill);
    if let Some(need) = b.need {
        let x = r.left() + r.width() * (need / b.scale.max(1e-12)).clamp(0., 1.) as f32;
        p.rect_filled(Rect::from_center_size(pos2(x.min(r.right() - 1.), r.center().y), vec2(2., r.height() + 6.)), 1., t.text);
    }
}

// ---------------------------------------------------------------- the list

pub(super) fn list(ui: &mut Ui, t: &Theme, sim: &mut Sim, frame: &Frame<'_>, actions: &mut Actions) {
    // Without a material there is nothing to weigh or load: ask for it, before the answers.
    let bare: Vec<_> = frame.build.parts.iter().filter(|p| p.ours && p.of.is_none()).map(|p| p.name).collect();
    if let Some(first) = bare.first() {
        let of = if bare.len() == 1 { runs::pretty(first) } else { format!("{} parts", bare.len()) };
        if ask_row(ui, t, (icons::BOX, t.warn, t.warn_bg), &format!("{of}: no material"), "Ask the agent to choose one") {
            let names: Vec<String> = bare.iter().map(|n| format!("`{n}`")).collect();
            actions.ask = Some(format!("Choose a material for {}, and how each is made. Ask me if it depends on how I will use it.", names.join(", ")));
        }
    }
    let mut open = None;
    for (name, groups) in SECTIONS {
        let some: Vec<&Found> = groups.iter().filter_map(|g| frame.found.iter().find(|f| f.group == *g)).collect();
        if some.is_empty() {
            continue;
        }
        caption(ui, t, name, None);
        for f in some {
            if entry(ui, t, f, frame.solving) {
                open = Some(f.page());
            }
        }
    }
    ui.add_space(6.);
    if let Some(page) = open {
        sim.go(page, widgets::now(ui));
    }
}

/// The word for a check that was not made.
pub(super) fn untested(f: &Found) -> &'static str {
    if f.lacks.is_empty() { "Not tested" } else { "Not applicable" }
}

/// A simulation's icon on its tile.
fn badge(p: &egui::Painter, t: &Theme, icon: &'static str, center: Pos2, lit: f32, color: Color32) {
    tile(p, t, center, lit);
    icons::paint(p, icon, center, 15., lerp_color(color, t.text, 0.6 * lit));
}

fn tile(p: &egui::Painter, t: &Theme, center: Pos2, lit: f32) {
    p.rect_filled(Rect::from_center_size(center, vec2(31., 31.)), 9., lerp_color(t.bg2, t.bg3, lit));
}

/// The same in the chat, for one that is solved.
pub(crate) fn still_badge(p: &egui::Painter, t: &Theme, g: Group, center: Pos2, lit: f32) {
    badge(p, t, g.icon(), center, lit, t.text);
}

/// One check: how many of its parts passed and failed, and the one thing to know. One that was not
/// tested, or cannot be, is only its name.
fn entry(ui: &mut Ui, t: &Theme, f: &Found, solving: bool) -> bool {
    let counts = if f.untested { vec![] } else { counts(f, solving) };
    let measured = match f.parts.len() {
        _ if f.untested || !counts.is_empty() => None,
        n if n > 1 => Some(format!("{n} parts measured")),
        _ => None,
    };
    let line = if f.note.is_empty() || !counts.is_empty() { &f.line } else { &f.note };
    // What there is to know goes beside its name and counts, on one line or two, where it has room.
    let wide = ui.available_width() - 39. - 20.;
    let long = |words: &str, font| widgets::text_width(ui, words, font);
    let left = if counts.is_empty() { measured.as_ref().map_or(0., |m| long(m, sans(13., 500))) } else { counts.iter().map(|c| long(&c.0, sans(13., 600)) + 10.).sum::<f32>() - 10. };
    let room = wide - left.max(long(f.group.name(), sans(13., 600))) - 14.;
    let beside = (!f.untested && left > 0. && !line.is_empty()).then(|| {
        let mut job = egui::text::LayoutJob::default();
        job.append(line, 0., egui::TextFormat { font_id: sans(12.5, 400), color: t.text2, line_height: Some(18.), ..Default::default() });
        job.halign = egui::Align::RIGHT;
        job.wrap = egui::text::TextWrapping { max_width: room.max(1.), max_rows: 2, break_anywhere: false, overflow_character: Some('…') };
        ui.fonts_mut(|f| f.layout_job(job))
    }).filter(|g| room > 90. && !g.elided);
    let third = beside.is_none() && !line.is_empty() || left == 0.;
    let tall = if f.untested { 47. } else { 18. + if third { 18. } else { 0. } + if left == 0. { 0. } else { 18. } + if counts.is_empty() { 0. } else { 12. } + 19. };
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), tall), Sense::click());
    let lit = widgets::hover_css(ui, &resp);
    let press = widgets::anim(ui, resp.id.with("press"), resp.is_pointer_button_down_on(), 0.16);
    ui.painter().rect_filled(r.expand2(vec2(6., 0.)), 12., alpha(t.bg2, 0.6 * lit));
    let x = r.left() + 39.;
    let right = r.right() - 20.;
    let cut = !f.untested && beside.is_none() && widgets::text_width(ui, line, sans(12.5, 400)) > right - x;
    widgets::scaled(ui, r.center(), 1. - 0.012 * press, |ui| {
        let p = ui.painter();
        let mid = if f.untested { r.center().y } else { r.top() + 9. + 15.5 };
        badge(p, t, f.group.icon(), pos2(r.left() + 15.5, mid), lit, if f.untested { t.muted } else { t.text2 });
        icons::paint(p, icons::CHEVRON_RIGHT, pos2(r.right() - 6. + 2. * lit, mid), 13., lerp_color(t.muted, t.text, lit));
        if f.untested {
            let word = widgets::put(p, pos2(right, mid), Align2::RIGHT_CENTER, widgets::galley(ui, untested(f), sans(12.5, 400), t.muted));
            widgets::put(p, pos2(x, mid), Align2::LEFT_CENTER, widgets::galley_elide(ui, f.group.name(), sans(13., 500), t.text2, word.left() - x - 8.));
            return;
        }
        let mut y = r.top() + 9. + 9.;
        widgets::put(p, pos2(x, y), Align2::LEFT_CENTER, widgets::galley_elide(ui, f.group.name(), sans(13., 600), t.text, right - x));
        y += 18.;
        if !counts.is_empty() {
            let mut at = x;
            for (word, how) in &counts {
                at = widgets::put(p, pos2(at, y), Align2::LEFT_CENTER, widgets::galley(ui, word, sans(13., 600), said(t, *how))).right() + 10.;
            }
            y += 18.;
        } else if let Some(m) = &measured {
            widgets::put(p, pos2(x, y), Align2::LEFT_CENTER, widgets::galley(ui, m, sans(13., 500), t.text2));
            y += 18.;
        }
        if let Some(g) = beside {
            // (Its last line is level with the counts.)
            p.galley(pos2(right, y - 9. - g.size().y), g, t.text2);
        }
        if third {
            widgets::put(p, pos2(x, y), Align2::LEFT_CENTER, widgets::galley_elide(ui, line, sans(12.5, 400), t.text2, right - x));
        } else {
            y -= 18.;
        }
        if !counts.is_empty() {
            strip(p, t, Rect::from_min_size(pos2(x, y + 9. + 5.), vec2(right - x, 5.)), &f.counts());
        }
    });
    let how = if f.untested { untested(f).into() } else { counts.iter().map(|c| c.0.as_str()).collect::<Vec<_>>().join(", ") };
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{}: {how}", f.group.name())));
    let clicked = resp.clicked();
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    if cut {
        resp.on_hover_text(line);
    }
    clicked
}

// ---------------------------------------------------------------- a check's parts

/// The parts a check's page shows at once: every one there is something to say about, and enough of
/// the rest to fill it.
fn shown(parts: &[Tested], all: bool) -> &[Tested] {
    let must = parts.iter().filter(|p| p.how < How::Passes).count();
    let most = must.next_multiple_of(2).max(6);
    if all || parts.len() <= most + 2 { parts } else { &parts[..most] }
}

pub(super) fn grid(ui: &mut Ui, t: &Theme, sim: &mut Sim, frame: &Frame<'_>, g: Group, actions: &mut Actions) {
    let Some(f) = frame.found.iter().find(|f| f.group == g) else { return };
    if f.untested {
        not_tested(ui, t, untested(f), &[f.lacks, g.about()]);
        if g == Group::Stability {
            forms::push_test(ui, t, sim, frame.build, actions);
            ui.add_space(18.);
        }
    } else {
        let words = counts(f, frame.solving);
        if words.is_empty() && g == Group::Size {
            ui.add_space(2.);
        } else if words.is_empty() {
            result(ui, t, if f.note.is_empty() { &f.line } else { &f.note }, How::Unsolved, false);
            ui.add_space(4.);
        } else {
            ui.add_space(3.);
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 5. + 7. + 18. + 12.), Sense::hover());
            strip(ui.painter(), t, r.with_max_y(r.top() + 5.), &f.counts());
            let words: Vec<_> = words.into_iter().map(|(s, how)| widgets::galley(ui, s, sans(13., 600), said(t, how))).collect();
            let gap = (r.width() - words.iter().map(|g| g.size().x).sum::<f32>()) / (words.len().max(2) - 1) as f32;
            let mut x = r.left();
            for g in words {
                x = widgets::put(ui.painter(), pos2(x, r.top() + 21.), Align2::LEFT_CENTER, g).right() + gap;
            }
        }
    }
    if g == Group::Size {
        measured(ui, t, sim, sim.page == Page::Group(g), &answers::measures(frame.build));
        if f.parts.len() > 1 {
            caption(ui, t, "Parts", None);
        }
    }
    let seen = shown(&f.parts, sim.all_shown);
    let mut near = None;
    for pair in seen.chunks(2) {
        if let Some(part) = pair_of(ui, t, sim, pair, frame.solving, &mut near) {
            sim.go(Page::Part(g, part), widgets::now(ui));
        }
        ui.add_space(9.);
    }
    if sim.page == Page::Group(g) {
        sim.near_part = near;
    }
    let more = f.parts.len() - seen.len();
    if more > 0 {
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 36.), Sense::hover());
        let held = f.parts[seen.len()..].iter().all(|p| p.how == How::Passes);
        if widgets::Pill::new(&format!("Show {more} more{}", if held { " that passed" } else { "" })).height(36.).show_in(ui, r).clicked() {
            sim.all_shown = true;
        }
        ui.add_space(9.);
    }
    ui.add_space(9.);
}

/// Weights and sizes in cards, as what is measured in Parts is. A size pointed at is drawn on the
/// model, and stays there once it is clicked. `live`: the page is not on its way out.
fn measured(ui: &mut Ui, t: &Theme, sim: &mut Sim, live: bool, all: &answers::Measures) {
    let id = ui.scope_id().with("measured");
    let now = widgets::now(ui);
    for row in all.iter().filter(|r| !r.is_empty()) {
        let (all, _) = ui.allocate_exact_size(vec2(ui.available_width(), figure::TALL), Sense::hover());
        let w = (all.width() - figure::GAP * (row.len() - 1) as f32) / row.len() as f32;
        let pad = if row.len() > 2 { 10. } else { 12. };
        // (As large as fits, and all of a row alike.)
        let widest = row.iter().map(|(_, v)| widgets::text_width(ui, v, sans(15., 600))).fold(1., f32::max);
        let size = (15. * ((w - 2. * pad) / widest).min(1.) * 2.).floor() / 2.;
        for (i, (name, text)) in row.iter().enumerate() {
            let r = Rect::from_min_size(all.min + vec2(i as f32 * (w + figure::GAP), 0.), vec2(w, figure::TALL));
            let way = answers::SIDES.iter().position(|s| s == name);
            let value = widgets::galley(ui, text, sans(size, 600), t.text);
            let card = Figure { name, icon: None, text, value, number: true, shows: way.is_some(), picked: way.is_some() && sim.sizes.picked == way, live, pad, fresh: 1. };
            let did = figure::figure(ui, t, r, id.with(*name), &card);
            if let Some(way) = way.filter(|_| live) {
                sim.sizes.did(ui.ctx(), way, did, now);
            }
        }
        ui.add_space(figure::GAP);
    }
}

/// Two parts side by side, as tall as the taller. The one clicked comes back.
fn pair_of(ui: &mut Ui, t: &Theme, sim: &Sim, pair: &[Tested], solving: bool, near: &mut Option<&'static str>) -> Option<&'static str> {
    const GAP: f32 = 9.;
    let w = (ui.available_width() - GAP) / 2.;
    let pic = (w / 1.5).round();
    let words: Vec<_> = pair.iter().map(|p| (!p.words.is_empty() && p.how != How::Unsolved).then(|| widgets::galley_lh(ui, &p.words, sans(12., 400), t.text2, w - 20., 16., 3))).collect();
    let values: Vec<_> = pair
        .iter()
        .map(|p| {
            let value = if p.how == How::Unsolved && solving { "Solving…" } else { &p.value };
            (!value.is_empty()).then(|| widgets::galley_lh(ui, value, sans(13., 600), said(t, p.how), w - 20., 18., 2))
        })
        .collect();
    let tall = pair.iter().zip(&words).zip(&values).map(|((p, g), v)| 8. + 18. + v.as_ref().map_or(0., |v| v.size().y) + if p.bar.is_some() { 14. } else { 0. } + g.as_ref().map_or(0., |g| g.size().y) + 10.).fold(0., f32::max);
    let (all, _) = ui.allocate_exact_size(vec2(ui.available_width(), pic + tall), Sense::hover());
    let mut out = None;
    for (i, ((p, words), value)) in pair.iter().zip(words).zip(values).enumerate() {
        let r = Rect::from_min_size(all.min + vec2(i as f32 * (w + GAP), 0.), vec2(w, all.height()));
        let resp = ui.interact(r, ui.scope_id().with(("part", p.part)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        let lit = widgets::hover_css(ui, &resp);
        let press = widgets::anim(ui, resp.id.with("press"), resp.is_pointer_button_down_on(), 0.16);
        if resp.hovered() && !p.part.is_empty() {
            *near = Some(p.part);
        }
        let late = p.how == How::Unsolved;
        widgets::scaled(ui, r.center(), 1. - 0.012 * press, |ui| {
            let q = ui.painter();
            q.rect_filled(r, 14., t.surface);
            let top = r.with_max_y(r.top() + pic);
            // (As the view behind a model is, whatever came of it: the mark says that.)
            q.rect_filled(top, CornerRadius { nw: 14, ne: 14, sw: 0, se: 0 }, t.viewer);
            if let Some((tex, size)) = sim.shots.of_part(p.part) {
                let whole = Rect::from_min_max(pos2(0., 0.), pos2(1., 1.));
                q.image(tex, viewer::thumb_rect(size, top.shrink(11.)), whole, Color32::WHITE.gamma_multiply(if late { 0.35 } else { 1. }));
            }
            q.rect_stroke(r, 14., Stroke::new(1., lerp_color(t.line, mix(t.muted, 0.6, t.line2), lit)), StrokeKind::Inside);
            if p.how != How::Plain {
                let c = top.right_top() + vec2(-17., 17.);
                q.circle_filled(c, 10., t.surface);
                if late && solving {
                    widgets::spinner(ui, c, 14., t.text2);
                } else {
                    icons::paint(q, icon(p.how), c, 16., said(t, p.how));
                }
            }
            let x = r.left() + 10.;
            let mut y = top.bottom() + 8.;
            widgets::put(q, pos2(x, y + 9.), Align2::LEFT_CENTER, widgets::galley_elide(ui, &p.name(), sans(13., 600), t.text, w - 20.));
            y += 18.;
            if let Some(v) = value {
                y = widgets::put(q, pos2(x, y), Align2::LEFT_TOP, v).bottom();
            }
            if let Some(b) = &p.bar {
                gauge(q, t, Rect::from_min_size(pos2(x, y + 5.), vec2(w - 20., 5.)), b, p.how, 1.);
                y += 14.;
            }
            if let Some(g) = words {
                widgets::put(q, pos2(x, y), Align2::LEFT_TOP, g);
            }
        });
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{}: {}", p.name(), p.value)));
        if resp.clicked() {
            out = Some(p.part);
        }
    }
    out
}

// ---------------------------------------------------------------- one part

/// The answer in small type, under the name in the way back.
fn result(ui: &mut Ui, t: &Theme, text: &str, how: How, busy: bool) {
    let left = IN + if busy { 20. } else { 0. };
    let g = widgets::galley_lh(ui, text, sans(13., 600), said(t, how), ui.available_width() - left, 18., 3);
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), g.size().y + 6.), Sense::hover());
    if busy {
        widgets::spinner(ui, r.min + vec2(IN + 6., 9.), 13., t.text2);
    }
    widgets::put(ui.painter(), r.min + vec2(left, 0.), Align2::LEFT_TOP, g);
}

/// What has not been tested: that it has not, and under it why, or what the check is for.
fn not_tested(ui: &mut Ui, t: &Theme, title: &str, words: &[&str]) {
    ui.add_space(6.);
    ui.add(egui::Label::new(RichText::new(title).font(sans(14., 600)).color(t.text)).wrap());
    for (i, w) in words.iter().filter(|w| !w.is_empty()).enumerate() {
        ui.add_space(if i == 0 { 4. } else { 8. });
        ui.add(egui::Label::new(RichText::new(*w).font(sans(13., 450)).color(t.text2)).wrap());
    }
    ui.add_space(18.);
}

pub(super) fn part(ui: &mut Ui, t: &Theme, sim: &mut Sim, frame: &Frame<'_>, g: Group, name: &'static str, actions: &mut Actions) {
    let b = frame.build;
    let found = frame.found.iter().find(|f| f.group == g).zip(frame.summary.get(g));
    let Some((a, p)) = found.and_then(|(f, a)| Some((a, f.part(name)?))) else { return };
    let a = &tested::of_part(b, frame.reads, a, name);
    // (Going out, it shows what it did.)
    let on = sim.page == Page::Part(g, name);
    let told = if on { sim.told() } else { None };
    let working = on && g.studied() && sim.source.is_some() && told.is_none() && sim.study.error.is_none();
    let bare = p.rows().next().is_none();
    if told.is_none() && !bare && p.rows().all(|r| r.how == How::Untested) {
        let mut why: Vec<String> = vec![];
        for r in p.rows() {
            let said = format!("{}.", r.words.trim_end_matches('.'));
            if !why.contains(&said) {
                why.push(said);
            }
        }
        return not_tested(ui, t, "Not tested", &why.iter().map(String::as_str).collect::<Vec<_>>());
    }
    match (&told, late(frame, sim.page).filter(|_| on)) {
        // (The button at the foot says so.)
        (_, Some(true)) => ui.add_space(2.),
        (_, Some(false)) => result(ui, t, "Not solved yet", How::Unsolved, false),
        // (Its page has all of that under its cards.)
        _ if matches!(g, Group::Vibration | Group::Heat | Group::HeatStress | Group::Fatigue | Group::Together | Group::Welds | Group::Flexing | Group::Spare | Group::Motion | Group::Size) => ui.add_space(2.),
        (Some(f), _) if bare => result(ui, t, &f.title, if f.bad { How::ToFix } else { How::Plain }, false),
        _ if bare && working => result(ui, t, "Working it out…", How::Unsolved, true),
        _ if bare => not_tested(ui, t, "Not tested", &[g.about()]),
        // (How it did its rows say, in their colours.)
        _ if p.says().is_empty() => ui.add_space(2.),
        _ => result(ui, t, p.says(), p.how, false),
    }
    if bare && working && !matches!(g, Group::Vibration | Group::HeatStress | Group::Together | Group::Welds | Group::Flexing | Group::Spare) {
        ui.add_space(4.);
        note(ui, t, g.about());
        ui.add_space(14.);
    }
    if g.studied() && a.checks.is_empty() {
        offered(ui, t, sim, b, g, name);
    }
    if g == Group::Vibration {
        vibration::page(ui, t, sim, frame, p, a, told.as_deref());
        ui.add_space(12.);
        return;
    }
    if g == Group::Heat {
        heat::page(ui, t, sim, frame, p, a);
        ui.add_space(12.);
        return;
    }
    if g == Group::HeatStress {
        hot::page(ui, t, sim, frame, p, a, told.as_ref());
        ui.add_space(12.);
        return;
    }
    if g == Group::Together {
        together::page(ui, t, sim, frame, p, a, told.as_ref());
        ui.add_space(12.);
        return;
    }
    if g == Group::Welds {
        welds::page(ui, t, sim, frame, p, a, told.as_ref());
        ui.add_space(12.);
        return;
    }
    if g == Group::Flexing {
        flexing::page(ui, t, sim, frame, p, a, told.as_ref());
        ui.add_space(12.);
        return;
    }
    if g == Group::Spare {
        spare::page(ui, t, sim, frame, p, a, told.as_ref());
        ui.add_space(12.);
        return;
    }
    if g == Group::Motion {
        motion::page(ui, t, sim, frame, p, a);
        ui.add_space(12.);
        return;
    }
    if g == Group::Stability {
        stability::page(ui, t, sim, frame, p, a);
        ui.add_space(12.);
        return;
    }
    if g == Group::Water {
        water::page(ui, t, sim, frame, p, a);
        ui.add_space(12.);
        return;
    }
    if g == Group::Fatigue {
        fatigue::page(ui, t, sim, frame, p, a);
        ui.add_space(12.);
        return;
    }
    let mut first = true;
    if g == Group::Size {
        // (One part alone is all of the design.)
        let several = b.parts.iter().filter(|p| !p.reference).count() > 1;
        measured(ui, t, sim, on, &b.part(name).filter(|_| several).map_or_else(|| answers::measures(b), |p| answers::measures_of(b, p)));
    }
    // (How far it bends is said of the load picked, under those.)
    let loaded = g == Group::Strength && p.blocks.iter().any(|b| b.title == tested::LOADS);
    for block in &p.blocks {
        if g == Group::Strength && block.title == tested::LOADS {
            strength::loads(ui, t, sim, frame, p, block, first, actions);
        } else if loaded {
            let rows: Vec<Row> = block.rows.iter().filter(|r| !matches!(r.pick, Pick::Check(i) if tested::said_by_load(&b.checks[i], frame.cases))).cloned().collect();
            if rows.is_empty() {
                continue;
            }
            let title = if rows.len() < block.rows.len() { "Deflection at a point".into() } else { block.title.clone() };
            self::block(ui, t, sim, frame, a, &Block { title, rows }, first);
        } else if g == Group::Size {
            // (What the cards do not say: how it does against its limits.)
            let rows: Vec<Row> = block.rows.iter().filter(|r| r.pick != Pick::None).cloned().collect();
            if rows.is_empty() {
                continue;
            }
            self::block(ui, t, sim, frame, a, &Block { title: block.title.clone(), rows }, first);
        } else {
            self::block(ui, t, sim, frame, a, block, first);
        }
        first = false;
    }
    if let Some(f) = &told {
        // What it read that no check has said.
        let new: Vec<Row> = f.stats.iter().map(|s| read(s, name)).filter(|s| !p.rows().any(|r| r.name == s.name || same(&r.value, &s.value))).collect();
        if !new.is_empty() {
            self::block(ui, t, sim, frame, a, &Block { title: String::new(), rows: new }, first);
        }
    }
    match g {
        Group::Making => {
            if let Some(Ok(flat)) = b.makings.iter().find(|m| m.part == name).and_then(|m| m.flat.as_ref()) {
                pattern(ui, t, flat);
                ui.add_space(14.);
            }
        }
        Group::Printability => {
            if let Some(p) = b.prints.iter().find(|p| p.part == name && !matches!(p.how, ploceus_eval::printing::How::Modelled)) {
                fact_under(ui, t, "Printed", &runs::pretty(answers::lies(p)));
            }
        }
        Group::Strength => strength::rest(ui, t, sim, frame, p),
        _ => {}
    }
    ui.add_space(12.);
}

/// Whether two readings come to the same, said in more figures or fewer.
fn same(a: &str, b: &str) -> bool {
    let split = |s: &str| {
        let end = s.find(|c: char| !(c.is_ascii_digit() || matches!(c, '.' | ',' | '-'))).unwrap_or(s.len());
        Some((s[..end].replace(',', "").parse::<f64>().ok()?, s[end..].trim().to_string()))
    };
    split(a).zip(split(b)).is_some_and(|(x, y)| x.1 == y.1 && (x.0 - y.0).abs() <= 0.02 * x.0.abs().max(y.0.abs()))
}

/// A reading of a page's own run as a row.
fn read(s: &Stat, part: &str) -> Row {
    let v = s.value as f64;
    let value = match s.unit.as_str() {
        _ if v.is_nan() => "–".into(),
        "×" => answers::times(v),
        "mm" => format!("{} mm", answers::bend(v)),
        unit => answers::shown(&(v, unit.into())),
    };
    // (That it is of this part the page says.)
    let words = if s.sub.eq_ignore_ascii_case(&format!("the {}", part.replace('_', " "))) { String::new() } else { s.sub.clone() };
    Row::plain(&s.label, value, if s.bad { How::Fails } else { How::Plain }).under(words)
}

/// A line that stands by itself under a rule: what it is, and its value.
pub(super) fn fact_under(ui: &mut Ui, t: &Theme, label: &str, value: &str) {
    ui.add_space(8.);
    rule(ui, t);
    ui.add_space(5.);
    fact(ui, t, None, label, value);
    ui.add_space(3.);
}

/// Rows under a heading.
pub(super) fn block(ui: &mut Ui, t: &Theme, sim: &mut Sim, frame: &Frame<'_>, a: &Answer, b: &Block, first: bool) {
    const SHOWN: usize = 8;
    if !b.title.is_empty() {
        caption(ui, t, &b.title, None);
    } else {
        ui.add_space(if first { 4. } else { 12. });
    }
    let some = if sim.all_shown || b.rows.len() <= SHOWN + 2 { &b.rows[..] } else { &b.rows[..SHOWN] };
    if matches!(b.title.as_str(), tested::TO_FIX | tested::SUGGESTION) {
        to_fix(ui, t, sim, frame.build, some);
    } else {
        rows(ui, t, sim, frame, a, some, &b.title);
    }
    let more = b.rows.len() - some.len();
    if more > 0 && link(ui, t, &format!("Show {more} more")) {
        sim.all_shown = true;
    }
}

/// Rows, each a figure against what it is held to. One that has something of its own to show in the
/// view goes there when it is clicked.
pub(super) fn rows(ui: &mut Ui, t: &Theme, sim: &mut Sim, frame: &Frame<'_>, a: &Answer, all: &[Row], salt: &str) {
    let runs = |i: usize| (a.group.studied() || a.group == Group::Heat) && frame.build.analysis.as_ref().is_some_and(|m| m.studied.iter().any(|s| s.check == frame.build.checks[i].text) || a.group == Group::Heat);
    let shown_heat = match &sim.source {
        Some(Source::Heat(case, ..)) => frame.build.analysis.as_ref().and_then(|m| m.heat.iter().position(|h| h.case == *case)),
        _ => None,
    };
    for (n, row) in all.iter().enumerate() {
        let placed = |i: usize| frame.reads[i].at.is_some() || frame.reads[i].load.is_some();
        let (live, on) = match row.pick {
            // (Loads are cards of their own.)
            Pick::None | Pick::Load(_) | Pick::Moves(_) => (false, false),
            Pick::Heat(k) => (true, shown_heat == Some(k) && all.len() > 1),
            Pick::Spot(i) => (i < sim.spots.len(), sim.fault.is_none() && sim.spot == i && i < sim.spots.len()),
            Pick::Fault(i) => (true, sim.fault.as_ref().is_some_and(|f| f.diag == i)),
            Pick::Check(i) => (runs(i) || placed(i), sim.selected == Some(i) || all.len() > 1 && sim.subject == Some(i)),
        };
        let focus = matches!(row.pick, Pick::Spot(_) | Pick::Fault(_)) && live;
        let (clicked, go) = meter(ui, t, row, (salt, n), live, on, focus);
        if !clicked && !go {
            continue;
        }
        match row.pick {
            Pick::None | Pick::Load(_) | Pick::Moves(_) => {}
            Pick::Heat(k) => (sim.warm, sim.subject, sim.course) = (Some(k), None, None),
            Pick::Spot(i) => show_spot(sim, i, go),
            Pick::Fault(i) => show_fault(sim, frame.build, i, go),
            Pick::Check(i) if runs(i) => (sim.subject, sim.course, sim.warm) = (Some(i), None, None),
            Pick::Check(i) => (sim.selected, sim.fault) = ((sim.selected != Some(i)).then_some(i), None),
        }
        ui.ctx().request_repaint();
    }
}

/// Marks a place in the view, and goes to it when `go`.
pub(super) fn show_spot(sim: &mut Sim, i: usize, go: bool) {
    sim.spot = i;
    (sim.selected, sim.fault) = (None, None);
    sim.at_peaks();
    sim.sample = None;
    sim.look = Some(go);
}

/// The same for the place of a warning. The readings keep theirs.
fn show_fault(sim: &mut Sim, b: &Build, i: usize, go: bool) {
    let Some(f) = faults::find(b, i) else { return };
    sim.fault = Some(f);
    sim.selected = None;
    sim.at_peaks();
    sim.sample = None;
    sim.look = Some(go);
}

/// What there is to fix, in a box as the readings are: each goes to its place, if it has one.
fn to_fix(ui: &mut Ui, t: &Theme, sim: &mut Sim, b: &Build, all: &[Row]) {
    // (A place that is not listed yet cannot be gone to.)
    let pick = |r: &Row| if matches!(r.pick, Pick::Spot(i) if i >= sim.spots.len()) { Pick::None } else { r.pick };
    let all: Vec<Row> = all.iter().map(|r| Row { pick: pick(r), more: String::new(), ..r.clone() }).collect();
    if let Some(n) = sim.wants_fault.take()
        && let Some(i) = all.iter().filter_map(|r| if let Pick::Fault(i) = r.pick { Some(i) } else { None }).nth(n)
    {
        show_fault(sim, b, i, true);
    }
    let lit = all.iter().position(|r| match (r.pick, &sim.fault) {
        (Pick::Fault(i), Some(f)) => f.diag == i,
        (Pick::Spot(i), None) => sim.selected.is_none() && sim.spot == i,
        _ => false,
    });
    if let Some((n, go)) = spot_list(ui, t, &all, "to-fix", lit) {
        match all[n].pick {
            Pick::Fault(i) => show_fault(sim, b, i, go),
            Pick::Spot(i) => show_spot(sim, i, go),
            _ => {}
        }
    }
}

/// A box as the loads' cards are, for what is listed under them.
pub(super) fn boxed(ui: &mut Ui, t: &Theme, tall: f32) -> Rect {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), tall), Sense::hover());
    ui.painter().rect_filled(r, 14., t.surface);
    ui.painter().rect_stroke(r, 14., Stroke::new(1., t.line), StrokeKind::Inside);
    r
}

/// How tall a place is in its list when its name takes one line.
pub(super) const PLACE: f32 = 52.;

/// Places on the part in one box, a line between them: each has its figure and its bar, and beside
/// both what goes to it in the view. `lit`: the one the view marks. The one clicked comes back, and
/// whether to go to it. Figures and bars run to those of another load.
pub(super) fn spot_list(ui: &mut Ui, t: &Theme, all: &[Row], salt: &str, lit: Option<usize>) -> Option<(usize, bool)> {
    spots(ui, t, all, salt, lit, false)
}

/// The same with no box of its own (`bare`), for where nothing is gone to: the chat's card.
pub(super) fn spots(ui: &mut Ui, t: &Theme, all: &[Row], salt: &str, lit: Option<usize>, bare: bool) -> Option<(usize, bool)> {
    const PAD: f32 = 12.;
    // (Nothing to go to leaves its room to the rest.)
    let go = if !bare && all.iter().any(|r| r.bar.is_some() || matches!(r.pick, Pick::Spot(_) | Pick::Fault(_))) { 28. } else { 0. };
    let wide = ui.available_width() - 2. * PAD - go;
    let texts: Vec<_> = all
        .iter()
        .enumerate()
        .map(|(n, row)| {
            let id = ui.scope_id().with(("place", salt, n));
            let ink = widgets::tween_color(ui.ctx(), id.with("ink"), said(t, row.how), 0.4, widgets::ease);
            // (What says another thing now fades over to it, and figures run to theirs.)
            let swap = |key: &str, text: &str| widgets::swapped(ui.ctx(), id.with(key), text);
            let (value, k) = swap("value", &row.value);
            let value = widgets::galley_elide(ui, &widgets::counted(ui.ctx(), id, &value), sans(13., 600), alpha(ink, k), wide * 0.6);
            // (The one picked says all there is to say of it.)
            let more = if lit == Some(n) && !row.says.is_empty() { &row.says } else { &row.words };
            let (more, k) = swap("words", more);
            let words = (!more.is_empty()).then(|| widgets::galley_lh(ui, &more, sans(12., 400), alpha(t.text2, k), wide, 16., 12));
            // (How much pushes there, beside its name.)
            let size = widgets::galley(ui, &row.more, sans(13., 500), t.text2);
            let beside = if row.more.is_empty() { 0. } else { size.size().x + 8. };
            let (name, k) = swap("name", &row.name);
            (widgets::galley_lh(ui, &name, sans(13., 500), alpha(t.text, k), wide - value.size().x - beside - 10., 18., 2), size, value, words)
        })
        .collect();
    let talls: Vec<f32> = all.iter().zip(&texts).map(|(row, x)| if row.bar.is_some() { PLACE } else { 38. } - 18. + x.0.size().y + x.3.as_ref().map_or(0., |g| g.size().y + 1.)).collect();
    let tall = widgets::tween(ui.ctx(), ui.scope_id().with(("places", salt)), talls.iter().sum(), 0.3, widgets::ease);
    let r = if bare { ui.allocate_exact_size(vec2(ui.available_width(), tall), Sense::hover()).0 } else { boxed(ui, t, tall) };
    let clip = ui.clip_rect();
    ui.set_clip_rect(clip.intersect(r));
    let mut out = None;
    let mut top = r.top();
    for (n, ((row, (name, size, value, words)), tall)) in all.iter().zip(texts).zip(talls).enumerate() {
        let live = matches!(row.pick, Pick::Spot(_) | Pick::Fault(_));
        let line = Rect::from_min_size(pos2(r.left(), top), vec2(r.width(), tall));
        let id = ui.scope_id().with(("place", salt, n));
        let sense = if live { Sense::click() } else { Sense::hover() };
        let cursor = if live { CursorIcon::PointingHand } else { CursorIcon::Default };
        let resp = ui.interact(line, id, sense).on_hover_cursor(cursor);
        let eye = Rect::from_center_size(pos2(r.right() - PAD - 7., line.center().y), vec2(26., 26.));
        let to = ui.interact(eye, id.with("go"), sense).on_hover_cursor(cursor);
        let (over, near) = if live { (widgets::hover_css(ui, &resp), widgets::hover_css(ui, &to)) } else { (0., 0.) };
        let k = widgets::anim(ui, id.with("on"), live && lit == Some(n), 0.2);
        let p = ui.painter();
        let (first, last) = (if n == 0 { 13 } else { 0 }, if n + 1 == all.len() { 13 } else { 0 });
        let inner = Rect::from_min_max(line.min + vec2(1., if first > 0 { 1. } else { 0. }), line.max - vec2(1., if last > 0 { 1. } else { 0. }));
        p.rect_filled(inner, CornerRadius { nw: first, ne: first, sw: last, se: last }, alpha(t.bg2, k.max(0.5 * over)));
        if n > 0 {
            widgets::hline(p, r.left() + 1., r.right() - 1., top, t.line);
        }
        let x = r.left() + PAD;
        widgets::put(p, pos2(x + wide, top + 19.), Align2::RIGHT_CENTER, value);
        let name = widgets::put(p, pos2(x, top + 10.), Align2::LEFT_TOP, name);
        widgets::put(p, pos2(name.right() + 8., top + 19.), Align2::LEFT_CENTER, size);
        let mut under = name.bottom();
        // (One without a limit has no bar: that goes as its box closes over it.)
        let barred = widgets::anim(ui, id.with("barred"), row.bar.is_some(), 0.3);
        let kept = id.with("kept-bar");
        if let Some(b) = row.bar {
            ui.data_mut(|d| d.insert_temp(kept, b));
        }
        if let Some(b) = &row.bar.or_else(|| ui.data(|d| d.get_temp(kept)).filter(|_| barred > 0.)) {
            let mut p = ui.painter().clone();
            p.multiply_opacity(barred);
            let run = |key: &str, v: f64| widgets::tween(ui.ctx(), id.with(key), (v / b.scale.max(1e-12)) as f32, 0.4, widgets::ease);
            let has = run("bar", b.has);
            let need = b.need.map(|n| run("need", n) as f64 * b.scale);
            let fill = widgets::tween_color(ui.ctx(), id.with("fill"), fill(t, row.how), 0.4, widgets::ease);
            gauge_in(&p, t, Rect::from_min_size(pos2(x, under + 8.), vec2(wide, 5.)), &Bar { need, ..*b }, fill, has.clamp(0.02, 1.));
            under += 14. * if row.bar.is_some() { 1. } else { barred };
        }
        let p = ui.painter();
        if let Some(g) = words {
            widgets::put(p, pos2(x, under + 1.), Align2::LEFT_TOP, g);
        }
        if live {
            p.rect_filled(eye, 8., alpha(t.bg3, near));
            icons::paint(p, icons::FOCUS, eye.center(), 14., lerp_color(t.muted, t.text, near.max(0.7 * k)));
            widgets::ring(p, &to, eye, 8., t.accent);
        }
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, live, format!("{}: {}", row.name, row.value)));
        if live {
            let go = to.on_hover_text("Go to it").clicked();
            if go || resp.clicked() {
                out = Some((n, go));
                ui.ctx().request_repaint();
            }
        }
        top += tall;
    }
    ui.set_clip_rect(clip);
    if !bare {
        ui.add_space(8.);
    }
    out
}

/// A part's loads to pick from, two in a row: the one outlined in ink is the one the view shows.
/// The one clicked comes back.
/// How a card's own figure is shown: one that holds is not green where something else about it does not.
fn figure(r: &Row) -> How {
    // (A figure past what it may be is itself what is wrong.)
    let over = r.how == How::ToFix && r.bar.is_some_and(|b| b.need.is_some_and(|n| if b.less { b.has > n } else { b.has < n }));
    if r.says.is_empty() || r.how == How::Fails || over { r.how } else { How::Plain }
}

pub(super) fn load_cards(ui: &mut Ui, t: &Theme, all: &[Row], picked: Option<Pick>) -> Option<Pick> {
    ring_cards(ui, t, all, picked, None)
}

/// The same, with the speeds it rings at.
pub(super) fn ring_cards(ui: &mut Ui, t: &Theme, all: &[Row], picked: Option<Pick>, rings: Option<&Rings>) -> Option<Pick> {
    const GAP: f32 = 9.;
    const PAD: f32 = 12.;
    let w = (ui.available_width() - GAP) / 2.;
    let wide = w - 2. * PAD;
    let mut out = None;
    ui.add_space(4.);
    if let Some(on) = all.iter().position(|r| Some(r.pick) == picked).or((all.len() == 1).then_some(0)).filter(|i| all[*i].bar.is_some() || all.len() > 1 && all.iter().any(|r| r.bar.is_some())) {
        let out = dial(ui, t, all, on, rings);
        ui.add_space(6.);
        return out;
    }
    for (n, pair) in all.chunks(2).enumerate() {
        if n > 0 {
            ui.add_space(GAP);
        }
        let texts: Vec<_> = pair
            .iter()
            .map(|r| {
                // (How much it is, beside its name.)
                let much = if r.how == How::Untested { "" } else { &r.more };
                let size = widgets::galley_elide(ui, much, sans(13., 500), t.text2, wide * 0.5);
                let name = widgets::galley_lh(ui, &r.name, sans(13., 500), t.text, wide - size.size().x - if much.is_empty() { 0. } else { 8. }, 18., 2);
                let value = widgets::galley_lh(ui, &r.value, sans(15., 600), said(t, figure(r)), wide, 19., 3);
                let words = (!r.words.is_empty()).then(|| widgets::galley_lh(ui, &r.words, sans(12., 400), t.text2, wide, 16., 3));
                // (Its margin may hold where it bends too far.)
                let too = (!r.says.is_empty()).then(|| widgets::galley_elide(ui, &r.says, sans(12., 600), said(t, if r.says == tested::NEARLY { How::Close } else if r.how == How::ToFix { r.how } else { How::Fails }), wide));
                (name, size, value, words, too)
            })
            .collect();
        // (Their bars line up, however long a name is.)
        let named = texts.iter().map(|x| x.0.size().y).fold(0., f32::max);
        let valued = texts.iter().map(|x| x.2.size().y).fold(0., f32::max).max(19.) + 3.;
        let under = |(r, x): (&Row, &(_, _, _, Option<std::sync::Arc<egui::Galley>>, Option<_>))| if r.bar.is_some() { 14. } else { 0. } + x.3.as_ref().map_or(0., |g| g.size().y + 1.) + if x.4.is_some() { 17. } else { 0. };
        let tall = 20. + named + valued + pair.iter().zip(&texts).map(under).fold(0., f32::max);
        let (line, _) = ui.allocate_exact_size(vec2(ui.available_width(), tall), Sense::hover());
        for (i, (row, (name, size, value, words, too))) in pair.iter().zip(texts).enumerate() {
            let load = match row.pick {
                Pick::Load(i) | Pick::Check(i) => (0, i),
                Pick::Heat(i) => (1, i),
                Pick::Moves(i) => (3, i.map_or(0, |i| i + 1)),
                // (Nothing of its own to show in the view.)
                _ => (2, 2 * n + i),
            };
            let live = load.0 != 2;
            let on_it = live && picked == Some(row.pick);
            let r = Rect::from_min_size(line.min + vec2(i as f32 * (w + GAP), 0.), vec2(w, tall));
            let resp = ui.interact(r, ui.scope_id().with(("load", load)), if live { Sense::click() } else { Sense::hover() });
            let resp = if live { resp.on_hover_cursor(CursorIcon::PointingHand) } else { resp };
            let lit = if live { widgets::hover_css(ui, &resp) } else { 0. };
            let on = widgets::anim(ui, resp.id.with("on"), on_it, 0.2);
            let q = ui.painter();
            q.rect_filled(r, 14., t.surface);
            q.rect_stroke(r, 14., Stroke::new(1. + 0.75 * on, lerp_color(lerp_color(t.line, mix(t.muted, 0.6, t.line2), lit), t.text, on)), StrokeKind::Inside);
            let x = r.left() + PAD;
            widgets::put(q, pos2(x, r.top() + 10.), Align2::LEFT_TOP, name);
            let short = size.size().x < wide * 0.49;
            widgets::put(q, pos2(r.right() - PAD, r.top() + 19.), Align2::RIGHT_CENTER, size);
            let mut y = r.top() + 10. + named;
            widgets::put(q, pos2(x, y + 1.5), Align2::LEFT_TOP, value);
            y += valued;
            if let Some(b) = &row.bar {
                let has = widgets::tween(ui.ctx(), resp.id.with("bar"), (b.has / b.scale.max(1e-12)) as f32, 0.4, widgets::ease) as f64 * b.scale;
                gauge(q, t, Rect::from_min_size(pos2(x, y + 5.), vec2(wide, 5.)), &Bar { has, ..*b }, figure(row), 1.);
                y += 14.;
            }
            if let Some(g) = words {
                y = widgets::put(q, pos2(x, y + 1.), Align2::LEFT_TOP, g).bottom();
            }
            if let Some(g) = too {
                widgets::put(q, pos2(x, y + 1.), Align2::LEFT_TOP, g);
            }
            resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, on_it, format!("{}, {}: {}", row.name, row.more, row.value)));
            if resp.clicked() {
                out = Some(row.pick);
            }
            if !short {
                resp.on_hover_text(&row.more);
            }
        }
    }
    ui.add_space(6.);
    out
}

/// One row. Whether it was clicked, and whether its place on the model was asked for.
fn meter(ui: &mut Ui, t: &Theme, row: &Row, salt: (&str, usize), live: bool, on: bool, focus: bool) -> (bool, bool) {
    let id = ui.scope_id().with(("row", salt));
    let w = ui.available_width();
    let ink = said(t, row.how);
    let value = widgets::galley_elide(ui, &row.value, sans(13., 600), ink, w * 0.62);
    // (What has no figure has its mark.)
    let flag = row.value.is_empty() && row.how != How::Plain;
    let end = if focus { 22. } else { 0. };
    let taken = value.size().x + end + if flag { 16. } else { 0. };
    let name = widgets::galley_lh(ui, &row.name, sans(13., 500), t.text, w - taken - 10., 18., 2);
    // The one picked says all there is to say of it.
    let more = if on && focus && !row.says.is_empty() { row.says.as_str() } else { row.words.as_str() };
    let words = (!more.is_empty()).then(|| widgets::galley_lh(ui, more, sans(12., 400), t.text2, w, 16., if on && focus { 12 } else { 3 }));
    let tall = 7. + name.size().y + if row.bar.is_some() { 14. } else { 0. } + words.as_ref().map_or(0., |g| g.size().y + 1.) + 7.;
    let (r, _) = ui.allocate_exact_size(vec2(w, tall), Sense::hover());
    let resp = ui.interact(r.expand2(vec2(6., 0.)), id, if live { Sense::click() } else { Sense::hover() });
    let lit = if live { widgets::hover_css(ui, &resp) } else { 0. };
    let k = widgets::anim(ui, id.with("on"), on && live, 0.2);
    ui.painter().rect_filled(r.expand2(vec2(6., 0.)), 10., alpha(t.bg2, k.max(0.5 * lit)));
    let mid = r.top() + 16.;
    let mut go = false;
    if focus {
        let eye = Rect::from_center_size(pos2(r.right() - 7., mid), vec2(24., 24.));
        let resp = ui.interact(eye, id.with("go"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        let near = widgets::hover_css(ui, &resp);
        ui.painter().rect_filled(eye, 8., alpha(t.bg3, near));
        icons::paint(ui.painter(), icons::FOCUS, eye.center(), 14., lerp_color(t.muted, t.text, near.max(0.7 * k)));
        widgets::ring(ui.painter(), &resp, eye, 8., t.accent);
        go = resp.on_hover_text("Go to it").clicked();
    }
    let p = ui.painter();
    if flag {
        icons::paint(p, icon(row.how), pos2(r.right() - end - 7., mid), 14., ink);
    }
    widgets::put(p, pos2(r.right() - end, mid), Align2::RIGHT_CENTER, value);
    let mut y = widgets::put(p, r.min + vec2(0., 7.), Align2::LEFT_TOP, name).bottom();
    if let Some(b) = &row.bar {
        let has = widgets::tween(ui.ctx(), id.with("bar"), (b.has / b.scale.max(1e-12)) as f32, 0.4, widgets::ease) as f64 * b.scale;
        gauge(p, t, Rect::from_min_size(pos2(r.left(), y + 5.), vec2(w, 5.)), &Bar { has, ..*b }, row.how, 1.);
        y += 14.;
    }
    if let Some(g) = words {
        widgets::put(p, pos2(r.left(), y + 1.), Align2::LEFT_TOP, g);
    }
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, live, format!("{}: {}", row.name, row.value)));
    let clicked = live && resp.clicked();
    let resp = if live { resp.on_hover_cursor(CursorIcon::PointingHand) } else { resp };
    if !row.more.is_empty() {
        resp.on_hover_text(&row.more);
    }
    (clicked, go)
}

// ---------------------------------------------------------------- pictures

/// The pictures on a check's page: each part in its own colour, and where strength is what was
/// tested, in the colours of the load it does worst in once those are solved.
#[derive(Default)]
pub(super) struct Shots {
    kind: Option<ModelKind>,
    own: HashMap<&'static str, (Target, egui::Vec2)>,
    stress: HashMap<&'static str, (Target, egui::Vec2)>,
    /// The colours shown are the ones of a strength check.
    strong: bool,
    run: field::Study,
    solving: Option<&'static str>,
    /// Those that have no colours to show.
    without: HashSet<&'static str>,
}

/// How large they are made.
const SHOT: f32 = 140.;

impl Shots {
    /// A part is solved for its picture.
    pub fn busy(&self) -> bool {
        self.run.busy()
    }
    pub fn of(&self, kind: ModelKind) -> bool {
        self.kind == Some(kind)
    }
    pub fn clear(&mut self, rs: &egui_wgpu::RenderState) {
        let mut r = rs.renderer.write();
        for (_, (t, _)) in self.own.drain().chain(self.stress.drain()) {
            if let Some(id) = t.tex {
                r.free_texture(&id);
            }
        }
        drop(r);
        *self = Shots::default();
    }

    /// What was solved for a picture becomes one. True while that still goes on.
    fn solved(&mut self, renderer: &mut crate::viewer::Renderer, rs: &egui_wgpu::RenderState, ctx: &egui::Context, project: &crate::data::Project, b: &Build, archive: &mut runs::Archive) -> bool {
        let Some(name) = self.solving else { return false };
        self.run.poll(archive);
        if self.run.busy() {
            return true;
        }
        self.solving = None;
        match (self.run.result.take(), b.part(name)) {
            (Some(mut field), Some(part)) => {
                if let Some(a) = self.run.current.as_ref().and_then(|r| answers::strength_of(b, name, &r.case)) {
                    field.judge(part, a);
                }
                let colours = field.surface(&rs.device, field::Metric::Stress);
                let points: Vec<Vec3> = part.tris.iter().flatten().copied().collect();
                let o = RenderOpts { field: Some((colours, 0.)), hidden: b.parts.iter().map(|p| p.name).collect(), edges: false, ..Default::default() };
                let new = renderer.thumbnail_from(rs, project.model, project.theme, &points, Camera::iso(), SHOT, ctx.pixels_per_point().max(1.), 0.3, o);
                self.stress.insert(name, new);
            }
            _ => drop(self.without.insert(name)),
        }
        ctx.request_repaint();
        false
    }
    fn of_part(&self, part: &str) -> Option<(egui::TextureId, egui::Vec2)> {
        let (t, size) = self.stress.get(part).filter(|_| self.strong).or_else(|| self.own.get(part))?;
        Some((t.tex?, *size))
    }
}

/// Make the pictures a check's page is to show, a few each frame.
#[allow(clippy::too_many_arguments)]
pub(super) fn picture(app: &mut App, ui: &Ui, sim: &mut Sim, project: &crate::data::Project, b: &std::sync::Arc<Build>, f: &Found, held: &[answers::Case], building: bool) {
    const AT_ONCE: usize = 4;
    let (Some(renderer), Some(rs)) = (app.renderer.as_mut(), app.rs.clone()) else { return };
    let (kind, theme, ppp) = (project.model, project.theme, ui.ctx().pixels_per_point().max(1.));
    if !sim.shots.of(kind) {
        sim.shots.clear(&rs);
        sim.shots.kind = Some(kind);
    }
    let Sim { shots, archive, all_shown, study, .. } = sim;
    let parts = shown(&f.parts, *all_shown);
    let missing: Vec<_> = parts.iter().map(|p| p.part).filter(|p| !shots.own.contains_key(p)).collect();
    for &part in missing.iter().take(AT_ONCE) {
        let new = renderer.thumbnail_of(&rs, kind, theme, SHOT, ppp, Some(part).filter(|p| !p.is_empty()).as_slice());
        shots.own.insert(part, new);
    }
    if missing.len() > AT_ONCE {
        ui.ctx().request_repaint();
    }
    shots.strong = f.group == Group::Strength;
    if !shots.strong {
        return;
    }
    if shots.solved(renderer, &rs, ui.ctx(), project, b, archive) {
        return;
    }
    // (What is asked for elsewhere goes first.)
    let Some(model) = b.analysis.as_ref().filter(|_| !building && !study.busy()) else { return };
    let next = parts.iter().filter(|p| !shots.stress.contains_key(p.part) && !shots.without.contains(p.part));
    for p in next {
        let Some(c) = p.rows().find_map(|r| if let Pick::Load(i) = r.pick { held.get(i) } else { None }) else { continue };
        shots.run = Default::default();
        match archive.latest(&c.part, &c.case) {
            Some(run) => shots.run.restore(run.clone(), archive, ui.ctx().clone()),
            None => shots.run.start(model.clone(), c.part.clone(), c.case.clone(), archive, ui.ctx().clone()),
        }
        shots.solving = Some(p.part);
        return;
    }
}

/// Whether the page is about what was not solved yet: whether it is being solved.
pub(super) fn late(frame: &Frame<'_>, page: Page) -> Option<bool> {
    let g = page.group().filter(|_| frame.valid)?;
    let f = frame.found.iter().find(|f| f.group == g)?;
    let how = match page.part() {
        Some(p) => f.part(p)?.how,
        None => f.how(),
    };
    (how == How::Unsolved).then_some(frame.solving)
}

/// How a page's check did, for its button.
pub(super) fn wrong(frame: &Frame<'_>, page: Page) -> bool {
    let Some(f) = page.group().and_then(|g| frame.found.iter().find(|f| f.group == g)) else { return false };
    page.part().map_or_else(|| Some(f.how()), |p| f.part(p).map(|p| p.how)).is_some_and(How::trouble)
}

/// What is wrong with a part, for the agent: "Landing: 1.3×, at least 1.5×".
pub(super) fn wrongs(p: &Tested) -> String {
    let all: Vec<String> = p
        .rows()
        .filter(|r| r.how.trouble())
        .take(6)
        .map(|r| [format!("{}{}{}", r.name, if r.value.is_empty() { "" } else { ": " }, r.value), answers::lower(&r.words)].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(", "))
        .collect();
    all.join("; ")
}
