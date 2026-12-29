//! The Files tab of a design opened from a `.weave` file: its folder as it is on disk, in a tree at
//! the left, and the open file beside it. Text is edited (edits to the design rebuild live off the UI
//! thread; Save, over it, writes them), also of the part files a design includes and the params it
//! uses: saving one builds the design again. What is not text, or says more drawn (a sheet, notes, a
//! drawing), is shown in the editor's place, and so is what was exported (`exports`), which says in
//! the tree when the design has moved on from it. Under the tree is what is known of the open file:
//! of a `.weave` file how its build went, what to put right and what it holds ([`side`]). In a narrow
//! window the tree and the file take turns.

mod outline;
mod side;

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use egui::{Align2, Color32, CursorIcon, Id, Rect, Sense, Stroke, Ui, pos2, vec2};

use crate::app::App;
use crate::changes;
use crate::chat::Preview;
use crate::exports::{self, Do, ExportsState};
use crate::exports::record::Entry as Export;
use crate::icons;
use crate::theme::{Theme, mono, sans};
use crate::widgets::{self, MenuItem, galley, galley_elide, put, theme};

#[derive(Default)]
pub struct ExplorerState {
    /// Byte offset to move the editor's cursor to (a clicked diagnostic).
    jump: Option<usize>,
    /// The tree, as it was last shown or folded by hand (none: as there is room), and whether that
    /// was in a narrow window.
    files_open: Option<bool>,
    slim: bool,
    /// What is known of the open file is folded away.
    folded: bool,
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
    /// One to open, or a folder to unfold, by its place in the design's folder.
    want: Option<String>,
    /// What was open the last time: another one is brought into sight in the tree.
    was: Option<PathBuf>,
    reveal: Option<PathBuf>,
    /// What the items of the menu that is open do.
    acts: Vec<Act>,
    /// Open the menu of the file or folder there (screenshot scenes).
    menu: Option<String>,
    /// What is wrong at a place in the text is said there, or is about to be.
    tip: Option<Tip>,
}

/// What is said at a place in the text.
struct Tip {
    /// The byte the problem starts at.
    at: usize,
    since: f64,
    /// It was gone to: it stays until something else is done.
    kept: bool,
    /// Where it is, once it shows.
    card: Option<Rect>,
}

/// What an item of a file's or a folder's menu does.
enum Act {
    None,
    Large,
    Do(Do),
}

impl ExplorerState {
    /// `PLOCEUS_ACT`'s `files:…`.
    pub fn act(&mut self, text: &str, what: &str) {
        match what.split_once('=').unwrap_or((what, "")) {
            ("tree", _) => self.files_open = Some(true),
            ("fold", _) => self.folded = !self.folded,
            ("open", name) => self.want = Some(name.into()),
            ("menu", name) => self.menu = Some(name.into()),
            ("changes", _) => self.compare = true,
            ("problem", _) => self.side.step = true,
            ("zoom", k) => {
                if let Some(v) = &mut self.preview {
                    v.zoom_to(k.parse().unwrap_or(1.0));
                }
            }
            ("line", n) => self.jump = n.parse::<usize>().ok().map(|n| text.split_inclusive('\n').take(n.saturating_sub(1)).map(str::len).sum()),
            _ => {}
        }
    }

    /// Open a file of the design's folder, or unfold a folder of it, by its place there.
    pub fn go(&mut self, name: String) {
        self.want = Some(name);
        self.tree = None;
    }

    /// The file that is open, if it isn't the design's own.
    pub fn shown(&self) -> Option<&Path> {
        self.open.as_deref()
    }

    /// The folder has other files by now.
    pub fn stale(&mut self) {
        self.tree = None;
    }

    /// A file or a folder was put in the trash.
    pub fn gone(&mut self, path: &Path) {
        self.tree = None;
        if self.open.as_ref().is_some_and(|o| o.starts_with(path)) {
            self.open = None;
        }
    }

    /// Back to the design's own file.
    pub fn show_own(&mut self) {
        self.open = None;
    }
}

