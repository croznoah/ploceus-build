//! Setup: a card for each way of making and what is bought, and a page for each with its parts.

use egui::{Align2, CornerRadius, CursorIcon, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};

use super::plan::{Group, Lot, Way};
use super::{Ask, AssembleState, CARD, CARD_HEAD, CardHead, Cx, EDGE, GAP, Press, beds, dialog, files, narrow, parts_word, pressable, row, rule, said, sections, side_card};
use crate::hardware::detail::Detail;
use crate::icons;
use crate::theme::sans;
use crate::widgets::{self, cr, galley, galley_elide, lerp_color, put};

/// What a thing to buy is ticked off by.
pub fn tick(l: &Lot) -> String {
    format!("{} {}", l.name, l.material)
}

pub fn show(ui: &mut Ui, cx: &mut Cx, st: &mut AssembleState, ws: Rect, details: Option<&mut Detail>, asks: &mut Vec<Ask>) {
    if st.group.is_some_and(|g| cx.s.plan.group(g).is_none()) {
        st.group = None;
    }
    // Under the switch, and beside the card, or under it folded when there is no room.
    let (under, w) = if narrow(ws) { (CARD_HEAD + GAP, ws.width() - 2.0 * EDGE) } else { (0.0, ws.width() - CARD - 3.0 * EDGE - GAP) };
    let switch = if cx.s.plan.guided() || st.group.is_some() || under > 0.0 { 38.0 + GAP } else { 0.0 };
    let area = Rect::from_min_max(pos2(ws.left() + EDGE, ws.top() + EDGE + switch + under), pos2(ws.left() + EDGE + w, ws.bottom()));
    match st.group {
        None => {
            groups(ui, cx, area, asks);
            plan_card(ui, cx, st, ws, asks);
        }
        Some(Way::Printed) => beds::show(ui, cx, st, ws, area, asks),
        Some(g) => {
            let group = cx.s.plan.group(g).expect("checked above");
            lots(ui, cx, group, area, details, asks);
            if g == Way::Hardware { checklist(ui, cx, st, ws, group, asks) } else { group_card(ui, cx, st, ws, group, asks) }
        }
    }
}

/// Cards in columns, scrolled when there are more than fit: how many, each `h` tall.
fn grid(ui: &mut Ui, area: Rect, key: &str, n: usize, h: f32, mut each: impl FnMut(&mut Ui, usize, Rect)) {
    let cols = if area.width() >= 440.0 && n > 1 { 2 } else { 1 };
    // (Room for the shadows of the cards at the edge.)
    let clip = area.expand2(vec2(EDGE * 0.75, 0.0));
    let mut c = widgets::child(ui, clip, ("grid", key));
    c.style_mut().spacing.scroll.bar_outer_margin = 0.0;
    egui::ScrollArea::vertical().id_salt(("grid", key)).auto_shrink([false, false]).show(&mut c, |ui| {
        let w = (area.width() - GAP * (cols - 1) as f32) / cols as f32;
        let rows = n.div_ceil(cols);
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), rows as f32 * (h + GAP) + EDGE - GAP + 2.0), Sense::hover());
        for i in 0..n {
            let at = pos2(area.left() + (i % cols) as f32 * (w + GAP), r.top() + 2.0 + (i / cols) as f32 * (h + GAP));
            let card = Rect::from_min_size(at, vec2(w, h));
            if ui.is_rect_visible(card) {
                each(ui, i, card);
            }
        }
    });
}

