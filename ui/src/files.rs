//! Files stage tab (`FilesPanel.svelte`): the project's file tree on the left, the
//! selected file on the right. Source files are shown with line numbers and
//! highlight.js-style colours, Markdown/JSON/CSV get a rendered view, images and
//! PDFs a preview, other files a short note. Every file here is dummy data.

use std::collections::HashMap;

use egui::text::{LayoutJob, TextFormat, TextWrapping};
use egui::{Align2, Color32, CursorIcon, FontId, Id, Pos2, Rect, Sense, Shadow, Stroke, StrokeKind, TextureId, Ui, Vec2, pos2, vec2};

use crate::app::App;
use crate::icons::{self, Icon, icon};
use crate::theme::{Theme, hex, mono, rgba, sans, sh};
use crate::widgets::{self, Pill, SegOpt, cr, galley, galley_elide, galley_ls, put, theme};

#[derive(Default)]
pub struct FilesState {
    selected: Option<String>,
    /// 0 rendered, 1 raw (for files with two views).
    mode: usize,
    /// Bumped on every open so a newly opened file starts scrolled to the top.
    opened: u32,
    /// Highlighted lines of the file and view on screen.
    source: Option<Prepared>,
    /// Rendered previews standing in for the project's PNG files.
    images: HashMap<&'static str, (TextureId, Vec2)>,
    targets: Vec<crate::viewer::Target>,
    pdf_zoom: Option<f32>,
    lightbox: Option<(&'static str, f64)>,
    seg_gen: u32,
    seg_shown: bool,
    src_gen: u32,
}

struct Prepared {
    path: String,
    raw: bool,
    lines: Vec<Line>,
    widest: usize,
    coloured: bool,
}

const TREE_W: f32 = 230.0;
const LINE: f32 = 19.2; // 12 px text at line-height 1.6

/// The sample files (screenshot scenes of the old Files tab; no design shows them now).
#[allow(dead_code)]
pub fn show(app: &mut App, ui: &mut Ui, rect: Rect) {
    let t = theme(ui.ctx());
    let files = project_files();
    if app.editor.files.selected.is_none()
        && let Ok(path) = std::env::var("PANDA_FILES_OPEN")
        && let Some(f) = files.iter().find(|f| f.path == path)
    {
        open(&mut app.editor.files, f.path);
        // Test hook: open the picture in the lightbox too.
        if std::env::var("PANDA_FILES_LIGHTBOX").is_ok() && matches!(f.content, Content::Image(_)) {
            app.editor.files.lightbox = Some((f.path, widgets::now(ui)));
        }
    }
    if app.editor.files.selected.is_none() {
        let first = files.iter().find(|f| f.path == "model.py").or_else(|| files.iter().find(|f| f.path == "notes.md"));
        if let Some(f) = first {
            open(&mut app.editor.files, f.path);
        }
    }
    let p = ui.painter().clone();
    let tree = Rect::from_min_size(rect.min, vec2(TREE_W, rect.height()));
    let preview = Rect::from_min_max(pos2(tree.right(), rect.top()), rect.max);
    p.rect_filled(preview, 0.0, t.bg);
    p.rect_filled(tree, 0.0, t.bg1);
    p.vline(tree.right() - 0.5, tree.y_range(), Stroke::new(1.0, t.line));

    tree_ui(app, ui, tree.with_max_x(tree.right() - 1.0), &files, &t);
    preview_ui(app, ui, preview, &files, &t);
    lightbox(app, ui, &t);
}

fn open(st: &mut FilesState, path: &str) {
    if st.selected.as_deref() == Some(path) {
        return;
    }
    st.mode = 0;
    st.pdf_zoom = None;
    st.selected = Some(path.to_string());
    st.opened += 1;
}

// ---------------------------------------------------------------- tree

fn tree_ui(app: &mut App, ui: &mut Ui, rect: Rect, files: &[DFile], t: &Theme) {
    let mut c = widgets::child(ui, rect, "files-tree");
    // Chromium's 10px scrollbar: 3px border, 4px thumb, 3px border.
    c.style_mut().spacing.scroll.bar_outer_margin = 3.0;
    let head_h = 2.0 + 34.0 + 6.0;
    let total = 8.0 + head_h + files.len() as f32 * 30.0 + 8.0;
    let st = &mut app.editor.files;
    let mut clicked: Option<&'static str> = None;
    egui::ScrollArea::vertical().id_salt("files-tree-scroll").auto_shrink([false, false]).show_viewport(&mut c, |ui, _vp| {
        let w = ui.available_width();
        let (area, _) = ui.allocate_exact_size(vec2(w, total), Sense::hover());
        let p = ui.painter().clone();
        let inner = area.shrink(8.0);
        // Head: "Project files" and the open-folder button.
        let head = Rect::from_min_size(inner.min, vec2(inner.width(), head_h));
        let hy = head.top() + 2.0 + 17.0;
        let g = galley_ls(ui, "PROJECT FILES", sans(11.5, 600), t.muted, 0.4 / 11.5);
        put(&p, pos2(head.left() + 8.0, hy), Align2::LEFT_CENTER, g);
        motion::icon_btn(ui, icons::FOLDER_OPEN, 14.0, true, pos2(head.right() - 4.0 - 17.0, hy), "files-reveal").on_hover_text("Open folder");
        let mut y = head.bottom();
        for f in files {
            let r = Rect::from_min_size(pos2(inner.left(), y), vec2(inner.width(), 30.0));
            y += 30.0;
            if !ui.is_rect_visible(r) {
                continue;
            }
            let id = ui.scope_id().with(("entry", f.path));
            let resp = ui.interact(r, id, Sense::click());
            let resp = if f.dir { resp } else { resp.on_hover_cursor(CursorIcon::PointingHand) };
            let resp = resp.on_hover_text(f.path);
            let sel = st.selected.as_deref() == Some(f.path);
            // `.entry { transition: background 0.15s }`: hover bg-2, selected bg-3.
            let target = if sel {
                t.bg3
            } else if resp.hovered() {
                t.bg2
            } else {
                Color32::TRANSPARENT
            };
            let fill = motion::color(ui.ctx(), id.with("bg"), target, 0.15, motion::CSS_EASE);
            if fill.a() > 0 {
                p.rect_filled(r, cr(15.0), fill);
            }
            let depth = f.path.matches('/').count() as f32;
            let x = r.left() + 10.0 + depth * 14.0;
            let fg = if f.dir {
                t.muted
            } else if sel {
                t.text
            } else {
                t.text2
            };
            icons::paint(&p, entry_icon(f.path, f.dir), pos2(x + 6.5, r.center().y), 13.0, fg);
            let mut right = r.right() - 10.0;
            if !f.dir {
                let g = galley(ui, size_label(f.size), sans(11.0, 400), t.muted);
                let sr = put(&p, pos2(right, r.center().y), Align2::RIGHT_CENTER, g);
                right = sr.left() - 7.0;
            }
            let name = f.path.rsplit('/').next().unwrap_or(f.path);
            let g = galley_elide(ui, name, sans(12.8, 400), fg, right - (x + 20.0));
            put(&p, pos2(x + 20.0, r.center().y), Align2::LEFT_CENTER, g);
            if resp.clicked() && !f.dir {
                clicked = Some(f.path);
            }
        }
    });
    if let Some(path) = clicked {
        open(st, path);
    }
}

pub(crate) fn entry_icon(path: &str, dir: bool) -> Icon {
    if dir {
        return icon(icons::FOLDER);
    }
    let ext = ext_of(path);
    let any = |list: &[&str]| list.contains(&ext.as_str());
    icon(if any(&["png", "jpg", "jpeg", "webp", "gif", "bmp", "avif", "ico", "svg"]) {
        icons::FILE_IMAGE
    } else if any(&["json", "geojson", "ipynb", "jsonl"]) {
        icons::FILE_BRACES
    } else if any(&["csv", "tsv", "xls", "xlsx", "ods"]) {
        icons::FILE_SPREADSHEET
    } else if any(&[
        "py", "pyi", "js", "mjs", "cjs", "ts", "tsx", "jsx", "sh", "bash", "c", "h", "cpp", "cc", "hpp", "ino", "rs", "scad", "gcode", "gco", "nc", "html",
        "htm", "css", "xml", "yml", "yaml", "toml", "ini", "cfg", "sql", "panda",
    ]) {
        icons::FILE_CODE
    } else if any(&["stl", "step", "stp", "3mf", "obj", "ply", "glb", "gltf", "iges", "igs", "brep", "brp", "fcstd", "off", "dxf"]) {
        icons::FILE_BOX
    } else if any(&["zip", "gz", "7z", "tar"]) {
        icons::FILE_ARCHIVE
    } else if any(&["pdf", "md", "markdown", "txt", "log", "rst"]) {
        icons::FILE_TEXT
    } else {
        icons::FILE
    })
}

fn ext_of(path: &str) -> String {
    path.rsplit('/').next().unwrap_or("").rsplit('.').next().unwrap_or("").to_lowercase()
}

pub(crate) fn size_label(n: u64) -> String {
    if n > 1_000_000 {
        format!("{:.1} MB", n as f64 / 1e6)
    } else if n > 1000 {
        format!("{} KB", (n as f64 / 1e3).round())
    } else {
        format!("{n} B")
    }
}

// ---------------------------------------------------------------- preview

#[derive(Clone, Copy, PartialEq)]
enum Special {
    Markdown,
    Json,
    Csv,
}

fn preview_ui(app: &mut App, ui: &mut Ui, rect: Rect, files: &[DFile], t: &Theme) {
    let Some(path) = app.editor.files.selected.clone() else {
        let c = widgets::child(ui, rect, "files-none");
        widgets::text(&c, &c.painter().clone(), rect.center(), Align2::CENTER_CENTER, "Select a file to preview it.", sans(13.0, 400), t.muted);
        return;
    };
    let Some(file) = files.iter().find(|f| f.path == path) else {
        let c = widgets::child(ui, rect, "files-missing");
        widgets::text(&c, &c.painter().clone(), rect.center(), Align2::CENTER_CENTER, "This file no longer exists.", sans(13.0, 400), t.muted);
        return;
    };
    let ext = ext_of(file.path);
    let special = match (&file.content, ext.as_str()) {
        (Content::Text(_), "md" | "markdown" | "mdown") => Some(Special::Markdown),
        (Content::Text(_), "json" | "geojson" | "ipynb") => Some(Special::Json),
        (Content::Text(_), "csv" | "tsv") => Some(Special::Csv),
        _ => None,
    };
    // The view switch lives in `{#if special}`: it is created afresh (thumb placed
    // without sliding) whenever a file without one was shown in between.
    let st = &mut app.editor.files;
    if special.is_none() && st.seg_shown {
        st.seg_gen += 1;
    }
    st.seg_shown = special.is_some();
    let mut doc = rect;
    if let Some(sp) = special {
        let labels = match sp {
            Special::Markdown => ["Rendered", "Raw"],
            Special::Json => ["Formatted", "Raw"],
            Special::Csv => ["Table", "Raw"],
        };
        let opts = [SegOpt::label(labels[0]), SegOpt::label(labels[1])];
        let mut sel = app.editor.files.mode;
        segmented_sm(ui, pos2(rect.right() - 16.0, rect.top() + 10.0), ("files-format", app.editor.files.seg_gen), &opts, &mut sel);
        app.editor.files.mode = sel;
        doc.min.y += 10.0 + 34.0 + 8.0;
    }
    let raw = app.editor.files.mode == 1;
    let salt = ("files-doc", app.editor.files.opened, raw);
    match file.content {
        Content::Text(text) => match special {
            Some(Special::Markdown) if !raw => markdown_view(ui, doc, text, salt, t, app.editor.files.opened),
            Some(Special::Csv) if !raw => csv_view(ui, doc, text, salt, t),
            _ => source_view(&mut app.editor.files, ui, doc, file.path, text, raw, salt, t),
        },
        Content::Image(which) => image_view(app, ui, doc, file.path, which, salt, t),
        Content::Pdf => pdf_view(app, ui, doc, file.path, salt, t),
        Content::Binary | Content::Dir => binary_view(ui, doc, file, t),
    }
}

/// `Segmented.svelte` at size sm, with its CSS timing: the thumb slides
/// (transform and width 0.32s --ease, not on first render), labels change colour
/// over 0.2s --ease, and the hover wash (accent-bg) has no transition.
fn segmented_sm(ui: &mut Ui, pos: Pos2, salt: impl std::hash::Hash + std::fmt::Debug, opts: &[SegOpt], selected: &mut usize) -> Rect {
    let t = theme(ui.ctx());
    let (h, pad, font) = (26.0, 11.0, sans(12.5, 560));
    let widths: Vec<f32> = opts.iter().map(|o| pad * 2.0 + widgets::text_width(ui, o.label, font.clone())).collect();
    let total = widths.iter().sum::<f32>() + 6.0 + 2.0;
    let rect = Align2::RIGHT_TOP.anchor_size(pos, vec2(total, h + 8.0));
    let p = ui.painter().clone();
    p.rect(rect, cr(rect.height() / 2.0), t.bg2, Stroke::new(1.0, t.line), StrokeKind::Inside);
    let id = ui.scope_id().with(("seg", salt));
    let mut xs = vec![];
    let mut x = rect.left() + 4.0;
    for w in &widths {
        xs.push(x);
        x += w;
    }
    let sel = (*selected).min(opts.len().saturating_sub(1));
    let tx = motion::value(ui.ctx(), id.with("tx"), xs[sel] - rect.left(), 0.32, motion::EASE) + rect.left();
    let tw = motion::value(ui.ctx(), id.with("tw"), widths[sel], 0.32, motion::EASE);
    let thumb = Rect::from_min_size(pos2(tx, rect.top() + 4.0), vec2(tw, h));
    widgets::shadows(&p, thumb, cr(h / 2.0), &t.shadow_sm());
    p.rect(thumb, cr(h / 2.0), t.surface, Stroke::new(1.0, t.line2), StrokeKind::Inside);
    let idle = crate::theme::mix(t.text2, 0.5, t.muted);
    for (i, o) in opts.iter().enumerate() {
        let r = Rect::from_min_size(pos2(xs[i], rect.top() + 4.0), vec2(widths[i], h));
        let resp = ui.interact(r, id.with(i), Sense::click()).on_hover_cursor(CursorIcon::PointingHand).on_hover_text(o.label);
        if i != sel && resp.hovered() {
            p.rect_filled(r, cr(h / 2.0), t.accent_bg);
        }
        let target = if i == sel || resp.hovered() { t.text } else { idle };
        let fg = motion::color(ui.ctx(), id.with(("fg", i)), target, 0.2, motion::EASE);
        widgets::text(ui, &p, pos2(r.left() + pad, r.center().y), Align2::LEFT_CENTER, o.label, font.clone(), fg);
        if resp.clicked() {
            *selected = i;
        }
    }
    rect
}

/// `Loading.svelte`: a spinning LoaderCircle (`spin 0.9s linear infinite`) over
/// a label, the whole fading in with `appear 0.2s var(--ease) 0.15s both`.
fn loading(ui: &Ui, rect: Rect, label: &str, key: impl std::hash::Hash + std::fmt::Debug) {
    let t = theme(ui.ctx());
    let ctx = ui.ctx();
    let id = Id::new(("files-loading", key));
    let op = motion::once(ctx, id, 0.2, 0.15, motion::EASE);
    let turn = (motion::since(ctx, id.with("spin")) / 0.9).fract() as f32 * std::f32::consts::TAU;
    ctx.request_repaint();
    let mut p = ui.painter().clone();
    p.set_opacity(op);
    let g = galley_elide(ui, label, sans(12.5, 400), t.muted, 320.0);
    let top = rect.center().y - (18.0 + 10.0 + g.size().y) / 2.0;
    // lucide LoaderCircle: `M21 12a9 9 0 1 1-6.219-8.56`, 288° of a r=9 circle (24 grid).
    let c = pos2(rect.center().x, top + 9.0);
    let k = 18.0 / 24.0;
    let pts: Vec<Pos2> = (0..=48)
        .map(|i| {
            let a = turn + (i as f32 / 48.0) * 288f32.to_radians();
            c + vec2(a.cos(), a.sin()) * 9.0 * k
        })
        .collect();
    p.add(egui::Shape::line(pts, Stroke::new(2.0 * k, t.muted)));
    put(&p, pos2(rect.center().x, top + 18.0 + 10.0), Align2::CENTER_TOP, g);
}

/// `@keyframes fade` (opacity from 0) over `dur` with --ease, started the first
/// time `key` is seen. Returns the opacity.
fn fade(ui: &Ui, key: impl std::hash::Hash + std::fmt::Debug, dur: f64) -> f32 {
    motion::once(ui.ctx(), Id::new(("files-fade", key)), dur, 0.0, motion::EASE)
}

// ---------------------------------------------------------------- source

#[allow(clippy::too_many_arguments)]
fn source_view(st: &mut FilesState, ui: &mut Ui, rect: Rect, path: &str, text: &str, raw: bool, salt: impl std::hash::Hash + std::fmt::Debug, t: &Theme) {
    let fresh = st.source.as_ref().is_none_or(|s| s.path != path || s.raw != raw);
    if fresh {
        let shown = if !raw && is_json(path) { format_json(text).unwrap_or_else(|| text.to_string()) } else { text.to_string() };
        let widest = shown.split('\n').map(|l| l.chars().count()).max().unwrap_or(0);
        let lines = highlight(&shown, path);
        let coloured = lines.is_some();
        let lines = lines.unwrap_or_else(|| shown.split('\n').map(|l| vec![(Tok::Plain, l.to_string())]).collect());
        st.source = Some(Prepared { path: path.to_string(), raw, lines, widest, coloured });
        st.src_gen += 1;
    }
    let opened = st.opened;
    let src = st.source.as_ref().unwrap();
    let mut c = widgets::child(ui, rect, ("files-src", path));
    c.style_mut().spacing.scroll.bar_outer_margin = 3.0;
    // The source is rebuilt on every open and view switch, and the first block's
    // code (not its line numbers) fades in: `animation: fade 0.15s var(--ease)`.
    let code_op = fade(&c, ("src", opened, st.src_gen), 0.15);
    let font = mono(12.0, 400);
    let ch = widgets::text_width(&c, "0000000000", font.clone()) / 10.0;
    let n = src.lines.len();
    let digits = n.to_string().len().max(3) as f32;
    let gutter = digits * ch + 24.0;
    let content_w = src.widest as f32 * ch + 80.0;
    let total_h = 24.0 + n as f32 * LINE;
    let base = if src.coloured { t.text } else { t.text2 };
    let colors = syntax(t);
    egui::ScrollArea::both().id_salt(salt).auto_shrink([false, false]).show_viewport(&mut c, |ui, vp| {
        let w = ui.available_width().max(content_w);
        let (area, _) = ui.allocate_exact_size(vec2(w, total_h), Sense::hover());
        let p = ui.painter().clone();
        let mut faded = p.clone();
        faded.set_opacity(code_op);
        let first = ((vp.top() - 12.0) / LINE).floor().max(0.0) as usize;
        let last = (((vp.bottom() - 12.0) / LINE).ceil().max(0.0) as usize + 1).min(n);
        for i in first..last {
            let y = area.top() + 12.0 + i as f32 * LINE + LINE / 2.0;
            let job = line_job(&src.lines[i], &font, base, &colors);
            let g = ui.fonts_mut(|f| f.layout_job(job));
            // Blocks are 500 lines; only the first one animates.
            put(if i < 500 { &faded } else { &p }, pos2(area.left() + gutter, y), Align2::LEFT_CENTER, g);
        }
        // Line numbers stay put when the code scrolls sideways.
        let gx = area.left() + vp.left();
        let gr = Rect::from_min_max(pos2(gx - 2.0, area.top()), pos2(gx + gutter, area.bottom()));
        p.rect_filled(gr, 0.0, t.bg);
        for i in first..last {
            let y = area.top() + 12.0 + i as f32 * LINE + LINE / 2.0;
            let g = galley(ui, (i + 1).to_string(), font.clone(), t.muted);
            put(&p, pos2(gx + gutter - 12.0, y), Align2::RIGHT_CENTER, g);
        }
    });
}

fn line_job(spans: &[(Tok, String)], font: &FontId, base: Color32, colors: &Syntax) -> LayoutJob {
    let mut job = LayoutJob::default();
    for (tok, s) in spans {
        if s.is_empty() {
            continue;
        }
        let (color, italics, bold) = match tok {
            Tok::Plain => (base, false, false),
            Tok::Kw => (colors.kw, false, false),
            Tok::Str => (colors.str, false, false),
            Tok::Num => (colors.num, false, false),
            Tok::Fn => (colors.fn_, false, false),
            Tok::Type => (colors.ty, false, false),
            Tok::Com => (colors.com, true, false),
            Tok::Attr => (colors.attr, false, false),
            Tok::Meta => (colors.meta, false, false),
            Tok::Strong => (base, false, true),
            Tok::Em => (base, true, false),
        };
        let font_id = if bold { mono(font.size, 600) } else { font.clone() };
        job.append(s, 0.0, TextFormat { font_id, color, italics, ..Default::default() });
    }
    if job.sections.is_empty() {
        job.append(" ", 0.0, TextFormat { font_id: font.clone(), color: base, ..Default::default() });
    }
    job.wrap = TextWrapping::no_max_width();
    job
}

/// Panda source as one layout job, coloured as the Files tab colours it (the
/// Code tab's editor). Plain if the colouring would not give back the text.
pub fn panda_job(text: &str, font: &FontId, t: &Theme) -> LayoutJob {
    let colors = syntax(t);
    let mut job = LayoutJob::default();
    let plain = TextFormat { font_id: font.clone(), color: t.text, ..Default::default() };
    for (i, line) in hl_panda(text).iter().enumerate() {
        if i > 0 {
            job.append("\n", 0.0, plain.clone());
        }
        if line.iter().all(|(_, s)| s.is_empty()) {
            continue;
        }
        let lj = line_job(line, font, t.text, &colors);
        for sec in &lj.sections {
            job.append(&lj.text[sec.byte_range.start.0..sec.byte_range.end.0], 0.0, sec.format.clone());
        }
    }
    if job.text != text {
        return LayoutJob::single_section(text.to_string(), plain);
    }
    job.wrap = TextWrapping::no_max_width();
    job
}

struct Syntax {
    kw: Color32,
    str: Color32,
    num: Color32,
    fn_: Color32,
    ty: Color32,
    com: Color32,
    attr: Color32,
    meta: Color32,
}

fn syntax(t: &Theme) -> Syntax {
    if t.dark {
        Syntax {
            kw: hex(0xd08bf0),
            str: hex(0x9ccc65),
            num: hex(0xf0a35e),
            fn_: hex(0x7cb0ff),
            ty: hex(0xe8c070),
            com: hex(0x7d838c),
            attr: hex(0xff8f80),
            meta: hex(0xa99cff),
        }
    } else {
        Syntax {
            kw: hex(0xa626a4),
            str: hex(0x3d8a2a),
            num: hex(0xb35c00),
            fn_: hex(0x2f63c9),
            ty: hex(0xb0761a),
            com: hex(0x8a8f98),
            attr: hex(0xc0392b),
            meta: hex(0x6b5fc7),
        }
    }
}

// ---------------------------------------------------------------- highlighting

/// highlight.js scopes, reduced to the colours FilesPanel gives them.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Tok {
    Plain,
    Kw,
    Str,
    Num,
    Fn,
    Type,
    Com,
    Attr,
    Meta,
    Strong,
    Em,
}

