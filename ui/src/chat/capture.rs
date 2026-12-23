//! Take a screenshot of the 3D view. The tools over the view slide out of it
//! (`model_view::show`); then the view is frozen, an area of it dragged out, marked
//! up and attached. What is captured is drawn again at a high resolution, not cut from the screen.
//! Crops and pen strokes live in the view's own pixels even when the window is resized.
use super::*;
use crate::viewer::{Camera, Renderer, Scene, View};
use egui::emath::RectTransform;
use resvg::tiny_skia as sk;

const COLORS: [u32; 7] = [0xf04445, 0xff982e, 0xffd336, 0x16b578, 0x3084ff, 0x9951ed, 0x202126];

#[derive(Clone)]
struct Ink {
    color: Color32,
    width: f32,
    points: Vec<Pos2>,
}

#[derive(Clone)]
pub(super) struct Shot {
    /// The view it is of, in pixels.
    view: egui::Vec2,
    cam: Camera,
    crop: Rect,
    /// The crop, drawn at a size of its own.
    image: image::RgbaImage,
    lines: Vec<Ink>,
}

impl Shot {
    fn bounds(&self) -> Rect {
        Rect::from_min_size(Pos2::ZERO, self.view)
    }

    /// Image pixels to a source pixel.
    fn scale(&self) -> f32 {
        self.image.width() as f32 / self.crop.width()
    }

    fn info(&self) -> String {
        let c = self.cam;
        let frame = self.bounds();
        let fov = c.vfov(frame.aspect_ratio());
        let scale = 2. * c.dist * (0.5 * fov).tan() / frame.height();
        let vector = |v: glam::Vec3| format!("({:.3}, {:.3}, {:.3})", v.x, v.y, v.z);
        let (_, ray) = c.ray(self.crop.center(), frame.size());
        format!(
            "Model viewport screenshot. World coordinates in mm, Z up. Camera eye {}, target {}, distance {:.3} mm, vertical FOV {:.2} degrees, {:.5} mm/source pixel at target depth. Source {} x {} px, crop from top left (x={}, y={}, width={}, height={}) px, drawn at {} x {} px ({:.3} image pixels/source pixel). Crop center viewing direction {}. {}",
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
            self.image.width(),
            self.image.height(),
            self.scale(),
            vector(ray),
            if self.lines.is_empty() { "" } else { "Freehand marks are user annotations, not part geometry." }
        )
    }

    /// Flatten on the attachment worker, independently of UI scaling or clipping.
    pub(super) fn render(self) -> Result<(image::RgbaImage, String), String> {
        let info = self.info();
        let (r, k) = (self.crop, self.scale());
        let mut out = self.image;
        let (w, h) = out.dimensions();
        let mut canvas = sk::PixmapMut::from_bytes(out.as_mut(), w, h).ok_or("Empty screenshot")?;
        for line in self.lines {
            let mut brush = sk::Paint::default();
            let [a, b, c, _] = line.color.to_array();
            brush.set_color_rgba8(a, b, c, 255);
            let start = (line.points[0] - r.min) * k;
            if line.points.len() == 1 {
                if let Some(dot) = sk::PathBuilder::from_circle(start.x, start.y, line.width * k / 2.) {
                    canvas.fill_path(&dot, &brush, sk::FillRule::Winding, Default::default(), None);
                }
                continue;
            }
            let mut path = sk::PathBuilder::new();
            path.move_to(start.x, start.y);
            for pt in &line.points[1..] {
                let v = (*pt - r.min) * k;
                path.line_to(v.x, v.y);
            }
            if let Some(path) = path.finish() {
                let stroke = sk::Stroke { width: line.width * k, line_cap: sk::LineCap::Round, line_join: sk::LineJoin::Round, ..Default::default() };
                canvas.stroke_path(&path, &brush, &stroke, Default::default(), None);
            }
        }
        Ok((out, info))
    }
}

/// A screenshot being taken, from the moment it is asked for until it has faded from the view.
pub(super) struct Capture {
    key: (u32, Option<u64>),
    born: f64,
    /// The view, once it is at rest.
    frozen: Option<Frozen>,
    /// When it was attached or left: what is left of it fades over the view.
    left: Option<f64>,
}

