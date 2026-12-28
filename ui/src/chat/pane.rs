//! A file of the design's folder to look at, in the Code tab: what `papers` makes of it, in place of
//! the editor.

use super::*;
use papers::{Look, Paper};

/// What is between a page and the edges.
const PAD: f32 = 24.0;
/// How wide a page or a text is at the most.
const SHEET: f32 = 880.0;

pub(crate) struct Preview {
    path: PathBuf,
    name: String,
    paper: Paper,
    /// What it is by now, while that is read: the one before stays until then.
    next: Option<Paper>,
    cell: Option<(usize, usize)>,
    /// Where it is, to grow from.
    pub(crate) at: Rect,
}

impl Preview {
    /// `text`: what is in it, where that is not saved yet.
    pub(crate) fn new(ctx: &egui::Context, path: &Path, text: Option<String>) -> Preview {
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        Preview { paper: papers::read(ctx, path, &name, text), path: path.into(), name, next: None, cell: None, at: Rect::NOTHING }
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
                let room = (r.size() - egui::Vec2::splat(2.0 * PAD)).max(vec2(20.0, 20.0));
                let q = Rect::from_center_size(r.center(), *size * (room.x / size.x).min(room.y / size.y).min(1.0));
                self.at = q;
                large = c.interact(q, c.scope_id().with("picture"), Sense::click()).on_hover_cursor(CursorIcon::ZoomIn).clicked();
                if !away {
                    c.painter().rect_filled(q, cr(8.0), Color32::WHITE);
                    c.painter().add(egui::epaint::RectShape::filled(q, cr(8.0), Color32::WHITE).with_texture(texture.id(), whole));
                    c.painter().rect_stroke(q, cr(8.0), Stroke::new(1.0, t.line2), StrokeKind::Inside);
                }
            }
            Paper::Pages(all) => {
                let (at, size) = pictures::stacked(&all.sizes, wide);
                let mut wants = None;
                scroll(&mut c, keys, |ui| {
                    let o = pos2(r.center().x - wide / 2.0, ui.allocate_exact_size(vec2(ui.available_width(), size.y + 2.0 * PAD), Sense::hover()).0.top() + PAD);
                    let at: Vec<Rect> = at.iter().map(|q| q.translate(o.to_vec2())).collect();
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
                    wants = Some(first..end);
                });
                if let Some(seen) = wants {
                    all.want(c.ctx(), seen, wide * c.ctx().pixels_per_point());
                }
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