type Line = Vec<(Tok, String)>;

fn is_json(path: &str) -> bool {
    matches!(ext_of(path).as_str(), "json" | "geojson" | "ipynb")
}

/// Coloured lines, or None for plain text (no language for the extension).
fn highlight(text: &str, path: &str) -> Option<Vec<Line>> {
    match ext_of(path).as_str() {
        "py" | "pyw" | "pyi" => Some(hl_python(text)),
        "json" | "geojson" | "jsonl" | "ipynb" => Some(hl_json(text)),
        "md" | "markdown" | "mdown" => Some(hl_markdown(text)),
        "panda" => Some(hl_panda(text)),
        _ => None,
    }
}

struct Spans(Line);

impl Spans {
    fn push(&mut self, tok: Tok, s: &str) {
        if s.is_empty() {
            return;
        }
        if let Some(last) = self.0.last_mut()
            && last.0 == tok
        {
            last.1.push_str(s);
            return;
        }
        self.0.push((tok, s.to_string()));
    }
}

fn ident_start(c: char) -> bool {
    c.is_alphabetic() || c == '_'
}
fn ident_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn cat(c: &[char]) -> String {
    c.iter().collect()
}

/// A number literal at `i`, if one starts there: returns its end.
fn number_at(c: &[char], i: usize) -> Option<usize> {
    if i > 0 && (ident_char(c[i - 1]) || c[i - 1] == '.') {
        return None;
    }
    let digit = |k: usize| k < c.len() && c[k].is_ascii_digit();
    if !(digit(i) || (c[i] == '.' && digit(i + 1))) {
        return None;
    }
    let mut j = i;
    if c[j] == '0' && j + 1 < c.len() && matches!(c[j + 1], 'x' | 'X') {
        j += 2;
        while j < c.len() && (c[j].is_ascii_hexdigit() || c[j] == '_') {
            j += 1;
        }
        return Some(j);
    }
    while digit(j) || (j < c.len() && c[j] == '_') {
        j += 1;
    }
    if j < c.len() && c[j] == '.' && !(j + 1 < c.len() && (ident_start(c[j + 1]) || c[j + 1] == '.')) {
        j += 1;
        while digit(j) {
            j += 1;
        }
    }
    if j < c.len() && matches!(c[j], 'e' | 'E') && (digit(j + 1) || (j + 2 < c.len() && matches!(c[j + 1], '+' | '-') && digit(j + 2))) {
        j += 2;
        while digit(j) {
            j += 1;
        }
    }
    if j < c.len() && matches!(c[j], 'j' | 'J' | 'l' | 'L') {
        j += 1;
    }
    if j < c.len() && ident_char(c[j]) {
        return None;
    }
    Some(j)
}

const PY_KEYWORDS: &[&str] = &[
    "and", "as", "assert", "async", "await", "break", "case", "class", "continue", "def", "del", "elif", "else", "except", "finally", "for", "from", "global",
    "if", "import", "in", "is", "lambda", "match", "nonlocal", "not", "or", "pass", "raise", "return", "try", "while", "with", "yield", "abs", "all", "any",
    "ascii", "bin", "bool", "breakpoint", "bytearray", "bytes", "callable", "chr", "classmethod", "compile", "complex", "delattr", "dict", "dir", "divmod",
    "enumerate", "eval", "exec", "filter", "float", "format", "frozenset", "getattr", "globals", "hasattr", "hash", "help", "hex", "id", "input", "int",
    "isinstance", "issubclass", "iter", "len", "list", "locals", "map", "max", "memoryview", "min", "next", "object", "oct", "open", "ord", "pow", "print",
    "property", "range", "repr", "reversed", "round", "set", "setattr", "slice", "sorted", "staticmethod", "str", "sum", "super", "tuple", "type", "vars",
    "zip", "__import__", "__debug__", "Ellipsis", "False", "None", "NotImplemented", "True",
];
const PY_TYPES: &[&str] = &["Any", "Callable", "Coroutine", "Dict", "List", "Literal", "Generic", "Optional", "Sequence", "Set", "Tuple", "Type", "Union"];