impl Capture {
    pub(super) fn begin(key: (u32, Option<u64>), born: f64) -> Self {
        Self { key, born, frozen: None, left: None }
    }
}

/// How a press moves the selection's edges: each axis its low edge (-1), its high one (1) or
/// neither; neither on both moves it whole.
#[derive(Clone, Copy)]
struct Hold {
    edges: [i8; 2],
    from: Rect,
    at: Pos2,
}

impl Hold {
    /// The selection with the pointer at `to`, kept inside `bounds`.
    fn moved(&self, to: Pos2, bounds: Rect) -> Rect {
        let d = to - self.at;
        if self.edges == [0, 0] {
            let r = self.from;
            let d = vec2(d.x.clamp(bounds.left() - r.left(), bounds.right() - r.right()), d.y.clamp(bounds.top() - r.top(), bounds.bottom() - r.bottom()));
            return Rect::from_min_size((r.min + d).round(), r.size());
        }
        let (mut a, mut b) = (self.from.min, self.from.max);
        for (axis, edge) in self.edges.into_iter().enumerate() {
            match edge {
                -1 => a[axis] += d[axis],
                1 => b[axis] += d[axis],
                _ => {}
            }
        }
        // (Dragged past the other side, it turns over.)
        Rect::from_two_pos(a.round(), b.round()).intersect(bounds)
    }
}

/// How long the selection's UI takes to appear, seconds.
const APPEAR: f32 = 0.18;

/// The smallest area worth taking, in source pixels.
const LEAST: f32 = 8.;

/// How long the longer side of what is captured is drawn, in pixels.
const SHARP: f32 = 2048.;

struct Frozen {
    shot: Shot,
    /// What the view showed, to draw the crop from, and its picture.
    scene: Scene,
    pixels: image::RgbaImage,
    texture: egui::TextureHandle,
    /// The crop drawn again, once captured.
    sharp: Option<egui::TextureHandle>,
    born: f64,
    /// The area dragged out, none at first.
    area: Option<Rect>,
    hold: Option<Hold>,
    editing: Option<f64>,
    color: usize,
    palette: [u32; 7],
    drawing: bool,
    /// Strokes taken back by Undo, newest last; a new stroke clears them.
    redo: Vec<Ink>,
}

impl Frozen {
    fn new(ctx: &egui::Context, view: &View, rs: &egui_wgpu::RenderState, born: f64) -> Option<Self> {
        let pixels = view.target.as_ref()?.snapshot(rs)?;
        let (w, h) = pixels.dimensions();
        let scene = view.last.clone()?;
        let texture = picture(ctx, &pixels);
        let size = vec2(w as _, h as _);
        let shot = Shot { view: size, cam: scene.cam, crop: Rect::from_min_size(Pos2::ZERO, size), image: Default::default(), lines: vec![] };
        let mut palette = COLORS;
        if theme(ctx).dark {
            palette[6] = 0xf9fafc;
        }
        Some(Self { shot, scene, pixels, texture, sharp: None, born, area: None, hold: None, editing: None, color: 0, palette, drawing: false, redo: vec![] })
    }

    /// Draw what was captured again, sharp at any size. (Cut from the screen's pixels if it can't be.)
    fn sharpen(&mut self, ctx: &egui::Context, renderer: Option<&mut Renderer>, rs: Option<&egui_wgpu::RenderState>) {
        let r = self.shot.crop;
        let k = (SHARP / r.width().max(r.height())).max(1.);
        let size = (r.size() * k).round();
        let drawn = renderer.zip(rs).and_then(|(g, rs)| g.capture(rs, &self.scene, r, [size.x as u32, size.y as u32]));
        self.shot.image = drawn.unwrap_or_else(|| image::imageops::crop_imm(&self.pixels, r.left() as _, r.top() as _, r.width() as _, r.height() as _).to_image());
        self.sharp = Some(picture(ctx, &self.shot.image));
    }

