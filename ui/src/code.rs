//! The Code tab of a design opened from a `.weave` file: every file in the
//! design's folder in a tree on the left, the open file in an editor (edits to
//! the design rebuild live off the UI thread; Ctrl+S saves to disk), and the
//! build beside it: errors and warnings (click one to jump to its line), the
//! checks, and the digest the CLI prints. Other files (the part files a design
//! includes, the params it uses) are edited here too; saving one builds the
//! design again.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use egui::{Align2, Color32, CursorIcon, Id, Rect, RichText, Sense, Stroke, Ui, pos2, vec2};

use crate::app::App;
use crate::icons;
use crate::theme::{Theme, mono, sans};
use crate::widgets::{self, SegOpt, galley, galley_elide, put, theme};

#[derive(Default)]
pub struct CodeState {
    /// Byte offset to move the editor's cursor to (a clicked diagnostic).
    jump: Option<usize>,
    /// The side panel: 0 problems, 1 checks, 2 digest.
    side: usize,
    /// The file in the editor when it isn't the design's own.
    open: Option<PathBuf>,
    /// That file, as loaded.
    other: Option<Other>,
    /// The design's folder, listed (re-read every few seconds).
    tree: Option<Tree>,
    /// Folders shown open in the tree.
    expanded: HashSet<PathBuf>,
    /// An image file opened from the tree, decoded (None: it could not be read).
    image: Option<(PathBuf, Option<egui::TextureHandle>)>,
}

impl CodeState {
    /// Show byte `at` of the design's own file (`None`) or of another file it reads (the
    /// Hardware tab's "Show in code").
    pub fn show_at(&mut self, file: Option<PathBuf>, at: usize) {
        if file != self.open {
            self.open = file;
            self.other = self.open.as_deref().map(Other::load);
        }
        self.jump = Some(at);
    }
}

struct Other {
    path: PathBuf,
    /// The editor's text and the text on disk.
    text: String,
    disk: String,
    /// Not text (or too large to edit): shown as a note instead.
    binary: Option<u64>,
}

impl Other {
    fn load(path: &Path) -> Other {
        let bytes = std::fs::read(path).unwrap_or_default();
        let size = bytes.len() as u64;
        let text = if size > 4_000_000 || bytes[..bytes.len().min(8000)].contains(&0) { None } else { String::from_utf8(bytes).ok() };
        match text {
            Some(text) => Other { path: path.to_path_buf(), disk: text.clone(), text, binary: None },
            None => Other { path: path.to_path_buf(), text: String::new(), disk: String::new(), binary: Some(size) },
        }
    }

    fn dirty(&self) -> bool {
        self.text != self.disk
    }
}

struct Tree {
    root: PathBuf,
    at: f64,
    entries: Vec<Entry>,
}

struct Entry {
    path: PathBuf,
    name: String,
    depth: usize,
    dir: bool,
    size: u64,
}

/// Folders not worth listing (build output, dependencies, VCS data).
const SKIP: &[&str] = &["target", "node_modules", "__pycache__"];
const MAX_ENTRIES: usize = 5000;

fn list(root: &Path) -> Vec<Entry> {
    fn walk(dir: &Path, depth: usize, out: &mut Vec<Entry>) {
        if depth > 12 || out.len() >= MAX_ENTRIES {
            return;
        }
        let Ok(rd) = std::fs::read_dir(dir) else { return };
        let mut items: Vec<(PathBuf, String, bool, u64)> = rd
            .filter_map(|e| e.ok())
            .filter_map(|e| {
                let name = e.file_name().to_string_lossy().to_string();
                if name.starts_with('.') {
                    return None;
                }
                let md = std::fs::metadata(e.path()).ok()?;
                if md.is_dir() && SKIP.contains(&name.as_str()) {
                    return None;
                }
                Some((e.path(), name, md.is_dir(), md.len()))
            })
            .collect();
        items.sort_by(|a, b| b.2.cmp(&a.2).then_with(|| a.1.to_lowercase().cmp(&b.1.to_lowercase())));
        for (path, name, dir, size) in items {
            if out.len() >= MAX_ENTRIES {
                return;
            }
            out.push(Entry { path: path.clone(), name, depth, dir, size });
            if dir {
                walk(&path, depth + 1, out);
            }
        }
    }
    let mut out = vec![];
    walk(root, 0, &mut out);
    out
}

