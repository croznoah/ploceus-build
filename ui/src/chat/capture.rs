//! Capture the rendered scene, without window chrome or any of the editor overlays.
//! Crops and pen strokes live in source pixels even when the window is resized.
use super::*;
use crate::viewer::{Camera, View};
use egui::emath::RectTransform;
use resvg::tiny_skia as sk;

const COLORS: [u32; 7] = [0xf04445, 0xff982e, 0xffd336, 0x16b578, 0x3084ff, 0x9951ed, 0x202126];

struct Ink {
    color: Color32,
    width: f32,
    points: Vec<Pos2>,
}

pub(super) struct Shot {
    pixels: image::RgbaImage,
    cam: Camera,
    tab: &'static str,
    crop: Rect,
    lines: Vec<Ink>,
}

impl Shot {
    fn bounds(&self) -> Rect {
        Rect::from_min_size(Pos2::ZERO, vec2(self.pixels.width() as _, self.pixels.height() as _))
    }

    fn info(&self) -> String {
        let c = self.cam;
        let frame = self.bounds();
        let fov = c.vfov(frame.aspect_ratio());
        let scale = 2. * c.dist * (0.5 * fov).tan() / frame.height();
        let vector = |v: glam::Vec3| format!("({:.3}, {:.3}, {:.3})", v.x, v.y, v.z);
        let (_, ray) = c.ray(self.crop.center(), frame.size());
        format!(
            "{} viewport screenshot. World coordinates in mm, Z up. Camera eye {}, target {}, distance {:.3} mm, vertical FOV {:.2} degrees, {:.5} mm/source pixel at target depth. Source {} x {} px, crop from top left (x={}, y={}, width={}, height={}) px. Crop center viewing direction {}. {}",
            self.tab,
            vector(c.eye()),
            vector(c.target),
            c.dist,
            fov.to_degrees(),
            scale,
            frame.width(),
            frame.height(),
            self.crop.left(),
            self.crop.top(),
            self.crop.width(),
            self.crop.height(),
            vector(ray),
            if self.lines.is_empty() { "" } else { "Freehand marks are user annotations, not part geometry." }
        )
    }

    /// Flatten on the attachment worker, independently of UI scaling or clipping.
    pub(super) fn render(self) -> Result<(image::RgbaImage, String), String> {
        let info = self.info();
        let r = self.crop;
        let (w, h) = (r.width() as u32, r.height() as u32);
        let mut out = image::imageops::crop_imm(&self.pixels, r.left() as _, r.top() as _, w, h).to_image();
        let mut canvas = sk::PixmapMut::from_bytes(out.as_mut(), w, h).ok_or("Empty screenshot")?;
        for line in self.lines {
            let mut brush = sk::Paint::default();
            let [a, b, c, _] = line.color.to_array();
            brush.set_color_rgba8(a, b, c, 255);
            let start = line.points[0] - r.min;
            if line.points.len() == 1 {
                if let Some(dot) = sk::PathBuilder::from_circle(start.x, start.y, line.width / 2.) {
                    canvas.fill_path(&dot, &brush, sk::FillRule::Winding, Default::default(), None);
                }
                continue;
            }
            let mut path = sk::PathBuilder::new();
            path.move_to(start.x, start.y);
            for pt in &line.points[1..] {
                let v = *pt - r.min;
                path.line_to(v.x, v.y);
            }
            if let Some(path) = path.finish() {
                let stroke = sk::Stroke { width: line.width, line_cap: sk::LineCap::Round, line_join: sk::LineJoin::Round, ..Default::default() };
                canvas.stroke_path(&path, &brush, &stroke, Default::default(), None);
            }
        }
        Ok((out, info))
    }
}

pub(super) struct Capture {
    key: (u32, Option<u64>),
    shot: Shot,
    texture: egui::TextureHandle,
    born: f64,
    editing: Option<f64>,
    color: usize,
    palette: [u32; 7],
    anchor: Option<Pos2>,
    drawing: bool,
    /// Strokes taken back by Undo, newest last; a new stroke clears them.
    redo: Vec<Ink>,
}