    /// Draw it, and take its input. True when it is to be attached. `live`: over the live view,
    /// which the tools are still leaving, and not the picture of it.
    fn show(&mut self, ui: &mut Ui, rect: Rect, live: bool) -> bool {
        let t = theme(ui.ctx());
        let p = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
        let now = now(ui.ctx());
        let q = played(ui.ctx(), self.born, APPEAR, EASE);
        let editing = self.editing.is_some();
        let edit = self.editing.map_or(0., |at| played(ui.ctx(), at, 0.26, EASE));
        let bounds = self.shot.bounds();
        let fit = |src: Rect, area: Rect| {
            let s = (area.width() / src.width()).min(area.height() / src.height()).max(0.001);
            Rect::from_center_size(area.center(), src.size() * s)
        };
        if editing || !live {
            p.rect_filled(rect, 0., t.bg1);
        }
        let frame = fit(bounds, rect);
        let full = Rect::from_min_max(Pos2::ZERO, pos2(1., 1.));
        let mut surface = frame;
        if editing {
            let start = RectTransform::from_to(bounds, frame).transform_rect(self.shot.crop);
            let dest = fit(self.shot.crop, rect.shrink2(vec2(24., 82.)));
            surface = Rect::from_min_max(start.min.lerp(dest.min, edit), start.max.lerp(dest.max, edit));
            let (texture, uv) = match &self.sharp {
                Some(sharp) => (sharp, full),
                None => (&self.texture, RectTransform::from_to(bounds, full).transform_rect(self.shot.crop)),
            };
            widgets::shadows(&p, surface, cr(9.), &t.shadow_sm());
            p.add(egui::epaint::RectShape::filled(surface, cr(9.), Color32::WHITE).with_texture(texture.id(), uv));
            p.rect_stroke(surface, cr(9.), Stroke::new(1., t.line2), StrokeKind::Outside);
        } else if !live {
            p.image(self.texture.id(), frame, full, Color32::WHITE);
        }
        let area = ui.interact(surface, ui.scope_id().with("capture-canvas"), Sense::click_and_drag());
        if editing && (area.hovered() || area.dragged()) {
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
            self.select(ui, &p, &area, frame, held.then_some(pos).flatten(), q);
        }

        let mut bar = p.clone();
        bar.multiply_opacity(q);
        let title = match self.area {
            _ if editing => "Draw to mark up".into(),
            None => START.into(),
            Some(r) => format!("{} × {} px", r.width(), r.height()),
        };
        let head = heading(ui, &bar, &t, rect, &title, !editing, q);
        let enter = !ui.ctx().egui_wants_keyboard_input() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        if !editing {
            if (button(ui, &bar, &t, capture_at(head), "Capture", self.area.is_some()) || enter)
                && let Some(crop) = self.area
            {
                self.shot.crop = crop;
                self.editing = Some(now);
                self.hold = None;
                ui.ctx().request_repaint();
            }
            return false;
        }

        let compact = rect.width() < 490.;
        let gap = if compact { ((rect.width() - 198.) / 7.).clamp(18., 24.) } else { 30. };
        let palette = COLORS.len() as f32 * gap;
        bar.multiply_opacity(edit);
        let dock = Rect::from_center_size(pos2(rect.center().x, rect.bottom() - 44. + 12. * (1. - edit)), vec2(palette + 192., 50.));
        pill(ui, &bar, &t, dock, "capture-dock");
        let y = dock.center().y;
        let primary = Rect::from_center_size(pos2(dock.right() - 53., y), vec2(90., 36.));
        let go = button(ui, &bar, &t, primary, "Attach", true) || enter;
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
        go
    }