const HEAD: f32 = 44.0;
const TREE_W: f32 = 240.0;
const ROW: f32 = 28.0;

pub fn show(app: &mut App, ui: &mut Ui, rect: Rect) {
    let t = theme(ui.ctx());
    let Some(id) = app.active else { return };
    let now = widgets::now(ui);
    let mut toast = None;
    let Some(doc) = app.docs.get_mut(&id) else { return };
    let st = &mut app.editor.code;
    let p = ui.painter().clone();
    p.rect_filled(rect, 0.0, t.bg);
    // The design's other files, from its last build (they may lie outside its folder).
    let files: Vec<(String, PathBuf)> = doc.latest.as_ref().map(|b| b.files.clone()).unwrap_or_default();
    if st.open.as_ref().is_some_and(|o| *o == doc.path) {
        st.open = None;
    }
    match &st.open {
        Some(path) if st.other.as_ref().is_none_or(|o| o.path != *path) => st.other = Some(Other::load(path)),
        Some(_) => {}
        None => st.other = None,
    }

    // ------------------------------------------------ the folder, listed
    let root = doc.path.parent().map(Path::to_path_buf).unwrap_or_default();
    if st.tree.as_ref().is_none_or(|tr| tr.root != root || now - tr.at > 3.0) {
        if st.tree.as_ref().is_none_or(|tr| tr.root != root) {
            st.expanded.clear();
        }
        st.tree = Some(Tree { root: root.clone(), at: now, entries: list(&root) });
    }
    // The open file's folders are shown open.
    let shown_path = st.open.clone().unwrap_or_else(|| doc.path.clone());
    for a in shown_path.ancestors().skip(1) {
        if a == root || !a.starts_with(&root) {
            break;
        }
        st.expanded.insert(a.to_path_buf());
    }
    let tree_w = TREE_W.min(rect.width() * 0.26);
    let tree = Rect::from_min_size(rect.min, vec2(tree_w, rect.height()));
    let rect = Rect::from_min_max(pos2(tree.right(), rect.top()), rect.max);
    p.rect_filled(tree, 0.0, t.bg1);
    p.vline(tree.right() - 0.5, tree.y_range(), Stroke::new(1.0, t.line));
    let outside: Vec<&(String, PathBuf)> = files.iter().filter(|f| !f.1.starts_with(&root)).collect();
    if let Some(pick) = tree_ui(ui, &t, tree.with_max_x(tree.right() - 1.0), id, st, &root, &shown_path, &outside) {
        st.open = if pick == doc.path { None } else { Some(pick) };
    }
    match &st.open {
        Some(path) if st.other.as_ref().is_none_or(|o| o.path != *path) => st.other = Some(Other::load(path)),
        Some(_) => {}
        None => st.other = None,
    }
    let other_dirty = st.other.as_ref().is_some_and(Other::dirty);

    // ------------------------------------------------ header: file, unsaved, revert
    let head = Rect::from_min_size(rect.min, vec2(rect.width(), HEAD));
    widgets::hline(&p, head.left(), head.right(), head.bottom() - 0.5, t.line);
    let cy = head.center().y;
    icons::paint(&p, icons::FILE_CODE, pos2(head.left() + 16.0 + 7.0, cy), 14.0, t.text2);
    let mut right = head.right() - 10.0;
    // No Save button: Ctrl+S saves.
    let saving = ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::S));
    if let Some(o) = &mut st.other {
        if other_dirty {
            let revert = widgets::Pill::new("Revert").icon(icons::UNDO2);
            let w = revert.width(ui);
            let r = Rect::from_min_size(pos2(right - w, cy - 15.0), vec2(w, 30.0));
            if revert.show_in(ui, r).on_hover_text("Drop the edits and take the file on disk").clicked() {
                o.text = o.disk.clone();
            }
            right = r.left() - 6.0;
        }
        // Saved to disk, the design builds again (the app watches the files it reads).
        if saving && o.binary.is_none() {
            let name = o.path.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default();
            toast = Some(match std::fs::write(&o.path, &o.text) {
                Ok(()) => {
                    o.disk = o.text.clone();
                    doc.touch();
                    format!("Saved {name}.")
                }
                Err(e) => format!("Couldn't save {name}: {e}"),
            });
        }
    } else {
        if doc.dirty() || doc.conflict {
            let revert = widgets::Pill::new("Revert").icon(icons::UNDO2);
            let w = revert.width(ui);
            let r = Rect::from_min_size(pos2(right - w, cy - 15.0), vec2(w, 30.0));
            if revert.show_in(ui, r).on_hover_text("Drop the edits and take the file on disk").clicked() {
                doc.revert(now);
            }
            right = r.left() - 6.0;
        }
        if saving {
            toast = Some(match doc.save() {
                Ok(()) => format!("Saved {}.", doc.file_name()),
                Err(e) => format!("Couldn't save {}: {e}", doc.file_name()),
            });
        }
    }
    let mut x = head.left() + 16.0 + 14.0 + 8.0;
    let shown_name = shown_path.strip_prefix(&root).map_or_else(|_| shown_path.display().to_string(), |r| r.display().to_string());
    let g = galley_elide(ui, &shown_name, mono(12.0, 500), t.text2, (right - x - 150.0).max(40.0));
    let gw = g.size().x;
    put(&p, pos2(x, cy), Align2::LEFT_CENTER, g);
    x += gw + 10.0;
    if st.other.is_none() && doc.dirty() {
        p.circle_filled(pos2(x + 3.0, cy), 3.5, t.warn);
        widgets::text(ui, &p, pos2(x + 12.0, cy), Align2::LEFT_CENTER, "unsaved · live preview · Ctrl+S saves", sans(12.0, 500), t.muted);
    } else if other_dirty {
        p.circle_filled(pos2(x + 3.0, cy), 3.5, t.warn);
        widgets::text(ui, &p, pos2(x + 12.0, cy), Align2::LEFT_CENTER, "unsaved · Ctrl+S saves and builds", sans(12.0, 500), t.muted);
    }

    // ------------------------------------------------ editor
    let side_w = 380f32.min(rect.width() * 0.42);
    let body = Rect::from_min_max(pos2(rect.left(), head.bottom()), rect.max);
    let editor = Rect::from_min_max(body.min, pos2(body.right() - side_w, body.bottom()));
    let side = Rect::from_min_max(pos2(editor.right(), body.top()), body.max);
    p.rect_filled(side, 0.0, t.bg1);
    p.vline(side.left() + 0.5, side.y_range(), Stroke::new(1.0, t.line));

    let font = mono(12.5, 400);
    let row_h = ui.fonts_mut(|f| f.row_height(&font));
    let edit_id = Id::NULL.with(("code-edit", id)).with(&shown_path);
    let mut scroll_to = None;
    let binary = st.other.as_ref().and_then(|o| o.binary);
    let ploceus = shown_path.extension().is_some_and(|e| e == "weave");
    let shown = match &mut st.other {
        Some(o) => &mut o.text,
        None => &mut doc.text,
    };
    if let Some(at) = st.jump.take() {
        let at = at.min(shown.len());
        let at = (0..=at).rev().find(|i| shown.is_char_boundary(*i)).unwrap_or(0);
        let ch = shown[..at].chars().count();
        let line = shown[..at].matches('\n').count();
        let mut state = egui::text_edit::TextEditState::load(ui.ctx(), edit_id).unwrap_or_default();
        state.cursor.set_char_range(Some(egui::text::CCursorRange::one(egui::text::CCursor::new(ch))));
        state.store(ui.ctx(), edit_id);
        ui.ctx().memory_mut(|m| m.request_focus(edit_id));
        scroll_to = Some((line as f32 * row_h - editor.height() * 0.35).max(0.0));
    }
    let mut changed = false;
    let is_image = matches!(shown_path.extension().and_then(|e| e.to_str()).map(|e| e.to_lowercase()).as_deref(), Some("png" | "jpg" | "jpeg" | "webp" | "gif"));
    if binary.is_some() && is_image {
        if st.image.as_ref().is_none_or(|(p, _)| *p != shown_path) {
            let tex = image::open(&shown_path).ok().map(|img| {
                let img = img.thumbnail(2048, 2048).to_rgba8();
                let ci = egui::ColorImage::from_rgba_unmultiplied([img.width() as usize, img.height() as usize], img.as_raw());
                ui.ctx().load_texture(format!("code-img-{}", shown_path.display()), ci, egui::TextureOptions::LINEAR)
            });
            st.image = Some((shown_path.clone(), tex));
        }
    }
    let image = if is_image { st.image.as_ref().and_then(|(_, t)| t.clone()) } else { None };
    if let (Some(_), Some(tex)) = (binary, image) {
        // A picture in the design's folder (a reference photo, a render): shown fitted.
        let area = editor.shrink(16.0);
        let sz = { let [w, h] = tex.resolution(); vec2(w as f32, h as f32) };
        let k = (area.width() / sz.x).min(area.height() / sz.y).min(1.0);
        let r = Rect::from_center_size(area.center(), sz * k);
        p.image(tex.id(), r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
    } else if let Some(size) = binary {
        let c = editor.center();
        icons::paint(&p, crate::files::entry_icon(&shown_name, false), pos2(c.x, c.y - 22.0), 22.0, t.muted);
        widgets::text(ui, &p, pos2(c.x, c.y + 4.0), Align2::CENTER_CENTER, "This file isn't text", sans(13.0, 600), t.text2);
        widgets::text(ui, &p, pos2(c.x, c.y + 24.0), Align2::CENTER_CENTER, &crate::files::size_label(size), sans(12.0, 400), t.muted);
    } else {
        let mut eui = widgets::child(ui, editor.shrink2(vec2(0.0, 1.0)), ("code-editor", id));
        let mut area = egui::ScrollArea::both().id_salt(("code-scroll", id, &shown_path)).auto_shrink([false, false]);
        if let Some(y) = scroll_to {
            area = area.vertical_scroll_offset(y);
        }
        area.show(&mut eui, |ui| {
            ui.add_space(10.0);
            ui.horizontal_top(|ui| {
                let n = shown.split('\n').count();
                let digits = n.to_string().len().max(3);
                let nums: String = (1..=n).map(|i| format!("{i:>digits$}")).collect::<Vec<_>>().join("\n");
                ui.add_space(12.0);
                ui.add(egui::Label::new(RichText::new(nums).font(font.clone()).color(t.muted)).selectable(false).wrap_mode(egui::TextWrapMode::Extend));
                ui.add_space(14.0);
                let tt = t;
                let mut layouter = |ui: &Ui, buf: &dyn egui::TextBuffer, _wrap: f32| {
                    let job = if ploceus {
                        crate::files::ploceus_job(buf.as_str(), &mono(12.5, 400), &tt)
                    } else {
                        egui::text::LayoutJob::simple(buf.as_str().to_string(), mono(12.5, 400), tt.text, f32::INFINITY)
                    };
                    ui.fonts_mut(|f| f.layout_job(job))
                };
                let out = ui.add(
                    egui::TextEdit::multiline(shown)
                        .id(edit_id)
                        .font(font.clone())
                        .code_editor()
                        .frame(egui::Frame::NONE)
                        .margin(vec2(0.0, 0.0))
                        .desired_width(f32::INFINITY)
                        .desired_rows(n.max(30))
                        .lock_focus(true)
                        .layouter(&mut layouter),
                );
                changed = out.changed();
            });
            ui.add_space(24.0);
        });
    }
    if changed && st.other.is_none() {
        doc.edited(now);
    }

    // ------------------------------------------------ side: problems, checks, digest
    let latest = doc.latest.clone();
    let building = doc.building().is_some();
    let mut sui = widgets::child(ui, side.shrink2(vec2(16.0, 12.0)), ("code-side", id));
    let sp = sui.painter().clone();
    let top = sui.max_rect().top();
    let (ic, ic_c, status) = match &latest {
        _ if building => (icons::LOADER_CIRCLE, t.muted, "Building…".to_string()),
        None => (icons::LOADER_CIRCLE, t.muted, "Building…".to_string()),
        Some(b) if b.errors > 0 => (icons::CIRCLE_X, t.bad, counts(b)),
        Some(b) if b.warnings > 0 => (icons::TRIANGLE_ALERT, t.warn, counts(b)),
        Some(b) => (icons::CIRCLE_CHECK, t.ok, format!("Built in {:.0} ms · {} part{}", b.total_ms, b.parts.len(), if b.parts.len() == 1 { "" } else { "s" })),
    };
    if building {
        icons::paint_rotated(&sp, ic, pos2(sui.max_rect().left() + 7.0, top + 12.0), 14.0, ic_c, (now as f32 * 5.0) % std::f32::consts::TAU);
        ui.ctx().request_repaint();
    } else {
        icons::paint(&sp, ic, pos2(sui.max_rect().left() + 7.0, top + 12.0), 14.0, ic_c);
    }
    widgets::text(&sui, &sp, pos2(sui.max_rect().left() + 22.0, top + 12.0), Align2::LEFT_CENTER, &status, sans(13.0, 650), t.text);
    let n_problems = latest.as_ref().map(|b| b.diags.len()).unwrap_or(0);
    let n_checks = latest.as_ref().map(|b| b.checks.len()).unwrap_or(0);
    let _ = (n_problems, n_checks);
    let opts = [SegOpt::label("Problems"), SegOpt::label("Checks"), SegOpt::label("Digest")];
    let seg_at = pos2(sui.max_rect().left(), top + 30.0);
    widgets::segmented(&mut sui, seg_at, Align2::LEFT_TOP, "code-side-tabs", &opts, &mut st.side, true);
    let list = Rect::from_min_max(pos2(sui.max_rect().left(), top + 30.0 + 26.0 + 12.0), sui.max_rect().max);
    let mut lui = widgets::child(&mut sui, list, ("code-side-list", id, st.side));
    lui.spacing_mut().item_spacing = vec2(6.0, 8.0);
    let Some(b) = latest else {
        if let Some(msg) = toast {
            app.notify(msg);
        }
        return;
    };
    egui::ScrollArea::vertical().id_salt(("code-side-scroll", id, st.side)).auto_shrink([false, false]).show(&mut lui, |ui| {
        ui.set_width(list.width());
        // Checks, notes and the digest can be selected and copied (diagnostics are clicked to jump).
        ui.style_mut().interaction.selectable_labels = true;
        match st.side {
            0 => {
                if b.diags.is_empty() {
                    ui.label(RichText::new("No errors or warnings.").font(sans(12.5, 500)).color(t.muted));
                }
                for (i, d) in b.diags.iter().enumerate() {
                    let at = d.file.map(|k| b.files[k].0.as_str());
                    if diag_row(ui, &t, d, i, at) {
                        // In another file: open it there.
                        let want = d.file.map(|k| b.files[k].1.clone());
                        if want != st.open {
                            st.open = want;
                            st.other = st.open.as_deref().map(Other::load);
                        }
                        st.jump = Some(d.start);
                    }
                }
                if !b.notes.is_empty() {
                    ui.add_space(6.0);
                    ui.label(RichText::new("Notes").font(sans(12.5, 650)).color(t.text));
                    for n in &b.notes {
                        ui.label(RichText::new(n).font(sans(12.0, 400)).color(t.text2));
                    }
                }
            }
            1 => {
                if b.checks.is_empty() {
                    ui.label(RichText::new("This design has no checks.").font(sans(12.5, 500)).color(t.muted));
                }
                for c in &b.checks {
                    let (ic, col) = match c.pass {
                        Some(true) => (icons::CIRCLE_CHECK, t.ok),
                        Some(false) => (icons::CIRCLE_X, t.bad),
                        None => (icons::CIRCLE_HELP, t.muted),
                    };
                    ui.horizontal_top(|ui| {
                        let (r, _) = ui.allocate_exact_size(vec2(16.0, 18.0), Sense::hover());
                        icons::paint(ui.painter(), ic, r.center(), 14.0, col);
                        ui.vertical(|ui| {
                            ui.label(RichText::new(&c.text).font(mono(12.0, 600)).color(t.text));
                            if !c.detail.is_empty() {
                                ui.label(RichText::new(&c.detail).font(sans(12.0, 400)).color(t.muted));
                            }
                        });
                    });
                }
            }
            _ => {
                egui::ScrollArea::horizontal().id_salt(("code-digest", id)).show(ui, |ui| {
                    ui.add(egui::Label::new(RichText::new(&b.digest).font(mono(11.0, 400)).color(t.text2)).wrap_mode(egui::TextWrapMode::Extend));
                });
            }
        }
    });
    if let Some(msg) = toast {
        app.notify(msg);
    }
}