enum Action {
    None,
    Cancel,
    Attach,
}

impl Capture {
    pub(super) fn freeze(ctx: &egui::Context, key: (u32, Option<u64>), tab: &'static str, view: &View, rs: &egui_wgpu::RenderState, born: f64) -> Option<Self> {
        let pixels = view.target.as_ref()?.snapshot(rs)?;
        let (w, h) = pixels.dimensions();
        let texture = ctx.load_texture("Frozen viewport", egui::ColorImage::from_rgba_unmultiplied([w as _, h as _], &pixels), Default::default());
        let shot = Shot { pixels, cam: view.cam, tab, crop: Rect::from_min_size(Pos2::ZERO, vec2(w as _, h as _)), lines: vec![] };
        let mut palette = COLORS;
        if theme(ctx).dark {
            palette[6] = 0xf9fafc;
        }
        Some(Self { key, shot, texture, born, editing: None, color: 0, palette, anchor: None, drawing: false, redo: vec![] })
    }

    fn show(&mut self, ui: &mut Ui, rect: Rect) -> Action {
        let t = theme(ui.ctx());
        let p = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
        let now = now(ui.ctx());
        let q = played(ui.ctx(), self.born, 0.22, EASE);
        let editing = self.editing.is_some();
        let edit = self.editing.map_or(0., |at| played(ui.ctx(), at, 0.26, EASE));
        let bounds = self.shot.bounds();
        let fit = |src: Rect, area: Rect| {
            let s = (area.width() / src.width()).min(area.height() / src.height()).max(0.001);
            Rect::from_center_size(area.center(), src.size() * s)
        };
        p.rect_filled(rect, 0., t.bg1);
        let frame = fit(bounds, rect);
        let full = Rect::from_min_max(Pos2::ZERO, pos2(1., 1.));
        let mut surface = frame;
        if editing {
            let start = RectTransform::from_to(bounds, frame).transform_rect(self.shot.crop);
            let dest = fit(self.shot.crop, rect.shrink2(vec2(24., 82.)));
            surface = Rect::from_min_max(start.min.lerp(dest.min, edit), start.max.lerp(dest.max, edit));
            let uv = RectTransform::from_to(bounds, full).transform_rect(self.shot.crop);
            widgets::shadows(&p, surface, cr(9.), &t.shadow_sm());
            p.add(egui::epaint::RectShape::filled(surface, cr(9.), Color32::WHITE).with_texture(self.texture.id(), uv));
            p.rect_stroke(surface, cr(9.), Stroke::new(1., t.line2), StrokeKind::Outside);
        } else {
            p.image(self.texture.id(), frame, full, Color32::WHITE);
        }
        let area = ui.interact(surface, ui.scope_id().with("capture-canvas"), Sense::click_and_drag());
        if area.hovered() || area.dragged() {
            ui.ctx().set_cursor_icon(CursorIcon::Crosshair);
        }
        let primary = egui::PointerButton::Primary;
        let held = area.is_pointer_button_down_on() && ui.input(|i| i.pointer.primary_down());
        let pos = area.interact_pointer_pos().map(|v| surface.clamp(v));
        let released = area.drag_stopped_by(primary) || area.clicked_by(primary);
        if editing {
            let map = RectTransform::from_to(self.shot.crop, surface);
            let scale = surface.width() / self.shot.crop.width();
            if (held || released)
                && let Some(pos) = pos
            {
                let inverse = map.inverse();
                let continuing = self.drawing;
                if !continuing {
                    let start = ui.input(|i| i.pointer.press_origin()).unwrap_or(pos);
                    self.shot.lines.push(Ink { color: hex(self.palette[self.color]), width: 3.6 / scale, points: vec![inverse.transform_pos(surface.clamp(start))] });
                    self.drawing = true;
                    self.redo.clear();
                }
                let line = self.shot.lines.last_mut().unwrap();
                let mut sample = |point| {
                    let v = inverse.transform_pos(surface.clamp(point));
                    if line.points.last().unwrap().distance(v) * scale > 0.5 {
                        line.points.push(v);
                    }
                };
                // Preserve pen samples between frames, especially on fast curves.
                if continuing {
                    ui.input(|i| {
                        for event in &i.events {
                            if let egui::Event::PointerMoved(pt) = event {
                                sample(*pt);
                            }
                        }
                    });
                }
                sample(pos);
            }
            if !held {
                self.drawing = false;
            }
            let ink = p.with_clip_rect(surface.intersect(p.clip_rect()));
            for line in &self.shot.lines {
                let weight = line.width * scale;
                let points: Vec<_> = line.points.iter().map(|v| map.transform_pos(*v)).collect();
                ink.circle_filled(points[0], weight / 2., line.color);
                if points.len() > 1 {
                    ink.circle_filled(*points.last().unwrap(), weight / 2., line.color);
                    ink.add(egui::Shape::line(points, Stroke::new(weight, line.color)));
                }
            }
            if area.hovered()
                && let Some(mouse) = area.hover_pos()
            {
                p.circle(mouse, 4., hex(self.palette[self.color]), Stroke::new(1.5, Color32::WHITE));
            }
        } else {
            let map = RectTransform::from_to(bounds, frame);
            let r = map.transform_rect(self.shot.crop);
            let corners = [(r.min, r.max), (r.right_top(), r.left_bottom()), (r.max, r.min), (r.left_bottom(), r.right_top())];
            if let Some(mouse) = area.hover_pos()
                && let Some(i) = corners.iter().position(|(v, _)| v.distance(mouse) < 13.)
            {
                ui.ctx().set_cursor_icon(if i % 2 == 0 { CursorIcon::ResizeNwSe } else { CursorIcon::ResizeNeSw });
            }
            if held
                && self.anchor.is_none()
                && let Some(pos) = pos
            {
                let origin = ui.input(|i| i.pointer.press_origin()).unwrap_or(pos);
                let start = corners.iter().find(|(v, _)| v.distance(origin) < 13.).map_or(origin, |(_, v)| *v);
                self.anchor = Some(map.inverse().transform_pos(frame.clamp(start)).round());
            }
            if let (Some(origin), Some(pos)) = (self.anchor, pos) {
                let crop = Rect::from_two_pos(origin, map.inverse().transform_pos(pos).round()).intersect(bounds);
                if crop.width() >= 8. && crop.height() >= 8. && crop != self.shot.crop {
                    self.shot.crop = crop;
                    self.shot.lines.clear();
                    self.redo.clear();
                }
            }
            if !held {
                self.anchor = None;
            }
            let r = map.transform_rect(self.shot.crop);
            let dim = Color32::from_black_alpha((116. * q) as u8);
            for panel in [
                Rect::from_min_max(frame.min, pos2(frame.right(), r.top())),
                Rect::from_min_max(pos2(frame.left(), r.bottom()), frame.max),
                Rect::from_min_max(pos2(frame.left(), r.top()), r.left_bottom()),
                Rect::from_min_max(r.right_top(), pos2(frame.right(), r.bottom())),
            ] {
                p.rect_filled(panel, 0., dim);
            }
            let blue = hex(0x3979ed);
            p.rect_stroke(r, 0., Stroke::new(1.7, alpha(blue, q)), StrokeKind::Inside);
            for v in [r.min, r.right_top(), r.left_bottom(), r.max] {
                p.circle(v, 4.5, Color32::WHITE, Stroke::new(1.7, blue));
            }
        }

        let mut bar = p.clone();
        bar.multiply_opacity(q);
        let (w, h) = (self.shot.crop.width(), self.shot.crop.height());
        let title = if editing {
            "Draw to mark up".into()
        } else if self.shot.crop == bounds {
            "Drag to select an area".into()
        } else {
            format!("{w} × {h} px")
        };
        let g = galley(ui, &title, sans(13., 550), t.text);
        let head = Rect::from_center_size(pos2(rect.center().x, rect.top() + 36. - 8. * (1. - q)), vec2(g.size().x + 143., 38.));
        pill(&bar, &t, head);
        put(&bar, head.left_center() + vec2(15., 0.), Align2::LEFT_CENTER, g);
        let cancel = Rect::from_center_size(head.right_center() - vec2(62., 0.), vec2(112., 28.));
        let esc = ui.interact(cancel, ui.scope_id().with("capture-cancel"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        bar.rect_filled(cancel, cr(14.), if esc.hovered() { t.bg3 } else { t.bg2 });
        put(&bar, cancel.center(), Align2::CENTER_CENTER, galley(ui, "Esc to cancel", sans(12., 500), t.text2));
        if esc.clicked() {
            return Action::Cancel;
        }

        let compact = rect.width() < 490.;
        let gap = if compact { ((rect.width() - 198.) / 7.).clamp(18., 24.) } else { 30. };
        let palette = COLORS.len() as f32 * gap;
        let width = if editing { palette + 192. } else { 230. };
        let dock = Rect::from_center_size(pos2(rect.center().x, rect.bottom() - 44. + 12. * (1. - q)), vec2(width, 50.));
        pill(&bar, &t, dock);
        let y = dock.center().y;
        let primary = Rect::from_center_size(pos2(dock.right() - 53., y), vec2(90., 36.));
        let go = button(ui, &bar, &t, primary, if editing { "Attach" } else { "Capture" }, true)
            || (!ui.ctx().egui_wants_keyboard_input() && ui.input(|i| i.key_pressed(egui::Key::Enter)));
        if !editing {
            if button(ui, &bar, &t, Rect::from_center_size(pos2(dock.left() + 66., y), vec2(112., 36.)), "Full view", false) {
                if self.shot.crop != bounds {
                    self.shot.lines.clear();
                    self.redo.clear();
                }
                self.shot.crop = bounds;
            }
            if go {
                self.editing = Some(now);
                self.anchor = None;
                ui.ctx().request_repaint();
            }
        } else {
            for (i, rgb) in self.palette.iter().enumerate() {
                let center = pos2(dock.left() + 12. + gap * (i as f32 + 0.5), y);
                let resp = ui.interact(Rect::from_center_size(center, vec2(gap, 32.)), ui.scope_id().with(("ink", i)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
                if resp.clicked() {
                    self.color = i;
                }
                let active = widgets::anim(ui, resp.id.with("active"), i == self.color, 0.14);
                let color = hex(*rgb);
                bar.circle(center, if resp.hovered() { 10. } else { 9. }, color, Stroke::new(1., t.line2));
                bar.circle_stroke(center, 11. + active, Stroke::new(1.8, alpha(if i == 6 { t.text } else { color }, active)));
            }
            // Undo and Redo arrows, just left of Attach.
            let typing = ui.ctx().egui_wants_keyboard_input();
            let (undo_key, redo_key) = ui.input(|i| {
                let cmd = i.modifiers.command;
                let shift = i.modifiers.shift;
                (cmd && !shift && i.key_pressed(egui::Key::Z), cmd && ((shift && i.key_pressed(egui::Key::Z)) || i.key_pressed(egui::Key::Y)))
            });
            let arrow = |center: Pos2, salt: &str, svg: &'static str, tip: &str, enabled: bool| {
                let resp = ui.interact(Rect::from_center_size(center, vec2(32., 32.)), ui.scope_id().with(salt), Sense::click()).on_hover_text(tip);
                if enabled && resp.hovered() {
                    ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                    bar.circle_filled(center, 15., t.bg2);
                }
                paint(&bar, svg, center, 18., if enabled { t.text } else { t.muted });
                enabled && resp.clicked()
            };
            let can_undo = !self.shot.lines.is_empty();
            let can_redo = !self.redo.is_empty();
            let undo = arrow(pos2(primary.left() - 52., y), "undo-ink", icons::UNDO2, "Undo last stroke", can_undo);
            let redo = arrow(pos2(primary.left() - 20., y), "redo-ink", icons::REDO2, "Redo stroke", can_redo);
            if (undo || (!typing && undo_key))
                && let Some(line) = self.shot.lines.pop()
            {
                self.redo.push(line);
                self.drawing = false;
            }
            if (redo || (!typing && redo_key))
                && let Some(line) = self.redo.pop()
            {
                self.shot.lines.push(line);
                self.drawing = false;
            }
            if go {
                return Action::Attach;
            }
        }
        Action::None
    }
}

fn pill(p: &Painter, t: &Theme, r: Rect) {
    widgets::shadows(p, r, cr(25.), &t.shadow_sm());
    p.rect(r, cr(25.), t.raised, Stroke::new(1., t.line), StrokeKind::Inside);
}

fn button(ui: &Ui, p: &Painter, t: &Theme, r: Rect, label: &str, primary: bool) -> bool {
    let resp = ui.interact(r, ui.scope_id().with(label), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    let h = widgets::anim(ui, resp.id.with("hover"), resp.hovered(), 0.14);
    let bg = if primary { lerp_color(t.accent, t.accent_hover, h) } else { alpha(t.bg3, h) };
    p.rect_filled(r, cr(18.), bg);
    put(p, r.center(), Align2::CENTER_CENTER, galley(ui, label, sans(13., 550), if primary { t.on_accent } else { t.text }));
    resp.clicked()
}

impl ChatState {
    pub(crate) fn capture_stage(&mut self, ui: &mut Ui, body: Rect, design: u32, tab: &str) -> bool {
        let key = (design, self.designs.get(&design).and_then(|d| d.current));
        let Some(capture) = self.capture.as_mut() else { return false };
        if capture.key != key || capture.shot.tab != tab || self.list || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.capture = None;
            return false;
        }
        match capture.show(ui, body) {
            Action::None => {}
            Action::Cancel => self.capture = None,
            Action::Attach => {
                let shot = self.capture.take().unwrap().shot;
                self.drafts.entry(key).or_default().load(ui.ctx(), Some(vec![Source::Screenshot(shot)]));
                ui.ctx().memory_mut(|m| m.request_focus(gid("composer-text")));
                ui.ctx().request_repaint();
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crop_and_ink_are_in_source_pixels() {
        let shot = Shot {
            pixels: image::RgbaImage::from_fn(101, 64, |x, y| image::Rgba([x as u8, y as u8, 0, 255])),
            cam: Camera::iso(),
            tab: "model",
            crop: Rect::from_min_max(pos2(12., 8.), pos2(84., 60.)),
            lines: vec![
                Ink { color: Color32::RED, width: 4., points: vec![pos2(15., 16.), pos2(60., 16.)] },
                Ink { color: Color32::BLUE, width: 6., points: vec![pos2(20., 22.)] },
            ],
        };
        let (image, info) = shot.render().unwrap();
        assert_eq!(image.dimensions(), (72, 52));
        assert_eq!(image.get_pixel(0, 0).0, [12, 8, 0, 255]);
        assert_eq!(image.get_pixel(12, 8).0, [255, 0, 0, 255]);
        assert_eq!(image.get_pixel(8, 14).0, [0, 0, 255, 255]);
        assert!(info.contains("distance 200.000 mm"));
        assert!(info.contains("x=12, y=8, width=72, height=52"));
        assert!(info.contains("vertical FOV 32.00 degrees"));
    }
}
