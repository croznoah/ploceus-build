//! What the agent looked at: a small preview at the right of the call it came with, and the
//! picture itself, large over the app, on a click. The sidecar keeps the files beside the chats
//! (`keep_pictures` in `agent/providers/common.py`); a chat holds their names.

use super::*;
use crate::app::App;
use crate::widgets::IconBtn;
use papers::{Look, Paper};
use egui::{Context, Order};
use std::sync::mpsc;

pub(super) const FOLDER: &str = ".ploceus/pictures";
/// How tall a preview is, what is between two, and how many a line shows.
const HEIGHT: f32 = 22.0;
const GAP: f32 = 5.0;
const MOST: usize = 3;
const RADIUS: f32 = 5.0;
/// How wide what is behind a button over a large picture is.
const DISC: f32 = 36.0;
/// A preview is made this large on its longer side.
const SMALL: u32 = 256;
/// What stays clear around the large one.
const MARGIN: f32 = 64.0;
/// How wide a page or a text is, what the text stands in, and what is between two pages.
const SHEET: f32 = 880.0;
const SHEET_PAD: f32 = 32.0;
const PAGES_GAP: f32 = 16.0;

#[derive(Clone)]
struct Made {
    texture: egui::TextureHandle,
    /// Of the file, whatever the texture's.
    size: egui::Vec2,
    /// Where there is something in it: a drawing has wide margins.
    drawn: Rect,
}

enum Slot {
    Coming(mpsc::Receiver<Option<(egui::ColorImage, egui::Vec2, Rect)>>),
    Made(Made),
    Gone,
}

/// Something of a chat to look at: what the agent looked at (it has no name), or a file sent with a
/// message.
#[derive(Clone, PartialEq, Debug)]
pub(crate) struct Media {
    pub(crate) path: PathBuf,
    pub(crate) name: String,
}

struct View {
    /// The one shown, and the one it was opened with.
    what: Media,
    first: Media,
    /// All there are to leaf through: those of the chat that are still there, of those `named` in it,
    /// or (`alone`) the ones it was opened with.
    all: Vec<Media>,
    named: Vec<Media>,
    alone: bool,
    /// Where the preview was that it grows out of, and its corners.
    from: Rect,
    round: f32,
    /// Zoomed in or on the way there, how far along, and what is seen of it before and then (`placed`).
    zoomed: bool,
    zoom: f32,
    pans: [egui::Vec2; 2],
    /// The cell of a sheet that is picked, by its row and column.
    cell: Option<(usize, usize)>,
    /// The pages seen of it, and how many pixels wide.
    wants: Option<(std::ops::Range<usize>, f32)>,
    opened: f64,
    closing: Option<f64>,
}

/// A page begins at its top.
const TOP: [egui::Vec2; 2] = [vec2(0.0, f32::INFINITY); 2];

#[derive(Default)]
pub(super) struct Shelf {
    /// The folder of the design whose chat is shown.
    folder: PathBuf,
    /// What there is to look at in that chat, in turn, each once.
    all: Vec<Media>,
    small: HashMap<PathBuf, Slot>,
    large: HashMap<PathBuf, Slot>,
    papers: HashMap<PathBuf, Paper>,
    view: Option<View>,
}

/// A name the sidecar made (a chat's file could hold any path).
pub(super) fn ours(name: &str) -> bool {
    name.split_once('.').is_some_and(|(n, kind)| n.len() == 40 && n.bytes().all(|b| b.is_ascii_hexdigit()) && matches!(kind, "png" | "jpg" | "gif" | "webp"))
}

pub(super) fn read(path: &Path, small: bool) -> Option<(egui::ColorImage, egui::Vec2, Rect)> {
    let mut r = image::ImageReader::open(path).ok()?.with_guessed_format().ok()?;
    let mut limits = image::Limits::default();
    limits.max_alloc = Some(256 << 20);
    r.limits(limits);
    let img = r.decode().ok()?;
    let size = vec2(img.width() as f32, img.height() as f32);
    let most = if small { SMALL } else { 2560 };
    let img = if img.width().max(img.height()) > most { img.thumbnail(most, most) } else { img }.into_rgba8();
    let drawn = drawn(&img);
    Some((egui::ColorImage::from_rgba_unmultiplied([img.width() as _, img.height() as _], &img), size, drawn))
}

