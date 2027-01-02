//! Make: the printed parts on their beds, and under them those made another way, a card each. How
//! they print and what they are exported as is at the top.

use egui::{Align2, Color32, CornerRadius, CursorIcon, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};

use super::plan::{self, Group, SPOOLS, Way, num};
use super::{Ask, AssembleState, Cx, EDGE, GAP, beds, files, look, round_button};
use crate::icons;
use crate::theme::{Theme, hex, sans};
use crate::widgets::{self, Kind, Pill, cr, galley, galley_elide, lerp_color, put};

pub fn show(ui: &mut Ui, cx: &mut Cx, st: &mut AssembleState, ws: Rect, asks: &mut Vec<Ask>) {
    let printed = cx.s.plan.group(Way::Printed).is_some();
    let size = beds::size_of(cx.s, &st.kept);
    // Beside the switch, or under it where there is no room.
    let room = ws.width() - 2.0 * EDGE - super::switch_width(ui, &cx.s.plan) - 20.0;
    let wide = if st.beds.open.is_some() { beds::tools_width(ui, &st.beds) } else { tools_width(ui, st, size, printed) };
    // (Only its icon, where all of them would not fit.)
    let usb = st.usb.map(|busy| Usb { busy, slim: wide + usb_pill(busy).width(ui) + 8.0 > ws.width() - 2.0 * EDGE });
    let wide = wide + usb.map_or(0.0, |u| 8.0 + if u.slim { ROUND } else { usb_pill(u.busy).width(ui) });
    let under = wide > room;
    let y = ws.top() + EDGE + widgets::SWITCH / 2.0 + if under { widgets::SWITCH + GAP } else { 0.0 };
    let right = if under { (ws.left() + EDGE + wide).min(ws.right() - EDGE) } else { ws.right() - EDGE };
    let area = Rect::from_min_max(pos2(ws.left() + EDGE, y + widgets::SWITCH / 2.0 + 10.0), pos2(ws.right() - EDGE, ws.bottom()));
    if printed {
        beds::show(ui, cx, &mut st.beds, size, ws, area, asks);
    } else {
        let mut c = widgets::child(ui, area, "made");
        c.style_mut().spacing.scroll.bar_outer_margin = 0.0;
        egui::ScrollArea::vertical().id_salt("made").auto_shrink([false, false]).show(&mut c, |ui| others(ui, cx, asks));
    }
    if st.beds.open.is_some() {
        beds::tools(ui, &mut st.beds, usb, pos2(right, y), asks);
    } else {
        tools(ui, cx, st, usb, size, printed, pos2(right, y), asks);
    }
}

// ---------------------------------------------------------------- how it is made

/// "Bed 220 × 220".
fn bed_word(b: [f64; 2]) -> String {
    format!("Bed {} × {}", num(b[0]), num(b[1]))
}

/// What is chosen: the colours, the bed, the files.
fn chosen(st: &AssembleState, size: [f64; 2]) -> [String; 3] {
    let color = st.kept.color.and_then(|c| SPOOLS.get(c)).map_or("By color", |s| s.0);
    [color.into(), bed_word(size), if st.kept.stl { "STL" } else { "3MF" }.into()]
}

fn menu_pill(label: &str) -> Pill<'_> {
    Pill::new(label).height(30.0).pad(13.0).font(sans(12.5, 560)).icon_right(icons::CHEVRON_DOWN).icon_size(13.0)
}

fn export_pill(label: &str) -> Pill<'_> {
    Pill::new(label).primary().icon(icons::DOWNLOAD).height(widgets::SWITCH).pad(16.0)
}

const BETWEEN: f32 = 10.0;

fn tools_width(ui: &Ui, st: &AssembleState, size: [f64; 2], printed: bool) -> f32 {
    let menus: f32 = if printed { chosen(st, size).iter().map(|c| menu_pill(c).width(ui) + BETWEEN).sum() } else { 0.0 };
    menus + export_pill("Export all").width(ui)
}

fn usb_pill(busy: bool) -> Pill<'static> {
    Pill::new("Copy to USB").icon(icons::USB).height(widgets::SWITCH).pad(14.0).busy(busy)
}

/// How Copy to USB is there: at work, and as its icon only.
#[derive(Clone, Copy)]
pub(super) struct Usb {
    busy: bool,
    slim: bool,
}

/// A round button, across.
const ROUND: f32 = 30.0;