/// Python as highlight.js's python grammar colours it.
fn hl_python(text: &str) -> Vec<Line> {
    let mut out = vec![];
    let mut triple: Option<char> = None;
    let mut params = 0i32;
    for line in text.split('\n') {
        let c: Vec<char> = line.chars().collect();
        let mut s = Spans(vec![]);
        let mut i = 0;
        if let Some(q) = triple {
            match find_triple(&c, 0, q) {
                Some(end) => {
                    s.push(Tok::Str, &cat(&c[..end]));
                    i = end;
                    triple = None;
                }
                None => {
                    s.push(Tok::Str, line);
                    out.push(s.0);
                    continue;
                }
            }
        }
        let trimmed = line.trim_start();
        let lead = c.len() - trimmed.chars().count();
        // `import x` / `from x import y`: only the three keywords are coloured.
        if i == 0 && params == 0 && (trimmed.starts_with("import ") || (trimmed.starts_with("from ") && trimmed.contains(" import"))) {
            s.push(Tok::Plain, &cat(&c[..lead]));
            let mut j = lead;
            while j < c.len() {
                if c[j] == '#' {
                    s.push(Tok::Com, &cat(&c[j..]));
                    break;
                }
                if ident_start(c[j]) {
                    let k = word_end(&c, j);
                    let w = cat(&c[j..k]);
                    s.push(if matches!(w.as_str(), "from" | "import" | "as") { Tok::Kw } else { Tok::Plain }, &w);
                    j = k;
                } else {
                    s.push(Tok::Plain, &c[j].to_string());
                    j += 1;
                }
            }
            out.push(s.0);
            continue;
        }
        if i == 0 && trimmed.starts_with('@') {
            let end = c.iter().position(|&x| x == '#').unwrap_or(c.len());
            s.push(Tok::Plain, &cat(&c[..lead]));
            s.push(Tok::Meta, &cat(&c[lead..end]));
            if end < c.len() {
                s.push(Tok::Com, &cat(&c[end..]));
            }
            out.push(s.0);
            continue;
        }
        let mut after_def = false;
        let mut after_class = false;
        while i < c.len() {
            let ch = c[i];
            let plain = if params > 0 { Tok::Type } else { Tok::Plain };
            if ch == '#' {
                s.push(Tok::Com, &cat(&c[i..]));
                break;
            }
            if let Some((end, open)) = string_at(&c, i) {
                let fstr = c[i..].iter().take_while(|x| **x != '"' && **x != '\'').any(|x| matches!(x, 'f' | 'F' | 't' | 'T'));
                push_string(&mut s, &c[i..end], fstr);
                if let Some(q) = open {
                    triple = Some(q);
                }
                i = end;
                continue;
            }
            if let Some(end) = number_at(&c, i) {
                s.push(Tok::Num, &cat(&c[i..end]));
                i = end;
                continue;
            }
            if ident_start(ch) {
                let k = word_end(&c, i);
                let w = cat(&c[i..k]);
                let mut tok = plain;
                let mut is_def_name = false;
                if after_def {
                    tok = Tok::Fn;
                    after_def = false;
                    is_def_name = true;
                } else if after_class {
                    tok = Tok::Type;
                    after_class = false;
                } else if i > 0 && c[i - 1] == '.' {
                    let mut j = k;
                    while j < c.len() && c[j].is_whitespace() {
                        j += 1;
                    }
                    tok = match c.get(j) {
                        Some('(') => Tok::Fn,
                        Some('[') => plain,
                        _ => Tok::Attr,
                    };
                } else if w == "self" {
                    tok = Tok::Attr;
                } else if w.chars().count() >= 2 && PY_KEYWORDS.contains(&w.as_str()) {
                    tok = Tok::Kw;
                    if w == "def" && params == 0 {
                        after_def = true;
                    }
                    if w == "class" {
                        after_class = true;
                    }
                } else if PY_TYPES.contains(&w.as_str()) {
                    tok = Tok::Type;
                }
                s.push(tok, &w);
                i = k;
                // `def name(`: the parameters take the params colour.
                if is_def_name && k < c.len() && c[k] == '(' && c.get(k + 1) != Some(&')') {
                    s.push(Tok::Plain, "(");
                    params = 1;
                    i = k + 1;
                }
                continue;
            }
            if params > 0 {
                if ch == '(' {
                    params += 1;
                } else if ch == ')' {
                    params -= 1;
                    if params == 0 {
                        s.push(Tok::Plain, ")");
                        i += 1;
                        continue;
                    }
                }
            }
            s.push(plain, &ch.to_string());
            i += 1;
        }
        out.push(s.0);
    }
    out
}

fn word_end(c: &[char], mut j: usize) -> usize {
    while j < c.len() && ident_char(c[j]) {
        j += 1;
    }
    j
}

fn find_triple(c: &[char], from: usize, q: char) -> Option<usize> {
    let mut j = from;
    while j + 3 <= c.len() {
        if c[j] == '\\' {
            j += 2;
            continue;
        }
        if c[j] == q && c[j + 1] == q && c[j + 2] == q {
            return Some(j + 3);
        }
        j += 1;
    }
    None
}

/// A Python string starting at `i`: its end, and the quote when a triple-quoted string runs on.
fn string_at(c: &[char], i: usize) -> Option<(usize, Option<char>)> {
    if i > 0 && ident_char(c[i - 1]) {
        return None;
    }
    let mut j = i;
    while j < c.len() && j - i < 2 && matches!(c[j], 'r' | 'R' | 'b' | 'B' | 'u' | 'U' | 'f' | 'F' | 't' | 'T') {
        j += 1;
    }
    if j >= c.len() || !matches!(c[j], '"' | '\'') {
        return None;
    }
    let q = c[j];
    if j + 2 < c.len() && c[j + 1] == q && c[j + 2] == q {
        return Some(match find_triple(c, j + 3, q) {
            Some(end) => (end, None),
            None => (c.len(), Some(q)),
        });
    }
    let mut k = j + 1;
    while k < c.len() {
        if c[k] == '\\' {
            k += 2;
            continue;
        }
        if c[k] == q {
            return Some((k + 1, None));
        }
        k += 1;
    }
    Some((c.len(), None))
}

/// A string, with f-string replacement fields in the subst colour.
fn push_string(s: &mut Spans, c: &[char], fstr: bool) {
    if !fstr {
        s.push(Tok::Str, &cat(c));
        return;
    }
    let mut depth = 0;
    let mut start = 0;
    for (k, &ch) in c.iter().enumerate() {
        if ch == '{' && depth == 0 && c.get(k + 1) != Some(&'{') {
            s.push(Tok::Str, &cat(&c[start..k]));
            start = k;
            depth = 1;
        } else if ch == '{' && depth > 0 {
            depth += 1;
        } else if ch == '}' && depth > 0 {
            depth -= 1;
            if depth == 0 {
                s.push(Tok::Meta, &cat(&c[start..=k]));
                start = k + 1;
            }
        }
    }
    s.push(if depth > 0 { Tok::Meta } else { Tok::Str }, &cat(&c[start..]));
}

/// JSON: keys as attributes, strings, numbers and literals.
fn hl_json(text: &str) -> Vec<Line> {
    text.split('\n')
        .map(|line| {
            let c: Vec<char> = line.chars().collect();
            let mut s = Spans(vec![]);
            let mut i = 0;
            while i < c.len() {
                let ch = c[i];
                if ch == '"' {
                    let mut k = i + 1;
                    while k < c.len() && c[k] != '"' {
                        if c[k] == '\\' {
                            k += 1;
                        }
                        k += 1;
                    }
                    let end = (k + 1).min(c.len());
                    let mut j = end;
                    while j < c.len() && c[j].is_whitespace() {
                        j += 1;
                    }
                    s.push(if c.get(j) == Some(&':') { Tok::Attr } else { Tok::Str }, &cat(&c[i..end]));
                    i = end;
                    continue;
                }
                if ch == '-' || ch.is_ascii_digit() {
                    let start = i;
                    let j = if ch == '-' { i + 1 } else { i };
                    if j < c.len()
                        && let Some(end) = number_at(&c, j)
                    {
                        s.push(Tok::Num, &cat(&c[start..end]));
                        i = end;
                        continue;
                    }
                }
                if ident_start(ch) {
                    let k = word_end(&c, i);
                    let w = cat(&c[i..k]);
                    s.push(if matches!(w.as_str(), "true" | "false" | "null") { Tok::Kw } else { Tok::Plain }, &w);
                    i = k;
                    continue;
                }
                s.push(Tok::Plain, &ch.to_string());
                i += 1;
            }
            s.0
        })
        .collect()
}

/// Markdown source: headings, list markers, code, emphasis, quotes and links.
fn hl_markdown(text: &str) -> Vec<Line> {
    let mut fenced = false;
    text.split('\n')
        .map(|line| {
            let mut s = Spans(vec![]);
            let t = line.trim_start();
            if t.starts_with("```") {
                fenced = !fenced;
                s.push(Tok::Str, line);
                return s.0;
            }
            if fenced {
                s.push(Tok::Str, line);
                return s.0;
            }
            if t.starts_with('#') {
                s.push(Tok::Fn, line);
                return s.0;
            }
            if t.starts_with('>') {
                s.push(Tok::Com, line);
                return s.0;
            }
            let lead = line.len() - t.len();
            let marker = if t.starts_with("- ") || t.starts_with("* ") || t.starts_with("+ ") {
                Some(1)
            } else {
                let d = t.chars().take_while(|c| c.is_ascii_digit()).count();
                (d > 0 && t[d..].starts_with(". ")).then_some(d + 1)
            };
            let mut rest = line;
            if let Some(m) = marker {
                s.push(Tok::Plain, &line[..lead]);
                s.push(Tok::Num, &line[lead..lead + m]);
                rest = &line[lead + m..];
            }
            md_inline_raw(&mut s, rest);
            s.0
        })
        .collect()
}

fn md_inline_raw(s: &mut Spans, text: &str) {
    let c: Vec<char> = text.chars().collect();
    let mut i = 0;
    while i < c.len() {
        if c[i] == '`'
            && let Some(k) = c[i + 1..].iter().position(|&x| x == '`')
        {
            s.push(Tok::Str, &cat(&c[i..i + k + 2]));
            i += k + 2;
            continue;
        }
        if c[i] == '*'
            && c.get(i + 1) == Some(&'*')
            && let Some(k) = (i + 2..c.len().saturating_sub(1)).find(|&k| c[k] == '*' && c[k + 1] == '*')
        {
            s.push(Tok::Strong, &cat(&c[i..k + 2]));
            i = k + 2;
            continue;
        }
        if (c[i] == '_' || c[i] == '*')
            && (i == 0 || !ident_char(c[i - 1]))
            && let Some(k) = c[i + 1..].iter().position(|&x| x == c[i])
            && k > 0
        {
            s.push(Tok::Em, &cat(&c[i..i + k + 2]));
            i += k + 2;
            continue;
        }
        if c[i] == '['
            && let Some(k) = c[i..].iter().position(|&x| x == ']')
            && c.get(i + k + 1) == Some(&'(')
            && let Some(e) = c[i + k + 1..].iter().position(|&x| x == ')')
        {
            s.push(Tok::Plain, "[");
            s.push(Tok::Str, &cat(&c[i + 1..i + k]));
            s.push(Tok::Plain, "](");
            s.push(Tok::Meta, &cat(&c[i + k + 2..i + k + 1 + e]));
            s.push(Tok::Plain, ")");
            i += k + 2 + e;
            continue;
        }
        s.push(Tok::Plain, &c[i].to_string());
        i += 1;
    }
}

const PANDA_KEYWORDS: &[&str] = &[
    "design", "param", "let", "part", "material", "check", "require", "in", "on", "at", "through", "cut", "add", "fn", "if", "else", "for", "use", "include", "as", "export",
    "along", "depth", "true", "false",
];

/// Panda source, coloured the way the highlight.js grammars colour their closest relatives.
fn hl_panda(text: &str) -> Vec<Line> {
    text.split('\n')
        .map(|line| {
            let c: Vec<char> = line.chars().collect();
            let mut s = Spans(vec![]);
            let mut i = 0;
            let mut name_next = false;
            while i < c.len() {
                let ch = c[i];
                if ch == '/' && c.get(i + 1) == Some(&'/') {
                    s.push(Tok::Com, &cat(&c[i..]));
                    break;
                }
                if ch == '"' {
                    let end = c[i + 1..].iter().position(|&x| x == '"').map(|k| i + k + 2).unwrap_or(c.len());
                    s.push(Tok::Str, &cat(&c[i..end]));
                    i = end;
                    continue;
                }
                if ch == '@' && c.get(i + 1).is_some_and(|x| ident_start(*x)) {
                    let k = word_end(&c, i + 1);
                    s.push(Tok::Meta, &cat(&c[i..k]));
                    i = k;
                    continue;
                }
                if let Some(end) = number_at(&c, i) {
                    s.push(Tok::Num, &cat(&c[i..end]));
                    i = end;
                    continue;
                }
                if ident_start(ch) {
                    let k = word_end(&c, i);
                    let w = cat(&c[i..k]);
                    let tok = if name_next {
                        name_next = false;
                        Tok::Type
                    } else if PANDA_KEYWORDS.contains(&w.as_str()) && c.get(k) != Some(&':') {
                        name_next = matches!(w.as_str(), "design" | "part");
                        Tok::Kw
                    } else if c.get(k) == Some(&'(') {
                        Tok::Fn
                    } else if i > 0 && c[i - 1] == '.' {
                        Tok::Attr
                    } else {
                        Tok::Plain
                    };
                    s.push(tok, &w);
                    i = k;
                    continue;
                }
                s.push(Tok::Plain, &ch.to_string());
                i += 1;
            }
            s.0
        })
        .collect()
}

// ---------------------------------------------------------------- JSON formatting

enum J {
    Plain(String),
    Arr(Vec<J>),
    Obj(Vec<(String, J)>),
}

struct JParser<'a> {
    c: &'a [char],
    i: usize,
}

impl JParser<'_> {
    fn ws(&mut self) {
        while self.i < self.c.len() && self.c[self.i].is_whitespace() {
            self.i += 1;
        }
    }
    fn string(&mut self) -> Option<String> {
        if self.c.get(self.i) != Some(&'"') {
            return None;
        }
        let start = self.i;
        self.i += 1;
        while self.i < self.c.len() && self.c[self.i] != '"' {
            if self.c[self.i] == '\\' {
                self.i += 1;
            }
            self.i += 1;
        }
        self.i += 1;
        (self.i <= self.c.len()).then(|| cat(&self.c[start..self.i]))
    }
    fn value(&mut self) -> Option<J> {
        self.ws();
        let ch = *self.c.get(self.i)?;
        match ch {
            '{' => {
                self.i += 1;
                let mut items = vec![];
                self.ws();
                if self.c.get(self.i) == Some(&'}') {
                    self.i += 1;
                    return Some(J::Obj(items));
                }
                loop {
                    self.ws();
                    let k = self.string()?;
                    self.ws();
                    if self.c.get(self.i) != Some(&':') {
                        return None;
                    }
                    self.i += 1;
                    let v = self.value()?;
                    items.push((k, v));
                    self.ws();
                    match self.c.get(self.i)? {
                        ',' => self.i += 1,
                        '}' => {
                            self.i += 1;
                            return Some(J::Obj(items));
                        }
                        _ => return None,
                    }
                }
            }
            '[' => {
                self.i += 1;
                let mut items = vec![];
                self.ws();
                if self.c.get(self.i) == Some(&']') {
                    self.i += 1;
                    return Some(J::Arr(items));
                }
                loop {
                    items.push(self.value()?);
                    self.ws();
                    match self.c.get(self.i)? {
                        ',' => self.i += 1,
                        ']' => {
                            self.i += 1;
                            return Some(J::Arr(items));
                        }
                        _ => return None,
                    }
                }
            }
            '"' => self.string().map(J::Plain),
            _ => {
                let start = self.i;
                while self.i < self.c.len() && !matches!(self.c[self.i], ',' | ']' | '}') && !self.c[self.i].is_whitespace() {
                    self.i += 1;
                }
                let tok = cat(&self.c[start..self.i]);
                if matches!(tok.as_str(), "true" | "false" | "null") {
                    return Some(J::Plain(tok));
                }
                let n: f64 = tok.parse().ok()?;
                Some(J::Plain(if n.fract() == 0.0 && n.abs() < 1e21 { format!("{}", n as i64) } else { format!("{n}") }))
            }
        }
    }
}

