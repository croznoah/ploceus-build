//! What is saved, and what is not yet. A new design opens at once and is saved nowhere: it is kept
//! in a folder of Ploceus's own until Save asks where it goes. What is done to a design that has a
//! place stays out of its file until Save. A tab with something unsaved has a dot, and asks before
//! it closes, as the window does.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, OnceLock};

use egui::{Align2, Context, Id, Key, LayerId, Modifiers, Order, Rect, Sense, ViewportCommand, pos2, vec2};

use crate::app::{App, Nav};
use crate::theme::sans;
use crate::widgets::{self, Pill, theme};

// ---------------------------------------------------------------- designs saved nowhere

/// Where designs are until they are saved somewhere.
fn place() -> PathBuf {
    if cfg!(test) {
        return std::env::temp_dir().join(format!("ploceus-unsaved-{}", std::process::id()));
    }
    crate::browser_setup::data().join("unsaved")
}

/// The folders this Ploceus has in there, each held by a lock beside it: another one that is open,
/// or opened after this one broke off, can tell whose they are.
fn held() -> MutexGuard<'static, HashMap<PathBuf, std::fs::File>> {
    static HELD: OnceLock<Mutex<HashMap<PathBuf, std::fs::File>>> = OnceLock::new();
    HELD.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner())
}

fn lock_of(folder: &Path) -> PathBuf {
    folder.with_extension("lock")
}

/// Hold `folder`, unless another Ploceus does.
fn hold(folder: &Path) -> bool {
    let Ok(f) = std::fs::File::create(lock_of(folder)) else { return false };
    let ours = f.try_lock().is_ok();
    if ours {
        held().insert(folder.to_path_buf(), f);
    }
    ours
}

/// A new folder for a design that is not saved yet, `<date>-<id>` in local time.
pub fn new_folder() -> PathBuf {
    let t = crate::agent::Local::at(crate::agent::unix_now());
    let folder = place().join(format!("{:04}-{:02}-{:02}-{}", t.year, t.month, t.day, &crate::agent::uuid()[..6]));
    let _ = std::fs::create_dir_all(place());
    hold(&folder);
    let _ = std::fs::create_dir_all(&folder);
    folder
}

/// The folder among those that `path` is in. (An imported design is in one of its own name in it.)
fn root(path: &Path) -> Option<PathBuf> {
    let place = place();
    let real = std::fs::canonicalize(&place).unwrap_or_else(|_| place.clone());
    let rest = path.strip_prefix(&real).or_else(|_| path.strip_prefix(&place)).ok()?;
    rest.components().next().map(|c| place.join(c))
}

/// Whether `path` is of a design that is saved nowhere yet.
pub fn nowhere(path: &Path) -> bool {
    root(path).is_some()
}

/// A design that is saved nowhere goes for good (or has been copied to where it is saved).
fn clear(path: &Path) {
    let Some(root) = root(path) else { return };
    let _ = std::fs::remove_dir_all(&root);
    let _ = std::fs::remove_file(lock_of(&root));
    held().remove(&root);
}

/// The designs a Ploceus that broke off left there. (Those nothing was done to go.)
pub fn left() -> Vec<PathBuf> {
    let mut out = vec![];
    for root in std::fs::read_dir(place()).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.is_dir()) {
        if held().contains_key(&root) || !hold(&root) {
            continue;
        }
        let inside = std::fs::read_dir(&root).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.is_dir());
        let file = std::iter::once(root.clone()).chain(inside).find_map(|f| crate::home::designs_in(&f).into_iter().next());
        match file {
            Some(f) if !std::fs::read_to_string(&f).is_ok_and(|t| is_blank(&t)) || crate::app::chats_path(&f).exists() => out.push(f),
            // (Files and no design: someone's work all the same.)
            None if std::fs::read_dir(&root).is_ok_and(|d| d.flatten().any(|e| !e.file_name().to_string_lossy().starts_with('.'))) => {}
            _ => clear(&root),
        }
    }
    out.sort();
    out
}

/// What a new design is called.
const NEW: &str = "Untitled";

/// All that is in a new design.
pub fn blank(title: &str) -> String {
    format!("design {} \"{title}\"\n", ploceus_eval::incoming::design_name(title))
}

fn is_new_title(title: &str) -> bool {
    title.strip_prefix(NEW).is_some_and(|n| n.trim().chars().all(|c| c.is_ascii_digit()))
}

