//! The Code tab of a design opened from a `.weave` file: every file in the
//! design's folder in a tree on the left, the open file in an editor (edits to
//! the design rebuild live off the UI thread; Ctrl+S saves to disk), and
//! beside it the model, what to put right, and what the file holds ([`side`]).
//! Other files (the part files a design includes, the params it uses) are edited
//! here too; saving one builds the design again. The editor keeps its width: what
//! there is no room for beside it folds away, and comes over it when asked for.

mod outline;
mod side;

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use egui::{Align2, Color32, CursorIcon, Id, Rect, Sense, Stroke, Ui, pos2, vec2};

use crate::app::App;
use crate::icons;
use crate::theme::{Theme, mono, sans};
use crate::widgets::{self, galley, galley_elide, put, theme};

#[derive(Default)]
pub struct CodeState {
    /// Byte offset to move the editor's cursor to (a clicked diagnostic).
    jump: Option<usize>,
    /// The files, and the panel at the right, as they were last shown or folded by hand (none: as
    /// there is room).
    files_open: Option<bool>,
    side_open: Option<bool>,
    side: side::SideState,
    /// The file in the editor when it isn't the design's own.
    open: Option<PathBuf>,
    /// That file, as loaded.
    other: Option<Other>,
    /// The design's folder, listed (re-read every few seconds).
    tree: Option<Tree>,
    /// Folders shown open in the tree.
    expanded: HashSet<PathBuf>,
    /// Where the agent is writing, as a byte offset, and since when it has been there (the tour).
    pub agent: Option<(usize, f64)>,
    /// An image file opened from the tree, decoded (None: it could not be read).
    image: Option<(PathBuf, Option<egui::TextureHandle>)>,
}

