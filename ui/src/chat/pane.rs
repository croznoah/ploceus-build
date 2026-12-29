//! A file of the design's folder to look at, in the Files tab: what `papers` makes of it, in place of
//! the editor.

use super::*;
use papers::{Look, Paper};

/// What is between a page and the edges.
const PAD: f32 = 24.0;
/// How wide a page or a text is at the most.
const SHEET: f32 = 880.0;
/// What is kept clear at the foot for the zoom.
const FOOT: f32 = 44.0;
/// What its buttons go through, and how near a picture and a page come. (1: it fits.)
const STEPS: [f32; 11] = [0.5, 0.75, 1.0, 1.25, 1.5, 2.0, 2.5, 3.0, 4.0, 6.0, 8.0];
const NEAREST: [f32; 2] = [8.0, 4.0];

pub(crate) struct Preview {
    path: PathBuf,
    name: String,
    paper: Paper,
    /// What it is by now, while that is read: the one before stays until then.
    next: Option<Paper>,
    cell: Option<(usize, usize)>,
    zoom: Zoom,
    /// Where it is, to grow from.
    pub(crate) at: Rect,
}

impl Preview {
    /// `text`: what is in it, where that is not saved yet.
    pub(crate) fn new(ctx: &egui::Context, path: &Path, text: Option<String>) -> Preview {
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        Preview { paper: papers::read(ctx, path, &name, text), path: path.into(), name, next: None, cell: None, zoom: Zoom::default(), at: Rect::NOTHING }
    }

    /// Text that says more drawn than read, and is shown so until it is to be edited.
    pub(crate) fn drawn(path: &Path) -> bool {
        papers::drawn(&path.to_string_lossy())
    }

    pub(crate) fn of(&self, path: &Path) -> bool {
        self.path == path
    }

    /// The file is another by now.
    pub(crate) fn again(&mut self, ctx: &egui::Context) {
        self.next = Some(papers::read(ctx, &self.path, &self.name, None));
    }

    /// Whether there is something to see large.
    pub(crate) fn there(&self) -> bool {
        !matches!(self.paper, Paper::Coming(_) | Paper::Nothing)
    }

    /// That near (screenshot scenes).
    pub(crate) fn zoom_to(&mut self, k: f32) {
        self.zoom.to = k;
    }

