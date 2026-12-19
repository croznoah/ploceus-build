//! Window chrome. The window has no system title bar: page headers drag it and
//! end with these controls. macOS keeps its own traffic lights instead.

use egui::{Pos2, Rect, ResizeDirection, Sense, Ui, ViewportCommand, pos2, vec2};

use crate::icons;
use crate::widgets::{cr, hover, lerp_color, theme};

/// Room macOS's traffic lights take at a header's left (`--lights`).
pub const LIGHTS: f32 = 88.0;

pub const fn is_mac() -> bool {
    cfg!(target_os = "macos")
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

/// Minimise, maximise and close, right-aligned ending at `right`. Returns the left edge.
pub fn window_controls(ui: &mut Ui, right: f32, cy: f32) -> f32 {
    if is_mac() {
        return right;
    }
    let t = theme(ui.ctx());
    let maximized = ui.ctx().input(|i| i.viewport().maximized.unwrap_or(false));
    let mut x = right - 17.0;
    for (i, kind) in ["close", "max", "min"].iter().enumerate() {
        let c = pos2(x, cy);
        let rect = Rect::from_center_size(c, vec2(34.0, 34.0));
        let resp = ui.interact(rect, ui.scope_id().with(("wc", i)), Sense::click());
        let h = hover(ui, &resp);
        let p = ui.painter();
        let (bg, fg) = if *kind == "close" {
            (lerp_color(t.bg3, egui::Color32::from_rgb(0xe5, 0x48, 0x4d), h), lerp_color(t.text, egui::Color32::WHITE, h))
        } else {
            (lerp_color(t.bg3, crate::theme::mix(t.text, 0.14, t.bg3), h), t.text)
        };
        p.rect_filled(rect, cr(17.0), bg);
        match *kind {
            "close" => icons::paint(p, icons::X, c, 18.0, fg),
            "min" => icons::paint(p, icons::MINUS, c, 18.0, fg),
            _ => {
                // The old inline SVG: 15px box, 16-unit viewBox, stroke 1.6 (scaled with it).
                let k = 15.0 / 16.0;
                let at = |x: f32, y: f32| c + vec2((x - 8.0) * k, (y - 8.0) * k);
                let s = egui::Stroke::new(1.6 * k, fg);
                if maximized {
                    // <rect x=2 y=5 width=9 height=9 rx=2/>
                    p.rect_stroke(Rect::from_min_max(at(2.0, 5.0), at(11.0, 14.0)), cr(2.0 * k), s, egui::StrokeKind::Middle);
                    // M5 5V4a2 2 0 0 1 2-2h5a2 2 0 0 1 2 2v5a2 2 0 0 1-2 2h-1
                    let mut pts = vec![at(5.0, 5.0), at(5.0, 4.0)];
                    let arc = |pts: &mut Vec<Pos2>, cx: f32, cy: f32, from: f32| {
                        for i in 1..=8 {
                            let a = (from + 90.0 * i as f32 / 8.0).to_radians();
                            pts.push(at(cx + 2.0 * a.cos(), cy + 2.0 * a.sin()));
                        }
                    };
                    arc(&mut pts, 7.0, 4.0, 180.0); // to (7, 2)
                    pts.push(at(12.0, 2.0));
                    arc(&mut pts, 12.0, 4.0, 270.0); // to (14, 4)
                    pts.push(at(14.0, 9.0));
                    arc(&mut pts, 12.0, 9.0, 0.0); // to (12, 11)
                    pts.push(at(11.0, 11.0));
                    p.add(egui::Shape::line(pts, s));
                } else {
                    // <rect x=2.5 y=2.5 width=11 height=11 rx=2.5/>
                    p.rect_stroke(Rect::from_min_max(at(2.5, 2.5), at(13.5, 13.5)), cr(2.5 * k), s, egui::StrokeKind::Middle);
                }
            }
        }
        if resp.clicked() {
            match *kind {
                "close" => ui.ctx().send_viewport_cmd(ViewportCommand::Close),
                "min" => ui.ctx().send_viewport_cmd(ViewportCommand::Minimized(true)),
                _ => ui.ctx().send_viewport_cmd(ViewportCommand::Maximized(!maximized)),
            }
        }
        x -= 40.0;
    }
    x + 40.0 - 17.0 - 4.0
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