    /// Drag out the area, move it, or size it by its edges and corners, and draw it. `to` is where
    /// the pointer is while it is held down.
    fn select(&mut self, ui: &Ui, p: &Painter, resp: &egui::Response, frame: Rect, to: Option<Pos2>, q: f32) {
        let bounds = self.shot.bounds();
        let map = RectTransform::from_to(bounds, frame);
        // What a press at `at` would take hold of: a corner, an edge, the inside, or nothing.
        let grip = |at: Pos2| {
            let r = map.transform_rect(self.area?);
            let near = |v: f32, lo: f32, hi: f32, reach: f32| if (v - lo).abs().min((v - hi).abs()) > reach { 0 } else if (v - lo).abs() < (v - hi).abs() { -1 } else { 1 };
            let corner = [near(at.x, r.left(), r.right(), 18.), near(at.y, r.top(), r.bottom(), 18.)];
            if !corner.contains(&0) {
                return Some(corner);
            }
            let edge = [near(at.x, r.left(), r.right(), 8.), near(at.y, r.top(), r.bottom(), 8.)];
            r.expand(8.).contains(at).then_some(edge)
        };
        if let Some(edges) = self.hold.map(|h| Some(h.edges)).or_else(|| resp.hover_pos().map(grip)) {
            ui.ctx().set_cursor_icon(match edges {
                Some([0, 0]) if self.hold.is_some() => CursorIcon::Grabbing,
                Some([0, 0]) => CursorIcon::Grab,
                Some([_, 0]) => CursorIcon::ResizeHorizontal,
                Some([0, _]) => CursorIcon::ResizeVertical,
                Some([x, y]) if x == y => CursorIcon::ResizeNwSe,
                Some(_) => CursorIcon::ResizeNeSw,
                None => CursorIcon::Crosshair,
            });
        }
        match to {
            Some(to) => {
                let inverse = map.inverse();
                let hold = self.hold.unwrap_or_else(|| {
                    let start = frame.clamp(ui.input(|i| i.pointer.press_origin()).unwrap_or(to));
                    let at = inverse.transform_pos(start);
                    match grip(start).zip(self.area) {
                        Some((edges, from)) => Hold { edges, from, at },
                        // A new one, from here.
                        None => Hold { edges: [1, 1], from: Rect::from_min_max(at, at), at },
                    }
                });
                self.hold = Some(hold);
                let r = hold.moved(inverse.transform_pos(to), bounds);
                self.area = (r.width() >= LEAST && r.height() >= LEAST).then_some(r);
            }
            None => self.hold = None,
        }

        let dim = dim(q);
        let Some(r) = self.area.map(|r| map.transform_rect(r)) else {
            p.rect_filled(frame, 0., dim);
            return;
        };
        for panel in [
            Rect::from_min_max(frame.min, pos2(frame.right(), r.top())),
            Rect::from_min_max(pos2(frame.left(), r.bottom()), frame.max),
            Rect::from_min_max(pos2(frame.left(), r.top()), r.left_bottom()),
            Rect::from_min_max(r.right_top(), pos2(frame.right(), r.bottom())),
        ] {
            p.rect_filled(panel, 0., dim);
        }
        // The line's shadow, soft to either side of it, then the line and its corners.
        for (width, a) in [(11., 10), (8.5, 16), (6., 26)] {
            p.rect_stroke(r.translate(vec2(0., 1.)), cr(2.), Stroke::new(width, Color32::from_black_alpha(a)), StrokeKind::Middle);
        }
        p.rect_stroke(r, 0., Stroke::new(3., Color32::WHITE), StrokeKind::Middle);
        let shadow = [egui::Shadow { offset: [0, 2], blur: 8, spread: 1, color: Color32::from_black_alpha(100) }];
        for v in [r.min, r.right_top(), r.left_bottom(), r.max] {
            widgets::shadows(p, Rect::from_center_size(v, vec2(18., 18.)), cr(9.), &shadow);
            p.circle_filled(v, 9., Color32::WHITE);
        }
    }
}

fn picture(ctx: &egui::Context, pixels: &image::RgbaImage) -> egui::TextureHandle {
    let size = [pixels.width() as usize, pixels.height() as usize];
    ctx.load_texture("Captured view", egui::ColorImage::from_rgba_unmultiplied(size, pixels), Default::default())
}

/// The bar at the top: `title`, and room for the Capture button when it is there.
fn heading(ui: &Ui, bar: &Painter, t: &Theme, rect: Rect, title: &str, capture: bool, q: f32) -> Rect {
    let g = galley(ui, title, sans(13., 550), t.text);
    // (As wide for any size, so it stays still while the area is dragged.)
    let words = if title.ends_with(" px") { g.size().x.max(widgets::text_width(ui, "0000 × 0000 px", sans(13., 550))) } else { g.size().x };
    let words = widgets::tween(ui.ctx(), ui.scope_id().with("capture-words"), words, 0.24, widgets::ease);
    let size = if capture { vec2(words + 18. + 16. + 96. + 7., 50.) } else { vec2(words + 36., 38.) };
    let head = Rect::from_center_size(pos2(rect.center().x, rect.top() + 40. - 12. * (1. - q)), size);
    pill(ui, bar, t, head, "capture-head");
    put(bar, pos2(head.left() + 18. + words / 2., head.center().y), Align2::CENTER_CENTER, g);
    head
}