/// The part of a picture inside its plain border, as shares of it, with a little of the border.
fn drawn(img: &image::RgbaImage) -> Rect {
    let plain = img.get_pixel(0, 0).0;
    let (mut a, mut b) = (pos2(f32::MAX, f32::MAX), pos2(-1.0, -1.0));
    for (x, y, p) in img.enumerate_pixels() {
        if p.0.iter().zip(plain).any(|(c, d)| c.abs_diff(d) > 24) {
            let at = pos2(x as f32, y as f32);
            (a, b) = (a.min(at), b.max(at + vec2(1.0, 1.0)));
        }
    }
    let whole = Rect::from_min_size(Pos2::ZERO, vec2(img.width() as f32, img.height() as f32));
    let r = if b.x < 0.0 { whole } else { Rect::from_min_max(a, b).expand(0.04 * whole.size().max_elem()).intersect(whole) };
    Rect::from_min_max((r.min.to_vec2() / whole.size()).to_pos2(), (r.max.to_vec2() / whole.size()).to_pos2())
}

impl Shelf {
    pub(super) fn of(&mut self, folder: &Path) {
        if self.folder != folder {
            self.folder = folder.into();
            self.small.clear();
            self.large.clear();
        }
    }

    pub(super) fn chat(&mut self, items: &[Item]) {
        if self.view.is_some() {
            self.all = all_of(items, &self.folder);
        }
    }

    /// Files of it were deleted.
    pub(super) fn forget(&mut self) {
        self.small.clear();
        self.large.clear();
        self.papers.clear();
        self.view = None;
    }

    pub(super) fn folder(&self) -> &Path {
        &self.folder
    }

    pub(super) fn viewing(&self) -> bool {
        self.view.is_some()
    }

    /// The picture the agent looked at that is called `name`.
    fn named(&self, name: &str) -> PathBuf {
        self.folder.join(FOLDER).join(if ours(name) { name } else { "none" })
    }

    /// What `papers` makes of `what`, while it is shown. None: it is a picture.
    fn paper(&mut self, ctx: &Context, what: &Media) -> Option<Paper> {
        if what.name.is_empty() || papers::picture(&what.name) && !matches!(self.get(ctx, &what.path, false), Slot::Gone) {
            return None;
        }
        let mut paper = self.papers.remove(&what.path).unwrap_or_else(|| papers::read(ctx, &what.path, &what.name, None));
        papers::arrived(&mut paper);
        Some(paper)
    }

    /// Show `what` large, grown out of `from`. `among`: what to leaf through, if not all of the chat's.
    pub(super) fn open(&mut self, ctx: &Context, what: Media, among: Option<Vec<Media>>, from: Rect, round: f32) {
        self.view = Some(View { first: what.clone(), what, alone: among.is_some(), all: among.unwrap_or_default(), named: vec![], from, round, zoomed: false, zoom: 0.0, pans: TOP, cell: None, wants: None, opened: now(ctx), closing: None });
        // (Esc closes it, and is not for the message box.)
        ctx.memory_mut(|m| m.stop_text_input());
    }

    /// Whether what is at `from` is away from there, being shown large: it is not in two places.
    pub(super) fn away(&self, path: &Path, from: Rect) -> bool {
        self.view.as_ref().is_some_and(|v| v.from == from && v.what == v.first && v.what.path == path)
    }