/// Beside Export, while a drive is plugged in: the same files, made now and copied to it. Returns
/// where what is left of it ends.
pub(super) fn usb(ui: &mut Ui, usb: Option<Usb>, export: Rect, want: files::Want, asks: &mut Vec<Ask>) -> f32 {
    let Some(Usb { busy, slim }) = usb else { return export.left() };
    if slim {
        if round_button(ui, &widgets::theme(ui.ctx()), pos2(export.left() - 8.0 - ROUND / 2.0, export.center().y), icons::USB, "Copy to USB", "copy-to-usb") && !busy {
            asks.push(Ask::Usb(want));
        }
        return export.left() - 8.0 - ROUND;
    }
    let r = usb_pill(busy).show_at(ui, pos2(export.left() - 8.0, export.center().y), Align2::RIGHT_CENTER);
    if r.clicked() && !busy {
        asks.push(Ask::Usb(want));
    }
    r.rect.left()
}

/// From `right` to the left: what they are exported as, and how.
#[allow(clippy::too_many_arguments)]
fn tools(ui: &mut Ui, cx: &Cx, st: &mut AssembleState, drive: Option<Usb>, size: [f64; 2], printed: bool, right: Pos2, asks: &mut Vec<Ask>) {
    let t = cx.t.clone();
    let all = export_pill("Export all").show_at(ui, right, Align2::RIGHT_CENTER);
    if all.clicked() {
        asks.push(Ask::Export(files::Want::All));
    }
    let left = usb(ui, drive, all.rect, files::Want::All, asks);
    if !printed {
        return;
    }
    let [color, bed, file] = chosen(st, size);
    let kept = &mut st.kept;
    let mine = [cx.s.build.machine.bed[0], cx.s.build.machine.bed[1]];
    let mut x = left - BETWEEN;
    x = menu(ui, &t, pos2(x, right.y), &file, 110.0, |ui| {
        for (stl, name) in [(false, "3MF"), (true, "STL")] {
            if widgets::menu_item(ui, &t, name, kept.stl == stl) {
                kept.stl = stl;
            }
        }
    });
    x = menu(ui, &t, pos2(x, right.y), &bed, 170.0, |ui| {
        for b in plan::BEDS.iter().copied().chain((!plan::BEDS.contains(&mine)).then_some(mine)) {
            if widgets::menu_item(ui, &t, &format!("{} × {} mm", num(b[0]), num(b[1])), b == size) {
                kept.bed = (b != mine).then_some(b);
            }
        }
    });
    menu(ui, &t, pos2(x, right.y), &color, 180.0, |ui| {
        if widgets::menu_item(ui, &t, "By color", kept.color.is_none()) {
            kept.color = None;
        }
        for (i, (name, c)) in SPOOLS.iter().enumerate() {
            if spool(ui, &t, name, hex(*c), kept.color == Some(i)) {
                kept.color = Some(i);
            }
        }
    });
}

/// A choice and the menu of what it can be. Returns where the next one ends.
fn menu(ui: &mut Ui, t: &Theme, right: Pos2, label: &str, w: f32, add: impl FnOnce(&mut Ui)) -> f32 {
    let resp = menu_pill(label).show_at(ui, right, Align2::RIGHT_CENTER);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, label));
    egui::Popup::menu(&resp).align(egui::RectAlign::BOTTOM_END).width(w).gap(6.0).frame(widgets::popup_frame(t)).show(|ui| {
        ui.set_width(w - 12.0);
        add(ui);
    });
    resp.rect.left() - BETWEEN
}

/// A colour to print in.
fn spool(ui: &mut Ui, t: &Theme, name: &str, color: Color32, on: bool) -> bool {
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    if resp.hovered() {
        ui.painter().rect_filled(r, 8.0, t.bg2);
    }
    beds::dot(ui, t, pos2(r.left() + 15.0, r.center().y), 5.5, color);
    put(ui.painter(), pos2(r.left() + 29.0, r.center().y), Align2::LEFT_CENTER, galley(ui, name, sans(13.0, if on { 650 } else { 500 }), t.text));
    if on {
        icons::paint(ui.painter(), icons::CHECK, r.right_center() - vec2(13.0, 0.0), 13.0, t.text);
    }
    resp.clicked()
}

// ---------------------------------------------------------------- what is made another way

/// The name over a way of making. Returns whether its files are asked for.
pub fn heading(ui: &mut Ui, cx: &Cx, w: Way) -> bool {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 50.0), Sense::hover());
    let y = r.top() + 29.0;
    let name = put(ui.painter(), pos2(r.left() + 2.0, y), Align2::LEFT_CENTER, galley(ui, w.title(), sans(15.0, 640), cx.t.text));
    round_button(ui, &cx.t, pos2(name.right() + 24.0, y), icons::DOWNLOAD, &format!("Export as {}", w.files()), ("save-group", w.title()))
}