fn is_blank(text: &str) -> bool {
    text.split('"').nth(1).is_some_and(|t| is_new_title(t) && text == blank(t))
}

/// Whether there is nothing in a design but its name.
pub fn is_empty(text: &str) -> bool {
    text.lines().all(|l| l.trim().is_empty() || l.starts_with("design "))
}

/// What a design that is saved nowhere began with, from what it has when it is opened: itself where
/// that is a new design's, else nothing (it was imported, or worked on before).
pub fn began(text: &str) -> String {
    if is_blank(text) { text.to_string() } else { String::new() }
}

fn copy(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for e in std::fs::read_dir(from)? {
        let e = e?;
        let there = to.join(e.file_name());
        if e.file_type()?.is_dir() { copy(&e.path(), &there)? } else { std::fs::copy(e.path(), there).map(|_| ())? }
    }
    Ok(())
}

/// A folder named by what was typed or picked: a design is saved as one, whatever its name ends in.
fn folder_for(picked: &Path) -> PathBuf {
    if picked.extension().is_some_and(|e| e == "weave") { picked.with_extension("") } else { picked.to_path_buf() }
}

/// Copy the design in `from` to a new folder `to`. Nothing that is there is written over.
fn put_in(from: &Path, to: &Path) -> Result<(), String> {
    let short = crate::home::short_path(to);
    if to.is_file() || std::fs::read_dir(to).is_ok_and(|mut d| d.next().is_some()) {
        return Err(format!("There is something at {short} already: pick another name."));
    }
    let new = !to.exists();
    copy(from, to).map_err(|e| {
        // (Half of it is no use to anyone.)
        if new {
            let _ = std::fs::remove_dir_all(to);
        }
        format!("Couldn't save to {short}: {e}")
    })
}

// ---------------------------------------------------------------- saving

/// Tabs that are to close, or the whole window, once it is said what comes of their edits.
pub struct Closing {
    /// The designs still to ask about: the first is.
    ids: Vec<u32>,
    quit: bool,
    opened: f64,
    /// Where it goes is being picked.
    picking: bool,
}

/// The window may close now.
#[derive(Default)]
pub struct Leaving(pub bool);

impl App {
    fn path_of(&self, id: u32) -> Option<&Path> {
        self.docs.get(&id).map(|d| d.path.as_path())
    }

    /// Whether design `id` is saved nowhere yet.
    pub fn is_nowhere(&self, id: u32) -> bool {
        self.docs.get(&id).is_some_and(|d| d.nowhere)
    }

    /// Whether anything of design `id` is not saved.
    pub fn unsaved(&self, id: u32) -> bool {
        self.docs.get(&id).is_some_and(|d| d.unsaved() || d.nowhere && self.editor.chat.has_chats(id) || self.editor.explorer.holds(d.path.parent()))
    }

    /// A new design: a tab of its own at once, with nothing in it.
    pub fn new_design(&mut self, ctx: &Context) {
        let taken = |t: &str| self.projects.iter().any(|p| p.title == t);
        let title = (1..).map(|n| if n == 1 { NEW.to_string() } else { format!("{NEW} {n}") }).find(|t| !taken(t)).unwrap_or_default();
        let file = new_folder().join(crate::home::ENTRY);
        if let Err(e) = std::fs::write(&file, blank(&title)) {
            clear(&file);
            return self.notify(format!("Couldn't start a design: {e}"));
        }
        if self.take_new(ctx, &file).is_some() {
            // (It begins in its chat.)
            self.editor.side_open = true;
        }
    }

    /// Open a design that was just made, in a folder of Ploceus's own.
    pub fn take_new(&mut self, ctx: &Context, file: &Path) -> Option<u32> {
        if let Some(folder) = file.parent()
            && let Err(e) = crate::vcs::init(folder, Some("Start the design"))
        {
            self.notify(format!("Couldn't start the design's history: {e}"));
        }
        match self.open_file(file, false) {
            Ok(id) => {
                self.navigate(ctx, Nav::Open(id));
                Some(id)
            }
            Err(e) => {
                self.notify(e);
                None
            }
        }
    }

