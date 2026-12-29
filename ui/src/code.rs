//! The Code tab of a design opened from a `.weave` file: every file in the
//! design's folder in a tree on the left, the open file in an editor (edits to
//! the design rebuild live off the UI thread; Save, over it, writes them), and
//! beside it the model, what to put right, and what the file holds ([`side`]).
//! Other files (the part files a design includes, the params it uses) are edited
//! here too; saving one builds the design again. What is not text, or says more drawn (a sheet,
//! notes, a drawing), is shown in the editor's place. The editor keeps its width: what
//! there is no room for beside it folds away, and comes over it when asked for.

mod outline;
mod side;

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use egui::{Align2, Color32, CursorIcon, Id, Rect, Sense, Stroke, Ui, pos2, vec2};

use crate::app::App;
use crate::changes;
use crate::chat::Preview;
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
    /// The others with edits that are not saved.
    kept: Vec<Other>,
    /// What is not saved of the file is shown, in place of its text.
    compare: bool,
    /// The design's folder, listed (re-read every few seconds).
    tree: Option<Tree>,
    /// Folders shown open in the tree.
    expanded: HashSet<PathBuf>,
    /// Where the agent is writing, as a byte offset, and since when it has been there (the tour).
    pub agent: Option<(usize, f64)>,
    /// That file to look at: one that isn't text, or one that says more drawn (until it is to be edited).
    preview: Option<Preview>,
    edit: bool,
    /// One to open, by its place in the folder (`PLOCEUS_ACT`).
    want: Option<String>,
}

impl CodeState {
    /// `PLOCEUS_ACT`'s `code:…`.
    pub fn act(&mut self, text: &str, what: &str) {
        match what.split_once('=').unwrap_or((what, "")) {
            ("files", _) => self.files_open = Some(true),
            ("outline", _) => self.side_open = Some(true),
            ("open", name) => self.want = Some(name.into()),
            ("changes", _) => self.compare = true,
            ("line", n) => self.jump = n.parse::<usize>().ok().map(|n| text.split_inclusive('\n').take(n.saturating_sub(1)).map(str::len).sum()),
            _ => {}
        }
    }
}

impl CodeState {
    /// The files opened from the design in `folder` whose edits are not saved.
    fn held<'a>(&'a self, folder: &Path) -> impl Iterator<Item = &'a Other> {
        self.other.iter().chain(&self.kept).filter(move |o| o.dirty() && !o.binary && o.root == folder)
    }

    /// Whether there are any.
    pub fn holds(&self, folder: Option<&Path>) -> bool {
        folder.is_some_and(|f| self.held(f).next().is_some())
    }

    /// Each of them, as it is on disk and as it is here.
    pub fn edits(&self, folder: &Path) -> Vec<(PathBuf, &str, &str)> {
        self.held(folder).map(|o| (o.path.clone(), &*o.disk, &*o.text)).collect()
    }

    /// Save them. (The app watches the files a design reads, and builds it again.)
    pub fn save_others(&mut self, folder: &Path) -> Result<(), String> {
        for o in self.other.iter_mut().chain(&mut self.kept).filter(|o| o.dirty() && !o.binary && o.root == folder) {
            std::fs::write(&o.path, &o.text).map_err(|e| format!("Couldn't save {}: {e}", o.path.file_name().unwrap_or_default().to_string_lossy()))?;
            o.disk = o.text.clone();
            o.stamp = stamp(&o.path);
            crate::vcs::edited(&o.path);
        }
        self.kept.retain(Other::dirty);
        Ok(())
    }

    /// Let go of them, as they are.
    pub fn close_others(&mut self, folder: &Path) {
        self.kept.retain(|o| o.root != folder);
        if self.other.as_ref().is_some_and(|o| o.root == folder) {
            (self.open, self.other, self.preview) = (None, None, None);
        }
        self.tree = None;
    }

    /// Show what is not saved of the file at `path`, or of the design's own.
    pub fn show_change(&mut self, path: Option<PathBuf>) {
        (self.open, self.compare) = (path, true);
    }

    /// Have the file that is to be open: the one that was keeps its edits.
    fn turn(&mut self, root: &Path) {
        if self.other.as_ref().map(|o| &o.path) == self.open.as_ref() {
            return;
        }
        self.kept.extend(self.other.take().filter(Other::dirty));
        if let Some(path) = &self.open {
            let kept = self.kept.iter().position(|o| o.path == *path).map(|i| self.kept.remove(i));
            self.other = Some(kept.unwrap_or_else(|| Other { root: root.to_path_buf(), ..Other::load(path) }));
        }
    }
}