    fn get(&mut self, ctx: &Context, path: &Path, small: bool) -> &Slot {
        let slot = if small { &mut self.small } else { &mut self.large }.entry(path.into()).or_insert_with(|| {
            if !path.is_file() {
                return Slot::Gone;
            }
            let (tx, rx) = mpsc::channel();
            let (ctx, path) = (ctx.clone(), path.to_path_buf());
            std::thread::spawn(move || {
                let _ = tx.send(read(&path, small));
                ctx.request_repaint();
            });
            Slot::Coming(rx)
        });
        if let Slot::Coming(rx) = slot {
            match rx.try_recv() {
                Ok(Some((img, size, drawn))) => *slot = Slot::Made(Made { texture: ctx.load_texture("chat picture", img, egui::TextureOptions::LINEAR), size, drawn }),
                Ok(None) | Err(mpsc::TryRecvError::Disconnected) => *slot = Slot::Gone,
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        slot
    }

    /// Those there still are.
    pub(super) fn there(&mut self, ctx: &Context, names: &[String]) -> Vec<String> {
        names.iter().filter(|n| !matches!(self.get(ctx, &self.named(n), true), Slot::Gone)).cloned().collect()
    }
}

/// The files sent and what the agent looked at in a chat, the first first. What comes again is not
/// another one.
fn all_of(items: &[Item], folder: &Path) -> Vec<Media> {
    let mut seen = HashSet::new();
    let mut all = vec![];
    for i in items {
        match i {
            Item::User { attachments, .. } => all.extend(attachments.iter().filter_map(|a| a.media(folder))),
            i => all.extend(steps::pictures(i).iter().filter(|n| ours(n)).map(|n| Media { path: folder.join(FOLDER).join(n), name: String::new() })),
        }
    }
    all.retain(|m| seen.insert(m.path.clone()));
    all
}

/// What of a picture fills `r`: all that is drawn in it across, or down, and the middle of the rest.
fn cover(size: egui::Vec2, drawn: Rect, r: Rect) -> Rect {
    let scale = r.aspect_ratio() / (size.x * drawn.width() / (size.y * drawn.height()).max(1.0));
    Rect::from_center_size(drawn.center(), drawn.size() * vec2(scale.min(1.0), scale.recip().min(1.0)))
}

/// The previews of a call's pictures side by side, ending at `right`: the newest of them, as many as
/// `room` has place for (two at the least, so that one is always clear to see). The first says how
/// many more there are. A click opens one large, with the rest of the chat's to leaf through. Returns how wide they are.
pub(super) fn previews(st: &mut ChatState, ui: &mut Ui, t: &Theme, names: &[String], right: Pos2, room: f32, salt: impl std::hash::Hash + std::fmt::Debug) -> f32 {
    let mut x = right.x;
    let mut places: Vec<(usize, Rect)> = vec![];
    for (at, name) in names.iter().enumerate().rev().take(MOST) {
        // (As wide as what is in it, from a square on. One still to come is taken for a square.)
        let path = st.shelf.named(name);
        let wide = if let Slot::Made(m) = st.shelf.get(ui.ctx(), &path, true) { m.size.x * m.drawn.width() / (m.size.y * m.drawn.height()).max(1.0) } else { 1.0 };
        let w = (HEIGHT * wide.clamp(1.0, 1.5)).round();
        if places.len() >= 2 && right.x - x + w > room {
            break;
        }
        places.push((at, Rect::from_min_size(pos2(x - w, right.y - HEIGHT / 2.0), vec2(w, HEIGHT))));
        x -= w + GAP;
    }
    let more = names.len() - places.len();
    let first = places.len().saturating_sub(1);
    for (n, (at, r)) in places.into_iter().enumerate() {
        preview(st, ui, t, names, at, r, if n == first { more } else { 0 }, (&salt, at));
    }
    (right.x - x - GAP).max(0.0)
}

#[allow(clippy::too_many_arguments)]
fn preview(st: &mut ChatState, ui: &mut Ui, t: &Theme, names: &[String], at: usize, r: Rect, more: usize, salt: impl std::hash::Hash + std::fmt::Debug) {
    if !ui.is_rect_visible(r) {
        return;
    }
    let path = st.shelf.named(&names[at]);
    let resp = ui.interact(r, ui.scope_id().with(("picture", salt)), Sense::click()).on_hover_cursor(CursorIcon::ZoomIn);
    let h = tb(ui, resp.id.with("hover"), resp.hovered(), 0.18, EASE);
    let away = st.shelf.away(&path, r);
    let p = ui.painter().clone();
    let q = r.expand(1.5 * h);
    let radius = cr(RADIUS);
    p.rect_filled(q, radius, t.bg2);
    if let Slot::Made(m) = st.shelf.get(ui.ctx(), &path, true)
        && !away
    {
        p.rect_filled(q, radius, Color32::WHITE);
        p.add(egui::epaint::RectShape::filled(q, radius, Color32::WHITE).with_texture(m.texture.id(), cover(m.size, m.drawn, q)));
    }
    if more > 0 && !away {
        p.rect_filled(q, radius, Color32::from_black_alpha(150));
        put(&p, q.center(), Align2::CENTER_CENTER, galley(ui, &format!("+{more}"), sans(10.5, 650), Color32::WHITE));
    }
    p.rect_stroke(q, radius, Stroke::new(1.0, lerp_color(t.line2, t.muted, h)), StrokeKind::Inside);
    if resp.clicked() {
        st.shelf.open(ui.ctx(), Media { path, name: String::new() }, None, r, RADIUS);
    }
}

/// Where what is shown is: `fit` as it opens, `by` times as large, `pan` from the middle of the
/// screen. No side of it comes further in than `edge` from the screen's, and what is smaller stays
/// in the middle.
fn placed(fit: Rect, by: f32, pan: &mut egui::Vec2, screen: Rect, edge: f32) -> Rect {
    let size = fit.size() * by;
    let play = ((size + egui::Vec2::splat(2.0 * edge) - screen.size()) / 2.0).max(egui::Vec2::ZERO);
    *pan = pan.clamp(-play, play);
    Rect::from_center_size(screen.center() + *pan, size)
}

/// How far a click zooms in: to the picture's own size, and at least twice, at most four times.
fn zoom_by(size: egui::Vec2, fit: Rect) -> f32 {
    (size.x / fit.width().max(1.0)).clamp(2.0, 4.0)
}

/// Where the pages of a PDF are, one under the other, `wide` at the most: from its top, and how
/// large they are together.
pub(super) fn stacked(sizes: &[egui::Vec2], wide: f32) -> (Vec<Rect>, egui::Vec2) {
    // (The widest fills it, and the others are as much smaller as they are.)
    let widest = sizes.iter().map(|s| s.x).fold(1.0, f32::max);
    let mut y = 0.0;
    let pages = sizes
        .iter()
        .map(|s| {
            let size = *s * (wide / widest);
            let r = Rect::from_min_size(pos2((wide - size.x) / 2.0, y), size);
            y += size.y + PAGES_GAP;
            r
        })
        .collect();
    (pages, vec2(wide, y - PAGES_GAP))
}

/// Words over what is shown, on a ground of their own.
fn label(ui: &Ui, t: &Theme, center: Pos2, most: f32, text: &str) {
    let g = widgets::galley_elide(ui, text, sans(13.0, 500), t.text2, most);
    let r = Rect::from_center_size(center, g.size() + vec2(24.0, 12.0));
    widgets::shadows(ui.painter(), r, cr(r.height() / 2.0), &t.shadow_sm());
    ui.painter().rect(r, cr(r.height() / 2.0), if t.dark { t.bg2 } else { t.bg }, Stroke::new(1.0, t.line2), StrokeKind::Inside);
    put(ui.painter(), center, Align2::CENTER_CENTER, g);
}

/// What is open, over the app: it grows out of its preview and goes back into it. The rest of the
/// chat's are to its left and right. A click on a picture or a page zooms in there, and the next one
/// out; what is taller than the window scrolls.
pub(crate) fn show(app: &mut App, ctx: &Context) {
    let st = &mut app.editor.chat;
    let Some(mut v) = st.shelf.view.take() else {
        st.shelf.large.clear();
        st.shelf.papers.clear();
        return;
    };
    let t = theme(ctx);
    let now = now(ctx);
    let k = match v.closing {
        Some(at) if now - at >= 0.2 => {
            ctx.request_repaint();
            return;
        }
        Some(at) => 1.0 - EASE.at(((now - at) / 0.2) as f32),
        None => EASE.at(((now - v.opened) / 0.3).min(1.0) as f32),
    };
    // (The agent may look at more while one is open.)
    if !v.alone && v.named != st.shelf.all {
        v.named = st.shelf.all.clone();
        v.all = v.named.iter().filter(|m| **m == v.what || m.path.is_file()).cloned().collect();
    }
    let step = ctx.input(|i| i.stable_dt.min(0.05)) / 0.25;
    v.zoom = if v.zoomed { (v.zoom + step).min(1.0) } else { (v.zoom - step).max(0.0) };
    if k < 1.0 || v.zoom != f32::from(v.zoomed) {
        ctx.request_repaint();
    }
    let zoom = EASE.at(v.zoom);
    let screen = ctx.content_rect();
    let whole = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
    let what = v.what.clone();
    let paper = st.shelf.paper(ctx, &what);
    let (mut close, mut turn) = (false, 0i32);
    egui::Area::new(Id::NULL.with("picture")).order(Order::Foreground).fixed_pos(screen.min).show(ctx, |ui| {
        close |= ui.allocate_exact_size(screen.size(), Sense::click()).1.clicked();
        let mut p = ui.painter().clone();
        p.multiply_opacity(k.clamp(0.0, 1.0));
        crate::backdrop::modal_backdrop(&p, screen, t.scrim);
        let room = (screen.size() - egui::Vec2::splat(2.0 * MARGIN)).max(vec2(80.0, 80.0));
        let mid = |size: egui::Vec2| Rect::from_center_size(screen.center(), size);
        // What there is of it: a picture, or what `papers` made of it.
        let mut picture = None;
        if let Some(Paper::Picture { texture, size }) = &paper {
            picture = Some(Made { texture: texture.clone(), size: *size, drawn: whole });
        } else if paper.is_none() {
            let small = if let Slot::Made(m) = st.shelf.get(ctx, &what.path, true) { Some(m.clone()) } else { None };
            let large = if let Slot::Made(m) = st.shelf.get(ctx, &what.path, false) { Some(m.clone()) } else { None };
            picture = large.or(small).map(|m| if what.name.is_empty() { m } else { Made { drawn: whole, ..m } });
        }
        let wide = room.x.min(SHEET);
        let ink = |ui: &Ui, text: &str, look: Look| {
            let font = if look == Look::Plain && papers::prose(&what.name) { sans(14.0, 440) } else { mono(12.5, 400) };
            lh(ui, text, font, t.text, wide - 2.0 * SHEET_PAD, 21.0)
        };
        let mut pages = None;
        let mut words = None;
        // How large it is as it opens, how much a click zooms in, and how near the screen's edge it may come.
        let (fit, by, edge) = match &paper {
            Some(Paper::Pages(all)) => {
                let (at, size) = stacked(&all.sizes, wide);
                pages = Some(at);
                (mid(size), 2.0, MARGIN)
            }
            // (It scrolls inside, and its letters and numbers stay.)
            Some(Paper::Table(sheet)) => (mid(sheet.size(ui).max(vec2(560.0, 360.0)).min(room)), 1.0, 0.0),
            Some(Paper::Text { text, look: Look::Markdown }) => (mid(vec2(wide, md_measure(ui, wide - 2.0 * SHEET_PAD, text, PROSE, PROSE_LH) + 2.0 * SHEET_PAD)), 1.0, MARGIN),
            Some(Paper::Text { text, look }) => {
                let g = ink(ui, text, *look);
                let size = vec2((g.size().x + 2.0 * SHEET_PAD).max(wide), g.size().y + 2.0 * SHEET_PAD);
                words = Some(g);
                (mid(size), 1.0, MARGIN)
            }
            _ => match &picture {
                Some(m) => {
                    let fit = mid(m.size * (room.x / m.size.x).min(room.y / m.size.y).min(1.0));
                    (fit, zoom_by(m.size, fit), 0.0)
                }
                None => (mid(vec2(320.0, 208.0)), 1.0, 0.0),
            },
        };
        let zooms = by > 1.0;
        // (Until it is there, how far it can move is not known.)
        let mut idle = v.pans;
        let pans = if picture.is_none() && !matches!(paper, Some(Paper::Pages(_) | Paper::Text { .. } | Paper::Table(_) | Paper::Nothing)) { &mut idle } else { &mut v.pans };
        let rest = placed(fit, 1.0, &mut pans[0], screen, edge);
        let near = placed(fit, by, &mut pans[1], screen, edge.min(24.0));
        let to = rest.lerp_towards(&near, zoom);
        // (Only a picture has a preview to grow out of and go back into, and only the one opened.)
        let home = picture.is_some() && v.what == v.first;
        let from = if home { v.from } else { Rect::from_center_size(screen.center() + (to.center() - screen.center()) * 0.96, to.size() * 0.96) };
        let r = from.lerp_towards(&to, k);
        let ip = if home { ui.painter().clone() } else { p.clone() };
        let sheet = |r: Rect| {
            widgets::shadows(&p, r, cr(12.0), &t.shadow_lg());
            ip.rect(r, cr(12.0), t.bg, Stroke::new(1.0, t.line2), StrokeKind::Inside);
        };
        let on = ui.interact(r.intersect(screen), ui.scope_id().with("large"), Sense::click_and_drag());
        let mut page = None;
        match (&paper, &picture) {
            (_, Some(m)) => {
                let radius = cr(egui::lerp(v.round..=12.0, k));
                let uv = if home { cover(m.size, m.drawn, v.from) } else { whole };
                widgets::shadows(&p, r, radius, &t.shadow_lg());
                ip.rect_filled(r, radius, Color32::WHITE);
                ip.add(egui::epaint::RectShape::filled(r, radius, Color32::WHITE).with_texture(m.texture.id(), uv.lerp_towards(&whole, k)));
                ip.rect_stroke(r, radius, Stroke::new(1.0, t.line2), StrokeKind::Inside);
            }
            (Some(Paper::Pages(all)), _) => {
                let scale = r.width() / fit.width();
                let at: Vec<Rect> = pages.iter().flatten().map(|q| Rect::from_min_size(r.min + q.min.to_vec2() * scale, q.size() * scale)).collect();
                let seen = |q: &Rect| q.intersects(screen);
                let first = at.iter().position(seen).unwrap_or(0);
                let end = at.iter().rposition(seen).map_or(first, |n| n + 1);
                for (n, q) in at.iter().enumerate().take(end).skip(first) {
                    widgets::shadows(&p, *q, cr(4.0), &t.shadow_sm());
                    ip.rect_filled(*q, cr(4.0), Color32::WHITE);
                    if let Some(tex) = all.page(n) {
                        ip.add(egui::epaint::RectShape::filled(*q, cr(4.0), Color32::WHITE).with_texture(tex.id(), whole));
                    } else {
                        widgets::spinner(ui, q.intersect(screen).center(), 18.0, hex(0x8a8f98));
                    }
                    ip.rect_stroke(*q, cr(4.0), Stroke::new(1.0, t.line2), StrokeKind::Inside);
                }
                // (The one in the middle of the screen is the one read.)
                page = at.iter().enumerate().take(end).skip(first).min_by(|a, b| a.1.distance_to_pos(screen.center()).total_cmp(&b.1.distance_to_pos(screen.center()))).map(|(n, _)| (n + 1, at.len()));
                v.wants = Some((first..end, fit.width() * if v.zoomed { by } else { 1.0 } * ctx.pixels_per_point()));
            }
            (Some(Paper::Text { text, look }), _) => {
                sheet(r);
                let at = r.min + egui::Vec2::splat(SHEET_PAD);
                match words {
                    Some(g) => drop(ip.galley(at, g, t.text)),
                    None if *look == Look::Markdown => drop(md(ui, &ip, at, r.width() - 2.0 * SHEET_PAD, text, PROSE, PROSE_LH, t.text)),
                    None => {}
                }
            }
            (Some(Paper::Table(sheet)), _) => {
                widgets::shadows(&p, r, cr(12.0), &t.shadow_lg());
                let mut c = ui.new_child(egui::UiBuilder::new().max_rect(r).id_salt("table"));
                c.set_opacity(k.clamp(0.0, 1.0));
                sheet.show(&mut c, &t, r, &mut v.cell, 12.0, true);
            }
            (Some(Paper::Nothing), _) => {
                sheet(r);
                let c = r.center();
                paint(&ip, icons::FILE_TEXT, c - vec2(0.0, 56.0), 30.0, t.text2);
                put(&ip, c - vec2(0.0, 18.0), Align2::CENTER_CENTER, widgets::galley_elide(ui, &what.name, sans(15.0, 600), t.text, r.width() - 40.0));
                put(&ip, c + vec2(0.0, 6.0), Align2::CENTER_CENTER, galley(ui, "It can't be shown here", sans(13.0, 450), t.text2));
            }
            _ => widgets::spinner(ui, screen.center(), 24.0, t.text2),
        }
        let blank = matches!(paper, Some(Paper::Nothing));
        let pan = &mut v.pans[usize::from(v.zoomed)];
        *pan += on.drag_delta();
        // (It is moved by the wheel wherever the pointer is, and by the keys of a page.)
        *pan += ctx.input(|i| i.smooth_scroll_delta());
        pan.y += papers::keys(ctx, 60.0, screen.height() * 0.8);
        if zooms && on.clicked() && v.closing.is_none() && let Some(at) = on.interact_pointer_pos() {
            // (What was clicked stays under the pointer.)
            let (was, times) = if v.zoomed { (near, 1.0 / by) } else { (rest, by) };
            v.zoomed = !v.zoomed;
            v.pans[usize::from(v.zoomed)] = (at - screen.center()) - (at - was.center()) * times;
            ctx.request_repaint();
        }
        let moves = r.height() > screen.height() || v.zoomed;
        let icon = match (zooms, v.zoomed) {
            _ if moves && on.dragged() => CursorIcon::Grabbing,
            (true, true) => CursorIcon::ZoomOut,
            (true, false) => CursorIcon::ZoomIn,
            _ => CursorIcon::Default,
        };
        on.on_hover_and_drag_cursor(icon);

        ui.set_opacity(k.clamp(0.0, 1.0));
        if blank {
            if widgets::Pill::new(papers::elsewhere(&what.name)).show_at(ui, screen.center() + vec2(0.0, 50.0), Align2::CENTER_CENTER).clicked() {
                papers::open(&what.path, &what.name);
            }
        }
        // How far down it is.
        let (tall, seen) = (r.height() + 2.0 * edge, screen.height());
        if k >= 1.0 && edge > 0.0 && tall > seen + 1.0 {
            let long = (seen * seen / tall).max(32.0);
            let down = ((screen.top() + edge - r.top()) / (tall - seen)).clamp(0.0, 1.0);
            let bar = Rect::from_min_size(pos2(screen.right() - 9.0, screen.top() + 4.0 + (seen - 8.0 - long) * down), vec2(5.0, long));
            ui.painter().rect_filled(bar, cr(2.5), alpha(t.muted, 0.6));
        }
        // (Each on a disc of its own, to stand out over any picture.)
        let over = if t.dark { t.line2 } else { t.bg2 };
        let disc = |ui: &Ui, at: Pos2| {
            let r = Rect::from_center_size(at, egui::Vec2::splat(DISC));
            widgets::shadows(ui.painter(), r, cr(DISC / 2.0), &t.shadow_sm());
            ui.painter().circle(at, DISC / 2.0, if t.dark { t.bg2 } else { t.bg }, Stroke::new(1.0, t.line2));
            at
        };
        let at = disc(ui, pos2(screen.right() - 34.0, screen.top() + 34.0));
        close |= IconBtn::new(icons::X).icon_size(18.0).hover_bg(over).show(ui, at, "picture-close").clicked();
        // (What the user sent has a program of its own.)
        if !what.name.is_empty() && !blank && papers::harmless(&what.name) {
            let at = disc(ui, pos2(screen.right() - 34.0 - DISC - 10.0, screen.top() + 34.0));
            if IconBtn::new(icons::EXTERNAL_LINK).icon_size(16.0).hover_bg(over).show(ui, at, "picture-open").on_hover_text("Open in its app").clicked() {
                papers::open(&what.path, &what.name);
            }
        }
        // (A picture says itself what it is.)
        if picture.is_none() && !blank || matches!(paper, Some(Paper::Picture { .. })) {
            let text = match page {
                Some((n, of)) if of > 1 => format!("{} · Page {n} of {of}", what.name),
                _ => what.name.clone(),
            };
            label(ui, &t, pos2(screen.center().x, screen.top() + 34.0), screen.width() - 280.0, &text);
        }
        if v.all.len() > 1 {
            for (x, icon, by, salt) in [(screen.left() + 34.0, icons::CHEVRON_LEFT, -1, "picture-prev"), (screen.right() - 34.0, icons::CHEVRON_RIGHT, 1, "picture-next")] {
                let at = disc(ui, pos2(x, screen.center().y));
                if IconBtn::new(icon).icon_size(20.0).hover_bg(over).show(ui, at, salt).clicked() {
                    turn = by;
                }
            }
            let at = v.all.iter().position(|m| *m == what).unwrap_or(0);
            ui.set_opacity(1.0 - zoom);
            label(ui, &t, pos2(screen.center().x, screen.bottom() - MARGIN / 2.0), 200.0, &format!("{} of {}", at + 1, v.all.len()));
        }
    });
    if let Some(paper) = paper {
        st.shelf.papers.insert(what.path.clone(), paper);
    }
    if let Some((seen, wide)) = v.wants.take()
        && let Some(Paper::Pages(all)) = st.shelf.papers.get_mut(&what.path)
    {
        all.want(ctx, seen, wide);
    }
    ctx.input_mut(|i| {
        close |= i.consume_key(egui::Modifiers::NONE, egui::Key::Escape);
        turn += i32::from(i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowRight)) - i32::from(i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowLeft));
    });
    if turn != 0 && v.closing.is_none() && !v.all.is_empty() {
        let at = v.all.iter().position(|m| *m == v.what).unwrap_or(0) as i32;
        v.what = v.all[(at + turn).rem_euclid(v.all.len() as i32) as usize].clone();
        (v.zoomed, v.zoom, v.pans, v.cell) = (false, 0.0, TOP, None);
        ctx.request_repaint();
    }
    if close && v.closing.is_none() {
        v.closing = Some(now);
        ctx.request_repaint();
    }
    st.shelf.view = Some(v);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_has_the_name_the_sidecar_made() {
        assert!(ours(&format!("{}.png", "a".repeat(40))));
        assert!(!ours("../../../etc/passwd.png") && !ours("a.png"));
    }

