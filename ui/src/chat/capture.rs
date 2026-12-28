//! Take a screenshot of the 3D view: an area of it is dragged out, over all that is on it, then
//! marked up and attached. The picture is of the model alone, as it was when the area was let go. What is captured is drawn again at a high resolution, not cut from the screen.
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
    /// The view, from when it was at rest.
    frozen: Option<Frozen>,
    /// When it was attached or left: what is left of it fades over the view.
    left: Option<f64>,
}

impl Capture {
    fn begin(key: (u32, Option<u64>), born: f64) -> Self {
        Self { key, born, frozen: None, left: None }
    }
}

/// How long the selection's UI takes to appear, seconds.
const APPEAR: f32 = 0.18;

/// The smallest area worth taking, in source pixels.
const LEAST: f32 = 8.;

/// How long the longer side of what is captured is drawn, in pixels.
const SHARP: f32 = 2048.;

/// How a screenshot ends.
enum End {
    Attach,
    Leave,
}

struct Frozen {
    shot: Shot,
    /// What the view showed, to draw the crop from, and its picture.
    scene: Scene,
    pixels: image::RgbaImage,
    texture: egui::TextureHandle,
    /// The crop drawn again, once captured.
    sharp: Option<egui::TextureHandle>,
    born: f64,
    /// The area being dragged out, and where from. Let go, it is taken.
    area: Option<Rect>,
    from: Option<Pos2>,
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
        Some(Self { shot, scene, pixels, texture, sharp: None, born, area: None, from: None, editing: None, color: 0, palette, drawing: false, redo: vec![] })
    }

    /// The view as it is now, which may have moved on since. (Not at another size: the area is in
    /// its pixels.)
    fn renew(&mut self, ctx: &egui::Context, view: &View, rs: &egui_wgpu::RenderState) {
        if let Some((pixels, scene)) = view.target.as_ref().and_then(|x| x.snapshot(rs)).zip(view.last.clone())
            && pixels.dimensions() == self.pixels.dimensions()
        {
            self.texture = picture(ctx, &pixels);
            self.shot.cam = scene.cam;
            (self.pixels, self.scene) = (pixels, scene);
        }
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

    /// Draw it, and take its input. Returns what is to become of it, once that is known. The live
    /// view is under it until there is an area.
    fn show(&mut self, ui: &mut Ui, rect: Rect) -> Option<End> {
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
        if editing {
            p.rect_filled(rect, 0., t.bg1);
        }
        let frame = fit(bounds, rect);
        let mut surface = frame;
        if editing {
            let full = Rect::from_min_max(Pos2::ZERO, pos2(1., 1.));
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
            if area.hovered() || held {
                ui.ctx().set_cursor_icon(CursorIcon::Crosshair);
            }
            self.select(ui, &p, frame, (held || released).then_some(pos).flatten(), q);
            if !held && self.from.take().is_some() && let Some(crop) = self.area {
                self.shot.crop = crop;
                self.editing = Some(now);
                ui.ctx().request_repaint();
            }
        }

        let mut bar = p.clone();
        bar.multiply_opacity(q);
        let size = self.area.map(|r| format!("{} × {} px", r.width(), r.height())).unwrap_or_default();
        let at = if editing { 2 } else if self.area.is_some() { 1 } else { 0 };
        if heading(ui, &bar, &t, rect, &size, at, self.born, q) {
            return Some(End::Leave);
        }
        if !editing {
            return None;
        }
        let enter = !ui.ctx().egui_wants_keyboard_input() && ui.input(|i| i.key_pressed(egui::Key::Enter));

        let compact = rect.width() < 436.;
        let gap = if compact { ((rect.width() - 144.) / 7.).clamp(18., 24.) } else { 30. };
        let palette = COLORS.len() as f32 * gap;
        bar.multiply_opacity(edit);
        let dock = Rect::from_center_size(pos2(rect.center().x, rect.bottom() - 44. + 12. * (1. - edit)), vec2(palette + 138., 50.));
        pill(ui, &bar, &t, dock, "capture-dock");
        let y = dock.center().y;
        let primary = Rect::from_center_size(pos2(dock.right() - 25., y), vec2(36., 36.));
        let go = attach(ui, &bar, &t, primary) || enter;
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
        // Undo and Redo arrows, just left of it.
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
            if enabled {
                widgets::ring(&bar, &resp, Rect::from_center_size(center, vec2(30., 30.)), 15., t.accent);
            }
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
        go.then_some(End::Attach)
    }

    /// Drag out the area, and draw it. `to` is where the pointer is while it is held down.
    fn select(&mut self, ui: &Ui, p: &Painter, frame: Rect, to: Option<Pos2>, q: f32) {
        let bounds = self.shot.bounds();
        let map = RectTransform::from_to(bounds, frame);
        if let Some(to) = to {
            let inverse = map.inverse();
            let from = *self.from.get_or_insert_with(|| inverse.transform_pos(frame.clamp(ui.input(|i| i.pointer.press_origin()).unwrap_or(to))));
            let r = Rect::from_two_pos(from.round(), inverse.transform_pos(to).round()).intersect(bounds);
            self.area = (r.width() >= LEAST && r.height() >= LEAST).then_some(r);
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
        // The line's shadow, soft to either side of it, then the line.
        for (width, a) in [(11., 10), (8.5, 16), (6., 26)] {
            p.rect_stroke(r.translate(vec2(0., 1.)), cr(2.), Stroke::new(width, Color32::from_black_alpha(a)), StrokeKind::Middle);
        }
        p.rect_stroke(r, 0., Stroke::new(3., Color32::WHITE), StrokeKind::Middle);
    }
}

fn picture(ctx: &egui::Context, pixels: &image::RgbaImage) -> egui::TextureHandle {
    let size = [pixels.width() as usize, pixels.height() as usize];
    ctx.load_texture("Captured view", egui::ColorImage::from_rgba_unmultiplied(size, pixels), Default::default())
}

/// The bar at the top: what to do, and a cross that leaves it all (true when pressed). It says one
/// thing after another: to drag, how large the area is (`size`), to draw; `at` is which of them.
/// `born` tells one screenshot from the next.
#[allow(clippy::too_many_arguments)]
fn heading(ui: &Ui, bar: &Painter, t: &Theme, rect: Rect, size: &str, at: usize, born: f64, q: f32) -> bool {
    const PAD: f32 = 18.;
    const CROSS: f32 = 26.;
    let font = || sans(13., 550);
    let id = ui.scope_id().with(("capture-head", born.to_bits()));
    let says = ["Drag to select an area", size, "Draw to mark up"].map(|s| galley(ui, s, font(), t.text));
    // (As wide for any size, so it stays still while the area is dragged.)
    let words = if at == 1 { says[1].size().x.max(widgets::text_width(ui, "0000 × 0000 px", font())) } else { says[at].size().x };
    let words = widgets::tween(ui.ctx(), id.with("words"), words, 0.24, widgets::ease);
    let head = Rect::from_center_size(pos2(rect.center().x, rect.top() + 40. - 12. * (1. - q)), vec2(PAD + words + 8. + CROSS + 6., 38.));
    pill(ui, bar, t, head, "capture-head");
    let c = pos2(head.left() + PAD + words / 2., head.center().y);
    for (i, g) in says.into_iter().enumerate() {
        // (What was said goes up as what is said now comes from below.)
        let k = widgets::tween(ui.ctx(), id.with(i), if i == at { 1. } else { 0. }, 0.24, widgets::ease);
        if k > 0. {
            let mut p = bar.with_clip_rect(head.intersect(bar.clip_rect()));
            p.multiply_opacity(k * k);
            put(&p, c + vec2(0., if i < at { -8. } else { 8. } * (1. - k)), Align2::CENTER_CENTER, g);
        }
    }
    let cross = pos2(head.right() - 6. - CROSS / 2., c.y);
    let resp = ui.interact(Rect::from_center_size(cross, vec2(CROSS, CROSS)), ui.scope_id().with("capture-leave"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand).on_hover_text("Cancel (Esc)");
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Cancel screenshot"));
    let h = widgets::anim(ui, resp.id.with("hover"), resp.hovered(), 0.14);
    bar.circle_filled(cross, CROSS / 2., alpha(t.bg2, h));
    paint(bar, icons::X, cross, 15., lerp_color(t.text2, t.text, h));
    widgets::ring(bar, &resp, Rect::from_center_size(cross, vec2(CROSS, CROSS)), CROSS / 2., t.accent);
    resp.clicked()
}

/// How dark the view is outside the area.
fn dim(q: f32) -> Color32 {
    Color32::from_black_alpha((116. * q) as u8)
}

/// What there is to see until the view is at rest and frozen: the same as after, with nothing
/// dragged yet. (A press on it carries over.) True when it is left.
fn opening(ui: &Ui, rect: Rect, born: f64) -> bool {
    let t = theme(ui.ctx());
    let q = played(ui.ctx(), born, APPEAR, EASE);
    let p = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
    p.rect_filled(rect, 0., dim(q));
    if ui.interact(rect, ui.scope_id().with("capture-canvas"), Sense::click_and_drag()).hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::Crosshair);
    }
    let mut bar = p.clone();
    bar.multiply_opacity(q);
    heading(ui, &bar, &t, rect, "", 0, born, q)
}