struct Other {
    path: PathBuf,
    /// The folder of the design it was opened from.
    root: PathBuf,
    /// The editor's text and the text on disk.
    text: String,
    disk: String,
    /// Not text (or too large to edit).
    binary: bool,
    /// When it was written, and how large it is.
    stamp: Stamp,
}

type Stamp = Option<(std::time::SystemTime, u64)>;

fn stamp(path: &Path) -> Stamp {
    let m = std::fs::metadata(path).ok()?;
    Some((m.modified().ok()?, m.len()))
}

impl Other {
    fn load(path: &Path) -> Other {
        let stamp = stamp(path);
        let bytes = if stamp.is_some_and(|s| s.1 > 4_000_000) { None } else { Some(std::fs::read(path).unwrap_or_default()) };
        let text = bytes.filter(|b| !b[..b.len().min(8000)].contains(&0)).and_then(|b| String::from_utf8(b).ok());
        Other { path: path.to_path_buf(), root: PathBuf::new(), binary: text.is_none(), disk: text.clone().unwrap_or_default(), text: text.unwrap_or_default(), stamp }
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
    let Some((kind, colour)) = app.current().map(|p| (p.model, p.theme)) else { return };
    let unsaved = app.changes(id);
    let Some(doc) = app.docs.get_mut(&id) else { return };
    let st = &mut app.editor.code;
    let p = ui.painter().clone();
    p.rect_filled(rect, 0.0, t.bg);
    // The design's other files, from its last build (they may lie outside its folder).
    let files: Vec<(String, PathBuf)> = doc.latest.as_ref().map(|b| b.files.clone()).unwrap_or_default();
    if st.open.as_ref().is_some_and(|o| *o == doc.path) {
        st.open = None;
    }
    let root = doc.path.parent().map(Path::to_path_buf).unwrap_or_default();
    // (What another design had open is that one's.)
    if st.other.as_ref().is_some_and(|o| o.root != root && st.open.as_ref() == Some(&o.path)) {
        st.open = None;
    }
    st.turn(&root);

    // ------------------------------------------------ the folder, listed
    if st.tree.as_ref().is_none_or(|tr| tr.root != root || now - tr.at > 3.0) {
        if st.tree.as_ref().is_none_or(|tr| tr.root != root) {
            st.expanded.clear();
        }
        st.tree = Some(Tree { root: root.clone(), at: now, entries: list(&root) });
        // The open file is shown as it is by now (what was typed in it stays).
        if let Some(o) = st.other.as_mut().filter(|o| !o.dirty() && o.stamp != stamp(&o.path)) {
            *o = Other { root: root.clone(), ..Other::load(&o.path) };
            if let Some(v) = &mut st.preview {
                v.again(ui.ctx());
            }
        }
    }
    if let Some(name) = st.want.take() {
        st.open = Some(root.join(name));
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
    // (A file to look at has the room to itself.)
    let side_on = st.side_open.unwrap_or(roomy_side && st.preview.is_none() && !st.open.as_deref().is_some_and(Preview::drawn));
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
        if let Some(pick) = tree_ui(&mut tui, &t, tree.with_max_x(tree.right() - 1.0), id, st, &root, &shown_path, &outside, &unsaved) {
            let (pick, compare) = pick;
            (st.edit, st.compare) = (false, compare);
            st.open = if pick == doc_path { None } else { Some(pick) };
            if !roomy_files {
                st.files_open = None;
            }
        }
    };
    if roomy_files {
        files_ui(ui, st);
    }
    st.turn(&root);
    // (Picked just now, or by hand all the same as it was.)
    let shown_path = st.open.clone().unwrap_or_else(|| doc.path.clone());
    let change = unsaved.iter().find(|c| c.path == shown_path);
    st.compare &= change.is_some();
    let comparing = st.compare;
    let other_dirty = st.other.as_ref().is_some_and(Other::dirty);
    let drawn = st.other.as_ref().is_some_and(|o| !o.binary && Preview::drawn(&o.path));
    match &st.other {
        Some(o) if o.binary || drawn && !st.edit && !comparing => {
            if st.preview.as_ref().is_none_or(|v| !v.of(&o.path)) {
                st.preview = Some(Preview::new(ui.ctx(), &o.path, o.dirty().then(|| o.text.clone())));
            }
            // (Another program may write it.)
            ui.ctx().request_repaint_after(std::time::Duration::from_secs(3));
        }
        _ => st.preview = None,
    }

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
    // To see it larger, and to edit what is drawn of a text.
    let mut large = false;
    let mut tool = |ui: &mut Ui, icon: &'static str, what: &str| {
        right -= 30.0;
        let hit = widgets::IconBtn::new(icon).size(30.0).icon_size(15.0).show(ui, pos2(right + 15.0, cy), ("code-tool", what)).on_hover_text(what).clicked();
        right -= 4.0;
        hit
    };
    if let Some(v) = &st.preview
        && v.there()
        // (The large one is of the file as it is saved.)
        && !other_dirty
        && tool(ui, icons::MAXIMIZE_2, "View large")
    {
        large = true;
    }
    if drawn && if st.edit { tool(ui, icons::EYE, "Preview") } else { tool(ui, icons::PENCIL, "Edit as text") } {
        st.edit = !st.edit;
        ui.ctx().request_repaint();
    }
    if change.is_some() {
        let pill = widgets::Pill::new("Changes").icon(icons::GIT_COMPARE).icon_size(13.0).pad(11.0).on(st.compare);
        let w = pill.width(ui);
        let r = Rect::from_min_size(pos2(right - w, cy - 15.0), vec2(w, 30.0));
        if pill.show_in(ui, r).on_hover_text(if st.compare { "Back to the text" } else { "Show what is not saved" }).clicked() {
            st.compare = !st.compare;
            ui.ctx().request_repaint();
        }
        right = r.left() - 6.0;
    }
    if let Some(o) = &mut st.other {
        if other_dirty {
            let revert = widgets::Pill::new("Revert").danger().icon(icons::UNDO2);
            let w = revert.width(ui);
            let r = Rect::from_min_size(pos2(right - w, cy - 15.0), vec2(w, 30.0));
            if revert.show_in(ui, r).on_hover_text("Drop the edits and take the file on disk").clicked() {
                o.text = o.disk.clone();
                st.preview = None;
            }
            right = r.left() - 6.0;
        }
    } else {
        if doc.dirty() && !doc.nowhere || doc.conflict {
            let revert = widgets::Pill::new("Revert").danger().icon(icons::UNDO2);
            let w = revert.width(ui);
            let r = Rect::from_min_size(pos2(right - w, cy - 15.0), vec2(w, 30.0));
            if revert.show_in(ui, r).on_hover_text("Drop the edits and take the file on disk").clicked() {
                doc.revert(now);
            }
            right = r.left() - 6.0;
        }
    }
    let mut x = head.left() + 48.0;
    icons::paint(&p, crate::files::entry_icon(&shown_path.to_string_lossy(), false), pos2(x + 7.0, cy), 14.0, t.text2);
    x += 14.0 + 8.0;
    let shown_name = shown_path.strip_prefix(&root).map_or_else(|_| shown_path.display().to_string(), |r| r.display().to_string());
    let g = galley_elide(ui, &shown_name, mono(12.0, 500), t.text2, (right - x - 14.0).max(40.0));
    let gw = g.size().x;
    put(&p, pos2(x, cy), Align2::LEFT_CENTER, g);
    x += gw + 10.0;
    let says = if st.other.is_none() && doc.dirty() && !doc.nowhere { Some("unsaved · live preview") } else if other_dirty { Some("unsaved · builds when saved") } else { None };
    if let Some(says) = says {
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
    if let Some(c) = change.filter(|_| comparing) {
        let area = editor.shrink2(vec2(0.0, 1.0)).with_min_y(editor.top() + 8.0);
        if let Some(at) = changes::show(ui, &t, area, c) {
            (st.jump, st.compare, st.edit) = (Some(at), false, true);
            ui.ctx().request_repaint();
        }
    } else if let Some(v) = &mut st.preview {
        let chat = &mut app.editor.chat;
        // (What is typed elsewhere is not for it.)
        let keys = !chat.viewing_large() && ui.ctx().memory(|m| m.focused().is_none());
        let away = chat.away(&shown_path, v.at);
        large |= v.show(ui, &t, editor, keys, away) && !other_dirty;
        if large && !chat.viewing_large() {
            chat.look_at(ui.ctx(), vec![shown_path.clone()], 0, v.at);
        }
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
                let nums = ui.add(egui::Label::new(nums).selectable(false).wrap_mode(egui::TextWrapMode::Extend)).rect;
                if let Some(c) = change {
                    marks(ui, &t, nums.left_top() - vec2(8.0, 0.0), row_h, c);
                }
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
        doc.typed(now);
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
            // (A place in its text is shown in its text.)
            st.edit = true;
            st.compare = false;
            st.open = want;
            st.turn(&root);
            st.jump = Some(at);
            if !roomy_side {
                st.side_open = None;
            }
            ui.ctx().request_repaint();
        }
        None => {}
    }
}

