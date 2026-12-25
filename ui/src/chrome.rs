//! Window chrome. The window has no system title bar: page headers drag it and
//! end with these controls. macOS keeps its own traffic lights instead.

use egui::{Pos2, Rect, ResizeDirection, Sense, Ui, ViewportCommand, pos2, vec2};

use crate::icons;
use crate::widgets::{cr, hover, lerp_color, theme};

/// Room macOS's traffic lights take at a header's left (`--lights`); they don't grow with the app.
pub fn lights(ctx: &egui::Context) -> f32 {
    88.0 / ctx.zoom_factor()
}

pub const fn is_mac() -> bool {
    cfg!(target_os = "macos")
}

/// The key that shortcuts go with (egui's `COMMAND`), as it is written here.
pub const CMD: &str = if is_mac() { "⌘" } else { "Ctrl" };

/// A shortcut as it is written: "⌘B" on a Mac ("⌘ Enter" for a key with a name), else "Ctrl+B".
pub fn keys(key: &str) -> String {
    let between = if !is_mac() { "+" } else if key.chars().count() > 1 { " " } else { "" };
    format!("{CMD}{between}{key}")
}

/// Make `rect` drag the window (and double-click toggles maximise). Call before
/// laying out the header's controls so they win the hit test.
pub fn drag_region(ui: &mut Ui, rect: Rect, salt: &str) {
    let resp = ui.interact(rect, ui.scope_id().with(("drag", salt)), Sense::click_and_drag());
    if resp.drag_started() {
        ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
    }
    if resp.double_clicked() {
        let max = ui.ctx().input(|i| i.viewport().maximized.unwrap_or(false));
        ui.ctx().send_viewport_cmd(ViewportCommand::Maximized(!max));
    }
}

/// How wide each of the window's controls is.
pub const CONTROL: f32 = 26.0;

/// Minimise, maximise and close, right-aligned ending at `right`. Returns the left edge.
pub fn window_controls(ui: &mut Ui, right: f32, cy: f32) -> f32 {
    if is_mac() {
        return right;
    }
    let t = theme(ui.ctx());
    let maximized = ui.ctx().input(|i| i.viewport().maximized.unwrap_or(false));
    let mut x = right - CONTROL / 2.0;
    for (i, kind) in ["close", "max", "min"].iter().enumerate() {
        let c = pos2(x, cy);
        let rect = Rect::from_center_size(c, vec2(CONTROL, CONTROL));
        let resp = ui.interact(rect, ui.scope_id().with(("wc", i)), Sense::click());
        let h = hover(ui, &resp);
        let p = ui.painter();
        let (bg, fg) = if *kind == "close" {
            (lerp_color(t.bg3, egui::Color32::from_rgb(0xe5, 0x48, 0x4d), h), lerp_color(t.text, egui::Color32::WHITE, h))
        } else {
            (lerp_color(t.bg3, crate::theme::mix(t.text, 0.14, t.bg3), h), t.text)
        };
        p.rect_filled(rect, cr(CONTROL / 2.0), bg);
        let glyph = match *kind {
            "max" if maximized => "restore",
            k => k,
        };
        control_glyph(p, glyph, c, fg);
        if resp.clicked() {
            match *kind {
                "close" => ui.ctx().send_viewport_cmd(ViewportCommand::Close),
                "min" => ui.ctx().send_viewport_cmd(ViewportCommand::Minimized(true)),
                _ => ui.ctx().send_viewport_cmd(ViewportCommand::Maximized(!maximized)),
            }
        }
        x -= 32.0;
    }
    x + 32.0 - CONTROL / 2.0 - 4.0
}