fn counts(b: &crate::real::Build) -> String {
    let mut s = vec![];
    if b.errors > 0 {
        s.push(format!("{} error{}", b.errors, if b.errors == 1 { "" } else { "s" }));
    }
    if b.warnings > 0 {
        s.push(format!("{} warning{}", b.warnings, if b.warnings == 1 { "" } else { "s" }));
    }
    s.join(" · ")
}

/// One diagnostic: code, path, message, where, and the fix. Returns whether it
/// was clicked (to jump to it).
fn diag_row(ui: &mut Ui, t: &Theme, d: &crate::real::Diag, i: usize, file: Option<&str>) -> bool {
    let (ic, col) = if d.error { (icons::CIRCLE_X, t.bad) } else { (icons::TRIANGLE_ALERT, t.warn) };
    let frame = egui::Frame::NONE.inner_margin(egui::Margin::symmetric(8, 6)).corner_radius(widgets::cr(10.0));
    let id = Id::NULL.with(("code-diag", i));
    let hovered = ui.ctx().data(|m| m.get_temp::<bool>(id)).unwrap_or(false);
    let frame = if hovered { frame.fill(t.accent_bg) } else { frame };
    let out = frame.show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.style_mut().interaction.selectable_labels = false;
        ui.horizontal_top(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(16.0, 18.0), Sense::hover());
            icons::paint(ui.painter(), ic, r.center(), 14.0, col);
            ui.vertical(|ui| {
                let head = format!("{}[{}]{}", if d.error { "error" } else { "warning" }, d.code, d.path.as_ref().map(|p| format!(" {p}")).unwrap_or_default());
                ui.label(RichText::new(head).font(mono(11.5, 650)).color(col));
                ui.label(RichText::new(&d.message).font(sans(12.5, 500)).color(t.text));
                let at = match file {
                    Some(f) => format!("{f}, line {}, column {}", d.line, d.col),
                    None => format!("line {}, column {}", d.line, d.col),
                };
                ui.label(RichText::new(at).font(mono(11.0, 400)).color(t.muted));
                if let Some(f) = &d.fix {
                    ui.label(RichText::new(format!("fix: {f}")).font(sans(12.0, 400)).color(t.text2));
                }
            });
        });
    });
    let resp = ui.interact(out.response.rect, id, Sense::click()).on_hover_cursor(CursorIcon::PointingHand).on_hover_text("Go to this line");
    ui.ctx().data_mut(|m| m.insert_temp(id, resp.hovered()));
    resp.clicked()
}