    /// Save design `id`. One that has no place yet asks for it. Whether it is saved now.
    pub fn save_design(&mut self, id: u32) -> bool {
        // (A file of its folder that is open in Files goes with it.)
        let folder = self.path_of(id).and_then(Path::parent).map(Path::to_path_buf);
        if let Some(folder) = &folder
            && let Err(e) = self.editor.explorer.save_others(folder)
        {
            self.notify(e);
            return false;
        }
        let Some(doc) = self.docs.get_mut(&id) else { return false };
        if doc.nowhere {
            if self.editor.chat.working_on(id) {
                self.notify("Ploceus is still working on this design. Save it when that is done, or stop it first.".into());
                return false;
            }
            let title = self.projects.iter().find(|p| p.id == id).map(|p| p.title.clone()).unwrap_or_default();
            crate::home::pick_place(id, &title);
            return false;
        }
        let name = doc.file_name();
        match doc.save() {
            Ok(()) => {
                self.saved_at = Some((id, std::time::Instant::now()));
                crate::history::keep_version(self, id);
                true
            }
            Err(e) => {
                self.notify(format!("Couldn't save {name}: {e}"));
                false
            }
        }
    }

    /// Where design `id` goes was picked: it is saved there, and is there from now on.
    pub fn save_as(&mut self, id: u32, picked: &Path, now: f64) {
        let folder = folder_for(picked);
        if let Err(e) = self.settle_in(id, &folder, now) {
            self.notify(e);
            self.closing = None;
        }
    }

    fn settle_in(&mut self, id: u32, folder: &Path, now: f64) -> Result<(), String> {
        let Some(doc) = self.docs.get_mut(&id).filter(|d| d.nowhere) else { return Ok(()) };
        let was = doc.path.clone();
        let from = was.parent().unwrap_or(Path::new("."));
        // It is called what its folder is.
        let title = folder.file_name().map(|s| s.to_string_lossy().trim().replace('"', "'")).unwrap_or_default();
        let old = self.projects.iter().find(|p| p.id == id).map(|p| p.title.clone()).unwrap_or_default();
        let named = !title.is_empty() && title != old;
        doc.write().map_err(|e| format!("Couldn't save {}: {e}", doc.file_name()))?;
        put_in(from, folder)?;
        let from = from.to_path_buf();
        // (By its real path, which another that opens it goes by.)
        let folder = std::fs::canonicalize(folder).unwrap_or_else(|_| folder.to_path_buf());
        let path = folder.join(was.file_name().unwrap_or(crate::home::ENTRY.as_ref()));
        doc.moved(path.clone(), now);
        if named {
            // (One that never had a name has one in the code, too.)
            if is_new_title(&old) && doc.text.starts_with(&blank(&old)) {
                doc.text.replace_range(..blank(&old).len(), &blank(&title));
                doc.edited(now - 1.0);
            } else {
                let _ = doc.set_description(&title, now - 1.0);
            }
        }
        let wrote = doc.save();
        if let Some(p) = self.projects.iter_mut().find(|p| p.id == id) {
            p.file = Some(path.clone());
            if named {
                p.title = title;
            }
        }
        // (An agent that waits for a message does so in the old folder.)
        self.editor.chat.leave(id, now);
        self.editor.chat.mark_dirty(id);
        self.editor.explorer.close_others(&from);
        clear(&was);
        crate::home::remember(self, &path);
        crate::history::bump();
        wrote.map_err(|e| format!("Couldn't save {}: {e}", crate::home::short_path(&path)))?;
        self.saved_at = Some((id, std::time::Instant::now()));
        crate::history::keep_version(self, id);
        self.notify(format!("Saved to {}.", crate::home::short_path(&folder)));
        Ok(())
    }

    // ------------------------------------------------------------ closing

    /// Close the tab of design `id`, which asks first where something is not saved.
    pub fn close_design(&mut self, ctx: &Context, id: u32) {
        if self.unsaved(id) {
            self.ask(ctx, vec![id], false);
        } else {
            self.close_now(ctx, id);
        }
    }

    fn ask(&mut self, ctx: &Context, ids: Vec<u32>, quit: bool) {
        self.menu = None;
        self.closing = Some(Closing { ids, quit, opened: ctx.input(|i| i.time), picking: false });
        ctx.request_repaint();
    }

    fn close_now(&mut self, ctx: &Context, id: u32) {
        if self.is_nowhere(id) {
            self.gone.push(id);
        }
        if self.tabs.contains(&id) {
            self.navigate(ctx, Nav::CloseTab(id));
        }
    }