/// A window control's icon. All of them fill the same box with the same line, measured in whole
/// device pixels, so they look like one set and stay sharp at any scale.
fn control_glyph(p: &egui::Painter, kind: &str, c: Pos2, color: egui::Color32) {
    let ppp = p.ctx().pixels_per_point();
    let line = (1.4 * ppp).round().max(1.0);
    // (Odd or even like the line, so that one through the middle covers whole pixels too.)
    let mut n = (9.0 * ppp).round();
    if (n - line) % 2.0 != 0.0 {
        n += 1.0;
    }
    let (lo, hi, mid) = (line / 2.0, n - line / 2.0, n / 2.0);
    let r = 1.5 * ppp;
    let shape = match kind {
        "close" => format!("M{lo} {lo}L{hi} {hi}M{hi} {lo}L{lo} {hi}"),
        "min" => format!("M{lo} {mid}H{hi}"),
        "restore" => {
            // A window in front, and what shows of the one behind it.
            let d = (2.25 * ppp).round().max(line + 1.0);
            let (top, right) = (lo + d, hi - d);
            format!(
                "M{x0} {top}H{x1}A{r} {r} 0 0 1 {right} {y0}V{y1}A{r} {r} 0 0 1 {x1} {hi}H{x0}A{r} {r} 0 0 1 {lo} {y1}V{y0}A{r} {r} 0 0 1 {x0} {top}Z\
                 M{d0} {lo}H{x2}A{r} {r} 0 0 1 {hi} {x0}V{d1}",
                x0 = lo + r,
                x1 = right - r,
                y0 = top + r,
                y1 = hi - r,
                x2 = hi - r,
                d0 = lo + d,
                d1 = hi - d,
            )
        }
        _ => format!("M{a} {lo}H{b}A{r} {r} 0 0 1 {hi} {a}V{b}A{r} {r} 0 0 1 {b} {hi}H{a}A{r} {r} 0 0 1 {lo} {b}V{a}A{r} {r} 0 0 1 {a} {lo}Z", a = lo + r, b = hi - r),
    };
    // (A hair over: the renderer draws lines of up to one pixel another way, with uneven corners.)
    let width = line + 0.01;
    let doc = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="{n}" height="{n}"><path d="{shape}" fill="none" stroke="#fff" stroke-width="{width}" stroke-linecap="round" stroke-linejoin="round"/></svg>"##
    );
    let min = (c.to_vec2() * ppp - vec2(mid, mid)).round() / ppp;
    icons::paint_svg(p, &format!("window-{kind}-{ppp}"), &doc, Rect::from_min_size(min.to_pos2(), vec2(n, n) / ppp), color);
}

/// Edge and corner grips so the undecorated window still resizes (Windows, Linux).
pub fn resize_edges(ctx: &egui::Context) {
    if is_mac() {
        return;
    }
    let maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false) || i.viewport().fullscreen.unwrap_or(false));
    if maximized {
        return;
    }
    // The grips reach 5px into the page and 10px out from it (the rest of the
    // shadow's margin isn't one: a grip there would be far from the edge).
    let (window, page) = crate::widgets::window_frame(ctx);
    let Some(p) = ctx.pointer_hover_pos() else { return };
    let dir = if window == page {
        edge_at(window, p, 5.0)
    } else {
        let grip = page.expand(10.0);
        if !grip.contains(p) {
            return;
        }
        edge_at(grip, p, 15.0)
    };
    let Some(dir) = dir else { return };
    use egui::CursorIcon as C;
    ctx.set_cursor_icon(match dir {
        ResizeDirection::North | ResizeDirection::South => C::ResizeVertical,
        ResizeDirection::East | ResizeDirection::West => C::ResizeHorizontal,
        ResizeDirection::NorthWest | ResizeDirection::SouthEast => C::ResizeNwSe,
        _ => C::ResizeNeSw,
    });
    if ctx.input(|i| i.pointer.primary_pressed()) {
        ctx.send_viewport_cmd(ViewportCommand::BeginResize(dir));
    }
}

fn edge_at(r: Rect, p: Pos2, m: f32) -> Option<ResizeDirection> {
    let l = p.x - r.left() < m;
    let rr = r.right() - p.x < m;
    let t = p.y - r.top() < m;
    let b = r.bottom() - p.y < m;
    Some(match (l, rr, t, b) {
        (true, _, true, _) => ResizeDirection::NorthWest,
        (_, true, true, _) => ResizeDirection::NorthEast,
        (true, _, _, true) => ResizeDirection::SouthWest,
        (_, true, _, true) => ResizeDirection::SouthEast,
        (true, ..) => ResizeDirection::West,
        (_, true, ..) => ResizeDirection::East,
        (_, _, true, _) => ResizeDirection::North,
        (_, _, _, true) => ResizeDirection::South,
        _ => return None,
    })
}