/// `formatJson` from highlight.js: short objects and plain lists stay on one line,
/// long number lists wrap like a paragraph.
fn format_json(text: &str) -> Option<String> {
    let c: Vec<char> = text.chars().collect();
    let mut p = JParser { c: &c, i: 0 };
    let v = p.value()?;
    p.ws();
    if p.i != c.len() {
        return None;
    }
    const WIDTH: usize = 100;
    fn plain(v: &J) -> bool {
        matches!(v, J::Plain(_))
    }
    fn s(v: &J) -> &str {
        match v {
            J::Plain(s) => s,
            _ => "",
        }
    }
    fn out(v: &J, pad: &str) -> String {
        let inner = format!("{pad}  ");
        match v {
            J::Plain(s) => s.clone(),
            J::Arr(items) => {
                if items.is_empty() {
                    return "[]".into();
                }
                if items.iter().all(plain) {
                    let strs: Vec<&str> = items.iter().map(s).collect();
                    let one = format!("[{}]", strs.join(", "));
                    if one.len() + pad.len() <= WIDTH {
                        return one;
                    }
                    let mut lines = vec![];
                    let mut line = String::new();
                    for item in strs {
                        if !line.is_empty() && inner.len() + line.len() + item.len() + 2 > WIDTH {
                            lines.push(format!("{inner}{line},"));
                            line.clear();
                        }
                        if !line.is_empty() {
                            line.push_str(", ");
                        }
                        line.push_str(item);
                    }
                    lines.push(format!("{inner}{line}"));
                    return format!("[\n{}\n{pad}]", lines.join("\n"));
                }
                let parts: Vec<String> = items.iter().map(|x| format!("{inner}{}", out(x, &inner))).collect();
                format!("[\n{}\n{pad}]", parts.join(",\n"))
            }
            J::Obj(items) => {
                if items.is_empty() {
                    return "{}".into();
                }
                if items.iter().all(|(_, v)| plain(v)) {
                    let one = format!("{{{}}}", items.iter().map(|(k, v)| format!("{k}: {}", s(v))).collect::<Vec<_>>().join(", "));
                    if one.len() + pad.len() <= 80 {
                        return one;
                    }
                }
                let parts: Vec<String> = items.iter().map(|(k, v)| format!("{inner}{k}: {}", out(v, &inner))).collect();
                format!("{{\n{}\n{pad}}}", parts.join(",\n"))
            }
        }
    }
    Some(out(&v, ""))
}

// ---------------------------------------------------------------- markdown

enum Block {
    Heading(u8, String),
    Para(String),
    List(bool, Vec<String>),
    Code(String),
    Quote(String),
    Table(Vec<Vec<String>>),
    Rule,
}

fn list_item(l: &str) -> Option<(bool, String)> {
    let t = l.trim_start();
    if let Some(r) = t.strip_prefix("- ").or_else(|| t.strip_prefix("* ")) {
        return Some((false, r.to_string()));
    }
    let d = t.chars().take_while(|c| c.is_ascii_digit()).count();
    if d > 0 && t[d..].starts_with(". ") {
        return Some((true, t[d + 2..].to_string()));
    }
    None
}

fn md_blocks(text: &str) -> Vec<Block> {
    let mut out = vec![];
    let lines: Vec<&str> = text.lines().collect();
    let mut i = 0;
    while i < lines.len() {
        let l = lines[i];
        let t = l.trim();
        if t.is_empty() {
            i += 1;
        } else if t.starts_with("```") {
            let mut code = vec![];
            i += 1;
            while i < lines.len() && !lines[i].trim().starts_with("```") {
                code.push(lines[i]);
                i += 1;
            }
            i += 1;
            out.push(Block::Code(code.join("\n")));
        } else if t.starts_with('#') {
            let level = t.chars().take_while(|&c| c == '#').count() as u8;
            out.push(Block::Heading(level, t[level as usize..].trim().to_string()));
            i += 1;
        } else if t == "---" || t == "***" {
            out.push(Block::Rule);
            i += 1;
        } else if t.starts_with('>') {
            let mut q = vec![];
            while i < lines.len() && lines[i].trim().starts_with('>') {
                q.push(lines[i].trim().trim_start_matches('>').trim());
                i += 1;
            }
            out.push(Block::Quote(q.join(" ")));
        } else if t.starts_with('|') {
            let mut rows = vec![];
            while i < lines.len() && lines[i].trim().starts_with('|') {
                let r = lines[i].trim().trim_matches('|');
                if !r.chars().all(|c| matches!(c, '-' | '|' | ':' | ' ')) {
                    rows.push(r.split('|').map(|x| x.trim().to_string()).collect());
                }
                i += 1;
            }
            out.push(Block::Table(rows));
        } else if let Some((ordered, _)) = list_item(l) {
            let mut items: Vec<String> = vec![];
            while i < lines.len() {
                if let Some((_, item)) = list_item(lines[i]) {
                    items.push(item);
                } else if !lines[i].trim().is_empty() && lines[i].starts_with("  ") && !items.is_empty() {
                    let last = items.last_mut().unwrap();
                    last.push(' ');
                    last.push_str(lines[i].trim());
                } else {
                    break;
                }
                i += 1;
            }
            out.push(Block::List(ordered, items));
        } else {
            let mut para = vec![];
            while i < lines.len() {
                let t = lines[i].trim();
                if t.is_empty() || t.starts_with('#') || t.starts_with("```") || t.starts_with('>') || t.starts_with('|') || list_item(lines[i]).is_some() {
                    break;
                }
                para.push(t);
                i += 1;
            }
            out.push(Block::Para(para.join(" ")));
        }
    }
    out
}

/// Inline Markdown (bold, italic, code, links) as a wrapped layout job.
#[allow(clippy::too_many_arguments)]
fn md_job(text: &str, size: f32, weight: u16, color: Color32, t: &Theme, width: f32, line_h: f32, letter: f32) -> LayoutJob {
    let mut job = LayoutJob::default();
    let c: Vec<char> = text.chars().collect();
    let fmt = |font_id: FontId, color: Color32| TextFormat { font_id, color, line_height: Some(line_h), extra_letter_spacing: letter, valign: egui::Align::Center, ..Default::default() };
    let mut i = 0;
    let mut buf = String::new();
    let flush = |job: &mut LayoutJob, buf: &mut String| {
        if !buf.is_empty() {
            job.append(buf, 0.0, fmt(sans(size, weight), color));
            buf.clear();
        }
    };
    while i < c.len() {
        if c[i] == '`'
            && let Some(k) = c[i + 1..].iter().position(|&x| x == '`')
        {
            flush(&mut job, &mut buf);
            let code = format!("\u{2009}{}\u{2009}", cat(&c[i + 1..i + 1 + k]));
            let mut f = fmt(mono(size * 0.86, 400), color);
            f.background = t.bg2;
            job.append(&code, 0.0, f);
            i += k + 2;
            continue;
        }
        if c[i] == '*'
            && c.get(i + 1) == Some(&'*')
            && let Some(k) = (i + 2..c.len().saturating_sub(1)).find(|&k| c[k] == '*' && c[k + 1] == '*')
        {
            flush(&mut job, &mut buf);
            job.append(&cat(&c[i + 2..k]), 0.0, fmt(sans(size, 700), color));
            i = k + 2;
            continue;
        }
        if (c[i] == '_' || c[i] == '*')
            && (i == 0 || !ident_char(c[i - 1]))
            && let Some(k) = c[i + 1..].iter().position(|&x| x == c[i])
            && k > 0
        {
            flush(&mut job, &mut buf);
            let mut f = fmt(sans(size, weight), color);
            f.italics = true;
            job.append(&cat(&c[i + 1..i + 1 + k]), 0.0, f);
            i += k + 2;
            continue;
        }
        if c[i] == '['
            && let Some(k) = c[i..].iter().position(|&x| x == ']')
            && c.get(i + k + 1) == Some(&'(')
            && let Some(e) = c[i + k + 1..].iter().position(|&x| x == ')')
        {
            flush(&mut job, &mut buf);
            let mut f = fmt(sans(size, weight), t.text);
            f.underline = Stroke::new(1.0, t.muted);
            job.append(&cat(&c[i + 1..i + k]), 0.0, f);
            i += k + 2 + e;
            continue;
        }
        buf.push(c[i]);
        i += 1;
    }
    flush(&mut job, &mut buf);
    job.wrap = TextWrapping { max_width: width, ..Default::default() };
    job
}

fn markdown_view(ui: &mut Ui, rect: Rect, text: &str, salt: impl std::hash::Hash + std::fmt::Debug, t: &Theme, _opened: u32) {
    // The rendered article has no entry animation in the old panel.
    let mut c = widgets::child(ui, rect, ("files-md", text.len()));
    c.style_mut().spacing.scroll.bar_outer_margin = 3.0;
    let blocks = md_blocks(text);
    let h_id = Id::new(("files-md-h", text.len()));
    let last_h: f32 = c.ctx().data(|d| d.get_temp(h_id)).unwrap_or(rect.height());
    egui::ScrollArea::vertical().id_salt(salt).auto_shrink([false, false]).show_viewport(&mut c, |ui, _vp| {
        let avail = ui.available_width();
        let (area, _) = ui.allocate_exact_size(vec2(avail, last_h), Sense::hover());
        let p = ui.painter().clone();
        let pad_x = (avail * 0.04).clamp(18.0, 36.0);
        let w = avail.min(820.0);
        let left = area.left() + (avail - w) / 2.0 + pad_x;
        let width = w - pad_x * 2.0;
        let mut y = area.top() + 8.0;
        let size = 15.0;
        let mut first = true;
        for b in &blocks {
            match b {
                Block::Heading(level, s) => {
                    let hs = match level {
                        1 => 24.0,
                        2 => 19.0,
                        3 => 16.0,
                        _ => 15.0,
                    };
                    let lh = if *level == 1 { 1.25 } else { 1.3 };
                    if !first {
                        y += 1.25 * hs;
                    }
                    let job = md_job(s, hs, 700, t.text, t, width, hs * lh, -0.018 * hs);
                    let g = ui.fonts_mut(|f| f.layout_job(job));
                    let h = g.size().y;
                    p.galley(pos2(left, y), g, t.text);
                    y += h + 0.45 * hs;
                }
                Block::Para(s) => {
                    let job = md_job(s, size, 400, t.text, t, width, size * 1.6, 0.0);
                    let g = ui.fonts_mut(|f| f.layout_job(job));
                    let h = g.size().y;
                    p.galley(pos2(left, y), g, t.text);
                    y += h + 0.85 * size;
                }
                Block::List(ordered, items) => {
                    let indent = 1.35 * size + 0.18 * size;
                    for (k, item) in items.iter().enumerate() {
                        if k > 0 {
                            y += 0.35 * size;
                        }
                        let job = md_job(item, size, 400, t.text, t, width - indent, size * 1.6, 0.0);
                        let g = ui.fonts_mut(|f| f.layout_job(job));
                        let h = g.size().y;
                        let marker = if *ordered { format!("{}.", k + 1) } else { "•".to_string() };
                        let mg = galley(ui, marker, sans(size, 600), t.text2);
                        put(&p, pos2(left + 1.35 * size - 5.0, y + size * 0.8), Align2::RIGHT_CENTER, mg);
                        p.galley(pos2(left + indent, y), g, t.text);
                        y += h;
                    }
                    y += 0.85 * size;
                }
                Block::Code(s) => {
                    let lines: Vec<&str> = s.split('\n').collect();
                    let fs = size * 0.86;
                    let h = lines.len() as f32 * fs * 1.6 + 24.0;
                    let r = Rect::from_min_size(pos2(left, y), vec2(width, h));
                    p.rect(r, cr(12.0), t.bg1, Stroke::new(1.0, t.line), StrokeKind::Inside);
                    for (k, l) in lines.iter().enumerate() {
                        let g = galley(ui, *l, mono(fs, 400), t.text);
                        put(&p, pos2(r.left() + 14.0, r.top() + 12.0 + (k as f32 + 0.5) * fs * 1.6), Align2::LEFT_CENTER, g);
                    }
                    y += h + 0.85 * size;
                }
                Block::Quote(s) => {
                    let job = md_job(s, size, 400, t.text2, t, width - 0.9 * size - 3.0, size * 1.6, 0.0);
                    let g = ui.fonts_mut(|f| f.layout_job(job));
                    let h = g.size().y + 0.3 * size;
                    p.rect_filled(Rect::from_min_size(pos2(left, y), vec2(3.0, h)), 0.0, t.line2);
                    p.galley(pos2(left + 3.0 + 0.9 * size, y + 0.15 * size), g, t.text2);
                    y += h + 0.85 * size;
                }
                Block::Rule => {
                    y += 1.25 * size;
                    widgets::hline(&p, left, left + width, y + 0.5, t.line);
                    y += 1.0 + 1.25 * size;
                }
                Block::Table(rows) => {
                    y += md_table(ui, &p, pos2(left, y), width, rows, t) + 0.85 * size;
                }
            }
            first = false;
        }
        let total = y - area.top() + 40.0 - 0.85 * size;
        ui.ctx().data_mut(|d| d.insert_temp(h_id, total));
        if (total - last_h).abs() > 0.5 {
            ui.ctx().request_repaint();
        }
    });
}