    /// Its edits are not to be saved: the design is as it was saved last (or is no more).
    fn drop_edits(&mut self, ctx: &Context, id: u32) {
        let now = ctx.input(|i| i.time);
        self.editor.chat.leave(id, now);
        if let Some(folder) = self.path_of(id).and_then(Path::parent).map(Path::to_path_buf) {
            self.editor.explorer.close_others(&folder);
        }
        if let Some(d) = self.docs.get_mut(&id)
            && let Err(e) = d.back_to_saved(now)
        {
            let name = d.file_name();
            self.notify(format!("Couldn't put {name} back as it was saved: {e}"));
        }
        crate::history::bump();
    }

    /// Designs that were saved nowhere and are not to be: forgotten once their tab is closed.
    fn let_go(&mut self) {
        let (ready, wait): (Vec<u32>, Vec<u32>) = std::mem::take(&mut self.gone).into_iter().partition(|id| !self.tabs.contains(id));
        self.gone = wait;
        for id in ready {
            self.editor.chat.forget(id, None);
            if let Some(d) = self.docs.remove(&id) {
                clear(&d.path);
            }
            if let Some(i) = self.projects.iter().position(|p| p.id == id) {
                let p = self.projects.remove(i);
                self.forget_model(p.model);
            }
        }
    }

    /// The designs something of is not saved: those with a tab first, as the tabs are.
    pub fn all_unsaved(&self) -> Vec<u32> {
        let rest = self.projects.iter().map(|p| p.id).filter(|id| !self.tabs.contains(id) && !self.gone.contains(id));
        self.tabs.iter().copied().chain(rest).filter(|id| self.unsaved(*id)).collect()
    }

    /// The window is asked to close: not while something is unsaved.
    fn guard(&mut self, ctx: &Context) {
        if !ctx.input(|i| i.viewport().close_requested()) || self.leaving.0 {
            return;
        }
        let ids = self.all_unsaved();
        if ids.is_empty() {
            return;
        }
        ctx.send_viewport_cmd(ViewportCommand::CancelClose);
        if self.closing.as_ref().is_none_or(|c| !c.quit) {
            self.ask(ctx, ids, true);
        }
    }

    /// Ploceus closes: new designs nothing was done to leave nothing behind.
    pub fn leave_nothing(&mut self) {
        let empty: Vec<u32> = self.docs.keys().copied().filter(|id| self.is_nowhere(*id) && !self.unsaved(*id)).collect();
        for id in empty.into_iter().chain(std::mem::take(&mut self.gone)) {
            if let Some(d) = self.docs.get(&id) {
                clear(&d.path);
            }
        }
    }

    /// The question before a tab closes, and what comes of the answer.
    pub fn saving_ui(&mut self, ctx: &Context) {
        self.let_go();
        self.guard(ctx);
        let Some(mut c) = self.closing.take() else { return };
        // (What was asked about is saved now, or gone.)
        while let Some(&id) = c.ids.first() {
            if self.unsaved(id) {
                break;
            }
            c.ids.remove(0);
            c.picking = false;
            c.opened = ctx.input(|i| i.time);
            self.close_now(ctx, id);
        }
        let Some(&id) = c.ids.first() else {
            if c.quit {
                self.leaving.0 = true;
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }
            return;
        };
        // (Seen behind the question.)
        if self.tabs.contains(&id) && self.active.is_some() {
            self.active = Some(id);
        }
        let answer = self.question(ctx, &c, id);
        match answer {
            None => self.closing = Some(c),
            Some(Answer::Cancel) => {}
            Some(Answer::Drop) => {
                self.drop_edits(ctx, id);
                self.close_now(ctx, id);
                c.ids.remove(0);
                c.opened = ctx.input(|i| i.time);
                self.closing = Some(c);
                ctx.request_repaint();
            }
            Some(Answer::Save) => {
                let now = ctx.input(|i| i.time);
                // (Closed, it goes no further.)
                self.editor.chat.leave(id, now);
                let nowhere = self.is_nowhere(id);
                if self.save_design(id) || nowhere {
                    c.picking = nowhere;
                    self.closing = Some(c);
                }
                ctx.request_repaint();
            }
        }
    }

    /// The place was not picked after all.
    pub fn not_picked(&mut self) {
        self.closing.take_if(|c| c.picking);
    }