/// Where the Capture button is on that bar.
fn capture_at(head: Rect) -> Rect {
    Rect::from_center_size(head.right_center() - vec2(7. + 48., 0.), vec2(96., 36.))
}

/// How dark the view is outside the area.
fn dim(q: f32) -> Color32 {
    Color32::from_black_alpha((116. * q) as u8)
}

const START: &str = "Drag to select an area";

/// What there is to see until the view is at rest and frozen: the same as after, with nothing
/// dragged yet. (A press on it carries over.)
fn opening(ui: &Ui, rect: Rect, born: f64) {
    let t = theme(ui.ctx());
    let q = played(ui.ctx(), born, APPEAR, EASE);
    let p = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
    p.rect_filled(rect, 0., dim(q));
    if ui.interact(rect, ui.scope_id().with("capture-canvas"), Sense::click_and_drag()).hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::Crosshair);
    }
    let mut bar = p.clone();
    bar.multiply_opacity(q);
    let head = heading(ui, &bar, &t, rect, START, true, q);
    button(ui, &bar, &t, capture_at(head), "Capture", false);
}

/// A bar over the frozen view, which presses on it do not reach.
fn pill(ui: &Ui, p: &Painter, t: &Theme, r: Rect, salt: &str) {
    let _ = ui.interact(r, ui.scope_id().with(salt), Sense::click_and_drag());
    widgets::shadows(p, r, cr(25.), &t.shadow_sm());
    p.rect(r, cr(25.), t.raised, Stroke::new(1., t.line), StrokeKind::Inside);
}

fn button(ui: &Ui, p: &Painter, t: &Theme, r: Rect, label: &str, enabled: bool) -> bool {
    let resp = ui.interact(r, ui.scope_id().with(label), Sense::click());
    let resp = if enabled { resp.on_hover_cursor(CursorIcon::PointingHand) } else { resp };
    let h = widgets::anim(ui, resp.id.with("hover"), resp.hovered(), 0.14);
    let on = widgets::anim(ui, resp.id.with("on"), enabled, 0.18);
    p.rect_filled(r, cr(18.), lerp_color(t.bg3, lerp_color(t.accent, t.accent_hover, h), on));
    put(p, r.center(), Align2::CENTER_CENTER, galley(ui, label, sans(13., 550), lerp_color(t.muted, t.on_accent, on)));
    enabled && resp.clicked()
}

impl ChatState {
    /// A screenshot is being taken: the tools over the 3D view are out of the way, or on their way.
    pub(crate) fn capturing(&self) -> bool {
        self.capture.as_ref().is_some_and(|c| c.left.is_none())
    }

    /// The view is frozen.
    pub(crate) fn capture_frozen(&self) -> bool {
        self.capture.as_ref().is_some_and(|c| c.left.is_none() && c.frozen.is_some())
    }

    pub(crate) fn leave_capture(&mut self, now: f64) {
        if let Some(c) = self.capture.as_mut().filter(|c| c.left.is_none()) {
            c.left = Some(now);
        }
    }