/// A bar over the frozen view, which presses on it do not reach.
fn pill(ui: &Ui, p: &Painter, t: &Theme, r: Rect, salt: &str) {
    let _ = ui.interact(r, ui.scope_id().with(salt), Sense::click_and_drag());
    widgets::shadows(p, r, cr(25.), &t.shadow_sm());
    p.rect(r, cr(25.), t.raised, Stroke::new(1., t.line), StrokeKind::Inside);
}

/// The round button that is done with it.
fn attach(ui: &Ui, p: &Painter, t: &Theme, r: Rect) -> bool {
    let resp = ui.interact(r, ui.scope_id().with("capture-attach"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand).on_hover_text("Attach to the chat");
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Attach"));
    let h = widgets::anim(ui, resp.id.with("hover"), resp.hovered(), 0.14);
    p.circle_filled(r.center(), r.width() / 2., lerp_color(t.accent, t.accent_hover, h));
    paint(p, icons::CHECK, r.center(), 18., t.on_accent);
    widgets::ring(p, &resp, r, r.width() / 2., t.accent);
    resp.clicked()
}

impl ChatState {
    /// A screenshot is being taken.
    pub(crate) fn capturing(&self) -> bool {
        self.capture.as_ref().is_some_and(|c| c.left.is_none())
    }

    /// Take a screenshot of `design`'s view, for the chat that is open.
    pub(crate) fn begin_capture(&mut self, design: u32, now: f64) {
        self.list = false;
        self.picker = None;
        self.capture = Some(Capture::begin((design, self.designs.get(&design).and_then(|d| d.current)), now));
    }

    /// Ploceus works in `design`'s chat that is open: nothing can be attached until it is done.
    pub(crate) fn at_work(&self, design: u32) -> bool {
        self.running_in(design, self.designs.get(&design).and_then(|d| d.current))
    }

    /// It has its area, and is being marked up: there is no more of the view to see.
    pub(crate) fn capture_marking(&self) -> bool {
        self.capture.as_ref().is_some_and(|c| c.left.is_none() && c.frozen.as_ref().is_some_and(|f| f.editing.is_some()))
    }

    pub(crate) fn leave_capture(&mut self, now: f64) {
        if let Some(c) = self.capture.as_mut().filter(|c| c.left.is_none()) {
            c.left = Some(now);
        }
    }

    /// The screenshot being taken, over the 3D view in `body`. `view` is the live view, drawn
    /// under this, while it is at rest. Returns what to tell the user, if anything.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn capture_stage(&mut self, ui: &mut Ui, body: Rect, design: u32, view: Option<&View>, renderer: Option<&mut Renderer>, rs: Option<&egui_wgpu::RenderState>) -> Option<String> {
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
            f.from = None;
            f.show(&mut ui, body);
            return None;
        }
        let Some(f) = c.frozen.as_mut() else {
            c.frozen = view.zip(rs).and_then(|(v, rs)| Frozen::new(ui.ctx(), v, rs, c.born));
            if opening(ui, body, c.born) {
                c.left = Some(now);
            }
            ui.ctx().request_repaint();
            if c.frozen.is_none() && now - c.born > 3. {
                self.capture = None;
                return Some("The 3D view is still loading. Try capturing again.".into());
            }
            return None;
        };
        let end = f.show(ui, body);
        if f.editing.is_some() && f.sharp.is_none() {
            if let Some((view, rs)) = view.zip(rs) {
                f.renew(ui.ctx(), view, rs);
            }
            f.sharpen(ui.ctx(), renderer, rs);
        }
        if end.is_some() {
            c.left = Some(now);
            ui.ctx().request_repaint();
        }
        if let Some(End::Attach) = end {
            self.shot = true;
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
}