    /// Draw it in `r`. `keys`: the arrows and the like are for it. `away`: it is shown large just now.
    /// Whether it is to be, for a click on it.
    pub(crate) fn show(&mut self, ui: &mut Ui, t: &Theme, r: Rect, keys: bool, away: bool) -> bool {
        for paper in std::iter::once(&mut self.paper).chain(&mut self.next) {
            papers::arrived(paper);
        }
        if self.next.as_ref().is_some_and(|p| !matches!(p, Paper::Coming(_)))
            && let Some(paper) = self.next.take()
        {
            self.paper = paper;
        }
        let whole = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        let mut large = false;
        self.at = r;
        let mut c = widgets::child(ui, r, ("preview", &self.path));
        let wide = (r.width() - 2.0 * PAD).clamp(40.0, SHEET);
        match &mut self.paper {
            Paper::Coming(_) => widgets::spinner(&c, r.center(), 20.0, t.muted),
            Paper::Picture { texture, size } => {
                let room = (r.size() - vec2(2.0 * PAD, 2.0 * PAD + FOOT)).max(vec2(20.0, 20.0));
                let fit = *size * (room.x / size.x).min(room.y / size.y).min(1.0);
                let near = self.zoom.near();
                self.at = self.zoom.show(&mut c, r, fit, NEAREST[0], keys, |ui, q, _| {
                    // (Nearer than it fits, a drag moves it.)
                    large = !near && ui.interact(q, ui.scope_id().with("picture"), Sense::click()).on_hover_cursor(CursorIcon::ZoomIn).clicked();
                    if !away {
                        ui.painter().rect_filled(q, cr(8.0), Color32::WHITE);
                        ui.painter().add(egui::epaint::RectShape::filled(q, cr(8.0), Color32::WHITE).with_texture(texture.id(), whole));
                        ui.painter().rect_stroke(q, cr(8.0), Stroke::new(1.0, t.line2), StrokeKind::Inside);
                    }
                    q
                });
                if !away {
                    self.zoom.controls(&mut c, t, r, NEAREST[0]);
                }
            }
            Paper::Pages(all) => {
                let (at, size) = pictures::stacked(&all.sizes, wide);
                let seen = self.zoom.show(&mut c, r, size, NEAREST[1], keys, |ui, all_of, k| {
                    let at: Vec<Rect> = at.iter().map(|q| Rect::from_min_size(all_of.min + q.min.to_vec2() * k, q.size() * k)).collect();
                    let first = at.iter().position(|q| q.intersects(r)).unwrap_or(0);
                    let end = at.iter().rposition(|q| q.intersects(r)).map_or(first, |n| n + 1);
                    let p = ui.painter();
                    for (n, q) in at.iter().enumerate().take(end).skip(first) {
                        widgets::shadows(p, *q, cr(4.0), &t.shadow_sm());
                        p.rect_filled(*q, cr(4.0), Color32::WHITE);
                        match all.page(n) {
                            Some(tex) => drop(p.add(egui::epaint::RectShape::filled(*q, cr(4.0), Color32::WHITE).with_texture(tex.id(), whole))),
                            None => widgets::spinner(ui, q.intersect(r).center(), 18.0, hex(0x8a8f98)),
                        }
                        p.rect_stroke(*q, cr(4.0), Stroke::new(1.0, t.line2), StrokeKind::Inside);
                    }
                    first..end
                });
                all.want(c.ctx(), seen, wide * self.zoom.to.max(1.0) * c.ctx().pixels_per_point());
                self.zoom.controls(&mut c, t, r, NEAREST[1]);
            }
            Paper::Text { text, look } => scroll(&mut c, keys, |ui| {
                let x = r.center().x - wide / 2.0;
                let top = |ui: &mut Ui, tall: f32| pos2(x, ui.allocate_exact_size(vec2(ui.available_width(), tall + 2.0 * PAD), Sense::hover()).0.top() + PAD);
                if *look == Look::Markdown {
                    let at = top(ui, md_measure(ui, wide, text, PROSE, PROSE_LH));
                    md(ui, ui.painter(), at, wide, text, PROSE, PROSE_LH, t.text);
                } else {
                    let g = lh(ui, text, if papers::prose(&self.name) { sans(14.0, 440) } else { mono(12.5, 400) }, t.text, wide, 21.0);
                    let at = top(ui, g.size().y);
                    ui.painter().galley(at, g, t.text);
                }
            }),
            Paper::Table(sheet) => sheet.show(&mut c, t, r, &mut self.cell, 0.0, keys),
            Paper::Nothing => {
                let (p, m) = (c.painter().clone(), r.center());
                paint(&p, crate::files::entry_icon(&self.name, false), m - vec2(0.0, 56.0), 24.0, t.muted);
                put(&p, m - vec2(0.0, 22.0), Align2::CENTER_CENTER, widgets::galley_elide(&c, &self.name, sans(14.0, 600), t.text, r.width() - 40.0));
                put(&p, m, Align2::CENTER_CENTER, galley(&c, "It can't be shown here", sans(13.0, 450), t.text2));
                if widgets::Pill::new(papers::elsewhere(&self.name)).show_at(&mut c, m + vec2(0.0, 38.0), Align2::CENTER_CENTER).clicked() {
                    papers::open(&self.path, &self.name);
                }
            }
        }
        large
    }
}

/// How near something is looked at, and what of it is in sight.
struct Zoom {
    /// How near it is to be, and how near it is on the way there. (1: as it fits.)
    to: f32,
    now: f32,
    /// What stays where it is meanwhile, from the corner of the view. (None: its middle.)
    about: Option<egui::Vec2>,
    offset: egui::Vec2,
}