/// The folder's files as a tree (folders open and close), then any file the
/// design reads from outside it. Returns a clicked file.
#[allow(clippy::too_many_arguments)]
fn tree_ui(ui: &mut Ui, t: &Theme, rect: Rect, doc_id: u32, st: &mut CodeState, root: &Path, shown: &Path, outside: &[&(String, PathBuf)]) -> Option<PathBuf> {
    let Some(tree) = &st.tree else { return None };
    let mut c = widgets::child(ui, rect, ("code-tree", doc_id));
    c.style_mut().spacing.scroll.bar_outer_margin = 3.0;
    // The rows on screen: an entry is shown when every folder above it is open.
    let mut rows: Vec<&Entry> = vec![];
    let mut hidden_below: Option<usize> = None;
    for e in &tree.entries {
        if let Some(d) = hidden_below {
            if e.depth > d {
                continue;
            }
            hidden_below = None;
        }
        rows.push(e);
        if e.dir && !st.expanded.contains(&e.path) {
            hidden_below = Some(e.depth);
        }
    }
    let head_h = 36.0;
    let extra = if outside.is_empty() { 0.0 } else { head_h + outside.len() as f32 * ROW };
    let total = 6.0 + head_h + rows.len().max(1) as f32 * ROW + extra + 8.0;
    let mut clicked = None;
    let mut toggle = None;
    let folder = root.file_name().map(|f| f.to_string_lossy().to_uppercase()).unwrap_or_else(|| "PROJECT".into());
    egui::ScrollArea::vertical().id_salt(("code-tree-scroll", doc_id)).auto_shrink([false, false]).show_viewport(&mut c, |ui, _vp| {
        let w = ui.available_width();
        let (area, _) = ui.allocate_exact_size(vec2(w, total), Sense::hover());
        let p = ui.painter().clone();
        let inner = area.shrink2(vec2(8.0, 0.0));
        let mut y = inner.top() + 6.0;
        let heading = |ui: &Ui, y: f32, s: &str| {
            let g = widgets::galley_ls(ui, s, sans(11.5, 600), t.muted, 0.4 / 11.5);
            let g = if g.size().x > inner.width() - 16.0 { galley_elide(ui, s, sans(11.5, 600), t.muted, inner.width() - 16.0) } else { g };
            put(&p, pos2(inner.left() + 8.0, y + head_h / 2.0), Align2::LEFT_CENTER, g);
        };
        heading(ui, y, &folder);
        let _ = ui.interact(Rect::from_min_size(pos2(inner.left(), y), vec2(inner.width(), head_h)), ui.scope_id().with("root"), Sense::hover()).on_hover_text(root.display().to_string());
        y += head_h;
        if rows.is_empty() {
            widgets::text(ui, &p, pos2(inner.left() + 10.0, y + ROW / 2.0), Align2::LEFT_CENTER, "No files", sans(12.5, 400), t.muted);
        }
        let mut row = |ui: &mut Ui, y: f32, path: &Path, name: &str, depth: usize, dir: Option<bool>, size: u64| {
            let r = Rect::from_min_size(pos2(inner.left(), y), vec2(inner.width(), ROW));
            if !ui.is_rect_visible(r) {
                return;
            }
            let rid = ui.scope_id().with(("entry", path));
            let resp = ui.interact(r, rid, Sense::click()).on_hover_cursor(CursorIcon::PointingHand).on_hover_text(path.display().to_string());
            let sel = dir.is_none_or(|d| !d) && path == shown;
            let target = if sel {
                t.bg3
            } else if resp.hovered() {
                t.bg2
            } else {
                Color32::TRANSPARENT
            };
            let fill = crate::files::motion::color(ui.ctx(), rid.with("bg"), target, 0.15, crate::files::motion::CSS_EASE);
            if fill.a() > 0 {
                p.rect_filled(r, widgets::cr(10.0), fill);
            }
            let x = r.left() + 6.0 + depth as f32 * 12.0;
            let cy = r.center().y;
            let fg = if sel { t.text } else { t.text2 };
            if let Some(open) = dir {
                icons::paint(&p, if open { icons::CHEVRON_DOWN } else { icons::CHEVRON_RIGHT }, pos2(x + 6.0, cy), 12.0, t.muted);
                icons::paint(&p, if open { icons::FOLDER_OPEN } else { icons::FOLDER }, pos2(x + 21.0, cy), 13.0, t.muted);
            } else {
                icons::paint(&p, crate::files::entry_icon(name, false), pos2(x + 21.0, cy), 13.0, fg);
            }
            let mut right = r.right() - 8.0;
            if dir.is_none() {
                let g = galley(ui, crate::files::size_label(size), sans(11.0, 400), t.muted);
                let sr = put(&p, pos2(right, cy), Align2::RIGHT_CENTER, g);
                right = sr.left() - 6.0;
            }
            let g = galley_elide(ui, name, sans(12.8, 400), fg, (right - (x + 34.0)).max(10.0));
            put(&p, pos2(x + 34.0, cy), Align2::LEFT_CENTER, g);
            if resp.clicked() {
                match dir {
                    Some(_) => toggle = Some(path.to_path_buf()),
                    None => clicked = Some(path.to_path_buf()),
                }
            }
        };
        for e in &rows {
            let dir = e.dir.then(|| st.expanded.contains(&e.path));
            row(ui, y, &e.path, &e.name, e.depth, dir, e.size);
            y += ROW;
        }
        if !outside.is_empty() {
            y += 6.0;
            heading(ui, y, "OUTSIDE THE FOLDER");
            y += head_h;
            for (name, path) in outside {
                let size = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
                row(ui, y, path, name, 0, None, size);
                y += ROW;
            }
        }
    });
    if let Some(d) = toggle
        && !st.expanded.remove(&d)
    {
        st.expanded.insert(d);
    }
    clicked
}