/// The face of a card that can be pressed, and what is on it.
fn card(ui: &mut Ui, cx: &mut Cx, r: Rect, name: &str, salt: &'static str, on: impl FnOnce(&mut Ui, &mut Cx)) -> bool {
    let t = cx.t.clone();
    let id = ui.scope_id().with(("assembly-card", salt));
    let resp = ui.interact(r, id, Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
    let hv = widgets::anim(ui, id.with("hover"), resp.hovered(), 0.22);
    let down = widgets::anim(ui, id.with("press"), resp.is_pointer_button_down_on(), 0.16);
    widgets::scaled(ui, r.center(), 1.0 + 0.008 * hv - 0.02 * down, |ui| {
        let p = ui.painter().clone();
        widgets::shadows(&p, r, cr(16.0), &t.shadow_sm());
        p.rect(r, CornerRadius::same(16), t.surface, Stroke::new(1.0, lerp_color(t.line, t.line2, hv)), StrokeKind::Inside);
        icons::paint(&p, icons::CHEVRON_RIGHT, pos2(r.right() - 23.0, r.bottom() - 22.0), 15.0, lerp_color(t.muted, t.text, hv));
        on(ui, cx);
    });
    resp.clicked()
}

/// The words along a card's top and bottom.
fn words(ui: &mut Ui, cx: &Cx, r: Rect, x: f32, name: &str, count: &str, below: &str) {
    let t = &cx.t;
    let n = put(ui.painter(), pos2(r.right() - 16.0, r.top() + 23.0), Align2::RIGHT_CENTER, galley(ui, count, sans(12.5, 500), t.muted));
    put(ui.painter(), pos2(x, r.top() + 23.0), Align2::LEFT_CENTER, galley_elide(ui, name, sans(14.5, 620), t.text, n.left() - x - 10.0));
    put(ui.painter(), pos2(r.left() + 16.0, r.bottom() - 22.0), Align2::LEFT_CENTER, galley_elide(ui, below, sans(12.5, 500), t.text2, r.width() - 60.0));
}

fn groups(ui: &mut Ui, cx: &mut Cx, area: Rect, asks: &mut Vec<Ask>) {
    let s = cx.s;
    grid(ui, area, "groups", s.plan.groups.len(), 172.0, |ui, i, r| {
        let g = &s.plan.groups[i];
        let hit = card(ui, cx, r, g.way.title(), g.way.title(), |ui, cx| {
            icons::paint(ui.painter(), g.way.icon(), pos2(r.left() + 25.0, r.top() + 23.0), 17.0, cx.t.text2);
            words(ui, cx, r, r.left() + 42.0, g.way.title(), &parts_word(g.count()), &g.stocks().join(" · "));
            let mid = Rect::from_min_max(pos2(r.left() + 20.0, r.top() + 42.0), pos2(r.right() - 20.0, r.bottom() - 40.0));
            let one = cx.one_of(g.way);
            // The largest by itself, and two more beside it.
            let some = first_three(g);
            let c = mid.center();
            let big = |x: f32| Rect::from_center_size(pos2(x, c.y), vec2((mid.width() * 0.44).min(130.0), mid.height()));
            match some[..] {
                [] => {}
                [a] => cx.picture(ui, a, big(c.x), true, one),
                [a, b] => {
                    cx.picture(ui, a, big(mid.left() + mid.width() * 0.25), true, one);
                    cx.picture(ui, b, big(mid.left() + mid.width() * 0.75), true, one);
                }
                [a, b, d, ..] => {
                    cx.picture(ui, a, big(mid.left() + mid.width() * 0.25), true, one);
                    let small = |x: f32, y: f32| Rect::from_center_size(pos2(mid.left() + mid.width() * x, y), vec2(mid.width() * 0.24, mid.height() * 0.62));
                    cx.picture(ui, b, small(0.66, c.y - mid.height() * 0.17), true, one);
                    cx.picture(ui, d, small(0.86, c.y + mid.height() * 0.17), true, one);
                }
            }
        });
        if hit {
            asks.push(Ask::Group(Some(g.way)));
        }
    });
}

/// Three of a group's lots to picture it by: the largest first, and of each kind before another
/// of one.
fn first_three(g: &Group) -> Vec<&Lot> {
    let mut v: Vec<&Lot> = g.lots.iter().collect();
    v.sort_by(|a, b| (b.size.length() as i32).cmp(&(a.size.length() as i32)));
    if g.way == Way::Hardware {
        v.sort_by_key(|l| match l.row.as_ref().map_or("", |r| r.kind.as_str()) {
            "screw" | "bolt" => 1,
            "nut" | "washer" => 2,
            _ => 0,
        });
        // (One of each, then the rest.)
        let mut seen = std::collections::HashSet::new();
        let (a, b): (Vec<&Lot>, Vec<&Lot>) = v.into_iter().partition(|l| seen.insert(l.row.as_ref().map(|r| r.kind.clone())));
        v = a.into_iter().chain(b).collect();
    }
    v.truncate(3);
    v
}

fn plan_card(ui: &mut Ui, cx: &mut Cx, st: &mut AssembleState, ws: Rect, asks: &mut Vec<Ask>) {
    let t = cx.t.clone();
    let plan = &cx.s.plan;
    let head = CardHead { icon: Some(icons::LAYERS), title: "Assembly plan", count: parts_word(plan.total()) };
    let mut to = None;
    let guided = plan.guided();
    let buttons = [("Export all", Some(icons::DOWNLOAD), None), ("Start guide", None, Some(icons::ARROW_RIGHT))];
    let pressed = side_card(ui, &t, ws, "plan", &mut st.folded, head, if guided { &buttons } else { &buttons[..1] }, |ui| {
        ui.add_space(4.0);
        for g in &plan.groups {
            let r = row(ui, 50.0);
            if pressable(ui, r.expand2(vec2(6.0, -4.0)), g.way.title(), &t).clicked() {
                to = Some(g.way);
            }
            let y = r.center().y;
            icons::paint(ui.painter(), g.way.icon(), pos2(r.left() + 10.0, y), 16.0, t.text2);
            icons::paint(ui.painter(), icons::CHEVRON_RIGHT, pos2(r.right() - 8.0, y), 14.0, t.muted);
            let n = put(ui.painter(), pos2(r.right() - 25.0, y), Align2::RIGHT_CENTER, galley(ui, g.count().to_string(), sans(13.0, 650), t.text));
            let f = put(ui.painter(), pos2(n.right() - 26.0, y), Align2::RIGHT_CENTER, galley(ui, g.way.files(), sans(11.5, 500), t.muted));
            put(ui.painter(), pos2(r.left() + 30.0, y), Align2::LEFT_CENTER, galley_elide(ui, g.way.title(), sans(13.5, 580), t.text, f.left() - r.left() - 40.0));
        }
        ui.add_space(4.0);
    });
    match pressed {
        Some(Press::Right) if guided => asks.push(Ask::Guide),
        Some(Press::Left | Press::Right) => asks.push(Ask::Dialog(dialog::What::Export(None))),
        _ => {}
    }
    if to.is_some() {
        asks.push(Ask::Group(to));
    }
}

/// A group's parts, a card each.
fn lots(ui: &mut Ui, cx: &mut Cx, g: &Group, area: Rect, mut details: Option<&mut Detail>, asks: &mut Vec<Ask>) {
    let alone = g.lots.len() == 1;
    let h = if alone { (area.height() - EDGE).clamp(237.0, 490.0) } else { 237.0 };
    grid(ui, area, g.way.title(), g.lots.len(), h, |ui, i, r| {
        let l = &g.lots[i];
        let mid = Rect::from_min_max(pos2(r.left() + 20.0, r.top() + 46.0), pos2(r.right() - 20.0, r.bottom() - 46.0));
        let mid = Rect::from_center_size(mid.center(), vec2(mid.width().min(if alone { 420.0 } else { 220.0 }), mid.height().min(300.0)));
        let below = if l.row.is_some() { l.material.clone() } else { l.stock() };
        if let (Some(d), Some(b)) = (&mut details, &l.row)
            && d.is(b)
        {
            d.home(r, mid);
        }
        let hit = card(ui, cx, r, &l.name, l.id(), |ui, cx| {
            words(ui, cx, r, r.left() + 16.0, &l.name, &format!("×{}", l.qty), &below);
            cx.picture(ui, l, mid, true, None);
        });
        if hit {
            asks.push(open(g.way, l, r, mid));
        }
    });
}

/// Look at a lot closely.
fn open(w: Way, l: &Lot, card: Rect, picture: Rect) -> Ask {
    match &l.row {
        Some(b) => Ask::Bought(Box::new(b.clone()), card, picture),
        None => Ask::Dialog(dialog::What::Part(w, l.id())),
    }
}

fn group_card(ui: &mut Ui, cx: &mut Cx, st: &mut AssembleState, ws: Rect, g: &Group, asks: &mut Vec<Ask>) {
    let t = cx.t.clone();
    let head = CardHead { icon: None, title: g.way.title(), count: parts_word(g.count()) };
    let mut to = None;
    let pressed = side_card(ui, &t, ws, g.way.title(), &mut st.folded, head, &[("Export", Some(icons::DOWNLOAD), None), ("All groups", None, None)], |ui| {
        ui.add_space(6.0);
        said(ui, &t, 38.0, "Files", g.way.files());
        ui.add_space(6.0);
        to = sections(ui, cx, &g.lots, None).map(|l| dialog::What::Part(g.way, l.id()));
    });
    done(pressed, g.way, asks);
    asks.extend(to.map(Ask::Dialog));
}

/// The buttons under a group's card.
pub fn done(pressed: Option<Press>, w: Way, asks: &mut Vec<Ask>) {
    match pressed {
        Some(Press::Back | Press::Right) => asks.push(Ask::Group(None)),
        Some(Press::Left) => asks.push(Ask::Dialog(dialog::What::Export(Some(w)))),
        None => {}
    }
}

fn checklist(ui: &mut Ui, cx: &mut Cx, st: &mut AssembleState, ws: Rect, g: &Group, asks: &mut Vec<Ask>) {
    let t = cx.t.clone();
    // (Of what is still in the design.)
    let have: u32 = g.lots.iter().filter(|l| st.kept.ready.contains(&tick(l))).map(|l| l.qty).sum();
    let ready = &mut st.kept.ready;
    let head = CardHead { icon: None, title: "Checklist", count: format!("{have} of {} ready", g.count()) };
    let pressed = side_card(ui, &t, ws, "checklist", &mut st.folded, head, &[("Export CSV", Some(icons::DOWNLOAD), None), ("All groups", None, None)], |ui| {
        ui.add_space(4.0);
        for (i, l) in g.lots.iter().enumerate() {
            if i > 0 {
                rule(ui, &t);
            }
            let r = row(ui, 54.0);
            let key = tick(l);
            let on = ready.contains(&key);
            let resp = pressable(ui, r.expand2(vec2(6.0, -4.0)), ("tick", l.id()), &t);
            resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, on, &l.name));
            if resp.clicked() && !ready.remove(&key) {
                ready.insert(key);
            }
            let k = widgets::anim(ui, resp.id.with("on"), on, 0.18);
            let y = r.center().y;
            // The box.
            let b = Rect::from_center_size(pos2(r.right() - 10.0, y), vec2(18.0, 18.0));
            ui.painter().rect(b, cr(5.5), lerp_color(t.surface, t.accent, k), Stroke::new(1.3, lerp_color(t.muted, t.accent, k)), StrokeKind::Inside);
            if k > 0.0 {
                icons::paint(ui.painter(), icons::icon(icons::CHECK).stroke(3.0), b.center(), 12.0, crate::theme::alpha(t.on_accent, k));
            }
            let n = put(ui.painter(), pos2(b.left() - 14.0, y), Align2::RIGHT_CENTER, galley(ui, format!("×{}", l.qty), sans(12.5, 500), t.text2));
            let dim = 1.0 - 0.5 * k;
            ui.scope(|ui| {
                ui.multiply_opacity(dim);
                cx.picture(ui, l, Rect::from_center_size(pos2(r.left() + 19.0, y), vec2(34.0, 32.0)), false, None);
                let (x, w) = (r.left() + 48.0, n.left() - r.left() - 58.0);
                if l.material.is_empty() {
                    put(ui.painter(), pos2(x, y), Align2::LEFT_CENTER, galley_elide(ui, &l.name, sans(13.5, 560), t.text, w));
                } else {
                    put(ui.painter(), pos2(x, y - 8.5), Align2::LEFT_CENTER, galley_elide(ui, &l.name, sans(13.5, 560), t.text, w));
                    put(ui.painter(), pos2(x, y + 9.5), Align2::LEFT_CENTER, galley_elide(ui, &l.material, sans(12.0, 480), t.muted, w));
                }
            });
        }
        ui.add_space(4.0);
    });
    match pressed {
        Some(Press::Left) => asks.push(Ask::Export(files::Want::Group(Way::Hardware))),
        other => done(other, Way::Hardware, asks),
    }
}