impl Default for Zoom {
    fn default() -> Self {
        Zoom { to: 1.0, now: 1.0, about: None, offset: egui::Vec2::ZERO }
    }
}

/// How large it all is with `size` drawn `k` times as large in a view of `room`, and where that is in it.
fn laid(size: egui::Vec2, k: f32, room: egui::Vec2) -> (egui::Vec2, egui::Vec2) {
    let all = (size * k + vec2(2.0 * PAD, 2.0 * PAD + FOOT)).max(room);
    (all, (all - vec2(0.0, FOOT) - size * k) / 2.0)
}

/// How far it is scrolled once it is `to` times as large and not `from`, with what is at `about` still there.
fn kept(size: egui::Vec2, room: egui::Vec2, offset: egui::Vec2, about: egui::Vec2, from: f32, to: f32) -> egui::Vec2 {
    let on = (offset + about - laid(size, from, room).1) / from;
    let (all, at) = laid(size, to, room);
    (at + on * to - about).clamp(egui::Vec2::ZERO, all - room)
}

impl Zoom {
    fn near(&self) -> bool {
        self.now > 1.001
    }

    /// The next step of the buttons, in or out.
    fn step(&self, nearer: bool, most: f32) -> Option<f32> {
        let mut all = STEPS.into_iter().filter(|s| *s <= most);
        if nearer { all.find(|s| *s > self.to + 0.01) } else { all.rfind(|s| *s < self.to - 0.01) }
    }

    /// Have what is `size` large where it fits drawn in `r`, by its place there and how much larger it
    /// is. Two fingers, or the wheel with Ctrl, zoom at the pointer; it scrolls, and is dragged about
    /// once it is near.
    fn show<R>(&mut self, ui: &mut Ui, r: Rect, size: egui::Vec2, most: f32, keys: bool, add: impl FnOnce(&mut Ui, Rect, f32) -> R) -> R {
        let (by, pointer, dt) = ui.input(|i| (i.zoom_delta(), i.pointer.hover_pos(), i.stable_dt.min(0.05)));
        let was = self.now;
        if by != 1.0 && ui.rect_contains_pointer(r) {
            self.now = (self.now * by).clamp(STEPS[0], most);
            (self.to, self.about) = (self.now, pointer.map(|p| p - r.min));
        } else if self.now != self.to {
            self.now = self.to + (self.now - self.to) * (-dt * 16.0).exp();
            if (self.now / self.to - 1.0).abs() < 0.002 {
                self.now = self.to;
            }
            ui.ctx().request_repaint();
        }
        let page = r.height() * 0.85;
        let down = if keys { papers::keys(ui.ctx(), 60.0, page) } else { 0.0 };
        // (The bars are over it, and take none of its room.)
        let bars = &mut ui.spacing_mut().scroll;
        (bars.floating, bars.floating_allocated_width, bars.floating_width) = (true, 0.0, bars.bar_width);
        (bars.dormant_handle_opacity, bars.active_handle_opacity, bars.interact_handle_opacity) = (0.8, 0.9, 1.0);
        (bars.dormant_background_opacity, bars.active_background_opacity, bars.interact_background_opacity) = (0.0, 0.0, 0.0);
        let mut area = egui::ScrollArea::both().auto_shrink([false, false]);
        if self.near() {
            area = area.scroll_source(egui::containers::scroll_area::ScrollSource::ALL);
        }
        if self.now != was {
            self.offset = kept(size, r.size(), self.offset, self.about.unwrap_or(r.size() / 2.0), was, self.now);
            area = area.scroll_offset(self.offset);
        }
        let k = self.now;
        let (all, at) = laid(size, k, r.size());
        let out = area.show(ui, |ui| {
            if down != 0.0 {
                ui.scroll_with_delta(vec2(0.0, down));
            }
            let o = ui.allocate_exact_size(all, Sense::hover()).0.min;
            add(ui, Rect::from_min_size(o + at, size * k), k)
        });
        // (By itself it would be kept to how far it went before it was this large.)
        self.offset = out.state.unclamped_offset().clamp(egui::Vec2::ZERO, all - r.size());
        if self.near() && ui.rect_contains_pointer(r) {
            ui.ctx().set_cursor_icon(if ui.input(|i| i.pointer.primary_down()) { CursorIcon::Grabbing } else { CursorIcon::Grab });
        }
        out.inner
    }