impl CodeState {
    /// `PLOCEUS_ACT`'s `code:…`.
    pub fn act(&mut self, text: &str, what: &str) {
        match what.split_once('=').unwrap_or((what, "")) {
            ("files", _) => self.files_open = Some(true),
            ("outline", _) => self.side_open = Some(true),
            ("line", n) => self.jump = n.parse::<usize>().ok().map(|n| text.split_inclusive('\n').take(n.saturating_sub(1)).map(str::len).sum()),
            _ => {}
        }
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
const TREE_W: f32 = 224.0;
const SIDE_W: f32 = 304.0;
/// The least the editor keeps.
const EDITOR_W: f32 = 340.0;
const ROW: f32 = 28.0;

pub fn show(app: &mut App, ui: &mut Ui, rect: Rect) {
    let t = theme(ui.ctx());
    let Some(id) = app.active else { return };
    let now = widgets::now(ui);
    let mut toast = None;
    let Some((kind, colour)) = app.current().map(|p| (p.model, p.theme)) else { return };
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
    // What is beside the editor, and what is over it for want of room.
    let whole = rect;
    let (w, ctx) = (rect.width(), ui.ctx().clone());
    let roomy_side = w >= SIDE_W + EDITOR_W;
    let side_on = st.side_open.unwrap_or(roomy_side);
    let roomy_files = w - if side_on && roomy_side { SIDE_W } else { 0.0 } >= TREE_W + EDITOR_W;
    let files_on = st.files_open.unwrap_or(w >= SIDE_W + TREE_W + EDITOR_W && !app.editor.tour);
    let fold = |salt: &str, on: bool| widgets::tween(&ctx, Id::NULL.with(("code-fold", salt)), if on { 1.0 } else { 0.0 }, 0.28, widgets::ease);
    let (fk, sk) = (fold("files", files_on), fold("side", side_on));
    let tree = Rect::from_min_size(pos2(whole.left() - TREE_W * (1.0 - fk), whole.top()), vec2(TREE_W, whole.height()));
    let rect = whole.with_min_x(if roomy_files { tree.right() } else { whole.left() });
    let outside: Vec<&(String, PathBuf)> = files.iter().filter(|f| !f.1.starts_with(&root)).collect();
    let doc_path = doc.path.clone();
    // The files, beside the editor or over it.
    let files_ui = |ui: &mut Ui, st: &mut CodeState| {
        if fk <= 0.0 {
            return;
        }
        let mut tui = widgets::child(ui, whole, "code-files");
        tui.set_clip_rect(whole.intersect(ui.clip_rect()));
        let p = tui.painter().clone();
        if !roomy_files {
            over(&mut tui, &t, tree, fk);
        }
        p.rect_filled(tree, 0.0, t.bg1);
        p.vline(tree.right() - 0.5, tree.y_range(), Stroke::new(1.0, t.line));
        if let Some(pick) = tree_ui(&mut tui, &t, tree.with_max_x(tree.right() - 1.0), id, st, &root, &shown_path, &outside) {
            st.open = if pick == doc_path { None } else { Some(pick) };
            if !roomy_files {
                st.files_open = None;
            }
        }
    };
    if roomy_files {
        files_ui(ui, st);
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
    // What is folded away, or folds: the files at the left, the panel at the right.
    let press = |ui: &mut Ui, x: f32, icon: &'static str, on: bool, what: &str| {
        widgets::IconBtn::new(icon).size(30.0).icon_size(15.0).show(ui, pos2(x, cy), ("code-fold", what)).on_hover_text(format!("{} {what}", if on { "Hide" } else { "Show" })).clicked()
    };
    if press(ui, head.left() + 8.0 + 15.0, icons::PANEL_LEFT, files_on, "files") {
        st.files_open = Some(!files_on);
        // (One at a time over the editor.)
        if !files_on && !roomy_side {
            st.side_open = None;
        }
    }
    if press(ui, head.right() - 8.0 - 15.0, icons::PANEL_RIGHT, side_on, "outline") {
        st.side_open = Some(!side_on);
        if !side_on && !roomy_side {
            st.files_open = None;
        }
    }
    let mut right = head.right() - 46.0;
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
                    crate::vcs::edited(&o.path);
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
    let mut x = head.left() + 48.0;
    icons::paint(&p, icons::FILE_CODE, pos2(x + 7.0, cy), 14.0, t.text2);
    x += 14.0 + 8.0;
    let shown_name = shown_path.strip_prefix(&root).map_or_else(|_| shown_path.display().to_string(), |r| r.display().to_string());
    let g = galley_elide(ui, &shown_name, mono(12.0, 500), t.text2, (right - x - 14.0).max(40.0));
    let gw = g.size().x;
    put(&p, pos2(x, cy), Align2::LEFT_CENTER, g);
    x += gw + 10.0;
    let unsaved = if st.other.is_none() && doc.dirty() { Some("unsaved · live preview") } else if other_dirty { Some("unsaved · builds when saved") } else { None };
    if let Some(says) = unsaved {
        p.circle_filled(pos2(x + 3.0, cy), 3.5, t.warn);
        put(&p, pos2(x + 12.0, cy), Align2::LEFT_CENTER, galley_elide(ui, &format!("{says} · {} saves", crate::chrome::keys("S")), sans(12.0, 500), t.muted, (right - x - 12.0).max(0.0)));
    }

    // ------------------------------------------------ editor
    let body = Rect::from_min_max(pos2(rect.left(), head.bottom()), rect.max);
    let side = Rect::from_min_size(pos2(body.right() - SIDE_W * sk, body.top()), vec2(SIDE_W, body.height()));
    let editor = if roomy_side { body.with_max_x(side.left()) } else { body };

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
    let latest = doc.latest.clone();
    let wrong: Vec<(usize, bool)> = latest.iter().flat_map(|b| b.diags.iter().filter(|d| d.file.map_or(&doc.path, |k| &b.files[k].1) == &shown_path).map(|d| (d.line, d.error))).collect();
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
        // (In the tour there is room over the first line to say who writes it.)
        let (agent, over) = (st.agent, if app.editor.tour { 28.0 } else { 10.0 });
        let mut eui = widgets::child(ui, editor.shrink2(vec2(0.0, 1.0)), ("code-editor", id));
        let mut area = egui::ScrollArea::both().id_salt(("code-scroll", id, &shown_path)).auto_shrink([false, false]);
        if let Some(y) = scroll_to {
            area = area.vertical_scroll_offset(y);
        }
        area.show(&mut eui, |ui| {
            ui.add_space(over);
            ui.horizontal_top(|ui| {
                let n = shown.split('\n').count();
                let digits = n.to_string().len().max(3);
                // (The lines something is wrong on are marked.)
                let mut nums = egui::text::LayoutJob::default();
                for i in 1..=n {
                    let ink = wrong.iter().filter(|w| w.0 == i).map(|w| w.1).max().map_or(t.muted, |e| if e { t.bad } else { t.warn });
                    nums.append(&format!("{i:>digits$}{}", if i < n { "\n" } else { "" }), 0.0, egui::TextFormat::simple(font.clone(), ink));
                }
                ui.add_space(12.0);
                ui.add(egui::Label::new(nums).selectable(false).wrap_mode(egui::TextWrapMode::Extend));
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
                if let Some((at, since)) = agent {
                    let g = layouter(ui, &*shown, f32::INFINITY);
                    let ch = shown.char_indices().take_while(|(i, _)| *i < at).count();
                    agent_cursor(ui, &t, g.pos_from_cursor(egui::text::CCursor::new(ch)).translate(out.rect.min.to_vec2()), now - since);
                }
            });
            ui.add_space(24.0);
        });
    }
    if changed && st.other.is_none() {
        doc.edited(now);
    }

    // ------------------------------------------------ beside it: the model, problems, the outline
    let mut did = None;
    if sk > 0.0 {
        let mut sui = widgets::child(ui, body, "code-side");
        sui.set_clip_rect(body.intersect(ui.clip_rect()));
        if !roomy_side {
            over(&mut sui, &t, side, sk);
        }
        let p = sui.painter().clone();
        p.rect_filled(side, 0.0, t.bg);
        let text = st.other.as_ref().map_or(&doc.text, |o| &o.text);
        // The cursor's line, while the editor has the keys.
        let line = ui.ctx().memory(|m| m.has_focus(edit_id)).then(|| egui::text_edit::TextEditState::load(ui.ctx(), edit_id)).flatten();
        let line = line.and_then(|s| s.cursor.char_range()).map(|r| text.chars().take(r.primary.index.0).filter(|c| *c == '\n').count() + 1);
        let of = side::Of {
            t,
            build: latest.as_deref(),
            building: doc.building().is_some(),
            kind,
            theme: colour,
            edges: app.editor.edges,
            path: &shown_path,
            main: (&doc.path, &doc.text),
            text,
            line,
        };
        did = side::show(&mut st.side, &mut sui, side, &of, &mut app.editor.model, app.renderer.as_mut().zip(app.rs.as_ref()));
        p.vline(side.left() + 0.5, side.y_range(), Stroke::new(1.0, t.line));
    }
    if !roomy_files {
        files_ui(ui, st);
    }
    // A click beside what is over the editor puts it away.
    if let Some(at) = ui.input(|i| i.pointer.primary_pressed().then(|| i.pointer.interact_pos()).flatten()).filter(|at| body.contains(*at)) {
        if side_on && !roomy_side && !side.contains(at) {
            st.side_open = None;
        }
        if files_on && !roomy_files && !tree.contains(at) {
            st.files_open = None;
        }
    }
    match did {
        Some(side::Go(file, at)) => {
            let want = (file != doc.path).then_some(file);
            if want != st.open {
                st.other = want.as_deref().map(Other::load);
                st.open = want;
            }
            st.jump = Some(at);
            if !roomy_side {
                st.side_open = None;
            }
            ui.ctx().request_repaint();
        }
        None => {}
    }
    if let Some(msg) = toast {
        app.notify(msg);
    }
}

/// The ground of a panel that is over the editor: it has a shadow, and takes the pointer.
/// The agent's own cursor, `idle` seconds after it last wrote: a bar with its name over it, which
/// glides back up to what it changes.
fn agent_cursor(ui: &Ui, t: &Theme, to: Rect, idle: f64) {
    let id = ui.scope_id().with("agent-cursor");
    let dt = ui.input(|i| i.stable_dt).min(0.05);
    let was = ui.data(|d| d.get_temp::<egui::Pos2>(id)).unwrap_or(to.min);
    let at = if to.top() < was.y - 0.3 { to.min + (was - to.min) * (-dt * 26.0).exp() } else { to.min };
    ui.data_mut(|d| d.insert_temp(id, at));
    ui.request_repaint();
    let p = ui.painter();
    // (It blinks once it has stopped.)
    if idle < 0.5 || idle % 1.06 < 0.53 {
        p.rect_filled(Rect::from_min_size(at - vec2(1.0, 3.0), vec2(3.0, to.height() + 6.0)), 1.5, t.accent);
    }
    let g = galley(ui, "Agent", sans(11.0, 620), t.on_accent);
    let size = vec2(g.size().x + 14.0, 18.0);
    let seen = ui.clip_rect();
    let x = (at.x - 1.0).min(seen.right() - size.x - 8.0);
    let r = Rect::from_min_size(pos2(x, (at.y - size.y - 5.0).max(seen.top() + 2.0)), size);
    p.rect_filled(r, 4.0, t.accent);
    put(p, r.center(), Align2::CENTER_CENTER, g);
}

fn over(ui: &mut Ui, t: &Theme, r: Rect, k: f32) {
    ui.interact(r, ui.scope_id().with("over"), Sense::click_and_drag());
    let mut p = ui.painter().clone();
    p.multiply_opacity(k);
    widgets::shadows(&p, r, 0.0, &t.shadow());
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
            let g = widgets::caps(ui, s, &t);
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