    #[test]
    fn the_pictures_of_a_chat_are_counted_once_each() {
        let call = |id, pictures: &[&str]| Item::Tool { id, name: "render", label: String::new(), detail: String::new(), status: Status::Done, writing: false, args: None, output: None, error: false, built: None, pictures: pictures.iter().map(|p| p.to_string()).collect() };
        let [a, b, c] = ['a', 'b', 'c'].map(|c| format!("{}.png", c.to_string().repeat(40)));
        let mut spec = attachments::Sent::file(Path::new("spec.pdf"));
        spec.kept = Some(format!("{}/spec.pdf", "d".repeat(40)));
        let mut bad = attachments::Sent::file(Path::new("x"));
        bad.kept = Some("../../x".into());
        let said = Item::User { id: 9, text: String::new(), attachments: vec![spec, bad].into(), steer: None };
        let all = all_of(&[said, call(1, &[&a, &b]), call(2, &["../no.png"]), call(3, &[&b, &c])], Path::new("/d"));
        let names: Vec<String> = all.iter().map(|m| m.path.file_name().unwrap().to_string_lossy().into_owned()).collect();
        assert_eq!(names, ["spec.pdf".to_string(), a, b, c]);
        assert_eq!((all[0].name.as_str(), all[1].name.as_str()), ("spec.pdf", ""));
    }