    /// Out, how near it is (a click on that has it fit again), and in, at the foot of `r`.
    fn controls(&mut self, ui: &mut Ui, t: &Theme, r: Rect, most: f32) {
        let b = Rect::from_center_size(pos2(r.center().x, r.bottom() - 28.0), vec2(126.0, 36.0));
        ui.interact(b, ui.scope_id().with("zoom"), Sense::click_and_drag());
        widgets::tools_ground(ui.painter(), t, b);
        for (nearer, icon, x, tip) in [(false, icons::MINUS, b.left() + 18.0, "Zoom out"), (true, icons::PLUS, b.right() - 18.0, "Zoom in")] {
            let to = self.step(nearer, most);
            let resp = widgets::IconBtn::new(icon).ghost().size(30.0).icon_size(15.0).enabled(to.is_some()).show(ui, pos2(x, b.center().y), ("zoom", nearer)).on_hover_text(tip);
            if let Some(to) = to.filter(|_| resp.clicked()) {
                (self.to, self.about) = (to, None);
                ui.ctx().request_repaint();
            }
        }
        let mid = Rect::from_center_size(b.center(), vec2(54.0, 30.0));
        let resp = ui.interact(mid, ui.scope_id().with("zoom-fit"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Fit"));
        let ink = widgets::lerp_color(t.text2, t.text, widgets::hover_css(ui, &resp));
        put(ui.painter(), mid.center(), Align2::CENTER_CENTER, galley(ui, format!("{:.0}%", self.to * 100.0), sans(12.5, 560), ink));
        if resp.on_hover_text("Fit").clicked() {
            (self.to, self.about) = (1.0, None);
            ui.ctx().request_repaint();
        }
    }
}

/// What is taller than the room for it, with the keys of a page to move it.
fn scroll(ui: &mut Ui, keys: bool, add: impl FnOnce(&mut Ui)) {
    let page = ui.max_rect().height() * 0.85;
    let by = if keys { papers::keys(ui.ctx(), 60.0, page) } else { 0.0 };
    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
        if by != 0.0 {
            ui.scroll_with_delta(vec2(0.0, by));
        }
        add(ui);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_under_the_pointer_stays_there_as_it_zooms() {
        let (size, room) = (vec2(400.0, 300.0), vec2(500.0, 420.0));
        // As it fits it is in the middle, over what is kept clear.
        let (all, at) = laid(size, 1.0, room);
        assert_eq!((all, at), (room, vec2(50.0, 38.0)));
        let about = vec2(300.0, 200.0);
        let offset = kept(size, room, egui::Vec2::ZERO, about, 1.0, 4.0);
        let under = |offset: egui::Vec2, k: f32| (offset + about - laid(size, k, room).1) / k;
        assert!((under(offset, 4.0) - under(egui::Vec2::ZERO, 1.0)).length() < 1e-3);
        // Out again, there is nothing to scroll.
        assert_eq!(kept(size, room, offset, about, 4.0, 1.0), egui::Vec2::ZERO);
        let z = |to| Zoom { to, now: to, ..Default::default() };
        assert_eq!((z(1.0).step(true, 4.0), z(1.0).step(false, 4.0), z(1.7).step(true, 4.0)), (Some(1.25), Some(0.75), Some(2.0)));
        assert_eq!((z(4.0).step(true, 4.0), z(4.0).step(true, 8.0), z(0.5).step(false, 8.0)), (None, Some(6.0), None));
    }
}
