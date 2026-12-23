//! Hardware stage tab. "In this design": a card per bought thing (its `hardware` lines, and its
//! reference parts from the catalogue) as the build checked it: how many, the size, where it goes,
//! what the build found along it and the problems on its line with their fixes. "Catalog": every
//! thing the library has, by group or by search, to look at in each size and add to the design.
//! The pictures are the catalogue's own designs, built and drawn off the UI thread (`shelf`).

use std::collections::HashMap;
use std::sync::{Arc, mpsc};

use egui::{Align2, Color32, ColorImage, CursorIcon, Pos2, Rect, Sense, Stroke, StrokeKind, TextureHandle, TextureOptions, Ui, pos2, vec2};
use glam::{Mat3, Vec3, vec3};
use ploceus_eval::catalog::{self, Entry, Item};

use crate::app::App;
use crate::data::ModelKind;
use crate::icons;
use crate::theme::{Theme, mono, sans};
use crate::viewer::FieldSurface;
use crate::widgets::{self, Pill, SegOpt, cr, galley, theme};

pub mod shelf;
use shelf::{Load, Model};

#[derive(Default)]
pub struct HardwareState {
    previews: HashMap<String, Preview>,
    /// Which side is up: the catalogue, or the design's own (none: what the design has).
    browse: Option<bool>,
    pub query: String,
    group: Option<String>,
    /// The last search and what it found.
    hits: Option<(String, Vec<(&'static Entry, Option<usize>)>)>,
    /// The size picked on an entry's card, and its settings.
    picks: HashMap<&'static str, (Option<usize>, Vec<(String, f64)>)>,
    frame: u64,
}

struct Preview {
    /// None until its model is there to choose a side of.
    rot: Option<Mat3>,
    tex: Option<TextureHandle>,
    drawn: Option<Drawn>,
    /// A picture being drawn.
    wait: Option<(Drawn, mpsc::Receiver<ColorImage>)>,
    seen: u64,
}

/// What a texture was drawn for: device px, background, side and design.
type Drawn = ([usize; 2], Color32, Mat3, String);

/// Pictures kept: those scrolled away longest ago go first.
const PICTURES: usize = 60;

pub fn act(app: &mut App, name: &str, arg: &str) {
    let st = &mut app.editor.hardware;
    match name {
        // `catalog:nema 17`: the catalogue, searched.
        "catalog" => {
            st.browse = Some(true);
            st.query = arg.to_string();
        }
        // `locate:2`: that line on the model.
        "locate" => locate(app, arg.parse().unwrap_or(0)),
        _ => {}
    }
}

// ---------------------------------------------------------------- in the 3D view

/// The design's bought parts as last put together for the 3D view.
#[derive(Default)]
pub struct Bought {
    key: Option<(ModelKind, Option<usize>, usize)>,
    surfaces: Vec<(&'static str, FieldSurface)>,
}

/// Whether anything bought has a place to be drawn at.
pub fn has_placed(b: &crate::real::Build) -> bool {
    b.hardware.iter().any(|h| h.line.design.is_some() && !h.line.placed.is_empty())
}

impl Bought {
    /// Each part's bought things, where they go in it; one line's `lit`. Those still being built
    /// join when they are ready.
    pub fn surfaces(&mut self, device: &egui_wgpu::wgpu::Device, ctx: &egui::Context, kind: ModelKind, b: &crate::real::Build, lit: Option<(usize, Color32)>) -> Vec<(&'static str, FieldSurface)> {
        // (All ready and nothing changed: the usual frame does no more than this.)
        if self.key.is_some_and(|k| (k.0, k.1) == (kind, lit.map(|l| l.0)) && k.2 == 0) {
            return self.surfaces.clone();
        }
        let mut waiting = 0;
        let mut ready: Vec<(usize, &crate::real::Hardware, Arc<Model>)> = vec![];
        for (i, h) in b.hardware.iter().enumerate().filter(|(_, h)| !h.line.placed.is_empty()) {
            match h.line.design.as_deref().map(|d| shelf::model(ctx, d, &h.line.look)) {
                Some(Load::Ready(m)) => ready.push((i, h, m)),
                Some(Load::Building) => waiting += 1,
                _ => {}
            }
        }
        let key = Some((kind, lit.map(|l| l.0), waiting));
        if self.key != key {
            self.key = key;
            let mut by_part: Vec<(&'static str, Vec<(Vec3, Vec3, Color32)>)> = vec![];
            let v = |p: ploceus_geom::Vec3| vec3(p.x as f32, p.y as f32, p.z as f32);
            for (i, h, m) in &ready {
                for (part, f) in &h.line.placed {
                    let name = crate::real::intern(part);
                    let at = by_part.iter().position(|p| p.0 == name).unwrap_or_else(|| {
                        by_part.push((name, vec![]));
                        by_part.len() - 1
                    });
                    let (o, r) = (v(f.origin), Mat3::from_cols(v(f.x), v(f.y), v(f.z)));
                    let out = &mut by_part[at].1;
                    for t in &m.tris {
                        let c = lit.filter(|l| l.0 == *i).map_or(m.mats[t.m].srgb, |l| l.1);
                        out.extend((0..3).map(|k| (o + r * t.p[k], r * t.n[k], c)));
                    }
                }
            }
            self.surfaces = by_part.into_iter().map(|(n, v)| (n, FieldSurface::new(device, v.into_iter()))).collect();
        }
        self.surfaces.clone()
    }
}

/// Where a line's things are, as a box: their places, and how far each reaches.
pub fn bounds(b: &crate::real::Build, line: usize) -> Option<(Vec3, Vec3)> {
    let l = &b.hardware.get(line)?.line;
    let reach = l.dims.iter().filter(|d| ploceus_eval::catalog::unit(&d.0) == "mm").map(|d| d.1 as f32).fold(4.0, f32::max).min(200.0);
    l.placed.iter().map(|(_, f)| vec3(f.origin.x as f32, f.origin.y as f32, f.origin.z as f32)).map(|p| (p - reach, p + reach)).reduce(|(a, b), (c, d)| (a.min(c), b.max(d)))
}

/// Show a line's things in the 3D view, the parts round them faint.
fn locate(app: &mut App, line: usize) {
    app.editor.tab = "model";
    app.editor.model.spot(Some(line));
}

// ---------------------------------------------------------------- rows

/// A bought thing of the design as a card shows it.
struct Row {
    key: String,
    name: String,
    spec: String,
    qty: u32,
    design: Option<String>,
    look: Vec<(String, String)>,
    /// Muted lines under it, then what the build says.
    under: Vec<String>,
    found: Option<String>,
    /// Problems on its line: error, message and fix.
    problems: Vec<(bool, String, Option<String>)>,
    /// Where the line is: file to open (`None`: the design's own) and byte offset.
    at: (Option<std::path::PathBuf>, usize),
    placed: bool,
}

/// `diameter 3 · pitch 0.5 · length 12 mm`.
fn spec(dims: &[(String, f64)]) -> String {
    ploceus_eval::catalog::spec(dims, " · ")
}

fn rows(b: &crate::real::Build, design: &std::path::Path) -> Vec<Row> {
    b.hardware
        .iter()
        .enumerate()
        .map(|(i, h)| {
            let l = &h.line;
            let file_name = match h.file {
                Some(k) => b.files[k].0.clone(),
                None => design.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default(),
            };
            let place = match (&l.part, &h.at) {
                (Some(p), _) => format!("part {p}"),
                (None, Some(a)) => format!("at {a}"),
                (None, None) => "not placed".into(),
            };
            let mut under = vec![format!("{place} · {file_name}:{}", h.row)];
            if l.title.is_some() && l.assumed {
                under.push(format!("Taken as the usual kind for `{}`", l.words));
            }
            under.extend(l.note.clone());
            under.extend(l.source.as_ref().map(|s| format!("Sizes from {s}")));
            Row {
                key: format!("{i}:{}", l.words),
                name: l.title.clone().unwrap_or_else(|| l.words.clone()),
                spec: spec(&l.dims),
                qty: l.count,
                design: l.design.clone(),
                look: l.look.clone(),
                under,
                found: l.found.clone(),
                problems: h.diags.iter().filter_map(|&k| b.diags.get(k)).map(|d| (d.error, format!("{} {}", d.code, d.message), d.fix.clone())).collect(),
                at: (h.file.map(|k| b.files[k].1.clone()), h.span.0),
                placed: l.design.is_some() && !l.placed.is_empty(),
            }
        })
        .collect()
}

/// Write a thing into the design: after its last `hardware` line, or at the end.
fn with_line(text: &str, words: &str) -> (usize, String) {
    let mut at = None;
    let mut pos = 0;
    let mut inside = false;
    for l in text.split_inclusive('\n') {
        if l.starts_with("hardware ") {
            inside = true;
        } else if inside && !(l.starts_with([' ', '\t']) && !l.trim().is_empty()) {
            inside = false;
        }
        pos += l.len();
        if inside {
            at = Some(pos);
        }
    }
    let end = at.unwrap_or(text.len());
    let gap = if end > 0 && !text[..end].ends_with('\n') { "\n" } else { "" };
    let blank = if at.is_none() && !text.trim().is_empty() { "\n" } else { "" };
    (end, format!("{gap}{blank}hardware {words} x1\n"))
}

enum Do {
    Code((Option<std::path::PathBuf>, usize)),
    Locate(usize),
    Add(String),
    Export,
}

// ---------------------------------------------------------------- layout

const PREVIEW_H: f32 = 172.0;
const GAP: f32 = 16.0;

struct CardText {
    name: Arc<egui::Galley>,
    lines: Vec<(f32, Arc<egui::Galley>)>,
    height: f32,
}

fn card_text(ui: &Ui, row: &Row, w: f32, t: &Theme) -> CardText {
    let name = title(ui, &row.name, w, t);
    let mut h = 16.0 + name.size().y;
    let mut lines = vec![];
    let mut para = |text: &str, font: egui::FontId, color: Color32, gap: f32| {
        let lh = font.size * 1.45;
        let g = widgets::galley_lh(ui, text, font, color, w, lh, usize::MAX);
        h += gap + g.size().y;
        lines.push((gap, g));
    };
    if !row.spec.is_empty() {
        para(&row.spec, mono(11.5, 400), t.text2, 5.0);
    }
    for (i, n) in row.under.iter().enumerate() {
        para(n, sans(13.0, 400), t.muted, if i == 0 { 5.0 } else { 3.0 });
    }
    if let Some(f) = &row.found {
        para(&format!("Build: {f}"), sans(13.0, 400), t.text2, 8.0);
    }
    for (error, msg, fix) in &row.problems {
        para(msg, sans(13.0, 400), if *error { t.bad } else { t.warn }, 8.0);
        if let Some(fix) = fix {
            para(&format!("Fix: {fix}"), sans(13.0, 400), t.text2, 3.0);
        }
    }
    h += 14.0 + 32.0 + 16.0;
    CardText { name, lines, height: h }
}

/// The card title: 17px/650 with -0.3px letter spacing, wrapped at line-height 1.5.
fn title(ui: &Ui, text: &str, w: f32, t: &Theme) -> Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::default();
    job.append(text, 0.0, egui::TextFormat { font_id: sans(17.0, 650), color: t.text, line_height: Some(25.5), extra_letter_spacing: -0.3, ..Default::default() });
    job.wrap = egui::text::TextWrapping { max_width: w, ..Default::default() };
    ui.fonts_mut(|f| f.layout_job(job))
}

pub fn show(app: &mut App, ui: &mut Ui, rect: Rect) {
    let t = theme(ui.ctx());
    let kind = app.current().map(|p| p.model).unwrap_or(ModelKind::Empty);
    let design = app.active.and_then(|id| app.docs.get(&id)).map(|d| d.path.clone()).unwrap_or_default();
    let build = crate::real::get(kind);
    let rows = build.as_ref().map(|b| rows(b, &design)).unwrap_or_default();
    ui.painter().rect_filled(rect, 0.0, t.bg1);
    let pad = (ui.ctx().content_rect().width() * 0.03).clamp(16.0, 36.0);
    let st = &mut app.editor.hardware;
    st.frame += 1;
    let mut todo = None;

    // ---- the bar: which side, and the search or the export
    let section_w = rect.width().min(1240.0);
    let left = rect.center().x - section_w / 2.0 + pad;
    let inner_w = section_w - pad * 2.0;
    let bar = Rect::from_min_size(pos2(left, rect.top() + pad.min(24.0)), vec2(inner_w, 34.0));
    let mut b = widgets::child(ui, rect, "hardware-bar");
    let mut side = st.browse.unwrap_or(rows.is_empty()) as usize;
    let seg = widgets::segmented(&mut b, bar.min, Align2::LEFT_TOP, "hardware-side", &[SegOpt::label("In this design"), SegOpt::label("Catalog")], &mut side, false);
    if side != st.browse.unwrap_or(rows.is_empty()) as usize {
        st.browse = Some(side == 1);
    }
    let browse = side == 1;
    if browse {
        search_bar(&mut b, st, Rect::from_min_max(pos2(seg.right() + 12.0, bar.top()), bar.max), &t);
    } else if !rows.is_empty() {
        let pill = Pill::new("Export parts list").icon(icons::FILE_TEXT).height(32.0).pad(13.0);
        let w = pill.width(&b);
        if crate::files::motion::btn(&mut b, pill, bar.right_center(), Align2::RIGHT_CENTER).clicked() {
            todo = Some(Do::Export);
        }
        let pieces: u32 = rows.iter().map(|r| r.qty).sum();
        let flagged = rows.iter().filter(|r| !r.problems.is_empty()).count();
        let mut sum = format!("{} kind{} · {pieces} piece{} to buy", rows.len(), if rows.len() == 1 { "" } else { "s" }, if pieces == 1 { "" } else { "s" });
        if flagged > 0 {
            sum += &format!(" · {flagged} with problems");
        }
        let g = widgets::galley_elide(&b, &sum, sans(13.0, 500), if flagged > 0 { t.warn } else { t.muted }, (bar.right() - w - seg.right() - 28.0).max(10.0));
        widgets::put(b.painter(), pos2(seg.right() + 14.0, bar.center().y), Align2::LEFT_CENTER, g);
    }

    // ---- the cards
    let body = Rect::from_min_max(pos2(rect.left(), bar.bottom() + 14.0), rect.max);
    let mut c = widgets::child(ui, body, "hardware");
    c.set_clip_rect(body.intersect(ui.clip_rect()));
    c.style_mut().spacing.scroll.bar_outer_margin = 3.0;
    // grid-template-columns: repeat(auto-fill, minmax(min(260px, 100%), 1fr)); gap 16px
    let min = 260f32.min(inner_w);
    let cols = (((inner_w + GAP) / (min + GAP)).floor() as usize).max(1);
    let col_w = (inner_w - GAP * (cols - 1) as f32) / cols as f32;
    let grid = Grid { left, cols, w: col_w };
    egui::ScrollArea::vertical().id_salt(("hardware-scroll", browse)).auto_shrink([false, false]).show_viewport(&mut c, |ui, _| {
        let top = ui.max_rect().top() + 4.0;
        let avail = ui.available_width();
        let bottom = if browse { catalogue(ui, st, &grid, top, &mut todo, &t) } else { in_design(ui, st, &grid, top, &rows, build.is_some(), &mut todo, &t) };
        ui.allocate_exact_size(vec2(avail, bottom + pad - ui.max_rect().top()), Sense::hover());
    });
    if st.previews.len() > PICTURES {
        let mut seen: Vec<u64> = st.previews.values().map(|p| p.seen).collect();
        seen.sort_unstable();
        let cut = seen[seen.len() - PICTURES].min(st.frame - 1);
        st.previews.retain(|_, p| p.seen > cut);
    }

    match todo {
        Some(Do::Code((file, at))) => {
            app.editor.code.show_at(file, at);
            app.editor.tab = "code";
        }
        Some(Do::Locate(i)) => locate(app, i),
        Some(Do::Export) => crate::editor::export(app, ui.ctx(), "Parts list"),
        Some(Do::Add(words)) => {
            let now = widgets::now(ui);
            let note = match app.active.and_then(|id| app.docs.get_mut(&id)) {
                Some(d) => {
                    let (at, line) = with_line(&d.text, &words);
                    match d.apply_edit(at..at, &line, now) {
                        Ok(()) => format!("Added {words} to {}. Say where it goes with `at part.holes`.", d.path.file_name().map(|f| f.to_string_lossy()).unwrap_or_default()),
                        Err(e) => format!("Cannot write the design: {e}"),
                    }
                }
                None => "This design has no file yet. Ploceus writes design.weave when it first builds it.".into(),
            };
            app.notify(note);
        }
        None => {}
    }
}

struct Grid {
    left: f32,
    cols: usize,
    w: f32,
}

#[allow(clippy::too_many_arguments)]
fn in_design(ui: &mut Ui, st: &mut HardwareState, g: &Grid, top: f32, rows: &[Row], built: bool, todo: &mut Option<Do>, t: &Theme) -> f32 {
    if rows.is_empty() {
        let msg = if built { "This design buys nothing yet. Add parts from the catalog, or ask for them." } else { "The design has not built yet." };
        widgets::text(ui, ui.painter(), pos2(g.left, top + 14.0), Align2::LEFT_CENTER, msg, sans(13.0, 400), t.muted);
        return top + 28.0;
    }
    let texts: Vec<CardText> = rows.iter().map(|r| card_text(ui, r, g.w - 32.0, t)).collect();
    let mut y = top;
    for (ri, chunk) in rows.chunks(g.cols).enumerate() {
        let row_h = (0..chunk.len()).map(|k| PREVIEW_H + texts[ri * g.cols + k].height).fold(0.0, f32::max) + 2.0;
        for (k, row) in chunk.iter().enumerate() {
            let i = ri * g.cols + k;
            let card = Rect::from_min_size(pos2(g.left + k as f32 * (g.w + GAP), y), vec2(g.w, row_h));
            if let Some(d) = card_ui(ui, st, card, i, row, &texts[i], t) {
                *todo = Some(d);
            }
        }
        y += row_h + GAP;
    }
    y - GAP
}

fn card_frame(p: &egui::Painter, card: Rect, t: &Theme) {
    widgets::shadows(p, card, cr(16.0), &t.shadow_sm());
    p.rect_filled(card, cr(16.0), t.surface);
}

fn preview_rect(card: Rect) -> Rect {
    Rect::from_min_size(card.min + vec2(1.0, 1.0), vec2(card.width() - 2.0, PREVIEW_H))
}

fn card_ui(ui: &mut Ui, st: &mut HardwareState, card: Rect, i: usize, row: &Row, text: &CardText, t: &Theme) -> Option<Do> {
    if !ui.is_rect_visible(card.expand(8.0)) {
        return None;
    }
    let p = ui.painter().clone();
    card_frame(&p, card, t);
    let prev = preview_rect(card);
    preview_ui(ui, st, prev, &row.key, &row.name, row.design.as_deref(), &row.look, t);
    // Quantity badge.
    let g = galley(ui, format!("× {}", row.qty), sans(13.0, 650), t.text);
    let br = Rect::from_min_size(card.min + vec2(12.0, 12.0), vec2(g.size().x + 18.0, 19.5 + 8.0));
    p.rect_filled(br, cr(br.height() / 2.0), t.raised);
    widgets::put(&p, br.center(), Align2::CENTER_CENTER, g);
    let x = card.left() + 16.0;
    let mut y = prev.bottom() + 16.0;
    p.galley(pos2(x, y), text.name.clone(), t.text);
    y += text.name.size().y;
    for (gap, g) in &text.lines {
        y += gap;
        p.galley(pos2(x, y), g.clone(), t.text2);
        y += g.size().y;
    }
    let mut todo = None;
    let mid = card.bottom() - 1.0 - 16.0 - 16.0;
    let b = Pill::new("Code").icon(icons::FILE_CODE).height(32.0).pad(13.0);
    let w = b.width(ui);
    let mut c = widgets::child(ui, card, ("hw-buttons", i));
    if crate::files::motion::btn(&mut c, b, pos2(x, mid), Align2::LEFT_CENTER).clicked() {
        todo = Some(Do::Code(row.at.clone()));
    }
    if row.placed && crate::files::motion::btn(&mut c, Pill::new("Show on model").icon(icons::BOX).height(32.0).pad(13.0), pos2(x + w + 8.0, mid), Align2::LEFT_CENTER).clicked() {
        todo = Some(Do::Locate(i));
    }
    p.rect_stroke(card, cr(16.0), Stroke::new(1.0, t.line), StrokeKind::Inside);
    todo
}

// ---------------------------------------------------------------- catalogue

fn search_bar(ui: &mut Ui, st: &mut HardwareState, r: Rect, t: &Theme) {
    const GROUP_W: f32 = 190.0;
    let field = Rect::from_min_max(r.min, pos2((r.right() - GROUP_W - 10.0).max(r.left() + 80.0), r.bottom()));
    let id = ui.scope_id().with("hardware-search");
    let focused = ui.ctx().memory(|m| m.has_focus(id));
    let p = ui.painter().clone();
    p.rect(field, cr(17.0), t.surface, Stroke::new(1.0, if focused { t.text } else { t.line2 }), StrokeKind::Inside);
    icons::paint(&p, icons::SEARCH, pos2(field.left() + 18.0, field.center().y), 15.0, t.muted);
    let n = catalog::entries().len();
    let edit = egui::TextEdit::singleline(&mut st.query)
        .id(id)
        .frame(egui::Frame::NONE)
        .font(sans(13.5, 440))
        .text_color(t.text)
        .hint_text(egui::RichText::new(format!("Search {n} kinds of parts: M3 insert, 608, nema 17…")).color(t.muted).font(sans(13.5, 440)))
        .align(Align2::LEFT_CENTER)
        .margin(egui::Margin::ZERO);
    ui.put(Rect::from_min_max(pos2(field.left() + 34.0, field.top() + 2.0), pos2(field.right() - 14.0, field.bottom() - 2.0)), edit);
    let shown = st.group.clone().unwrap_or_else(|| "All groups".into());
    let mut c = widgets::child(ui, Rect::from_min_max(pos2(r.right() - GROUP_W, r.top()), r.max), "hardware-group");
    widgets::combo(&mut c, t, "hardware-group", &shown, GROUP_W, |ui| {
        if widgets::menu_item(ui, t, "All groups", st.group.is_none()) {
            st.group = None;
            ui.close();
        }
        for g in groups() {
            if widgets::menu_item(ui, t, g, st.group.as_deref() == Some(g)) {
                st.group = Some(g.to_string());
                ui.close();
            }
        }
    });
}

/// The catalogue's groups, in its order.
fn groups() -> &'static [&'static str] {
    static G: std::sync::OnceLock<Vec<&'static str>> = std::sync::OnceLock::new();
    G.get_or_init(|| {
        let mut out: Vec<&str> = vec![];
        for e in catalog::entries() {
            if !out.contains(&e.group()) {
                out.push(e.group());
            }
        }
        out
    })
}

const CONTROLS: f32 = 34.0;
/// A catalogue card's height: every card has the same, so only those in view are looked at.
const ENTRY_H: f32 = PREVIEW_H + 14.0 + 22.0 + 18.0 + 10.0 + CONTROLS + 10.0 + 50.0 + 10.0 + 32.0 + 16.0;

fn catalogue(ui: &mut Ui, st: &mut HardwareState, g: &Grid, top: f32, todo: &mut Option<Do>, t: &Theme) -> f32 {
    if st.hits.as_ref().is_none_or(|h| h.0 != st.query) {
        // (What was picked on a card gives way to the size searched for.)
        st.picks.clear();
        st.hits = Some((st.query.clone(), catalog::search(&st.query)));
    }
    let hits = st.hits.take().expect("just set");
    let within = |e: &Entry| st.group.as_deref().is_none_or(|g| e.group() == g);
    let list: Vec<(&'static Entry, Option<usize>)> = hits.1.iter().filter(|h| within(h.0)).copied().collect();
    st.hits = Some(hits);
    if list.is_empty() {
        let msg = "Nothing in the catalog has all those words. A part of your own goes in quotes: `hardware \"Draw latch\" x1`.";
        widgets::text(ui, ui.painter(), pos2(g.left, top + 14.0), Align2::LEFT_CENTER, msg, sans(13.0, 400), t.muted);
        return top + 28.0;
    }
    // Under headings when browsing; best first when searching.
    let sections: Vec<(Option<&str>, Vec<(&'static Entry, Option<usize>)>)> = if st.query.trim().is_empty() {
        groups().iter().map(|&n| (Some(n), list.iter().filter(|e| e.0.group() == n).copied().collect::<Vec<_>>())).filter(|s| !s.1.is_empty()).collect()
    } else {
        vec![(None, list)]
    };
    let mut y = top;
    for (head, items) in sections {
        if let Some(h) = head {
            let r = widgets::text(ui, ui.painter(), pos2(g.left, y + 14.0), Align2::LEFT_CENTER, h, sans(15.0, 650), t.text);
            widgets::text(ui, ui.painter(), pos2(r.right() + 9.0, y + 14.5), Align2::LEFT_CENTER, &items.len().to_string(), sans(13.0, 500), t.muted);
            y += 28.0 + 10.0;
        }
        for chunk in items.chunks(g.cols) {
            for (k, (e, row)) in chunk.iter().enumerate() {
                let card = Rect::from_min_size(pos2(g.left + k as f32 * (g.w + GAP), y), vec2(g.w, ENTRY_H));
                if ui.is_rect_visible(card.expand(8.0)) {
                    entry_ui(ui, st, card, e, *row, todo, t);
                }
            }
            y += ENTRY_H + GAP;
        }
        y += 8.0;
    }
    y - GAP
}

fn entry_ui(ui: &mut Ui, st: &mut HardwareState, card: Rect, e: &'static Entry, found: Option<usize>, todo: &mut Option<Do>, t: &Theme) {
    let (row, set) = st.picks.get(e.name.as_str()).cloned().unwrap_or((found, vec![]));
    let Some(mut item) = Item::shown(e, row) else { return };
    for (k, v) in &set {
        item = item.with(k, *v);
    }
    let p = ui.painter().clone();
    card_frame(&p, card, t);
    let prev = preview_rect(card);
    preview_ui(ui, st, prev, &e.name, &item.label(), Some(&item.design()), &e.look(), t);
    let x = card.left() + 16.0;
    let w = card.width() - 32.0;
    let mut y = prev.bottom() + 14.0;
    widgets::put(&p, pos2(x, y), Align2::LEFT_TOP, widgets::galley_elide(ui, &e.title, sans(15.5, 650), t.text, w));
    y += 22.0;
    let n = e.sizes.len();
    let sub = if n > 1 { format!("{} · {n} sizes", e.group()) } else { e.group().to_string() };
    widgets::put(&p, pos2(x, y), Align2::LEFT_TOP, widgets::galley_elide(ui, &sub, sans(12.5, 450), t.muted, w));
    y += 18.0 + 10.0;

    // Its size, and what can be set besides.
    let settings = item.settings();
    let sizes_w = if n < 2 { 0.0 } else if settings.is_empty() { w } else { (w * 0.52).floor() };
    let mut pick = (row, set.clone());
    let mut c = widgets::child(ui, Rect::from_min_size(pos2(x, y), vec2(w, CONTROLS)), ("hw-entry", &e.name));
    if n > 1 {
        let now = item.row.unwrap_or(0);
        let mut s = widgets::child(&mut c, Rect::from_min_size(pos2(x, y), vec2(sizes_w, CONTROLS)), "sizes");
        widgets::combo(&mut s, t, &e.name, &e.sizes[now], sizes_w, |ui| {
            // Long tables: only the names in view are laid out.
            let h = 30.0 + ui.spacing().item_spacing.y;
            let (from, _) = (ui.cursor().top(), 0);
            for (i, s) in e.sizes.iter().enumerate() {
                let r = Rect::from_min_size(pos2(ui.max_rect().left(), from + i as f32 * h), vec2(10.0, 30.0));
                if !ui.is_rect_visible(r) {
                    ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::hover());
                } else if widgets::menu_item(ui, t, s, i == now) {
                    pick = (Some(i), vec![]);
                    ui.close();
                }
            }
        });
    }
    let mut left = x + if sizes_w > 0.0 { sizes_w + 8.0 } else { 0.0 };
    let each = ((x + w - left + 8.0) / settings.len().max(1) as f32 - 8.0).min(130.0);
    for (name, word, v) in &settings {
        let r = Rect::from_min_size(pos2(left, y), vec2(each, CONTROLS));
        let mut v2 = *v;
        let mut s = widgets::child(&mut c, r, ("setting", name));
        p.rect(r, 9.0, t.surface, Stroke::new(1.0, t.line2), StrokeKind::Inside);
        s.visuals_mut().widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
        s.visuals_mut().widgets.hovered.weak_bg_fill = t.bg2;
        s.style_mut().override_font_id = Some(sans(13.0, 560));
        // Short words fit beside the number.
        let prefix = if each > 96.0 { format!("{word} ") } else { String::new() };
        let drag = egui::DragValue::new(&mut v2).range(0.5..=2000.0).speed(0.25).max_decimals(2).prefix(prefix);
        if s.put(r.shrink(2.0), drag).on_hover_text(format!("{word}, mm")).changed() {
            pick.1.retain(|(k, _)| k != name);
            pick.1.push((name.clone(), v2));
        }
        left += each + 8.0;
    }
    if pick != (row, set) {
        st.picks.insert(e.name.as_str(), pick);
    }
    y += CONTROLS + 10.0;
    // (The settings are already shown above.)
    let dims: Vec<(String, f64)> = item.dims().into_iter().filter(|(k, _)| !settings.iter().any(|s| s.1 == *k)).collect();
    p.galley(pos2(x, y), widgets::galley_lh(ui, &spec(&dims), mono(11.5, 400), t.text2, w, 16.6, 3), t.text2);

    let mid = card.bottom() - 1.0 - 16.0 - 16.0;
    let mut b = widgets::child(ui, card, ("hw-entry-buttons", &e.name));
    if crate::files::motion::btn(&mut b, Pill::new("Add to design").icon(icons::PLUS).height(32.0).pad(13.0), pos2(x, mid), Align2::LEFT_CENTER).on_hover_text(format!("hardware {} x1", item.words())).clicked() {
        *todo = Some(Do::Add(item.words()));
    }
    if let Some(s) = item.source() {
        let url = s.split_whitespace().find(|w| w.starts_with("https://")).map(|u| u.trim_end_matches([',', ';', ')', '.']));
        let resp = widgets::IconBtn::new(if url.is_some() { icons::GLOBE } else { icons::FILE_TEXT }).ghost().size(32.0).icon_size(15.0).show(&mut b, pos2(card.right() - 16.0 - 14.0, mid), ("hw-source", &e.name));
        let resp = resp.on_hover_text(format!("Sizes from {s}"));
        if let Some(u) = url.filter(|_| resp.clicked()) {
            ui.ctx().open_url(egui::OpenUrl::new_tab(u));
        }
    }
    p.rect_stroke(card, cr(16.0), Stroke::new(1.0, t.line), StrokeKind::Inside);
}

// ---------------------------------------------------------------- preview

#[allow(clippy::too_many_arguments)]
fn preview_ui(ui: &mut Ui, st: &mut HardwareState, rect: Rect, key: &str, label: &str, design: Option<&str>, look: &[(String, String)], t: &Theme) {
    let ppp = ui.ctx().pixels_per_point();
    let size = [(rect.width() * ppp).round().max(1.0) as usize, (rect.height() * ppp).round().max(1.0) as usize];
    let load = design.map_or(Load::Nothing, |d| shelf::model(ui.ctx(), d, look));
    let pv = st.previews.entry(key.to_string()).or_insert_with(|| Preview { rot: None, tex: None, drawn: None, wait: None, seen: 0 });
    pv.seen = st.frame;
    let p = ui.painter().clone();
    if let Load::Ready(model) = &load {
        let mut rot = pv.rot.unwrap_or_else(|| shelf::pose(model));
        let resp = ui.interact(rect, ui.scope_id().with(("hw-preview", key)), Sense::click_and_drag());
        // The canvas takes focus (tabindex 0); arrow keys turn it 0.2 rad a press.
        if resp.clicked() || resp.drag_started() {
            resp.request_focus();
        }
        let mut turned = false;
        if resp.has_focus() {
            // Keep the arrows for rotating rather than moving focus.
            ui.memory_mut(|m| m.set_focus_lock_filter(resp.id, egui::EventFilter { horizontal_arrows: true, vertical_arrows: true, ..Default::default() }));
            let (mut dx, mut dy) = (0.0, 0.0);
            ui.input(|i| {
                for (k, x, y) in [(egui::Key::ArrowLeft, -0.2, 0.0), (egui::Key::ArrowRight, 0.2, 0.0), (egui::Key::ArrowUp, 0.0, -0.2), (egui::Key::ArrowDown, 0.0, 0.2)] {
                    if i.key_pressed(k) {
                        dx += x;
                        dy += y;
                    }
                }
            });
            if dx != 0.0 || dy != 0.0 {
                rot = Mat3::from_rotation_x(dy) * Mat3::from_rotation_y(dx) * rot;
                turned = true;
            }
        }
        if resp.dragged() {
            let d = resp.drag_delta();
            rot = Mat3::from_rotation_x(d.y * 0.016) * Mat3::from_rotation_y(d.x * 0.016) * rot;
            turned = true;
        }
        // `canvas { cursor: grab }`, `:active` grabbing.
        if resp.dragged() || resp.is_pointer_button_down_on() {
            ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
        } else if resp.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::Grab);
        }
        resp.on_hover_text(format!("{label}. Drag to rotate"));
        if turned {
            pv.rot = Some(rot);
        }
        let want: Drawn = (size, t.viewer, rot, design.unwrap_or_default().to_string());
        let mut img = None;
        if let Some((what, rx)) = &pv.wait
            && let Ok(i) = rx.try_recv()
        {
            img = Some((what.clone(), i));
            pv.wait = None;
        }
        if turned && pv.tex.is_some() {
            // In hand it keeps up with the pointer.
            img = Some((want.clone(), shelf::render(size, ppp, Some(model), rot, t.viewer)));
            pv.wait = None;
        } else if pv.drawn.as_ref() != Some(&want) && img.as_ref().is_none_or(|i| i.0 != want) && pv.wait.as_ref().is_none_or(|w| w.0 != want) {
            let (tx, rx) = mpsc::channel();
            let (ctx, model, bg) = (ui.ctx().clone(), model.clone(), t.viewer);
            shelf::later(move || {
                // (Dropped when another was asked for since.)
                let _ = tx.send(shelf::render(size, ppp, Some(&model), rot, bg));
                ctx.request_repaint();
            });
            pv.wait = Some((want, rx));
        }
        if let Some((what, img)) = img {
            match &mut pv.tex {
                Some(tex) => tex.set(img, TextureOptions::LINEAR),
                None => pv.tex = Some(ui.ctx().load_texture(format!("hw-{key}"), img, TextureOptions::LINEAR)),
            }
            pv.drawn = Some(what);
        }
    }
    match &pv.tex {
        Some(tex) if !matches!(load, Load::Nothing) => top_rounded_image(&p, tex.id(), rect, 15.0),
        _ => {
            p.rect_filled(rect, egui::CornerRadius { nw: 15, ne: 15, sw: 0, se: 0 }, t.viewer);
        }
    }
    match load {
        Load::Ready(_) if pv.tex.is_some() => {
            icons::paint(&p, icons::ROTATE3D, pos2(rect.right() - 14.0 - 8.0, rect.bottom() - 10.0 - 8.0), 16.0, t.muted);
        }
        // (The last size's picture stays while the next is made.)
        Load::Ready(_) | Load::Building => {
            if pv.tex.is_none() {
                icons::paint(&p, icons::LOADER_CIRCLE, rect.center(), 22.0, t.muted);
            }
        }
        // A thing of the design's own, by name only.
        Load::Nothing => {
            icons::paint(&p, icons::icon(icons::PACKAGE).stroke(1.2), rect.center() - vec2(0.0, 10.0), 40.0, t.muted);
            widgets::text(ui, &p, rect.center() + vec2(0.0, 26.0), Align2::CENTER_CENTER, "Not in the catalog", sans(12.0, 500), t.muted);
        }
    }
}

/// An image whose top corners are rounded (the card clips its preview).
fn top_rounded_image(p: &egui::Painter, tex: egui::TextureId, rect: Rect, r: f32) {
    let mut mesh = egui::Mesh::with_texture(tex);
    let uv = |q: Pos2| pos2((q.x - rect.left()) / rect.width(), (q.y - rect.top()) / rect.height());
    let mut pts = vec![];
    for (c, a0) in [(pos2(rect.left() + r, rect.top() + r), 180.0f32), (pos2(rect.right() - r, rect.top() + r), 270.0)] {
        for k in 0..=10 {
            let a = (a0 + k as f32 * 9.0).to_radians();
            pts.push(c + vec2(a.cos(), a.sin()) * r);
        }
    }
    pts.push(rect.right_bottom());
    pts.push(rect.left_bottom());
    let c = rect.center();
    mesh.vertices.push(egui::epaint::Vertex { pos: c, uv: uv(c), color: Color32::WHITE });
    for q in &pts {
        mesh.vertices.push(egui::epaint::Vertex { pos: *q, uv: uv(*q), color: Color32::WHITE });
    }
    let n = pts.len() as u32;
    for k in 0..n {
        mesh.add_triangle(0, 1 + k, 1 + (k + 1) % n);
    }
    p.add(mesh);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_is_added_after_the_others() {
        let add = |text: &str| {
            let (at, line) = with_line(text, "608 ball bearing");
            let mut s = text.to_string();
            s.insert_str(at, &line);
            s
        };
        assert_eq!(add("part a { b = box(1, 1, 1) }\n"), "part a { b = box(1, 1, 1) }\n\nhardware 608 ball bearing x1\n");
        assert_eq!(add("hardware M3 nut x4\n  at a.holes\n\ncheck x\n"), "hardware M3 nut x4\n  at a.holes\nhardware 608 ball bearing x1\n\ncheck x\n");
        assert_eq!(add("hardware M3 nut x4"), "hardware M3 nut x4\nhardware 608 ball bearing x1\n");
    }

    #[test]
    fn a_model_is_coloured_by_what_it_is_made_of() {
        let ctx = egui::Context::default();
        let e = catalog::named("lock_nut").unwrap();
        let it = Item::shown(e, None).unwrap();
        let m = loop {
            match shelf::model(&ctx, &it.design(), &e.look()) {
                Load::Ready(m) => break m,
                Load::Building => std::thread::sleep(std::time::Duration::from_millis(5)),
                Load::Nothing => panic!("no model"),
            }
        };
        assert_eq!(m.mats.len(), 2, "steel and nylon");
        let img = shelf::render([200, 120], 1.0, Some(&m), shelf::pose(&m), Color32::BLACK);
        assert!(img.pixels().iter().any(|p| *p != Color32::BLACK));
    }
}