/// A card's height, and what its words take of that, at its foot.
const CARD: f32 = 214.0;
pub const WORDS: f32 = 66.0;

/// How many cards stand beside each other.
pub fn columns(w: f32) -> usize {
    ((w + GAP) / (250.0 + GAP)).floor().clamp(1.0, 4.0) as usize
}

/// What a card is drawn on, `hv` of the way to being pointed at.
pub fn paper(p: &egui::Painter, t: &Theme, r: Rect, hv: f32) {
    widgets::shadows(p, r, cr(16.0), &t.shadow_sm());
    p.rect(r, CornerRadius::same(16), t.surface, Stroke::new(1.0, lerp_color(t.line, t.line2, hv)), StrokeKind::Inside);
}

/// The parts that are not printed, by how they are made.
pub fn others(ui: &mut Ui, cx: &mut Cx, asks: &mut Vec<Ask>) {
    let s = cx.s;
    let made: Vec<&Group> = s.plan.groups.iter().filter(|g| g.way != Way::Hardware).collect();
    for g in made.iter().filter(|g| g.way != Way::Printed) {
        if made.len() > 1 && heading(ui, cx, g.way) {
            asks.push(Ask::Export(files::Want::Group(g.way)));
        }
        // (Room for the shadows of the cards at the edge.)
        let full = ui.available_width() - 2.0;
        let cols = columns(full);
        let w = (full - GAP * (cols - 1) as f32) / cols as f32;
        let rows = g.lots.len().div_ceil(cols);
        let (r, _) = ui.allocate_exact_size(vec2(full, rows as f32 * (CARD + GAP) + 4.0), Sense::hover());
        for (i, l) in g.lots.iter().enumerate() {
            let at = pos2(r.left() + 1.0 + (i % cols) as f32 * (w + GAP), r.top() + 2.0 + (i / cols) as f32 * (CARD + GAP));
            let c = Rect::from_min_size(at, vec2(w, CARD));
            if ui.is_rect_visible(c) && card(ui, cx, c, l) {
                asks.push(Ask::Dialog(look(g.way, l)));
            }
        }
    }
    ui.add_space(EDGE);
}

/// A part: its picture, what it is called, of what, and how many.
fn card(ui: &mut Ui, cx: &mut Cx, r: Rect, l: &plan::Lot) -> bool {
    let t = cx.t.clone();
    let id = ui.scope_id().with(("assembly-card", l.id()));
    let resp = ui.interact(r, id, Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &l.name));
    let hv = widgets::anim(ui, id.with("hover"), resp.hovered(), 0.22);
    let down = widgets::anim(ui, id.with("press"), resp.is_pointer_button_down_on(), 0.16);
    widgets::scaled(ui, r.center(), 1.0 + 0.008 * hv - 0.02 * down, |ui| {
        let p = ui.painter().clone();
        paper(&p, &t, r, hv);
        let mid = Rect::from_min_max(pos2(r.left() + 20.0, r.top() + 18.0), pos2(r.right() - 20.0, r.bottom() - WORDS));
        cx.picture(ui, l, Rect::from_center_size(mid.center(), vec2(mid.width().min(220.0), mid.height())), true, None);
        let n = put(&p, pos2(r.right() - 16.0, r.bottom() - 41.0), Align2::RIGHT_CENTER, galley(ui, format!("×{}", l.qty), sans(12.5, 500), t.text2));
        put(&p, pos2(r.left() + 16.0, r.bottom() - 41.0), Align2::LEFT_CENTER, galley_elide(ui, &l.name, sans(13.5, 620), t.text, n.left() - r.left() - 26.0));
        put(&p, pos2(r.left() + 16.0, r.bottom() - 21.0), Align2::LEFT_CENTER, galley_elide(ui, &l.stock(), sans(12.5, 480), t.muted, r.width() - 32.0));
    });
    resp.clicked()
}

/// A bed's own buttons, in the same place: back to all of them, and its file.
pub fn bed_pills<'a>() -> [Pill<'a>; 2] {
    let mut back = Pill::new("All beds").icon(icons::ARROW_LEFT).height(30.0).pad(13.0).font(sans(12.5, 560)).icon_size(13.0);
    back.kind = Kind::Default;
    [back, export_pill("Export bed")]
}