/// `.md .md-table`: a bordered, rounded table with a shaded header row. Returns its height.
fn md_table(ui: &mut Ui, p: &egui::Painter, at: Pos2, width: f32, rows: &[Vec<String>], t: &Theme) -> f32 {
    if rows.is_empty() {
        return 0.0;
    }
    let fs = 15.0 * 0.91;
    let cols = rows.iter().map(|r| r.len()).max().unwrap_or(1);
    let weight = |ri: usize, k: usize| if ri == 0 { 700 } else if k == 0 { 560 } else { 400 };
    // Columns as wide as their longest cell, the rest shared out like `width: 100%`.
    let mut ws = vec![0f32; cols];
    for (ri, r) in rows.iter().enumerate() {
        for (k, cell) in r.iter().enumerate() {
            let plain = cell.replace('`', "");
            ws[k] = ws[k].max(widgets::text_width(ui, &plain, sans(fs, weight(ri, k))) + 26.0);
        }
    }
    let sum: f32 = ws.iter().sum();
    let scale = width / sum;
    if sum < width {
        let extra = (width - sum) / cols as f32;
        for w in &mut ws {
            *w += extra;
        }
    } else {
        for w in &mut ws {
            *w *= scale;
        }
    }
    let mut heights = vec![];
    let mut galleys = vec![];
    for (ri, r) in rows.iter().enumerate() {
        let mut h: f32 = 0.0;
        let mut gs = vec![];
        for (k, cell) in r.iter().enumerate() {
            let job = md_job(cell, fs, weight(ri, k), t.text, t, ws[k] - 24.0, fs * 1.4, 0.0);
            let g = ui.fonts_mut(|f| f.layout_job(job));
            h = h.max(g.size().y + 18.0);
            gs.push(g);
        }
        heights.push(h);
        galleys.push(gs);
    }
    let total: f32 = heights.iter().sum::<f32>() + 2.0;
    let r = Rect::from_min_size(at, vec2(width, total));
    widgets::shadows(p, r, cr(13.0), &t.shadow_sm());
    p.rect_filled(r, cr(13.0), t.surface);
    let head = Rect::from_min_size(r.min + vec2(1.0, 1.0), vec2(width - 2.0, heights[0]));
    p.rect_filled(head, egui::CornerRadius { nw: 12, ne: 12, sw: 0, se: 0 }, t.bg2);
    let mut y = r.top() + 1.0;
    for (ri, gs) in galleys.into_iter().enumerate() {
        if ri > 0 {
            widgets::hline(p, r.left() + 1.0, r.right() - 1.0, y + 0.5, t.line);
        }
        let mut x = r.left() + 1.0;
        for (k, g) in gs.into_iter().enumerate() {
            p.galley(pos2(x + 12.0, y + 9.0), g, t.text);
            x += ws[k];
        }
        y += heights[ri];
    }
    p.rect_stroke(r, cr(13.0), Stroke::new(1.0, t.line2), StrokeKind::Inside);
    total
}

// ---------------------------------------------------------------- CSV

fn csv_view(ui: &mut Ui, rect: Rect, text: &str, salt: impl std::hash::Hash + std::fmt::Debug, t: &Theme) {
    let rows: Vec<Vec<&str>> = text.lines().filter(|l| !l.is_empty()).map(|l| l.split(',').collect()).collect();
    let mut c = widgets::child(ui, rect, ("files-csv", text.len()));
    c.style_mut().spacing.scroll.bar_outer_margin = 3.0;
    let font = mono(12.0, 400);
    let bold = mono(12.0, 600);
    let cols = rows.iter().map(|r| r.len()).max().unwrap_or(0);
    let mut ws = vec![0f32; cols + 1];
    ws[0] = widgets::text_width(&c, &rows.len().to_string(), font.clone()) + 24.0;
    for r in &rows {
        for (k, cell) in r.iter().enumerate() {
            ws[k + 1] = ws[k + 1].max((widgets::text_width(&c, cell, bold.clone()) + 24.0).min(360.0));
        }
    }
    let rh = 18.0 + 8.0 + 1.0;
    let total = vec2(ws.iter().sum(), rows.len() as f32 * rh + 20.0);
    egui::ScrollArea::both().id_salt(salt).auto_shrink([false, false]).show_viewport(&mut c, |ui, vp| {
        let (area, _) = ui.allocate_exact_size(total, Sense::hover());
        let p = ui.painter().clone();
        let hover = ui.input(|i| i.pointer.hover_pos());
        // Body rows first, then the sticky header row over them.
        let order: Vec<usize> = (1..rows.len()).chain(std::iter::once(0)).collect();
        for ri in order {
            let r = &rows[ri];
            let y = if ri == 0 { area.top() + vp.top() } else { area.top() + ri as f32 * rh };
            let row = Rect::from_min_size(pos2(area.left(), y), vec2(total.x, rh));
            let hovered = ri > 0 && hover.is_some_and(|h| row.contains(h) && ui.clip_rect().contains(h));
            let mut x = area.left();
            let mut cells = vec![];
            for k in 0..=cols {
                cells.push((k, x));
                x += ws[k];
            }
            // The number column sticks to the left edge: draw it last.
            cells.rotate_left(1);
            for (k, x) in cells {
                let cell = Rect::from_min_size(pos2(if k == 0 { area.left() + vp.left() } else { x }, y), vec2(ws[k], rh));
                let bg = if ri == 0 || k == 0 { t.bg1 } else if hovered { t.bg2 } else { t.bg };
                p.rect_filled(cell, 0.0, bg);
                p.hline(cell.x_range(), cell.bottom() - 0.5, Stroke::new(1.0, t.line));
                p.vline(cell.right() - 0.5, cell.y_range(), Stroke::new(1.0, t.line));
                let (s, f, col) = if k == 0 {
                    (if ri == 0 { String::new() } else { ri.to_string() }, font.clone(), t.muted)
                } else {
                    (r.get(k - 1).copied().unwrap_or("").to_string(), if ri == 0 { bold.clone() } else { font.clone() }, if ri == 0 { t.text } else { t.text2 })
                };
                let g = galley_elide(ui, &s, f, col, ws[k] - 24.0);
                let align = if k == 0 { Align2::RIGHT_CENTER } else { Align2::LEFT_CENTER };
                let ax = if k == 0 { cell.right() - 12.0 } else { cell.left() + 12.0 };
                put(&p, pos2(ax, cell.center().y), align, g);
            }
        }
    });
}

// ---------------------------------------------------------------- binary

fn binary_view(ui: &mut Ui, rect: Rect, f: &DFile, t: &Theme) {
    let mut c = widgets::child(ui, rect, ("files-bin", f.path));
    let p = c.painter().clone();
    let name = f.path.rsplit('/').next().unwrap_or(f.path);
    let what = match ext_of(f.path).as_str() {
        "stl" => "an STL mesh",
        "step" | "stp" => "a STEP model",
        "3mf" => "a 3MF print file",
        "glb" => "a glTF model",
        "fcstd" => "a FreeCAD file",
        "zip" => "a zip archive",
        _ => "a binary file",
    };
    let note = if f.size > 50_000_000 {
        format!("At {}, this file is too large to preview here.", size_label(f.size))
    } else {
        format!("This is {what}, which can't be previewed here.")
    };
    let mut job = LayoutJob::default();
    job.append(&note, 0.0, TextFormat { font_id: sans(12.5, 400), color: t.muted, line_height: Some(12.5 * 1.45), ..Default::default() });
    job.wrap = TextWrapping { max_width: 340.0, ..Default::default() };
    job.halign = egui::Align::Center;
    let ng = c.fonts_mut(|f| f.layout_job(job));
    let bg = galley(&c, name, sans(14.0, 600), t.text2);
    let btn = Pill::new("Show in folder");
    let total = 30.0 + 8.0 + 4.0 + bg.size().y + 8.0 + ng.size().y + 8.0 + 8.0 + btn.height;
    let mut y = rect.center().y - total / 2.0;
    icons::paint(&p, entry_icon(f.path, false).stroke(1.4), pos2(rect.center().x, y + 15.0), 30.0, t.muted);
    y += 30.0 + 8.0 + 4.0;
    let h = bg.size().y;
    put(&p, pos2(rect.center().x, y), Align2::CENTER_TOP, bg);
    y += h + 8.0;
    let h = ng.size().y;
    p.galley(pos2(rect.center().x, y), ng, t.muted);
    y += h + 8.0 + 8.0;
    motion::btn(&mut c, btn, pos2(rect.center().x, y), Align2::CENTER_TOP);
}

// ---------------------------------------------------------------- images

/// The texture standing in for a project PNG (a render of the design).
fn image_tex(app: &mut App, ui: &Ui, path: &'static str, which: Img) -> Option<(TextureId, Vec2)> {
    if let Some(x) = app.editor.files.images.get(path) {
        return Some(*x);
    }
    let project = app.current()?.clone();
    let (Some(renderer), Some(rs)) = (app.renderer.as_mut(), app.rs.clone()) else { return None };
    let ppp = ui.ctx().pixels_per_point();
    let solo = match which {
        Img::Assembly => None,
    };
    let (target, size) = renderer.thumbnail_of(&rs, project.model, project.theme, 420.0, ppp * 1.5, solo);
    let tex = target.tex?;
    app.editor.files.targets.push(target);
    app.editor.files.images.insert(path, (tex, size));
    Some((tex, size))
}

const IMG_SIZE: Vec2 = vec2(1600.0, 1000.0);

fn image_view(app: &mut App, ui: &mut Ui, rect: Rect, path: &'static str, which: Img, salt: impl std::hash::Hash + std::fmt::Debug, t: &Theme) {
    let tex = image_tex(app, ui, path, which);
    // Test hook: hold the image back, to check the loading state.
    let tex = if std::env::var("PANDA_FILES_LOADING").is_ok() { None } else { tex };
    let opened = app.editor.files.opened;
    let mut c = widgets::child(ui, rect, ("files-img", path));
    c.style_mut().spacing.scroll.bar_outer_margin = 3.0;
    // `.img img { transition: opacity 0.2s var(--ease) }`: 0 until the image is
    // ready (here: its render exists), then it fades up.
    let op = if tex.is_some() { motion::once(c.ctx(), Id::new(("files-img-ready", opened)), 0.2, 0.0, motion::EASE) } else { 0.0 };
    if tex.is_none() {
        let name = path.rsplit('/').next().unwrap_or(path);
        loading(&c, rect, &format!("Loading {name}…"), ("img", opened));
        c.ctx().request_repaint();
    }
    let mut zoom = false;
    egui::ScrollArea::vertical().id_salt(salt).auto_shrink([false, false]).show(&mut c, |ui| {
        let w = (ui.available_width() - 28.0).min(IMG_SIZE.x);
        let h = w * IMG_SIZE.y / IMG_SIZE.x;
        let (area, _) = ui.allocate_exact_size(vec2(ui.available_width(), h + 28.0 + 4.0), Sense::hover());
        let r = Rect::from_min_size(area.min + vec2(14.0, 14.0), vec2(w, h));
        let resp = ui.interact(r, ui.scope_id().with("img"), Sense::click()).on_hover_cursor(CursorIcon::ZoomIn);
        let mut p = ui.painter().clone();
        p.set_opacity(op);
        paint_picture(&p, r, 14.0, tex, which, t, true);
        zoom = resp.clicked();
    });
    if zoom {
        app.editor.files.lightbox = Some((path, widgets::now(ui)));
    }
}