impl ExplorerState {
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
        if self.open.as_ref().is_some_and(|o| o.starts_with(folder)) {
            self.open = None;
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
        // (What is only looked at is not read here.)
        if let Some(path) = self.open.as_ref().filter(|p| !exports::seen(p)) {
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
                // (Nor what the app keeps of the exports, for itself.)
                if name.starts_with('.') || depth == 1 && name == "exports.json" && dir.ends_with("exports") {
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
const TREE_W: f32 = 272.0;
/// The panel beside the editor in the tour, with the model.
const SIDE_W: f32 = 304.0;
/// The least the open file keeps beside the tree.
const EDITOR_W: f32 = 300.0;
const ROW: f32 = 27.0;
const MENU: &str = "files-menu";

pub fn show(app: &mut App, ui: &mut Ui, rect: Rect) {
    let mut ex = std::mem::take(&mut app.editor.exports);
    let mut asks = vec![];
    ex.exporting(app.editor.export.as_ref().filter(|j| Some(j.design) == app.active));
    exports::begin(&mut ex, ui.ctx(), &mut asks);
    if let Some(i) = app.take_pick(MENU) {
        let acts = std::mem::take(&mut app.editor.explorer.acts);
        match acts.into_iter().nth(i) {
            Some(Act::Do(what)) => asks.push(what),
            Some(Act::Large) => {
                let e = &mut app.editor;
                if let Some((path, v)) = e.explorer.open.clone().zip(e.explorer.preview.as_ref())
                    && !e.chat.viewing_large()
                {
                    e.chat.look_at(ui.ctx(), vec![path], 0, v.at);
                }
            }
            _ => {}
        }
    }
    if let Some((main, looked)) = page(app, ui, rect, &mut ex, &mut asks) {
        if !looked {
            ex.drop_look(app);
        }
        let t = theme(ui.ctx());
        exports::over(app, ui, &t, &mut ex, rect, main, &mut asks);
    }
    exports::settle(app, ui.ctx(), &mut ex, asks);
    app.editor.exports = ex;
}

/// The tree and the open file. Where that is, and whether it is one that is only looked at.
fn page(app: &mut App, ui: &mut Ui, rect: Rect, ex: &mut ExportsState, asks: &mut Vec<Do>) -> Option<(Rect, bool)> {
    let t = theme(ui.ctx());
    let id = app.active?;
    let now = widgets::now(ui);
    let (kind, colour) = app.current().map(|p| (p.model, p.theme))?;
    let unsaved = app.changes(id);
    let tour = app.editor.tour;
    let doc = app.docs.get_mut(&id)?;
    let st = &mut app.editor.explorer;
    let p = ui.painter().clone();
    p.rect_filled(rect, 0.0, t.bg);
    // The design's other files, from its last build (they may lie outside its folder).
    let latest = doc.latest.clone();
    let files: Vec<(String, PathBuf)> = latest.as_ref().map(|b| b.files.clone()).unwrap_or_default();
    let root = doc.path.parent().map(Path::to_path_buf).unwrap_or_default();
    let slim = rect.width() < TREE_W + EDITOR_W;
    if std::mem::replace(&mut st.slim, slim) != slim {
        st.files_open = None;
    }
    if let Some(name) = st.want.take() {
        let path = root.join(name.trim_end_matches('/'));
        (st.edit, st.compare, st.tree) = (false, false, None);
        if path.is_dir() {
            st.expanded.insert(path.clone());
            st.files_open = slim.then_some(true).or(st.files_open.filter(|on| *on));
            st.reveal = Some(path);
        } else if path.exists() {
            st.open = Some(path);
            st.files_open = st.files_open.filter(|_| !slim);
        }
    }
    if st.open.as_ref().is_some_and(|o| *o == doc.path) {
        st.open = None;
    }
    // (What another design had open is that one's.)
    if st.other.as_ref().is_some_and(|o| o.root != root && st.open.as_ref() == Some(&o.path)) {
        st.open = None;
    }
    st.turn(&root);

    // ------------------------------------------------ the folder, listed
    if st.tree.as_ref().is_none_or(|tr| tr.root != root || now - tr.at > 3.0) {
        if st.tree.as_ref().is_some_and(|tr| tr.root != root) {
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
        // (One that is only looked at, and is gone.)
        if st.open.as_ref().is_some_and(|o| exports::seen(o) && !o.exists()) {
            st.open = None;
        }
    }
    // Another file that is open has its folders open, and is brought into sight.
    let shown_path = st.open.clone().unwrap_or_else(|| doc.path.clone());
    if st.was.as_ref() != Some(&shown_path) {
        st.was = Some(shown_path.clone());
        st.reveal.get_or_insert(shown_path.clone());
    }
    if let Some(path) = &st.reveal {
        for a in path.ancestors().skip(1).take_while(|a| *a != root && a.starts_with(&root)) {
            st.expanded.insert(a.to_path_buf());
        }
    }
    let (whole, ctx) = (rect, ui.ctx().clone());
    let files_on = st.files_open.unwrap_or(!slim && !tour);
    let fk = if files_on { 1.0 } else { 0.0 };
    // (In a narrow window it is the one or the other.)
    let fk = if slim { fk } else { widgets::tween(&ctx, Id::NULL.with("files-fold"), fk, 0.28, widgets::ease) };
    let tree_w = if slim { whole.width() } else { TREE_W };
    let tree = Rect::from_min_size(pos2(whole.left() - tree_w * (1.0 - fk), whole.top()), vec2(tree_w, whole.height()));
    let rect = whole.with_min_x(if slim { whole.left() } else { tree.right() });
    let outside: Vec<&(String, PathBuf)> = files.iter().filter(|f| !f.1.starts_with(&root)).collect();
    let doc_path = doc.path.clone();
    let part_of = |path: &Path| path == doc_path || files.iter().any(|f| f.1 == path);
    let problems = latest.as_ref().filter(|_| part_of(&shown_path)).map(|b| side::problems(b, (&doc.path, &doc.text), st.other.as_ref().map(|o| (o.path.as_path(), o.disk.as_str(), o.text.as_str())))).unwrap_or_default();
    let edit_id = Id::NULL.with(("code-edit", id)).with(&shown_path);
    let mut large = false;
    let mut did = None;
    let mut more: Option<(PathBuf, bool, egui::Pos2, bool)> = None;

    // ------------------------------------------------ the tree, and what is known of the open file
    if fk > 0.0 {
        let mut tui = widgets::child(ui, whole, "files-tree");
        tui.set_clip_rect(whole.intersect(ui.clip_rect()));
        let p = tui.painter().clone();
        p.rect_filled(tree, 0.0, t.bg1);
        p.vline(tree.right() - 0.5, tree.y_range(), Stroke::new(1.0, t.line));
        let mut low = tree.bottom();
        let inner = tree.with_max_x(tree.right() - 1.0);
        // What is out of date, to be exported again.
        let old = ex.old("");
        if old > 0 {
            low -= 46.0;
            again(&mut tui, &t, inner.with_min_y(low), ex, old, asks);
        }
        let text = st.other.as_ref().map_or(&doc.text, |o| &o.text);
        // The cursor's line, while the editor has the keys.
        let line = ctx.memory(|m| m.has_focus(edit_id)).then(|| egui::text_edit::TextEditState::load(&ctx, edit_id)).flatten();
        let line = line.and_then(|s| s.cursor.char_range()).map(|r| text.chars().take(r.primary.index.0).filter(|c| *c == '\n').count() + 1);
        let of = side::Of {
            t,
            build: latest.as_deref().filter(|_| part_of(&shown_path)),
            wrong: &problems,
            building: doc.building().is_some(),
            kind,
            theme: colour,
            edges: false,
            path: &shown_path,
            main: (&doc.path, &doc.text),
            text,
            line,
        };
        let room = inner.with_max_y(low);
        let (top, go) = known(&mut tui, &mut st.side, &mut st.folded, room, &of, ex);
        did = go;
        let picked = tree_ui(&mut tui, &t, room.with_max_y(top), id, st, ex, Of { root: &root, shown: &shown_path, outside: &outside, unsaved: &unsaved, slim });
        match picked {
            Some(Hit::File(pick)) => {
                (st.edit, st.compare, st.tip) = (false, false, None);
                st.open = if pick == doc_path { None } else { Some(pick) };
                if slim {
                    st.files_open = None;
                }
            }
            Some(Hit::Menu(path, dir, at)) => more = Some((path, dir, at, false)),
            Some(Hit::Away) => st.files_open = if slim { None } else { Some(false) },
            None => {}
        }
        st.turn(&root);
    }
    if let Some(name) = st.menu.take() {
        let path = if name.is_empty() { shown_path.clone() } else { root.join(name) };
        more = Some((path.clone(), path.is_dir(), whole.left_top() + vec2(TREE_W - 30.0, 120.0), false));
    }
    // (Picked just now.)
    let shown_path = st.open.clone().unwrap_or_else(|| doc.path.clone());
    let change = unsaved.iter().find(|c| c.path == shown_path);
    let export: Option<Export> = ex.entry(&shown_path).cloned();
    // What is only looked at: an export, or a file of a like kind that is none.
    let look: Option<Export> = (st.open.is_some() && exports::seen(&shown_path)).then(|| export.clone().or_else(|| exports::plain(&shown_path))).flatten();
    let looked = st.open.is_some() && exports::seen(&shown_path);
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
    let head = Rect::from_min_size(rect.min, vec2(rect.width(), HEAD));
    let body = Rect::from_min_max(pos2(rect.left(), head.bottom()), rect.max);
    // (The list is all there is to see.)
    let hidden = slim && fk >= 1.0;

    // ------------------------------------------------ header: the file, and what to do with it
    if !hidden {
        widgets::hline(&p, head.left(), head.right(), head.bottom() - 0.5, t.line);
        let cy = head.center().y;
        // (What hides them is over them.)
        if !files_on && widgets::IconBtn::new(icons::PANEL_LEFT).size(30.0).icon_size(15.0).show(ui, pos2(head.left() + 23.0, cy), "files-fold").on_hover_text("Show the files").clicked() {
            st.files_open = Some(true);
        }
        let mut right = head.right() - 8.0;
        if !tour {
            let at = pos2(right - 15.0, cy);
            if widgets::IconBtn::new(icons::ELLIPSIS).size(30.0).icon_size(16.0).show(ui, at, "files-more").on_hover_text("More").clicked() {
                more = Some((shown_path.clone(), false, at + vec2(15.0, 19.0), true));
            }
            right -= 36.0;
        }
        // (With words where there is room for them beside the name.)
        let wordy = head.width() > 470.0;
        let mut tool = |ui: &mut Ui, icon: &'static str, what: &str, tip: &str, on: bool, danger: bool| {
            if wordy {
                let mut pill = widgets::Pill::new(what).icon(icon).icon_size(13.0).pad(11.0).on(on);
                if danger {
                    pill = pill.danger();
                }
                let w = pill.width(ui);
                let r = Rect::from_min_size(pos2(right - w, cy - 15.0), vec2(w, 30.0));
                right = r.left() - 6.0;
                pill.show_in(ui, r).on_hover_text(tip).clicked()
            } else {
                right -= 34.0;
                let b = widgets::IconBtn::new(icon).size(30.0).icon_size(15.0);
                let b = if danger { b.color(t.bad) } else if on { b.color(t.text) } else { b };
                b.show(ui, pos2(right + 19.0, cy), ("files-tool", what)).on_hover_text(what).clicked()
            }
        };
        if let Some(e) = export.as_ref().filter(|_| ex.plugged())
            && tool(ui, icons::USB, "Copy to USB", "Copy it to a USB drive", false, false)
        {
            asks.push(Do::Usb(vec![e.rec.file.clone()]));
        }
        if drawn && export.is_none() && if st.edit { tool(ui, icons::EYE, "Preview", "Show it as it reads", false, false) } else { tool(ui, icons::PENCIL, "Edit as text", "Edit what it is written as", false, false) } {
            st.edit = !st.edit;
            ui.ctx().request_repaint();
        }
        if change.is_some() && tool(ui, icons::GIT_COMPARE, "Changes", if st.compare { "Back to the text" } else { "Show what is not saved" }, st.compare, false) {
            st.compare = !st.compare;
            ui.ctx().request_repaint();
        }
        let own = st.open.is_none();
        let reverts = if own { doc.dirty() && !doc.nowhere || doc.conflict } else { other_dirty };
        if reverts && tool(ui, icons::UNDO2, "Revert", "Drop the edits and take the file on disk", false, true) {
            match &mut st.other {
                Some(o) => {
                    o.text = o.disk.clone();
                    st.preview = None;
                }
                None => doc.revert(now),
            }
        }
        let mut x = head.left() + egui::lerp(48.0..=16.0, fk);
        icons::paint(&p, crate::files::entry_icon(&shown_path.to_string_lossy(), false), pos2(x + 7.0, cy), 14.0, t.text2);
        x += 14.0 + 8.0;
        let dirty = own && doc.dirty() && !doc.nowhere || other_dirty;
        let name = shown_path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let mark = if dirty { widgets::text_width(ui, "Not saved", sans(12.5, 500)) + 24.0 } else { 0.0 };
        x = put(&p, pos2(x, cy), Align2::LEFT_CENTER, galley_elide(ui, &name, sans(13.5, 580), t.text, (right - x - 10.0).max(40.0))).right() + 12.0;
        if dirty && right - x > 14.0 {
            p.circle_filled(pos2(x + 3.0, cy), 3.5, t.warn);
            let mut end = x + 7.0;
            if right - x > mark {
                end = put(&p, pos2(x + 12.0, cy), Align2::LEFT_CENTER, galley(ui, "Not saved", sans(12.5, 500), t.muted)).right();
            }
            let r = Rect::from_min_max(pos2(x - 4.0, cy - 12.0), pos2(end + 4.0, cy + 12.0));
            ui.interact(r, ui.scope_id().with("not-saved"), Sense::hover()).on_hover_text(format!("{} saves it{}", crate::chrome::keys("S"), if own { "" } else { ", and builds the design with it" }));
        }
    }

    // ------------------------------------------------ the file
    let sk = widgets::tween(&ctx, Id::NULL.with("tour-side"), if tour && body.width() >= SIDE_W + EDITOR_W { 1.0 } else { 0.0 }, 0.28, widgets::ease);
    let side = Rect::from_min_size(pos2(body.right() - SIDE_W * sk, body.top()), vec2(SIDE_W, body.height()));
    let editor = body.with_max_x(side.left());
    if looked {
        if let (Some(e), Some(rs), Some(renderer), false) = (&look, app.rs.clone(), app.renderer.as_mut(), hidden) {
            let mut c = widgets::child(ui, body, ("look", &e.path));
            exports::look(&mut c, &t, ex, e, body, &rs, renderer, asks);
        }
        menu(app, ui, ex, &root, more, false);
        return Some((body, true));
    }
    let font = mono(12.5, 400);
    let row_h = ui.fonts_mut(|f| f.row_height(&font));
    let edit_id = Id::NULL.with(("code-edit", id)).with(&shown_path);
    // (An export the design has moved on from says so over it.)
    let editor = export.as_ref().map_or(editor, |e| editor.with_min_y(exports::changed(ui, &t, ex, e, editor, asks)));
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
    let wrong: Vec<(&side::Problem, &side::At)> = problems.iter().filter_map(|q| Some((q, q.at.as_ref().filter(|at| at.file == shown_path)?))).collect();
    if hidden {
        // (The tree is over all of it.)
    } else if let Some(c) = change.filter(|_| comparing) {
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
                    let ink = wrong.iter().filter(|w| w.1.line == i).map(|w| w.0.error).max().map_or(t.muted, |e| if e { t.bad } else { t.warn });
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
                if changed {
                    st.tip = None;
                }
                if !wrong.is_empty() {
                    let g = layouter(ui, &*shown, f32::INFINITY);
                    underline(ui, &t, &wrong, shown, (&g, out.rect.min), &out, editor, now, &mut st.tip);
                }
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

    // ------------------------------------------------ beside it in the tour: the model, problems, the outline
    if sk > 0.0 {
        let mut sui = widgets::child(ui, body, "code-side");
        sui.set_clip_rect(body.intersect(ui.clip_rect()));
        let p = sui.painter().clone();
        p.rect_filled(side, 0.0, t.bg);
        let of = side::Of { t, build: latest.as_deref(), wrong: &problems, building: doc.building().is_some(), kind, theme: colour, edges: app.editor.edges, path: &shown_path, main: (&doc.path, &doc.text), text: &doc.text, line: None };
        did = side::show(&mut st.side, &mut sui, side, &of, &mut app.editor.model, app.renderer.as_mut().zip(app.rs.as_ref()));
        p.vline(side.left() + 0.5, side.y_range(), Stroke::new(1.0, t.line));
    }
    match did {
        Some(side::Go(file, at, say)) => {
            let want = (file != doc.path).then_some(file);
            // (A place in its text is shown in its text.)
            st.edit = true;
            st.compare = false;
            st.open = want;
            st.turn(&root);
            st.jump = Some(at);
            st.tip = say.then_some(Tip { at, since: now, kept: true, card: None });
            if slim {
                st.files_open = None;
            }
            ui.ctx().request_repaint();
        }
        None => {}
    }
    let there = st.preview.as_ref().is_some_and(Preview::there) && !other_dirty;
    menu(app, ui, ex, &root, more, there);
    Some((body, false))
}

/// Where a folder is in `exports` ("": it is that itself).
fn exported(root: &Path, path: &Path) -> Option<String> {
    let within = path.strip_prefix(root.join("exports")).ok()?;
    Some(within.components().map(|c| c.as_os_str().to_string_lossy()).collect::<Vec<_>>().join("/"))
}

/// Open the menu of a file or a folder, where one was asked for: `(what, whether it is a folder,
/// where, whether that is its right end)`. `large`: the open file can be seen large.
fn menu(app: &mut App, ui: &Ui, ex: &ExportsState, root: &Path, more: Option<(PathBuf, bool, egui::Pos2, bool)>, large: bool) {
    let Some((path, dir, at, right)) = more else { return };
    let mut items = vec![];
    let mut acts = vec![];
    let mut add = |item: MenuItem, act: Act| {
        items.push(item);
        acts.push(act);
    };
    let entry = ex.entry(&path);
    if let Some(under) = exported(root, &path).filter(|_| dir || entry.is_some()) {
        let files: Vec<String> = entry.map_or_else(|| ex.under(&under).map(|e| e.rec.file.clone()).collect(), |e| vec![e.rec.file.clone()]);
        let stale: Vec<String> = ex.stale(if dir { &under } else { "" }).into_iter().filter(|k| entry.is_none_or(|e| e.rec.key == *k)).collect();
        if large && right {
            add(MenuItem::new(icons::MAXIMIZE_2, "View large"), Act::Large);
        }
        if !dir {
            add(MenuItem::new(icons::EXTERNAL_LINK, "Open in its app"), Act::Do(Do::Open(path.clone())));
        }
        if ex.plugged() && !files.is_empty() {
            add(MenuItem::new(icons::USB, "Copy to USB"), Act::Do(Do::Usb(files.clone())));
        }
        if !stale.is_empty() {
            let label = if dir { format!("Export {} again", stale.len()) } else { "Export again".into() };
            add(MenuItem::new(icons::ROTATE_CW, label), Act::Do(Do::Again(stale)));
        }
        // (A folder of its own is what one kind of them is in.)
        use exports::record::Kind;
        let kind = Kind::ALL.into_iter().find(|k| k.title() == under);
        if dir && !files.is_empty() && (under.is_empty() || kind.is_some_and(|k| k != Kind::Zip)) {
            add(MenuItem::new(icons::ARCHIVE, "ZIP to send"), Act::Do(Do::Zip(kind)));
        }
        add(MenuItem::new(icons::FOLDER, "Show in folder"), Act::Do(if dir { Do::Open(path.clone()) } else { Do::Folder(path.clone()) }));
        add(MenuItem::Sep, Act::None);
        add(MenuItem::new(icons::TRASH2, "Move to trash").danger().disabled(cfg!(windows)), Act::Do(Do::Trash(path)));
    } else {
        if large && right {
            add(MenuItem::new(icons::MAXIMIZE_2, "View large"), Act::Large);
        }
        // (A design's own app is this one.)
        if !dir && path.extension().is_none_or(|e| e != "weave") {
            add(MenuItem::new(icons::EXTERNAL_LINK, "Open in its app"), Act::Do(Do::Open(path.clone())));
        }
        add(MenuItem::new(icons::FOLDER, "Show in folder"), Act::Do(if dir { Do::Open(path) } else { Do::Folder(path) }));
    }
    app.editor.explorer.acts = acts;
    app.open_custom_menu(ui.ctx(), MENU, items, at, right);
}

/// The line at the foot of the tree: how much is out of date, and to export it again.
fn again(ui: &mut Ui, t: &Theme, r: Rect, ex: &ExportsState, old: usize, asks: &mut Vec<Do>) {
    widgets::hline(ui.painter(), r.left(), r.right(), r.top() + 0.5, t.line);
    let end = put(ui.painter(), pos2(r.left() + 16.0, r.center().y), Align2::LEFT_CENTER, galley(ui, format!("{old} out of date"), sans(12.8, 500), t.text2)).right();
    let stale = ex.stale("");
    if stale.is_empty() {
        return;
    }
    fn pill(p: widgets::Pill) -> widgets::Pill {
        p.icon(icons::ROTATE_CW).icon_size(13.0).pad(11.0).height(28.0)
    }
    let b = if end + 8.0 + pill(widgets::Pill::new("Export again")).width(ui) < r.right() - 10.0 {
        ex.again(ui, "Export again", &stale, pill, pos2(r.right() - 10.0, r.center().y), Align2::RIGHT_CENTER)
    } else if ex.is_making(&stale) {
        widgets::spinner(ui, pos2(r.right() - 24.0, r.center().y), 14.0, t.text2);
        return;
    } else {
        // (No room for its words.)
        widgets::IconBtn::new(icons::ROTATE_CW).size(28.0).icon_size(14.0).show(ui, pos2(r.right() - 24.0, r.center().y), "files-again").on_hover_text("Export again")
    };
    let b = if stale.len() < old { b.on_hover_text(format!("Exports {} of them. Open the others to make them again", stale.len())) } else { b };
    if b.clicked() {
        asks.push(Do::Again(stale));
    }
}

/// How high the name of the part under the tree is, and a line of it.
const PART: (f32, f32) = (36.0, 25.0);

/// What is known of the open file, at the foot of `r`: of a `.weave` file its build, what to put right
/// and what it holds; of another its kind, how large it is and what it says of itself. Where it
/// starts, and a place in a file that was asked for.
fn known(ui: &mut Ui, side: &mut side::SideState, folded: &mut bool, r: Rect, of: &side::Of, ex: &ExportsState) -> (f32, Option<side::Go>) {
    let t = &of.t;
    let ploceus = of.path.extension().is_some_and(|e| e == "weave");
    let id = ui.scope_id().with(("known", ploceus));
    let tall = ui.ctx().data(|d| d.get_temp::<f32>(id)).unwrap_or(160.0);
    // (The tree keeps what it needs, or the larger part.)
    let tree = ui.ctx().data(|d| d.get_temp::<f32>(ui.scope_id().with("tree"))).unwrap_or(0.0);
    let most = (r.height() - tree).max(r.height() * 0.42) - PART.0;
    let open = widgets::tween(ui.ctx(), id.with("open"), if *folded { 0.0 } else { 1.0 }, 0.22, widgets::ease);
    let top = (r.bottom() - PART.0 - tall.min(most) * open).round();
    let head = Rect::from_min_max(pos2(r.left(), top), pos2(r.right(), top + PART.0));
    widgets::hline(ui.painter(), r.left(), r.right(), top + 0.5, t.line);
    let resp = ui.interact(head, id.with("head"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    let title = if ploceus { "Outline" } else { "Details" };
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, title));
    let lit = widgets::hover_css(ui, &resp);
    put(ui.painter(), pos2(r.left() + 16.0, head.center().y), Align2::LEFT_CENTER, widgets::caps(ui, title, t));
    icons::paint_rotated(ui.painter(), icons::CHEVRON_RIGHT, pos2(r.right() - 18.0, head.center().y), 14.0, widgets::lerp_color(t.muted, t.text, lit), open * std::f32::consts::FRAC_PI_2);
    if resp.clicked() {
        *folded = !*folded;
        ui.ctx().request_repaint();
    }
    let mut did = None;
    if open > 0.0 {
        let body = r.with_min_y(head.bottom());
        let mut c = widgets::child(ui, body, ("known", ploceus));
        c.set_clip_rect(body.intersect(ui.clip_rect()));
        c.style_mut().spacing.item_spacing = egui::Vec2::ZERO;
        c.style_mut().spacing.scroll.bar_outer_margin = 3.0;
        c.multiply_opacity(open);
        let got = egui::ScrollArea::vertical().id_salt(("known", of.path)).auto_shrink([false, false]).show(&mut c, |ui| {
            let from = ui.cursor().top();
            if ploceus {
                did = side::list(side, ui, of, false);
            } else {
                let lines = ex.entry(of.path).map_or_else(|| about(of.path), exports::about);
                for (k, v) in &lines {
                    let (l, resp) = ui.allocate_exact_size(vec2(ui.available_width(), PART.1), Sense::hover());
                    let end = put(ui.painter(), pos2(l.left() + 16.0, l.center().y), Align2::LEFT_CENTER, galley(ui, k.as_str(), sans(12.5, 460), t.muted)).right();
                    let g = galley_elide(ui, v, sans(12.5, 520), t.text, l.right() - 16.0 - end - 14.0);
                    let cut = g.elided;
                    put(ui.painter(), pos2(l.right() - 16.0, l.center().y), Align2::RIGHT_CENTER, g);
                    if cut {
                        resp.on_hover_text(v);
                    }
                }
                ui.add_space(10.0);
            }
            ui.min_rect().bottom() - from
        });
        if (got.inner - tall).abs() > 0.5 {
            ui.ctx().data_mut(|d| d.insert_temp(id, got.inner));
            ui.ctx().request_repaint();
        }
    }
    (top, did)
}

/// What there is to say of a file that is no export.
fn about(path: &Path) -> Vec<(String, String)> {
    let kind = path.extension().map_or("File".into(), |e| match e.to_string_lossy().to_lowercase().as_str() {
        "md" | "markdown" => "Markdown".to_string(),
        "txt" => "Text".into(),
        e => e.to_uppercase(),
    });
    let mut out = vec![("Type".to_string(), kind)];
    if let Some((when, size)) = stamp(path) {
        out.push(("File size".into(), crate::files::size_label(size)));
        let when = when.duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
        out.push(("Changed".into(), exports::capital(&crate::history::said(when))));
    }
    out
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

/// Under what is wrong in the text, a wave in its colour (over a warning, an error's). The pointer
/// resting on one has it said there, for as long as it is on that or on what is said; one that was
/// gone to is said until something else is done. `drawn`: the text as it is laid out, and where.
#[allow(clippy::too_many_arguments)]
fn underline(ui: &Ui, t: &Theme, wrong: &[(&side::Problem, &side::At)], text: &str, drawn: (&egui::Galley, egui::Pos2), out: &egui::Response, seen: Rect, now: f64, tip: &mut Option<Tip>) {
    let row = |x: usize| drawn.0.pos_from_cursor(egui::text::CCursor::new(text[..x].chars().count())).translate(drawn.1.to_vec2());
    let mut marks: Vec<_> = wrong
        .iter()
        .map(|(q, at)| {
            let on = side::underlined(text, at.from, at.to);
            (row(on.start).union(row(on.end)), on, *q, at.from)
        })
        .collect();
    marks.sort_by_key(|m| m.2.error);
    let clip = ui.clip_rect();
    for (r, _, q, _) in marks.iter().filter(|m| clip.intersects(m.0)) {
        let y = r.bottom() - 0.5;
        let n = ((r.width().max(6.0)) / 2.0).ceil() as usize;
        let wave = (0..=n).map(|i| pos2(r.left() + i as f32 * 2.0, y + if i % 2 == 0 { 1.1 } else { -1.1 })).collect();
        ui.painter().add(egui::Shape::line(wave, Stroke::new(1.2, if q.error { t.bad } else { t.warn })));
    }

    let (pointer, pressed, gone) = ui.input(|i| (i.pointer.hover_pos(), i.pointer.any_pressed(), i.key_pressed(egui::Key::Escape)));
    let on_card = tip.as_ref().and_then(|s| s.card).zip(pointer).is_some_and(|(c, p)| c.contains(p));
    let under = pointer.filter(|p| out.contains_pointer() && !on_card && seen.contains(*p)).and_then(|p| marks.iter().rev().find(|m| m.0.expand2(vec2(1.0, 2.0)).contains(p))).map(|m| m.3);
    if gone || pressed && !on_card {
        // (Not again until the pointer was somewhere else.)
        *tip = tip.take().filter(|s| under == Some(s.at) && !gone).map(|s| Tip { since: f64::INFINITY, kept: false, card: None, ..s });
    }
    match (under, &*tip) {
        (Some(at), Some(s)) if s.at == at => {}
        (Some(at), _) => *tip = Some(Tip { at, since: now, kept: false, card: None }),
        // (On its way to what is said it may be between the two.)
        (None, Some(s)) if !s.kept && !on_card => {
            let near = s.card.zip(pointer).is_some_and(|(c, p)| c.expand2(vec2(0.0, 8.0)).contains(p));
            if !near {
                *tip = None;
            }
        }
        _ => {}
    }
    let Some(s) = tip else { return };
    const REST: f64 = 0.3;
    if !s.kept && s.card.is_none() && now - s.since < REST {
        if s.since.is_finite() {
            ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64((REST - (now - s.since)).max(0.01)));
        }
        return;
    }
    // (With all that is wrong there.)
    let Some(at) = marks.iter().rev().find(|m| m.3 == s.at).map(|m| (m.0, m.1.clone())) else {
        *tip = None;
        return;
    };
    s.card = (seen.contains(at.0.center()) || seen.contains(at.0.left_center())).then(|| {
        let of: Vec<_> = marks.iter().rev().filter(|m| m.1.start < at.1.end && at.1.start < m.1.end || m.1 == at.1).map(|m| m.2).collect();
        side::card(ui, t, &of, at.0, seen)
    });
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

/// What was pressed in the tree.
enum Hit {
    File(PathBuf),
    /// The menu of a file, or of a folder, there.
    Menu(PathBuf, bool, egui::Pos2),
    /// Put it away.
    Away,
}

/// What the tree is of.
struct Of<'a> {
    root: &'a Path,
    shown: &'a Path,
    outside: &'a [&'a (String, PathBuf)],
    unsaved: &'a [changes::Change],
    slim: bool,
}

/// The rows on screen: an entry is shown when every folder above it is open.
fn rows<'a>(all: &'a [Entry], open: &HashSet<PathBuf>) -> Vec<&'a Entry> {
    let mut out: Vec<&Entry> = vec![];
    let mut below: Option<usize> = None;
    for e in all {
        if below.is_some_and(|d| e.depth > d) {
            continue;
        }
        below = (e.dir && !open.contains(&e.path)).then_some(e.depth);
        out.push(e);
    }
    out
}

/// The design's folder as a tree (folders open and close), then any files the design reads from
/// outside it. A file says at its right how large it is, what in it is not saved, or that the design
/// has moved on from it; a folder how many files are in it.
fn tree_ui(ui: &mut Ui, t: &Theme, rect: Rect, doc_id: u32, st: &mut ExplorerState, ex: &ExportsState, of: Of) -> Option<Hit> {
    let tree = st.tree.as_ref()?;
    let Of { root, shown, outside, unsaved, slim } = of;
    let head = rect.with_max_y(rect.top() + HEAD);
    let body = rect.with_min_y(head.bottom());
    let mut c = widgets::child(ui, body, ("code-tree", doc_id));
    c.set_clip_rect(body.intersect(ui.clip_rect()));
    c.style_mut().spacing.scroll.bar_outer_margin = 3.0;
    let rows = rows(&tree.entries, &st.expanded);
    let head_h = 36.0;
    let extra = if outside.is_empty() { 0.0 } else { head_h + 6.0 + outside.len() as f32 * ROW };
    let total = rows.len().max(1) as f32 * ROW + extra + 8.0;
    if ui.ctx().data_mut(|d| std::mem::replace(d.get_temp_mut_or_default::<f32>(ui.scope_id().with("tree")), HEAD + total)) != HEAD + total {
        ui.ctx().request_repaint();
    }
    let mut hit = None;
    let mut toggle = None;
    let mut seen = false;
    let nowhere = crate::saving::nowhere(root);
    let folder = if nowhere { "NOT SAVED YET".into() } else { root.file_name().map(|f| f.to_string_lossy().to_uppercase()).unwrap_or_else(|| "PROJECT".into()) };
    let caps = |ui: &Ui, at: egui::Pos2, s: &str, room: f32| {
        let g = widgets::caps(ui, s, t);
        let g = if g.size().x > room { galley_elide(ui, s, sans(11.5, 600), t.muted, room) } else { g };
        put(ui.painter(), at, Align2::LEFT_CENTER, g);
    };
    // Its name and what puts it away stay where they are, level with the open file's.
    let cy = head.center().y;
    let name = head.with_max_x(head.right() - 42.0);
    caps(ui, pos2(head.left() + 16.0, cy), &folder, name.width() - 16.0);
    let _ = ui.interact(name, ui.scope_id().with("root"), Sense::hover()).on_hover_text(if nowhere { "Save picks where it goes".into() } else { root.display().to_string() });
    if widgets::IconBtn::new(icons::PANEL_LEFT).size(30.0).icon_size(15.0).show(ui, pos2(head.right() - 23.0, cy), "files-away").on_hover_text(if slim { "Back to the file" } else { "Hide the files" }).clicked() {
        hit = Some(Hit::Away);
    }
    egui::ScrollArea::vertical().id_salt(("code-tree-scroll", doc_id)).auto_shrink([false, false]).show_viewport(&mut c, |ui, _vp| {
        let w = ui.available_width();
        let (area, _) = ui.allocate_exact_size(vec2(w, total), Sense::hover());
        let p = ui.painter().clone();
        let inner = area.shrink2(vec2(8.0, 0.0));
        let mut y = inner.top();
        if rows.is_empty() {
            widgets::text(ui, &p, pos2(inner.left() + 10.0, y + ROW / 2.0), Align2::LEFT_CENTER, "No files", sans(12.5, 400), t.muted);
        }
        let mut row = |ui: &mut Ui, y: f32, path: &Path, name: &str, depth: usize, dir: Option<bool>, size: u64| {
            let r = Rect::from_min_size(pos2(inner.left(), y), vec2(inner.width(), ROW));
            if st.reveal.as_deref() == Some(path) {
                seen = true;
                ui.scroll_to_rect_animation(r.expand2(vec2(0.0, ROW)), None, egui::style::ScrollAnimation::none());
            }
            if !ui.is_rect_visible(r) {
                return;
            }
            let rid = ui.scope_id().with(("entry", path));
            let resp = ui.interact(r, rid, Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
            resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, path == shown, name));
            let sel = dir.is_none() && path == shown;
            let over = ui.rect_contains_pointer(r);
            let target = if sel { t.bg3 } else if over { t.bg2 } else { Color32::TRANSPARENT };
            let fill = crate::files::motion::color(ui.ctx(), rid.with("bg"), target, 0.15, crate::files::motion::CSS_EASE);
            if fill.a() > 0 {
                p.rect_filled(r, widgets::cr(9.0), fill);
            }
            let x = r.left() + 6.0 + depth as f32 * 13.0;
            let cy = r.center().y;
            let fg = if sel { t.text } else { t.text2 };
            if let Some(open) = dir {
                icons::paint(&p, if open { icons::CHEVRON_DOWN } else { icons::CHEVRON_RIGHT }, pos2(x + 6.0, cy), 12.0, t.muted);
                icons::paint(&p, if open { icons::FOLDER_OPEN } else { icons::FOLDER }, pos2(x + 21.0, cy), 13.5, t.muted);
            } else {
                icons::paint(&p, crate::files::entry_icon(name, false), pos2(x + 21.0, cy), 13.5, fg);
            }
            let end = pos2(r.right() - 9.0, cy);
            let mut right = end.x;
            let mut tip = path.display().to_string();
            match dir {
                // What can be done with all that is in it.
                Some(_) if over && !ui.input(|i| i.pointer.any_down() && !i.pointer.primary_down()) => {
                    let at = pos2(r.right() - 14.0, cy);
                    if widgets::IconBtn::new(icons::ELLIPSIS).ghost().size(24.0).icon_size(15.0).show(ui, at, ("row-more", path)).on_hover_text("More").clicked() {
                        hit = Some(Hit::Menu(path.to_path_buf(), true, at + vec2(-10.0, 15.0)));
                    }
                    right = at.x - 14.0;
                }
                // (Of a folder, how many are in it.)
                Some(open) => {
                    right = chip(ui, pos2(right, cy), &size.to_string(), t.text2, t.bg3).left() - 6.0;
                    // (Open, each of them says so itself.)
                    if !open && unsaved.iter().any(|c| c.path.starts_with(path)) {
                        p.circle_filled(pos2(right - 5.5, cy), 3.5, t.warn);
                        right -= 17.0;
                    }
                }
                None => {
                    if let Some(c) = unsaved.iter().find(|c| c.path == path) {
                        p.circle_filled(pos2(right - 3.5, cy), 3.5, t.warn);
                        right = changes::tally(ui, t, pos2(right - 14.0, cy), c) - 2.0;
                        tip = format!("{tip}\nNot saved");
                    } else if ex.entry(path).is_some_and(|e| ex.is_old(e)) {
                        right = chip(ui, end, "Out of date", t.warn, t.warn_bg).left() - 6.0;
                    } else {
                        right = put(&p, end, Align2::RIGHT_CENTER, galley(ui, crate::files::size_label(size), sans(11.0, 400), t.muted)).left() - 6.0;
                    }
                }
            }
            let g = galley_elide(ui, name, sans(13.0, if sel { 540 } else { 460 }), fg, (right - (x + 34.0)).max(10.0));
            put(&p, pos2(x + 34.0, cy), Align2::LEFT_CENTER, g);
            let resp = resp.on_hover_text(tip);
            if resp.secondary_clicked() {
                hit = Some(Hit::Menu(path.to_path_buf(), dir.is_some(), resp.interact_pointer_pos().unwrap_or(end)));
            } else if resp.clicked() {
                match dir {
                    Some(_) => toggle = Some(path.to_path_buf()),
                    None => hit = Some(Hit::File(path.to_path_buf())),
                }
            }
        };
        for e in &rows {
            let dir = e.dir.then(|| st.expanded.contains(&e.path));
            row(ui, y, &e.path, &e.name, e.depth, dir, if e.dir { held(&tree.entries, e) as u64 } else { e.size });
            y += ROW;
        }
        if !outside.is_empty() {
            y += 6.0;
            caps(ui, pos2(inner.left() + 8.0, y + head_h / 2.0), "OUTSIDE THE FOLDER", inner.width() - 16.0);
            y += head_h;
            for (name, path) in outside {
                let size = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
                row(ui, y, path, name, 0, None, size);
                y += ROW;
            }
        }
    });
    if seen {
        st.reveal = None;
    }
    if let Some(d) = toggle
        && !st.expanded.remove(&d)
    {
        st.expanded.insert(d);
    }
    hit
}

/// How many files are in a folder of the list, and in those in it.
fn held(all: &[Entry], folder: &Entry) -> usize {
    let from = all.iter().position(|e| std::ptr::eq(e, folder)).map_or(all.len(), |i| i + 1);
    all[from..].iter().take_while(|e| e.depth > folder.depth).filter(|e| !e.dir).count()
}

/// A few words at the right of a row, on a ground of their own. Their place.
fn chip(ui: &Ui, at: egui::Pos2, words: &str, ink: Color32, ground: Color32) -> Rect {
    let g = galley(ui, words, sans(11.0, 580), ink);
    let r = Align2::RIGHT_CENTER.anchor_size(at + vec2(3.0, 0.0), vec2((g.size().x + 14.0).max(19.0), 19.0));
    ui.painter().rect_filled(r, widgets::cr(9.5), ground);
    put(ui.painter(), r.center(), Align2::CENTER_CENTER, g);
    r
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
        let mut st = ExplorerState::default();
        let show = |st: &mut ExplorerState, path: Option<&PathBuf>| {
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

    #[test]
    fn the_folder_is_listed_as_it_is_open() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::create_dir_all(root.join("exports/Sheet cut")).unwrap();
        for f in ["design.weave", "exports/exports.json", "exports/Sheet cut/leg.dxf", ".hidden"] {
            std::fs::write(root.join(f), "a").unwrap();
        }
        let all = list(root);
        let named = |open: &[&str]| rows(&all, &open.iter().map(|o| root.join(o)).collect()).iter().map(|e| e.name.clone()).collect::<Vec<_>>();
        // (What the app keeps for itself is not there.)
        assert_eq!(named(&[]), ["exports", "design.weave"]);
        assert_eq!(named(&["exports"]), ["exports", "Sheet cut", "design.weave"]);
        assert_eq!(named(&["exports", "exports/Sheet cut"]), ["exports", "Sheet cut", "leg.dxf", "design.weave"]);
        // (A folder's count is of all that is in it.)
        assert_eq!(all.iter().filter(|e| e.dir).map(|e| (e.name.as_str(), held(&all, e))).collect::<Vec<_>>(), [("exports", 1), ("Sheet cut", 1)]);
        // One that is open in a folder that is closed is not.
        assert_eq!(named(&["exports/Sheet cut"]), ["exports", "design.weave"]);
        assert_eq!((exported(root, &root.join("exports")), exported(root, &root.join("refs"))), (Some(String::new()), None));
        assert_eq!(exported(root, &root.join("exports/Sheet cut")).as_deref(), Some("Sheet cut"));
    }
}