    /// The screenshot being taken, over the 3D view in `body`. `view` is the live view once it is
    /// at rest, to freeze, and `live` while it is drawn under this. Returns what to tell the user, if anything.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn capture_stage(&mut self, ui: &mut Ui, body: Rect, design: u32, view: Option<&View>, live: bool, renderer: Option<&mut Renderer>, rs: Option<&egui_wgpu::RenderState>) -> Option<String> {
        let key = (design, self.designs.get(&design).and_then(|d| d.current));
        let now = now(ui.ctx());
        if self.list {
            self.leave_capture(now);
        }
        let c = self.capture.as_mut()?;
        if c.key != key {
            self.capture = None;
            return None;
        }
        if let Some(at) = c.left {
            let k = played(ui.ctx(), at, 0.24, EASE);
            let Some(f) = c.frozen.as_mut().filter(|_| k < 1.) else {
                self.capture = None;
                return None;
            };
            let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(body).id_salt("capture-left"));
            ui.disable();
            ui.multiply_opacity(1. - k);
            f.hold = None;
            f.show(&mut ui, body, false);
            return None;
        }
        let Some(f) = c.frozen.as_mut() else {
            c.frozen = view.zip(rs).and_then(|(v, rs)| Frozen::new(ui.ctx(), v, rs, c.born));
            opening(ui, body, c.born);
            ui.ctx().request_repaint();
            if c.frozen.is_none() && now - c.born > 3. {
                self.capture = None;
                return Some("The 3D view is still loading. Try capturing again.".into());
            }
            return None;
        };
        let attach = f.show(ui, body, live);
        if f.editing.is_some() && f.sharp.is_none() {
            f.sharpen(ui.ctx(), renderer, rs);
        }
        if attach {
            c.left = Some(now);
            ui.ctx().memory_mut(|m| m.request_focus(gid("composer-text")));
            let shot = f.shot.clone();
            self.drafts.entry(key).or_default().load(ui.ctx(), Some(vec![Source::Screenshot(shot)]));
            ui.ctx().request_repaint();
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crop_and_ink_are_in_source_pixels() {
        let shot = Shot {
            view: vec2(101., 64.),
            // Twice as fine as the view.
            image: image::RgbaImage::from_fn(144, 104, |x, y| image::Rgba([x as u8, y as u8, 0, 255])),
            cam: Camera::iso(),
            crop: Rect::from_min_max(pos2(12., 8.), pos2(84., 60.)),
            lines: vec![
                Ink { color: Color32::RED, width: 4., points: vec![pos2(15., 16.), pos2(60., 16.)] },
                Ink { color: Color32::BLUE, width: 6., points: vec![pos2(20., 22.)] },
            ],
        };
        let (image, info) = shot.render().unwrap();
        assert_eq!(image.dimensions(), (144, 104));
        assert_eq!(image.get_pixel(3, 5).0, [3, 5, 0, 255]);
        assert_eq!(image.get_pixel(24, 16).0, [255, 0, 0, 255]);
        assert_eq!(image.get_pixel(24, 19).0, [255, 0, 0, 255]);
        assert_eq!(image.get_pixel(24, 21).0, [24, 21, 0, 255]);
        assert_eq!(image.get_pixel(16, 28).0, [0, 0, 255, 255]);
        assert!(info.contains("drawn at 144 x 104 px (2.000 image pixels/source pixel)"));
        assert!(info.contains("distance 200.000 mm"));
        assert!(info.contains("x=12, y=8, width=72, height=52"));
        assert!(info.contains("vertical FOV 32.00 degrees"));
    }

    #[test]
    fn the_selection_is_dragged_out_moved_and_sized() {
        let bounds = Rect::from_min_size(Pos2::ZERO, vec2(200., 100.));
        let from = Rect::from_min_max(pos2(20., 20.), pos2(60., 50.));
        let hold = |edges, at| Hold { edges, from, at };
        // Whole, kept inside.
        assert_eq!(hold([0, 0], pos2(30., 30.)).moved(pos2(40., 25.), bounds), from.translate(vec2(10., -5.)));
        assert_eq!(hold([0, 0], pos2(30., 30.)).moved(pos2(900., -900.), bounds), Rect::from_min_max(pos2(160., 0.), pos2(200., 30.)));
        // By an edge, only that edge; by a corner, past the opposite one.
        assert_eq!(hold([1, 0], pos2(60., 30.)).moved(pos2(80., 90.), bounds), Rect::from_min_max(pos2(20., 20.), pos2(80., 50.)));
        assert_eq!(hold([-1, -1], from.min).moved(pos2(90., 70.), bounds), Rect::from_min_max(pos2(60., 50.), pos2(90., 70.)));
        // A new one, up and to the left of where it began.
        let at = pos2(50., 50.);
        let new = Hold { edges: [1, 1], from: Rect::from_min_max(at, at), at };
        assert_eq!(new.moved(pos2(-10., 10.), bounds), Rect::from_min_max(pos2(0., 10.), at));
    }
}