    #[test]
    fn a_zoomed_picture_covers_the_screen_and_goes_no_further() {
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 600.0));
        let fit = Rect::from_center_size(screen.center(), vec2(800.0, 200.0));
        let by = zoom_by(vec2(1600.0, 400.0), fit);
        assert_eq!(by, 2.0);
        // Clicked at its left end: that end is seen. It is not as high as the screen, so it stays in the middle.
        let mut pan = vec2(900.0, 90.0);
        assert_eq!(placed(fit, by, &mut pan, screen, 0.0), Rect::from_min_size(pos2(0.0, 100.0), vec2(1600.0, 400.0)));
        assert_eq!(pan, vec2(300.0, 0.0));
        assert_eq!((zoom_by(vec2(100.0, 100.0), fit), zoom_by(vec2(9000.0, 100.0), fit)), (2.0, 4.0));
    }

    #[test]
    fn pages_are_one_under_the_other() {
        let (at, size) = stacked(&[vec2(600.0, 800.0), vec2(300.0, 200.0)], 900.0);
        assert_eq!(at, [Rect::from_min_size(Pos2::ZERO, vec2(900.0, 1200.0)), Rect::from_min_size(pos2(225.0, 1216.0), vec2(450.0, 300.0))]);
        assert_eq!(size, vec2(900.0, 1516.0));
        // Opened at its top, which stays clear of the screen's edge.
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1200.0, 800.0));
        let r = placed(Rect::from_center_size(screen.center(), size), 1.0, &mut TOP[0].clone(), screen, MARGIN);
        assert_eq!(r.top(), MARGIN);
    }

    #[test]
    fn a_preview_shows_the_middle_of_its_picture() {
        let r = Rect::from_min_size(Pos2::ZERO, vec2(40.0, 20.0));
        let all = Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0));
        assert_eq!(cover(vec2(200.0, 200.0), all, r), Rect::from_min_max(pos2(0.0, 0.25), pos2(1.0, 0.75)));
        assert_eq!(cover(vec2(800.0, 200.0), all, r), Rect::from_min_max(pos2(0.25, 0.0), pos2(0.75, 1.0)));
        // A small drawing on a white page fills it.
        let mut page = image::RgbaImage::from_pixel(100, 100, image::Rgba([255; 4]));
        assert_eq!(drawn(&page), all, "nothing in it: all of it");
        for (x, y) in [(60, 60), (89, 74)] {
            page.put_pixel(x, y, image::Rgba([0, 0, 0, 255]));
        }
        assert_eq!(drawn(&page), Rect::from_min_max(pos2(0.56, 0.56), pos2(0.94, 0.79)));
    }
}