/// What is not saved, beside the lines' numbers: a bar along those that are new or other ones, and
/// a tick where some are gone.
fn marks(ui: &Ui, t: &Theme, at: egui::Pos2, row: f32, c: &changes::Change) {
    let (on, gone) = c.marks();
    let y = |line: usize| at.y + line as f32 * row;
    for (from, to, other) in on {
        ui.painter().rect_filled(Rect::from_min_max(pos2(at.x, y(from) + 1.0), pos2(at.x + 3.0, y(to) - 1.0)), 1.5, if other { t.warn } else { t.ok });
    }
    for line in gone {
        ui.painter().rect_filled(Rect::from_center_size(pos2(at.x + 4.0, y(line)), vec2(8.0, 2.0)), 1.0, t.bad);
    }
}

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

/// The ground of a panel that is over the editor: it has a shadow, and takes the pointer.
fn over(ui: &mut Ui, t: &Theme, r: Rect, k: f32) {
    ui.interact(r, ui.scope_id().with("over"), Sense::click_and_drag());
    let mut p = ui.painter().clone();
    p.multiply_opacity(k);
    widgets::shadows(&p, r, 0.0, &t.shadow());
}

/// The files that are not as they were saved, then the folder's as a tree (folders open and close),
/// then any the design reads from outside it. Returns a clicked file, and whether it is what
/// changed in it that is asked for.
#[allow(clippy::too_many_arguments)]
fn tree_ui(ui: &mut Ui, t: &Theme, rect: Rect, doc_id: u32, st: &mut CodeState, root: &Path, shown: &Path, outside: &[&(String, PathBuf)], unsaved: &[changes::Change]) -> Option<(PathBuf, bool)> {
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
    let above = if unsaved.is_empty() { 0.0 } else { head_h + unsaved.len() as f32 * ROW + 6.0 };
    let total = 6.0 + above + head_h + rows.len().max(1) as f32 * ROW + extra + 8.0;
    let mut clicked = None;
    let mut toggle = None;
    let nowhere = crate::saving::nowhere(root);
    let folder = if nowhere { "NOT SAVED YET".into() } else { root.file_name().map(|f| f.to_string_lossy().to_uppercase()).unwrap_or_else(|| "PROJECT".into()) };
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
        if !unsaved.is_empty() {
            heading(ui, y, "CHANGES");
            y += head_h;
            for c in unsaved {
                let r = Rect::from_min_size(pos2(inner.left(), y), vec2(inner.width(), ROW));
                let id = ui.scope_id().with(("change", &c.path));
                let resp = ui.interact(r, id, Sense::click()).on_hover_cursor(CursorIcon::PointingHand).on_hover_text("Show what is not saved");
                let sel = st.compare && c.path == shown;
                let ground = if sel { t.bg3 } else if resp.hovered() { t.bg2 } else { Color32::TRANSPARENT };
                p.rect_filled(r, widgets::cr(10.0), crate::files::motion::color(ui.ctx(), id.with("bg"), ground, 0.15, crate::files::motion::CSS_EASE));
                let (cy, ink) = (r.center().y, if sel { t.text } else { t.text2 });
                icons::paint(&p, crate::files::entry_icon(&c.name, false), pos2(r.left() + 15.0, cy), 13.0, ink);
                let end = changes::tally(ui, &t, pos2(r.right() - 8.0, cy), c);
                put(&p, pos2(r.left() + 28.0, cy), Align2::LEFT_CENTER, galley_elide(ui, &c.name, sans(12.8, 400), ink, (end - r.left() - 30.0).max(10.0)));
                if resp.clicked() {
                    clicked = Some((c.path.clone(), true));
                }
                y += ROW;
            }
            y += 6.0;
        }
        heading(ui, y, &folder);
        let _ = ui.interact(Rect::from_min_size(pos2(inner.left(), y), vec2(inner.width(), head_h)), ui.scope_id().with("root"), Sense::hover()).on_hover_text(if nowhere { "Save picks where it goes".into() } else { root.display().to_string() });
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
            let sel = dir.is_none_or(|d| !d) && path == shown && !st.compare;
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
                    None => clicked = Some((path.to_path_buf(), false)),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_is_edited_or_looked_at() {
        let dir = tempfile::tempdir().unwrap();
        let file = |name: &str, bytes: &[u8]| {
            let path = dir.path().join(name);
            std::fs::write(&path, bytes).unwrap();
            path
        };
        let text = Other::load(&file("a.json", b"{}"));
        assert!(!text.binary && text.text == "{}" && !Preview::drawn(&text.path));
        // (Not text, and too much of it.)
        assert!(Other::load(&file("a.pdf", b"%PDF\0")).binary && Other::load(&file("a.log", &vec![b'a'; 4_000_001])).binary);
        let notes = file("a.md", b"# A");
        let was = Other::load(&notes);
        assert!(Preview::drawn(&notes) && Preview::drawn(Path::new("B.CSV")) && !was.binary);
        // Written by another program, it is another.
        assert!(was.stamp == stamp(&notes));
        file("a.md", b"# A and B");
        assert!(was.stamp != stamp(&notes));
    }

    #[test]
    fn edits_stay_while_another_file_is_shown() {
        let dir = tempfile::tempdir().unwrap();
        let (a, b) = (dir.path().join("a.weave"), dir.path().join("b.weave"));
        for p in [&a, &b] {
            std::fs::write(p, "one\n").unwrap();
        }
        let mut st = CodeState::default();
        let show = |st: &mut CodeState, path: Option<&PathBuf>| {
            st.open = path.cloned();
            st.turn(dir.path());
        };
        show(&mut st, Some(&a));
        st.other.as_mut().unwrap().text = "two\n".into();
        show(&mut st, Some(&b));
        show(&mut st, None);
        assert!(st.other.is_none() && st.holds(Some(dir.path())) && !st.holds(Some(Path::new("/"))));
        assert_eq!(st.edits(dir.path()), [(a.clone(), "one\n", "two\n")]);
        show(&mut st, Some(&a));
        assert!(st.other.as_ref().unwrap().text == "two\n" && st.kept.is_empty());
        show(&mut st, Some(&b));
        st.save_others(dir.path()).unwrap();
        assert!(!st.holds(Some(dir.path())) && std::fs::read_to_string(&a).unwrap() == "two\n");
    }
}