/// A "PNG": white, rounded, shadowed, with the rendered design centred on it.
fn paint_picture(p: &egui::Painter, r: Rect, radius: f32, tex: Option<(TextureId, Vec2)>, which: Img, t: &Theme, shadow: bool) {
    if shadow {
        widgets::shadows(p, r, cr(radius), &t.shadow());
    }
    p.rect_filled(r, cr(radius), Color32::WHITE);
    // A soft studio floor, as the agent's renders have.
    let floor_top = r.top() + r.height() * 0.6;
    let bottom = hex(0xeef0f3);
    let mut mesh = egui::Mesh::default();
    let fb = r.bottom() - radius;
    mesh.colored_vertex(pos2(r.left(), floor_top), Color32::WHITE);
    mesh.colored_vertex(pos2(r.right(), floor_top), Color32::WHITE);
    mesh.colored_vertex(pos2(r.right(), fb), bottom);
    mesh.colored_vertex(pos2(r.left(), fb), bottom);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    p.add(mesh);
    p.rect_filled(Rect::from_min_max(pos2(r.left(), fb), r.max), egui::CornerRadius { nw: 0, ne: 0, sw: radius as u8, se: radius as u8 }, bottom);
    let Some((tex, size)) = tex else { return };
    let scale = match which {
        Img::Assembly => 0.56,
    };
    let fit = (r.height() * scale / size.y).min(r.width() * scale / size.x);
    let ir = Rect::from_center_size(r.center() + vec2(0.0, r.height() * 0.02), size * fit);
    p.image(tex, ir, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
}

/// `Lightbox.svelte`: the picture full size over a dark scrim.
fn lightbox(app: &mut App, ui: &mut Ui, t: &Theme) {
    let Some((path, at)) = app.editor.files.lightbox else { return };
    let files = project_files();
    let Some(Content::Image(which)) = files.iter().find(|f| f.path == path).map(|f| f.content) else {
        app.editor.files.lightbox = None;
        return;
    };
    let tex = app.editor.files.images.get(path).copied();
    let ctx = ui.ctx().clone();
    let screen = ctx.content_rect();
    // `.lightbox { animation: rise 0.15s ease }`: scrim and picture together come
    // up 8px from transparent. The close button has no animation; closing is instant.
    let k = motion::once(&ctx, Id::new(("files-lightbox-rise", at.to_bits())), 0.15, 0.0, motion::CSS_EASE);
    let lift = (1.0 - k) * 8.0;
    let mut close = false;
    egui::Area::new(Id::new("files-lightbox")).order(egui::Order::Foreground).fixed_pos(screen.min).show(&ctx, |ui| {
        let (_, resp) = ui.allocate_exact_size(screen.size(), Sense::click());
        let mut rise = ui.painter().clone();
        rise.set_opacity(k);
        let p = &rise;
        p.rect_filled(screen.translate(vec2(0.0, lift)), 0.0, rgba(5, 6, 8, 0.86));
        let avail = screen.shrink(40.0);
        let fit = (avail.width() / IMG_SIZE.x).min(avail.height() / IMG_SIZE.y).min(1.0);
        let r = Rect::from_center_size(avail.center() + vec2(0.0, lift), IMG_SIZE * fit);
        let big: Vec<Shadow> = vec![sh(0, 30, 80, 0, rgba(0, 0, 0, 0.6))];
        widgets::shadows(p, r, cr(10.0), &big);
        paint_picture(p, r, 10.0, tex, which, t, false);
        if resp.clicked() {
            close = true;
        }
        resp.on_hover_cursor(CursorIcon::ZoomOut);
        let cc = pos2(screen.right() - 20.0 - 20.0, screen.top() + 72.0 + 20.0);
        let rr = Rect::from_center_size(cc, vec2(40.0, 40.0));
        let b = ui.interact(rr, Id::new("files-lightbox-close"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand).on_hover_text("Close photo");
        let p = ui.painter();
        widgets::shadows(p, rr, cr(20.0), &t.shadow());
        p.circle_filled(cc, 20.0, if b.hovered() { t.bg2 } else { t.surface });
        icons::paint(p, icons::X, cc, 20.0, t.text);
        if b.clicked() {
            close = true;
        }
    });
    if close || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        app.editor.files.lightbox = None;
    }
}

// ---------------------------------------------------------------- PDF

fn pdf_view(app: &mut App, ui: &mut Ui, rect: Rect, path: &str, salt: impl std::hash::Hash + std::fmt::Debug, t: &Theme) {
    let pages = 3;
    let opened = app.editor.files.opened;
    let st = &mut app.editor.files;
    let mut zoom = st.pdf_zoom.unwrap_or(1.0);
    let mut c = widgets::child(ui, rect, ("files-pdf", path));
    c.style_mut().spacing.scroll.bar_outer_margin = 3.0;
    let p = c.painter().clone();
    // Bar: page count, zoom, show in folder.
    let bar = Rect::from_min_size(rect.min, vec2(rect.width(), 6.0 + 34.0 + 6.0 + 1.0));
    widgets::hline(&p, bar.left(), bar.right(), bar.bottom() - 0.5, t.line);
    let cy = bar.top() + 6.0 + 17.0;
    let page_w = ((rect.width() - 48.0 - 10.0) * zoom).max(120.0);
    let page_h = page_w * 792.0 / 612.0;
    let scroll_id = Id::new(("files-pdf-scroll", opened));
    let offset: f32 = c.ctx().data(|d| d.get_temp(scroll_id)).unwrap_or(0.0);
    let current = (((offset + 60.0) / (page_h + 16.0)).floor() as usize + 1).min(pages);
    widgets::text(&c, &p, pos2(bar.left() + 10.0, cy), Align2::LEFT_CENTER, &format!("Page {current} of {pages}"), sans(12.0, 400), t.muted);
    let folder_c = pos2(bar.right() - 10.0 - 17.0, cy);
    motion::icon_btn(&mut c, icons::FOLDER_OPEN, 14.0, true, folder_c, "pdf-folder").on_hover_text("Show in folder");
    let plus_c = pos2(folder_c.x - 17.0 - 8.0 - 17.0, cy);
    if motion::icon_btn(&mut c, icons::PLUS, 14.0, zoom < 3.0 - 1e-3, plus_c, "pdf-in").on_hover_text("Zoom in").clicked() {
        zoom = ((zoom + 0.2) * 10.0).round() / 10.0;
    }
    let label = if (zoom - 1.0).abs() < 1e-3 { "Fit".to_string() } else { format!("{}%", (zoom * 100.0).round()) };
    let lw = (widgets::text_width(&c, &label, sans(12.0, 400)) + 12.0).max(46.0);
    let pct = Rect::from_center_size(pos2(plus_c.x - 17.0 - 2.0 - lw / 2.0, cy), vec2(lw, 24.0));
    let pr = widgets::click_area(&mut c, pct, "pdf-fit").on_hover_text("Fit width");
    // `.pct:hover` has no transition.
    if pr.hovered() {
        p.rect_filled(pct, cr(8.0), t.bg3);
    }
    widgets::text(&c, &p, pct.center(), Align2::CENTER_CENTER, &label, sans(12.0, 400), t.text);
    if pr.clicked() {
        zoom = 1.0;
    }
    let minus_c = pos2(pct.left() - 2.0 - 17.0, cy);
    if motion::icon_btn(&mut c, icons::MINUS, 14.0, zoom > 0.4 + 1e-3, minus_c, "pdf-out").on_hover_text("Zoom out").clicked() {
        zoom = ((zoom - 0.2) * 10.0).round() / 10.0;
    }
    st.pdf_zoom = Some(zoom);
    // Pages on a grey desk.
    let body = Rect::from_min_max(pos2(rect.left(), bar.bottom()), rect.max);
    p.rect_filled(body, 0.0, t.bg2);
    let mut bc = widgets::child(&mut c, body, "pdf-body");
    let out = egui::ScrollArea::both().id_salt(salt).auto_shrink([false, false]).show(&mut bc, |ui| {
        let avail = ui.available_width();
        let total = vec2((page_w + 48.0).max(avail), 20.0 + pages as f32 * page_h + (pages - 1) as f32 * 16.0 + 28.0);
        let (area, _) = ui.allocate_exact_size(total, Sense::hover());
        let p = ui.painter();
        for n in 0..pages {
            let x = area.left() + ((total.x - page_w) / 2.0).max(24.0);
            let r = Rect::from_min_size(pos2(x, area.top() + 20.0 + n as f32 * (page_h + 16.0)), vec2(page_w, page_h));
            if !ui.is_rect_visible(r.expand(20.0)) {
                continue;
            }
            let ps = [sh(0, 1, 3, 0, rgba(0, 0, 0, 0.12)), sh(0, 6, 20, 0, rgba(0, 0, 0, 0.06))];
            widgets::shadows(p, r, cr(4.0), &ps);
            p.rect_filled(r, cr(4.0), Color32::WHITE);
            pdf_page(ui, p, r, n);
        }
    });
    c.ctx().data_mut(|d| d.insert_temp(scroll_id, out.state.clamped_offset().y));
}

/// A dummy datasheet page drawn in PDF points (612 × 792) scaled to `r`.
fn pdf_page(ui: &Ui, p: &egui::Painter, r: Rect, n: usize) {
    let s = r.width() / 612.0;
    let at = |x: f32, y: f32| pos2(r.left() + x * s, r.top() + y * s);
    let ink = hex(0x1d1f24);
    let grey = hex(0x5d6270);
    let rule = hex(0xd5d8de);
    let accent = hex(0x1f6f5c);
    let thin = Stroke::new((0.6 * s).max(0.5), rule);
    let para = |y: f32, x: f32, w: f32, text: &str, size: f32| -> f32 {
        let g = widgets::galley_lh(ui, text, sans(size * s, 400), grey, w * s, size * 1.45 * s, usize::MAX);
        let h = g.size().y / s;
        p.galley(at(x, y), g, grey);
        y + h
    };
    let head = |y: f32, text: &str| {
        widgets::text(ui, p, at(54.0, y), Align2::LEFT_TOP, text, sans(12.0 * s, 700), ink);
    };
    let table = |mut y: f32, xs: &[f32], rows: &[Vec<&str>]| -> f32 {
        for (k, row) in rows.iter().enumerate() {
            if k == 0 {
                p.rect_filled(Rect::from_min_max(at(54.0, y - 4.0), at(558.0, y + 16.0)), 0.0, hex(0xf1f3f5));
            }
            for (j, cell) in row.iter().enumerate() {
                let f = if k == 0 { sans(9.5 * s, 700) } else { sans(9.5 * s, 400) };
                widgets::text(ui, p, at(xs[j] + 6.0, y + 6.0), Align2::LEFT_CENTER, cell, f, if k == 0 { ink } else { grey });
            }
            y += 22.0;
            p.hline(at(54.0, 0.0).x..=at(558.0, 0.0).x, at(0.0, y - 4.0).y, thin);
        }
        y
    };
    // Running header and footer.
    widgets::text(ui, p, at(54.0, 34.0), Align2::LEFT_TOP, "TSB-40 telemetry sensor board", sans(8.0 * s, 600), grey);
    widgets::text(ui, p, at(558.0, 34.0), Align2::RIGHT_TOP, "Datasheet · Rev C", sans(8.0 * s, 400), grey);
    p.hline(at(54.0, 0.0).x..=at(558.0, 0.0).x, at(0.0, 48.0).y, thin);
    widgets::text(ui, p, at(306.0, 760.0), Align2::CENTER_TOP, &format!("{} / 3", n + 1), sans(8.0 * s, 400), grey);
    match n {
        0 => {
            widgets::text(ui, p, at(54.0, 78.0), Align2::LEFT_TOP, "TSB-40", sans(30.0 * s, 700), ink);
            widgets::text(ui, p, at(54.0, 116.0), Align2::LEFT_TOP, "Bike telemetry sensor board", sans(15.0 * s, 500), accent);
            let mut y = para(
                150.0,
                54.0,
                504.0,
                "A 50 × 22 mm logger for bicycle frames: 6-axis IMU, barometer, GNSS and a microSD slot, powered by a single-cell LiPo. Two M2.5 mounting holes sit on the board's centre line; all connectors exit on one short edge.",
                10.5,
            );
            y += 18.0;
            head(y, "Features");
            y += 22.0;
            for item in [
                "6-axis IMU, ±16 g / ±2000 dps, 1.6 kHz output",
                "Barometric altitude to ±0.1 m (relative)",
                "Multi-band GNSS with on-board chip antenna",
                "microSD logging, USB-C charging and data",
                "Deep sleep at 18 µA; wakes on motion",
            ] {
                p.circle_filled(at(60.0, y + 7.5), 1.8 * s, accent);
                y = para(y, 70.0, 488.0, item, 10.5) + 4.0;
            }
            y += 16.0;
            head(y, "Electrical ratings");
            y += 24.0;
            let rows = vec![
                vec!["Parameter", "Min", "Typ", "Max", "Unit"],
                vec!["Supply voltage (VBAT)", "3.0", "3.7", "4.35", "V"],
                vec!["Operating temperature", "-20", "25", "60", "°C"],
                vec!["Active current, logging", "", "38", "55", "mA"],
                vec!["Sleep current", "", "18", "30", "µA"],
                vec!["Mass, without battery", "", "6.2", "", "g"],
            ];
            table(y, &[54.0, 300.0, 370.0, 440.0, 510.0], &rows);
        }
        1 => {
            head(78.0, "Mechanical drawing");
            para(98.0, 54.0, 504.0, "All dimensions in millimetres. Tolerances ±0.1 unless noted. Keep 1.5 mm clear of the board edge for enclosure ribs.", 10.0);
            let k = 7.0;
            let o = (130.0, 190.0);
            let b = |x: f32, y: f32| at(o.0 + x * k, o.1 + y * k);
            let stroke = Stroke::new((1.2 * s).max(0.6), ink);
            let fine = Stroke::new((0.6 * s).max(0.5), grey);
            p.rect_stroke(Rect::from_min_max(b(0.0, 0.0), b(50.0, 22.0)), cr(2.0 * k * s), stroke, StrokeKind::Middle);
            for x in [4.0, 46.0] {
                p.circle_stroke(b(x, 11.0), 1.35 * k * s, stroke);
                p.circle_stroke(b(x, 11.0), 2.3 * k * s, fine);
            }
            p.rect_stroke(Rect::from_min_max(b(14.0, 5.0), b(24.0, 15.0)), cr(1.0), fine, StrokeKind::Middle);
            p.rect_stroke(Rect::from_min_max(b(27.0, 6.0), b(37.0, 16.0)), cr(1.0), fine, StrokeKind::Middle);
            p.rect_stroke(Rect::from_min_max(b(-1.2, 7.5), b(6.0, 14.5)), cr(1.0), stroke, StrokeKind::Middle);
            widgets::text(ui, p, b(32.0, 11.0), Align2::CENTER_CENTER, "IMU", sans(7.0 * s, 600), grey);
            widgets::text(ui, p, b(19.0, 10.0), Align2::CENTER_CENTER, "GNSS", sans(7.0 * s, 600), grey);
            widgets::text(ui, p, b(2.4, 17.5), Align2::CENTER_CENTER, "USB-C", sans(6.5 * s, 600), grey);
            let dim = |a: Pos2, c: Pos2, label: &str, horiz: bool| {
                p.line_segment([a, c], fine);
                for q in [a, c] {
                    let d = if horiz { vec2(0.0, 4.0 * s) } else { vec2(4.0 * s, 0.0) };
                    p.line_segment([q - d, q + d], fine);
                }
                let mid = pos2((a.x + c.x) / 2.0, (a.y + c.y) / 2.0);
                let off = if horiz { vec2(0.0, -8.0 * s) } else { vec2(-14.0 * s, 0.0) };
                widgets::text(ui, p, mid + off, Align2::CENTER_CENTER, label, sans(8.5 * s, 500), ink);
            };
            dim(b(0.0, -3.0), b(50.0, -3.0), "50.0", true);
            dim(b(4.0, 26.0), b(46.0, 26.0), "42.0", true);
            dim(b(-4.0, 0.0), b(-4.0, 22.0), "22.0", false);
            widgets::text(ui, p, b(46.0, 11.0) + vec2(0.0, 2.6 * k * s), Align2::CENTER_TOP, "2 × Ø2.7", sans(8.0 * s, 500), ink);
            let mut y = 430.0;
            head(y, "Mounting");
            y += 22.0;
            y = para(y, 54.0, 504.0, "Use M2.5 × 6 pan head screws into heat-set inserts, or 3 mm standoffs. The IMU's axes are printed on the silkscreen: X points away from the USB-C connector.", 10.0);
            y += 14.0;
            head(y, "Enclosure notes");
            y += 22.0;
            para(y, 54.0, 504.0, "The GNSS antenna needs 4 mm of plastic or less above it and no metal within 10 mm. Vent the barometer: a 1 mm hole in the enclosure is enough, covered with a membrane against spray.", 10.0);
        }
        _ => {
            head(78.0, "Pinout");
            let rows = vec![
                vec!["Pin", "Name", "Description"],
                vec!["1", "VBAT", "Battery input, 3.0 to 4.35 V"],
                vec!["2", "GND", "Ground"],
                vec!["3", "SDA", "I²C data, 4.7 kΩ pull-up on board"],
                vec!["4", "SCL", "I²C clock"],
                vec!["5", "INT", "Motion interrupt, active low"],
                vec!["6", "LED", "Status LED, open drain"],
                vec!["7", "EN", "Regulator enable, pull low to power off"],
                vec!["8", "TX", "Debug UART transmit, 115200 baud"],
            ];
            let mut y = table(104.0, &[54.0, 104.0, 184.0], &rows);
            y += 20.0;
            head(y, "Revision history");
            y += 22.0;
            for (rev, note) in [("A", "First release."), ("B", "Moved the mounting holes onto the centre line."), ("C", "Added the INT pin; sleep current down to 18 µA.")] {
                widgets::text(ui, p, at(60.0, y), Align2::LEFT_TOP, rev, sans(10.0 * s, 700), ink);
                y = para(y, 84.0, 470.0, note, 10.0) + 6.0;
            }
        }
    }
}

// ---------------------------------------------------------------- dummy project

#[derive(Clone, Copy)]
enum Img {
    Assembly,
}

#[derive(Clone, Copy)]
enum Content {
    Dir,
    Text(&'static str),
    Image(Img),
    Pdf,
    Binary,
}

struct DFile {
    path: &'static str,
    size: u64,
    dir: bool,
    content: Content,
}

/// The sensor box's project folder, sorted by path as the old file list was.
fn project_files() -> Vec<DFile> {
    let f = |path, size, content| DFile { path, size, dir: matches!(content, Content::Dir), content };
    let d = |path| f(path, 0, Content::Dir);
    let txt = |path, size, text: &'static str| f(path, size, Content::Text(text));
    vec![
        txt("model.py", 4096, MODEL_PY),
        txt("notes.md", 2930, NOTES_MD),
        d("out"),
        txt("out/assembly.json", 525, ASSEMBLY_JSON),
        f("out/box.stl", 1_843_284, Content::Binary),
        txt("out/changes.json", 176, CHANGES_JSON),
        txt("out/design_map.md", 5112, DESIGN_MAP_MD),
        f("out/downtube.stl", 25_284, Content::Binary),
        d("out/features"),
        txt("out/features/box.json", 5_870, FEATURES_BOX_JSON),
        txt("out/features/lid.json", 3_920, FEATURES_LID_JSON),
        f("out/lid.stl", 31_084, Content::Binary),
        txt("out/manifest.json", 1_712, MANIFEST_JSON),
        txt("out/parts.json", 1_134, PARTS_JSON),
        d("out/print"),
        f("out/print/box.stl", 1_843_284, Content::Binary),
        f("out/print/downtube.stl", 25_284, Content::Binary),
        f("out/print/lid.stl", 31_084, Content::Binary),
        txt("out/requirements.json", 2_874, REQUIREMENTS_JSON),
        d("out/step"),
        f("out/step/box.step", 251_906, Content::Binary),
        f("out/step/downtube.step", 7_340, Content::Binary),
        f("out/step/lid.step", 120_218, Content::Binary),
        txt("params.py", 3_740, PARAMS_PY),
        d("parts"),
        txt("parts/box.py", 3_210, PARTS_BOX_PY),
        txt("parts/downtube.py", 384, PARTS_DOWNTUBE_PY),
        txt("parts/lid.py", 2_160, PARTS_LID_PY),
        txt("parts/log.csv", 1_406, LOG_CSV),
        d("refs"),
        f("refs/tsb40_datasheet.pdf", 1_204_331, Content::Pdf),
        d("renders"),
        f("renders/assembly.png", 412_520, Content::Image(Img::Assembly)),
        txt("sensor_box.panda", 2_048, SENSOR_BOX_PANDA),
    ]
}

const MODEL_PY: &str = r#""""Bike downtube telemetry sensor box assembly, exports, and checks."""

from build123d import Rot
import panda
import printing
from params import (
    BOX_H,
    BOX_L,
    BOX_W,
    INNER_H,
    INNER_L,
    INNER_W,
    LID_THICK,
    SLIDE_GAP,
    SLIDE_TRAVEL,
    STRAP_W,
    TUBE_D,
    WALL,
)

shapes = panda.parts("box", "lid", "downtube")
box = shapes["box"]
lid = shapes["lid"]
downtube = shapes["downtube"]

# Export printable parts with optimal support-free print orientations
# Box prints standing on its flat -X end wall so dovetails and strap slots need zero support.
panda.export(
    box,
    "box",
    label="Sensor box body",
    material="PETG",
    process="FDM",
    print_pose=Rot(0, 0, 0),
    face_params={
        "+x": ("INNER_L", 0.5),
        "-x": ("INNER_L", 0.5),
        "+y": ("INNER_W", 0.5),
        "-y": ("INNER_W", 0.5),
        "+z": ("INNER_H", 1.0),
    },
)

# Lid prints upside down with the flat 79 x 31.8 mm top face on the bed.
panda.export(
    lid,
    "lid",
    label="Sliding top door",
    material="PETG",
    process="FDM",
    print_pose=Rot(180, 0, 0),
    face_params={
        "+z": ("LID_THICK", 1.0),
        "+x": ("SLIDE_TRAVEL", 0.5),
    },
)

# The downtube is a fit reference only: shown in the assembly, never printed.
panda.reference(downtube, "downtube", label="31.8 mm downtube")


def check_slide_clearance(travel=SLIDE_TRAVEL):
    """The lid must slide its full travel without binding on the dovetails."""
    gap = printing.clearance(box, lid, axis="x", travel=travel)
    return gap >= SLIDE_GAP - 0.05


def check_strap_slots(min_width=STRAP_W + 1.0):
    slots = [f for f in box.faces() if f.tag.startswith("strap_slot")]
    return len(slots) == 2 and all(s.width >= min_width for s in slots)


def check_tube_seat():
    seat = box.faces().filter_by_tag("tube_seat")[0]
    return abs(seat.radius - TUBE_D / 2) < 0.2


panda.check("Lid slides the full travel", check_slide_clearance)
panda.check("Strap slots fit a 20 mm strap", check_strap_slots)
panda.check("Box seats on a 31.8 mm downtube", check_tube_seat)
panda.check("Walls at least 1.6 mm", lambda: WALL >= 1.6)
panda.check("Fits a 220 x 220 mm bed", lambda: max(BOX_L, BOX_W, BOX_H) <= 220)
panda.check(f"Lid is {LID_THICK} mm or thicker", lambda: lid.bounding_box().size.Z >= LID_THICK)
"#;

const PARAMS_PY: &str = r#""""Driving dimensions for the bike telemetry sensor box, in millimetres."""

# Downtube and strap
TUBE_D = 31.8  # downtube outer diameter
STRAP_W = 20.0  # hook-and-loop strap width
STRAP_T = 2.5  # strap thickness, for the slot height

# Box shell
WALL = 2.0
BOX_L = 79.0
BOX_W = 31.8
BOX_H = 29.0
CORNER_R = 3.0
INNER_L = BOX_L - 2 * WALL
INNER_W = BOX_W - 2 * WALL
INNER_H = BOX_H - WALL

# Sliding lid
LID_THICK = 2.4
SLIDE_GAP = 0.25  # per side, tuned for PETG on a 0.4 mm nozzle
SLIDE_TRAVEL = 60.0
DOVETAIL_ANGLE = 60  # degrees
DETENT_D = 1.2  # bump that holds the lid shut

# Electronics bay
BOARD_L = 50.0
BOARD_W = 22.0
BOARD_HOLES = [(4.0, 11.0), (46.0, 11.0)]
BATTERY = (34.0, 20.0, 6.0)  # LiPo 402035
USB_CUTOUT = (9.5, 3.8)
"#;

const PARTS_BOX_PY: &str = r#""""The box body: a shell that seats on the downtube, with strap slots and lid rails."""

from build123d import *
from params import *


class SensorBox(BasePartObject):
    """Open-topped shell with a saddle that matches the downtube."""

    def __init__(self, length=BOX_L, width=BOX_W, height=BOX_H, wall=WALL):
        with BuildPart() as part:
            Box(length, width, height)
            fillet(part.edges().filter_by(Axis.Z), radius=CORNER_R)
            offset(amount=-wall, openings=part.faces().sort_by(Axis.Z)[-1])
            self._saddle(part, length)
            self._strap_slots(part)
            self._rails(part, length)
        super().__init__(part.part)

    @staticmethod
    def _saddle(part, length):
        # A half-pipe cut so the box sits on the tube without rocking.
        with Locations((0, 0, -BOX_H / 2 - TUBE_D / 2 + 3.0)):
            Cylinder(TUBE_D / 2, length + 2, rotation=(0, 90, 0), mode=Mode.SUBTRACT)
        part.faces().sort_by(Axis.Z)[0].tag = "tube_seat"

    @staticmethod
    def _strap_slots(part):
        for x in (-BOX_L / 4, BOX_L / 4):
            with Locations((x, 0, -BOX_H / 2 + 5)):
                Box(STRAP_W + 1.0, BOX_W + 2, STRAP_T + 0.6, mode=Mode.SUBTRACT)
        for i, face in enumerate(part.faces().group_by(Axis.X)[1:3]):
            face.tag = f"strap_slot_{i}"

    @staticmethod
    def _rails(part, length):
        profile = Trapezoid(WALL * 2, LID_THICK, DOVETAIL_ANGLE)
        for side in (-1, 1):
            with Locations((0, side * (INNER_W / 2 - WALL / 2), BOX_H / 2 - LID_THICK)):
                extrude(profile, amount=length, mode=Mode.SUBTRACT)


box = SensorBox()
"#;

const PARTS_LID_PY: &str = r#""""The sliding lid: dovetail edges, a finger grip and a detent bump."""

from build123d import *
from params import *


def lid(gap=SLIDE_GAP):
    with BuildPart() as part:
        with BuildSketch():
            Trapezoid(INNER_W - 2 * gap, LID_THICK, 180 - DOVETAIL_ANGLE)
        extrude(amount=BOX_L - WALL)
        # Finger grip: three shallow grooves near the open end.
        for i in range(3):
            with Locations((BOX_L / 2 - 8 - i * 2.5, 0, LID_THICK / 2)):
                Box(1.2, INNER_W * 0.6, 0.6, mode=Mode.SUBTRACT)
        with Locations((-BOX_L / 2 + 6, 0, -LID_THICK / 2)):
            Sphere(DETENT_D / 2)
    return part.part


lid_part = lid()
"#;

const PARTS_DOWNTUBE_PY: &str = r#"from build123d import Cylinder
from params import TUBE_D

# Reference only: a 120 mm stretch of downtube.
downtube = Cylinder(TUBE_D / 2, 120, rotation=(0, 90, 0))
"#;

const NOTES_MD: &str = r#"# Bike telemetry sensor box

A small PETG box that straps to a **31.8 mm downtube** and holds the TSB-40 logger board and a 402035 LiPo. The lid slides on dovetail rails, so there are no screws to lose on the trail.

## Decisions

- Print the box standing on its `-X` end wall: the dovetails and strap slots then need no support.
- The lid prints upside down, flat face on the bed, so the outside stays smooth.
- `SLIDE_GAP` is 0.25 mm per side. 0.2 bound up on the first print; 0.3 rattled.
- Two 20 mm hook-and-loop straps hold it. Zip ties also fit the slots.

## Open questions

1. Does the GNSS antenna get a fix through 2 mm of PETG? The datasheet says up to 4 mm is fine.
2. Should the detent bump be bigger? The lid slid open once on a rough descent.
3. Add a drain hole in the lowest corner?

> Test ride on the gravel loop: the box stayed put, the lid didn't rattle, logging ran for 3 h 40 min.

## Print settings

| Part | Layer | Walls | Infill | Time |
| --- | --- | --- | --- | --- |
| Box | 0.2 mm | 4 | 25% gyroid | 2 h 05 min |
| Lid | 0.2 mm | 3 | 100% | 24 min |

See [the datasheet](refs/tsb40_datasheet.pdf) for the board's mounting holes.
"#;

const DESIGN_MAP_MD: &str = r#"# Design map

How the model is put together, written by the agent after each build.

## Parts

- **box**: shell, saddle, strap slots, lid rails. Defined in `parts/box.py`.
- **lid**: sliding door with grip grooves and a detent bump. Defined in `parts/lid.py`.
- **downtube**: reference cylinder, not exported for printing.

## Parameters that drive the most

| Parameter | Used by | Effect |
| --- | --- | --- |
| `BOX_L` | box, lid | Overall length, strap slot positions |
| `TUBE_D` | box | Saddle radius |
| `SLIDE_GAP` | lid | Fit of the lid in its rails |
| `WALL` | box, lid | Shell thickness, rail depth |

## Checks

All six checks passed on build 4. The slide clearance check is the slowest (about 2 s); it sweeps the lid along its full travel.
"#;

const ASSEMBLY_JSON: &str = r##"{"parts":[{"name":"box","file":"box.stl","color":"#33a36b","position":[0,0,0]},{"name":"lid","file":"lid.stl","color":"#5cbf8a","position":[0,0,26.6]},{"name":"downtube","file":"downtube.stl","color":"#9aa3ad","position":[0,0,-17.9],"reference":true}],"units":"mm","up":"z"}"##;

const CHANGES_JSON: &str = r#"{"build":4,"changed":["lid"],"notes":"SLIDE_GAP 0.2 -> 0.25 mm","checks":{"passed":6,"total":6}}"#;

const MANIFEST_JSON: &str = r#"{"design":"Bike Telemetry Sensor Box for 31.8mm Downtube","build":4,"created":"2026-12-17T16:42:08Z","generator":"panda 0.9.2","files":{"stl":["box.stl","lid.stl","downtube.stl"],"step":["step/box.step","step/lid.step","step/downtube.step"],"print":["print/box.stl","print/lid.stl"]},"bed":[220,220,250],"material":"PETG","units":"mm"}"#;

const PARTS_JSON: &str = r#"[{"name":"box","label":"Sensor box body","number":"BTSB-001","rev":"A","material":"PETG","volume_cm3":26.1,"bbox":[79,31.8,29]},{"name":"lid","label":"Sliding top door","number":"BTSB-002","rev":"A","material":"PETG","volume_cm3":7.9,"bbox":[79,31.8,8.2]},{"name":"downtube","label":"31.8 mm downtube","reference":true,"bbox":[120,31.8,31.8]}]"#;

const REQUIREMENTS_JSON: &str = r#"{"requirements":[{"id":"R1","text":"Mounts on a 31.8 mm downtube with two 20 mm straps","status":"met","checks":["Box seats on a 31.8 mm downtube","Strap slots fit a 20 mm strap"]},{"id":"R2","text":"Holds a 50 x 22 mm board and a 402035 LiPo","status":"met","checks":[]},{"id":"R3","text":"Tool-free access to the electronics","status":"met","checks":["Lid slides the full travel"]},{"id":"R4","text":"Prints without supports on a 220 mm bed","status":"met","checks":["Fits a 220 x 220 mm bed"]},{"id":"R5","text":"Survives rain spray","status":"open","checks":[]}],"updated":"2026-12-17T16:42:08Z"}"#;

const FEATURES_BOX_JSON: &str = r#"{"part":"box","features":[{"id":"shell","kind":"box","size":[79,31.8,29],"fillet":3},{"id":"cavity","kind":"offset","amount":-2,"opening":"+z"},{"id":"saddle","kind":"cylinder_cut","radius":15.9,"axis":"x","depth":3},{"id":"strap_slot_0","kind":"slot","at":[-19.75,0,-9.5],"size":[21,33.8,3.1]},{"id":"strap_slot_1","kind":"slot","at":[19.75,0,-9.5],"size":[21,33.8,3.1]},{"id":"rail_left","kind":"dovetail","angle":60,"depth":2.4},{"id":"rail_right","kind":"dovetail","angle":60,"depth":2.4}],"faces":{"tube_seat":[14],"strap_slot_0":[22,23,24,25],"strap_slot_1":[26,27,28,29]},"mesh":{"vertices":12840,"triangles":25676,"bounds":[-39.5,-15.9,-14.5,39.5,15.9,14.5]}}"#;

const FEATURES_LID_JSON: &str = r#"{"part":"lid","features":[{"id":"plate","kind":"trapezoid_extrude","width":27.3,"height":2.4,"length":77},{"id":"grip","kind":"grooves","count":3,"pitch":2.5,"depth":0.6},{"id":"detent","kind":"sphere","diameter":1.2}],"mesh":{"vertices":4312,"triangles":8620,"bounds":[-38.5,-13.65,-1.2,38.5,13.65,1.2]}}"#;

const LOG_CSV: &str = r#"build,time,changed,checks_passed,checks_total,print_min
1,2026-12-16 10:12,box;lid,3,5,154
2,2026-12-16 14:40,box,4,5,149
3,2026-12-17 09:05,lid,5,6,149
4,2026-12-17 16:42,lid,6,6,149
"#;

const SENSOR_BOX_PANDA: &str = r#"// Bike telemetry sensor box: a shell that straps to a 31.8 mm downtube,
// with a lid that slides on dovetail rails.

design sensor_box "Bike Telemetry Sensor Box for 31.8mm Downtube"

param tube_d    = 31.8  in 25..40     @user
param strap_w   = 20    in 10..30     @user
param wall      = 2     in 1.6..4
param box_l     = 79    in 60..120
param box_h     = 29    in 20..40
param lid_t     = 2.4   in 1.6..4
param slide_gap = 0.25  in 0.1..0.5

let outer = size(box_l, tube_d)

part box material PETG {
  shell   = rounded_box(outer, h: box_h, r: 3)
  cavity  = cut pocket(inset: wall, depth: box_h - wall) on shell.top
  saddle  = cut cylinder(d: tube_d, l: box_l + 2) on shell.bottom along x depth 3
  strap_a = cut slot(strap_w + 1, 3.1) on shell.side(y) at {x: -box_l/4} through
  strap_b = cut slot(strap_w + 1, 3.1) on shell.side(y) at {x: box_l/4} through
  rails   = cut dovetail(angle: 60, depth: lid_t) on cavity.walls(y) at {z: box_h - lid_t}
}

part lid material PETG {
  plate  = dovetail_plate(box_l - wall, tube_d - 2*wall - 2*slide_gap, t: lid_t)
  grip   = cut grooves(3, pitch: 2.5, depth: 0.6) on plate.top at {x: box_l/2 - 8}
  detent = add sphere(d: 1.2) on plate.bottom at {x: -box_l/2 + 6}
}

check single_solid(box, lid)
check slides(lid, in: box, along: x, travel: 60)
check fits_bed(box, lid, bed: size(220, 220, 250))
require wall >= 1.6
"#;

// ---------------------------------------------------------------- motion

/// CSS transitions and keyframe animations for the Files, Browser and Hardware
/// tabs: exact cubic-bezier timing, retargeting from the current value, and
/// Chromium's reversing shortening when a transition is undone half way.
///
/// `PANDA_ANIM_FREEZE=<seconds>` pins every running animation here at that many
/// seconds after its start (for checking frames mid-animation in screenshots).
pub(crate) mod motion {
    use egui::{Color32, Context, Id};

    /// A CSS `cubic-bezier(x1, y1, x2, y2)`.
    pub type Curve = (f64, f64, f64, f64);
    /// `--ease`
    pub const EASE: Curve = (0.22, 1.0, 0.36, 1.0);
    /// CSS `ease` (the default timing function).
    pub const CSS_EASE: Curve = (0.25, 0.1, 0.25, 1.0);
    /// CSS `ease-in-out`
    pub const EASE_IN_OUT: Curve = (0.42, 0.0, 0.58, 1.0);

    /// The eased output of `curve` at input progress `x` (0..1).
    pub fn bezier(c: Curve, x: f64) -> f64 {
        if x <= 0.0 {
            return 0.0;
        }
        if x >= 1.0 {
            return 1.0;
        }
        let (x1, y1, x2, y2) = c;
        let bx = |t: f64| 3.0 * (1.0 - t) * (1.0 - t) * t * x1 + 3.0 * (1.0 - t) * t * t * x2 + t * t * t;
        let by = |t: f64| 3.0 * (1.0 - t) * (1.0 - t) * t * y1 + 3.0 * (1.0 - t) * t * t * y2 + t * t * t;
        let dx = |t: f64| 3.0 * (1.0 - t) * (1.0 - t) * x1 + 6.0 * (1.0 - t) * t * (x2 - x1) + 3.0 * t * t * (1.0 - x2);
        // Newton's method, then bisection if it didn't settle.
        let mut t = x;
        for _ in 0..8 {
            let e = bx(t) - x;
            if e.abs() < 1e-7 {
                return by(t);
            }
            let d = dx(t);
            if d.abs() < 1e-7 {
                break;
            }
            t = (t - e / d).clamp(0.0, 1.0);
        }
        let (mut lo, mut hi) = (0.0, 1.0);
        t = x;
        for _ in 0..40 {
            if bx(t) < x {
                lo = t;
            } else {
                hi = t;
            }
            t = (lo + hi) / 2.0;
        }
        by(t)
    }

    pub fn freeze() -> Option<f64> {
        static F: std::sync::OnceLock<Option<f64>> = std::sync::OnceLock::new();
        *F.get_or_init(|| std::env::var("PANDA_ANIM_FREEZE").ok().and_then(|v| v.parse().ok()))
    }

    fn elapsed(ctx: &Context, start: f64) -> f64 {
        freeze().unwrap_or_else(|| ctx.input(|i| i.time) - start)
    }

    #[derive(Clone, Copy)]
    struct Tr {
        from: [f32; 4],
        to: [f32; 4],
        start: f64,
        dur: f64,
        delay: f64,
        curve: Curve,
        /// Reversing shortening factor (CSS Transitions §3.1).
        factor: f64,
    }

    impl Tr {
        /// Current value, output progress, and whether it is still running.
        fn eval(&self, ctx: &Context) -> ([f32; 4], f64, bool) {
            let el = elapsed(ctx, self.start) - self.delay;
            let x = if self.dur <= 0.0 { if el >= 0.0 { 1.0 } else { 0.0 } } else { (el / self.dur).clamp(0.0, 1.0) };
            let p = bezier(self.curve, x);
            let v = std::array::from_fn(|i| self.from[i] + (self.to[i] - self.from[i]) * p as f32);
            (v, p, x < 1.0)
        }
    }

    /// A CSS transition of up to four numbers towards `target`.
    pub fn transition(ctx: &Context, id: Id, target: [f32; 4], dur: f64, delay: f64, curve: Curve) -> [f32; 4] {
        let now = ctx.input(|i| i.time);
        let tr = ctx.data(|d| d.get_temp::<Tr>(id));
        let tr = match tr {
            // First sight: no transition, like a freshly rendered element.
            None => Tr { from: target, to: target, start: f64::NEG_INFINITY, dur, delay, curve, factor: 1.0 },
            Some(tr) if tr.to != target => {
                let (value, p, running) = tr.eval(ctx);
                let factor = if running && target == tr.from { (p * tr.factor + 1.0 - tr.factor).abs().clamp(0.0, 1.0) } else { 1.0 };
                Tr { from: value, to: target, start: now, dur: dur * factor, delay, curve, factor }
            }
            Some(tr) => tr,
        };
        ctx.data_mut(|d| d.insert_temp(id, tr));
        let (v, _, running) = tr.eval(ctx);
        if running && tr.start.is_finite() {
            ctx.request_repaint();
        }
        v
    }

    pub fn value(ctx: &Context, id: Id, target: f32, dur: f64, curve: Curve) -> f32 {
        transition(ctx, id, [target, 0.0, 0.0, 0.0], dur, 0.0, curve)[0]
    }

    /// A colour transition (interpolated premultiplied, as CSS does).
    pub fn color(ctx: &Context, id: Id, target: Color32, dur: f64, curve: Curve) -> Color32 {
        let c = target.to_array().map(|v| v as f32);
        let v = transition(ctx, id, c, dur, 0.0, curve).map(|v| v.round().clamp(0.0, 255.0) as u8);
        Color32::from_rgba_premultiplied(v[0], v[1], v[2], v[3])
    }

    /// Progress (eased, 0..1) of a one-shot keyframe animation that starts the
    /// first time `id` is seen, after `delay`.
    pub fn once(ctx: &Context, id: Id, dur: f64, delay: f64, curve: Curve) -> f32 {
        let now = ctx.input(|i| i.time);
        let start: f64 = ctx.data_mut(|d| *d.get_temp_mut_or_insert_with(id, || now));
        let x = ((elapsed(ctx, start) - delay) / dur).clamp(0.0, 1.0);
        if x < 1.0 {
            ctx.request_repaint();
        }
        bezier(curve, x) as f32
    }

    use crate::icons::{self, Icon};
    use crate::widgets::{Pill, cr, galley, put, theme};
    use egui::{Align2, CursorIcon, Pos2, Rect, Response, Sense, Ui, Vec2, pos2};

    /// `.icon-btn` (app.css:203): background, color and transform over 0.18s
    /// --ease; `:active` scale(0.92); disabled opacity 0.35 (no transition).
    pub fn icon_btn(ui: &mut Ui, icon: impl Into<Icon>, icon_size: f32, enabled: bool, center: Pos2, salt: impl std::hash::Hash + std::fmt::Debug) -> Response {
        let t = theme(ui.ctx());
        let rect = Rect::from_center_size(center, Vec2::splat(34.0));
        let id = ui.scope_id().with(("iconbtn", salt));
        let resp = ui.interact(rect, id, if enabled { Sense::click() } else { Sense::hover() });
        let hot = enabled && resp.hovered();
        let ctx = ui.ctx().clone();
        let bg = color(&ctx, id.with("bg"), if hot { t.bg2 } else { Color32::TRANSPARENT }, 0.18, EASE);
        let fg = color(&ctx, id.with("fg"), if hot { t.text } else { t.text2 }, 0.18, EASE);
        let s = value(&ctx, id.with("scale"), if enabled && resp.is_pointer_button_down_on() { 0.92 } else { 1.0 }, 0.18, EASE);
        let mut p = ui.painter().clone();
        if !enabled {
            p.set_opacity(0.35);
        }
        p.rect_filled(Rect::from_center_size(center, Vec2::splat(34.0 * s)), cr(17.0 * s), bg);
        icons::paint(&p, icon.into(), center, icon_size * s, fg);
        if enabled { resp.on_hover_cursor(CursorIcon::PointingHand) } else { resp }
    }

    /// `.btn` (app.css:145), default kind: background (surface to bg-2 on hover)
    /// over 0.18s --ease, `:active` scale(0.97) over 0.18s --ease.
    pub fn btn(ui: &mut Ui, b: Pill, pos: Pos2, align: Align2) -> Response {
        let t = theme(ui.ctx());
        let w = b.width(ui);
        let rect = align.anchor_size(pos, egui::vec2(w, b.height));
        let id = ui.scope_id().with(("btn", b.label, rect.min.x as i32, rect.min.y as i32));
        let resp = ui.interact(rect, id, Sense::click());
        let ctx = ui.ctx().clone();
        let fill = color(&ctx, id.with("bg"), if resp.hovered() { t.bg2 } else { t.surface }, 0.18, EASE);
        let s = value(&ctx, id.with("scale"), if resp.is_pointer_button_down_on() { 0.97 } else { 1.0 }, 0.18, EASE);
        let r = Rect::from_center_size(rect.center(), rect.size() * s);
        let p = ui.painter();
        p.rect(r, cr(r.height() / 2.0), fill, egui::Stroke::new(s, t.line2), egui::StrokeKind::Inside);
        // Content scales with the box, around its centre.
        let c = rect.center();
        let at = |x: f32| c.x + (x - c.x) * s;
        let mut x = rect.left() + b.pad;
        if let Some(i) = b.icon {
            icons::paint(p, i, pos2(at(x + b.icon_size / 2.0), c.y), b.icon_size * s, t.text);
            x += b.icon_size + b.gap;
        }
        if !b.label.is_empty() {
            let mut f = b.font.clone();
            f.size *= s;
            put(p, pos2(at(x), c.y), Align2::LEFT_CENTER, galley(ui, b.label, f, t.text));
        }
        resp.on_hover_cursor(CursorIcon::PointingHand)
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        #[test]
        fn bezier_matches_css() {
            // Reference values from Chromium's gfx::CubicBezier.
            assert!((bezier(CSS_EASE, 0.5) - 0.8024033877399112).abs() < 1e-5);
            assert!((bezier(EASE_IN_OUT, 0.5) - 0.5).abs() < 1e-6);
            assert!((bezier(EASE_IN_OUT, 0.25) - 0.1291).abs() < 1e-3);
            let mut last = 0.0;
            for i in 0..=1000 {
                let y = bezier(EASE, i as f64 / 1000.0);
                assert!(y >= last - 1e-9 && y <= 1.0 + 1e-9);
                last = y;
            }
        }
    }

    /// Seconds since `id` was first seen (for looping keyframes).
    pub fn since(ctx: &Context, id: Id) -> f64 {
        let now = ctx.input(|i| i.time);
        let start: f64 = ctx.data_mut(|d| *d.get_temp_mut_or_insert_with(id, || now));
        elapsed(ctx, start)
    }

    /// Restart a [`since`] clock: the next call counts from then.
    pub fn since_reset(ctx: &Context, id: Id) {
        ctx.data_mut(|d| d.remove::<f64>(id));
    }
}