    fn question(&mut self, ctx: &Context, c: &Closing, id: u32) -> Option<Answer> {
        let t = theme(ctx);
        let title = self.projects.iter().find(|p| p.id == id).map(|p| p.title.clone()).unwrap_or_default();
        let mut says = String::from("This cannot be undone.");
        if self.editor.chat.working_on(id) {
            says.insert_str(0, "Ploceus is still working on it, and closing stops that. ");
        }
        match c.ids.len() {
            0 | 1 => {}
            2 => says += " One more design has changes too.",
            n => says += &format!(" {} more designs have changes too.", n - 1),
        }
        let screen = ctx.content_rect();
        egui::Area::new(Id::NULL.with("closing-backdrop")).order(Order::Foreground).fixed_pos(screen.min).show(ctx, |ui| {
            ui.allocate_exact_size(screen.size(), Sense::click());
            crate::backdrop::modal_backdrop(ui.painter(), screen, t.scrim);
        });
        let k = widgets::play(ctx, c.opened, 0.0, 0.26, widgets::ease);
        let w = 440f32.min(screen.width() * 0.94);
        let layer = LayerId::new(Order::Foreground, Id::NULL.with("closing"));
        ctx.move_to_top(layer);
        let mut answer = None;
        let mut card = Rect::NOTHING;
        egui::Area::new(Id::NULL.with("closing")).order(Order::Foreground).fixed_pos(screen.min).show(ctx, |ui| {
            ui.set_opacity(k);
            let mut job = egui::text::LayoutJob::single_section(says.clone(), egui::TextFormat { font_id: sans(14.0, 440), color: t.text2, line_height: Some(21.0), ..Default::default() });
            job.wrap.max_width = w - 48.0;
            let text = ui.fonts_mut(|f| f.layout_job(job));
            // (All of the name is there, over as many lines as it takes.)
            let mut job = egui::text::LayoutJob::single_section(format!("Save “{title}”?"), egui::TextFormat { font_id: sans(19.0, 680), color: t.text, line_height: Some(27.0), extra_letter_spacing: -0.38, ..Default::default() });
            job.wrap.max_width = w - 48.0;
            let head = ui.fonts_mut(|f| f.layout_job(job));
            let head_h = head.size().y;
            let h = 22.0 + head_h + 8.0 + text.size().y + 24.0 + 36.0 + 20.0;
            let rect = Rect::from_center_size(screen.center() + vec2(0.0, 8.0 * (1.0 - k)), vec2(w, h));
            card = rect;
            ui.allocate_rect(rect, Sense::click());
            let p = ui.painter().clone();
            widgets::card(&p, rect, 24.0, t.bg1, Some(t.line2), &t.shadow_lg());
            let (l, r) = (rect.left() + 24.0, rect.right() - 24.0);
            p.galley(pos2(l, rect.top() + 22.0), head, t.text);
            p.galley(pos2(l, rect.top() + 22.0 + head_h + 8.0), text, t.text2);
            let fy = rect.bottom() - 20.0 - 18.0;
            let pill = |s: &'static str| Pill::new(s).height(36.0).enabled(!c.picking);
            let save = pill("Save").primary().show_at(ui, pos2(r, fy), Align2::RIGHT_CENTER);
            let cancel = pill("Cancel").show_at(ui, pos2(save.rect.left() - 8.0, fy), Align2::RIGHT_CENTER);
            let drop = pill("Don’t save").danger().show_at(ui, pos2(l, fy), Align2::LEFT_CENTER);
            for (b, a) in [(save, Answer::Save), (cancel, Answer::Cancel), (drop, Answer::Drop)] {
                if b.clicked() {
                    answer = Some(a);
                }
            }
        });
        if c.picking {
            return None;
        }
        // (Not the click that asked for it.)
        let fresh = ctx.input(|i| i.time) - c.opened < 0.05;
        let outside = !fresh && ctx.input(|i| i.pointer.primary_clicked() && i.pointer.interact_pos().is_some_and(|p| !card.contains(p)));
        let key = |k| ctx.input_mut(|i| i.consume_key(Modifiers::NONE, k));
        if key(Key::Escape) || outside {
            answer = Some(Answer::Cancel);
        } else if key(Key::Enter) {
            answer = Some(Answer::Save);
        }
        answer
    }
}

#[derive(Clone, Copy)]
enum Answer {
    Save,
    Drop,
    Cancel,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wait(app: &App, id: u32) -> String {
        std::fs::read_to_string(&app.docs[&id].path).unwrap()
    }

    #[test]
    fn a_new_design_is_nowhere_until_it_is_saved() {
        let ctx = Context::default();
        let mut app = App::bare();
        app.new_design(&ctx);
        app.new_design(&ctx);
        let ids: Vec<u32> = app.projects.iter().map(|p| p.id).collect();
        assert_eq!(app.projects.iter().rev().map(|p| p.title.as_str()).collect::<Vec<_>>(), ["Untitled", "Untitled 2"]);
        let (b, a) = (ids[0], ids[1]);
        app.tabs = vec![a, b];
        assert!(app.is_nowhere(a) && !app.unsaved(a) && app.all_unsaved().is_empty());
        // Something is done to one: it is kept where it is, and not saved.
        let d = app.docs.get_mut(&a).unwrap();
        d.hold(format!("{}part x material PLA {{ p = box(9, 9, h: 9) }}\n", d.text), 1.0);
        d.keep("Added").unwrap();
        assert!(app.unsaved(a) && wait(&app, a).contains("box(9"));
        assert_eq!(app.all_unsaved(), [a]);
        // It is saved in a folder of its own, takes its name, and is not where it was.
        let dir = tempfile::tempdir().unwrap();
        let was = app.docs[&a].path.clone();
        app.save_as(a, &dir.path().join("Yarn_winder.weave"), 2.0);
        let to = std::fs::canonicalize(dir.path()).unwrap().join("Yarn_winder").join("design.weave");
        assert_eq!(app.docs[&a].path, to);
        assert!(!app.unsaved(a) && !app.is_nowhere(a) && !was.exists());
        assert!(wait(&app, a).starts_with("design yarn_winder \"Yarn_winder\"\npart x"), "{}", wait(&app, a));
        assert_eq!(crate::vcs::status(to.parent().unwrap()), crate::vcs::Repo::Own);
        // It has a version of it.
        assert_eq!(crate::vcs::changes(to.parent().unwrap()), []);
        // Nothing is written over.
        std::fs::write(dir.path().join("taken"), "mine").unwrap();
        app.save_as(b, &dir.path().join("taken"), 3.0);
        assert!(app.is_nowhere(b) && std::fs::read_to_string(dir.path().join("taken")).unwrap() == "mine");
        // The other goes with its tab.
        let was = app.docs[&b].path.clone();
        app.gone.push(b);
        app.let_go();
        assert!(was.exists(), "its tab is still open");
        app.tabs = vec![a];
        app.gone.push(b);
        app.let_go();
        assert!(!was.exists() && !app.docs.contains_key(&b) && app.projects.len() == 1);
    }

    #[test]
    fn a_design_is_called_what_its_folder_is() {
        let ctx = Context::default();
        let mut app = App::bare();
        app.new_design(&ctx);
        let id = app.projects[0].id;
        let d = app.docs.get_mut(&id).unwrap();
        d.text = "design hook \"Coat hook\"\nparam a = 1\n".into();
        app.projects[0].title = "Coat hook".into();
        assert_eq!(app.changes(id).len(), 1);
        let dir = tempfile::tempdir().unwrap();
        app.save_as(id, &dir.path().join("Hall v2"), 1.0);
        assert_eq!(app.projects[0].title, "Hall v2");
        assert_eq!(wait(&app, id), "design hook \"Hall v2\"\nparam a = 1\n");
        assert!(app.changes(id).is_empty() && !app.unsaved(id));
    }

    #[test]
    fn only_new_designs_are_blank() {
        assert!(is_blank(&blank("Untitled")) && is_blank(&blank("Untitled 12")));
        assert!(!is_blank(&blank("Untitled box")) && !is_blank(&(blank("Untitled") + "param a = 1\n")) && !is_blank(""));
        assert!(is_empty(&blank("Hall v2")) && is_empty("\n") && !is_empty("design a \"A\"\nparam a = 1\n"));
        assert_eq!(folder_for(Path::new("/a/b.weave")), Path::new("/a/b"));
        assert_eq!(folder_for(Path::new("/a/v1.2")), Path::new("/a/v1.2"));
        assert!(nowhere(&place().join("x/design.weave")) && !nowhere(Path::new("/a/design.weave")));
    }
}
