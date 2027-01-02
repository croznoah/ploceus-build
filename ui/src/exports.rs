//! The files exported from the design, which the Files tab (`explorer`) lists with its others. They
//! are in `exports` beside the design, and say themselves what they are (`record`); here each is
//! looked at (`look`), told from one that the design has moved on from, made again, put in a ZIP to
//! send, and copied to a USB drive (`usb`).

use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::mpsc;

use egui::{Align2, CursorIcon, Id, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};

use crate::app::App;
use crate::assemble::files::{Order, Want};
use crate::assemble::{EDGE, cover, plan, pressable, row};
use crate::icons;
use crate::theme::{Theme, alpha, sans};
use crate::widgets::{self, IconBtn, Pill, cr, galley, galley_elide, lerp_color, put};

mod look;
pub mod record;
mod usb;

use record::{Entry, Kind, Record, Stamp, Stand};

/// What each file would depend on now, by its key.
type Stamps = HashMap<String, Option<Stamp>>;

#[derive(Default)]
pub struct ExportsState {
    /// The design it is of.
    of: Option<PathBuf>,
    entries: Vec<Entry>,
    scan: Option<mpsc::Receiver<Vec<Entry>>>,
    /// When the folder was last looked in.
    scanned: Option<f64>,
    /// What the files would be of now, and what that was worked out from.
    now: Option<(String, Stamps)>,
    work: Option<(String, mpsc::Receiver<Stamps>)>,
    /// There is one that was not seen yet.
    pub fresh: bool,
    /// The keys of those that are made again just now, whether they are written and only to be found
    /// yet, and whether anything is exported.
    making: Vec<String>,
    written: bool,
    busy: bool,
    /// What was last said over a file that is out of date, while that goes.
    strip: Option<Strip>,
    look: Option<look::Look>,
    thumbs: look::Thumbs,
    usb: Usb,
    /// What is exported just now is to go to a drive.
    pub to_usb: bool,
    /// Asked for before there was anything to show (screenshot scenes).
    asked: Vec<(String, String)>,
}

struct Strip {
    path: PathBuf,
    what: String,
    how: String,
    /// Its button, and whether it was at work.
    act: Option<(&'static str, &'static str)>,
    making: bool,
}

#[derive(Default)]
struct Usb {
    drives: Vec<usb::Drive>,
    asking: Option<mpsc::Receiver<Vec<usb::Drive>>>,
    asked: Option<f64>,
    /// What is plugged in is known.
    told: bool,
    /// One that was plugged in while this was open, and when.
    new: Option<(usb::Drive, f64)>,
    card: Option<Card>,
    /// The copy is to begin (screenshots).
    go: bool,
}

/// Copy to USB, while it is up.
struct Card {
    /// The files to copy.
    picks: BTreeSet<String>,
    /// Which drive, by its name and device.
    to: Option<(String, String)>,
    copy: Option<usb::Copy>,
    /// What is listed first.
    first: Option<Kind>,
}

impl ExportsState {
    fn any(&self) -> bool {
        !self.entries.is_empty()
    }

    /// The export at `path`.
    pub fn entry(&self, path: &Path) -> Option<&Entry> {
        self.entries.iter().find(|e| e.path == path)
    }

    /// Those in a folder of `exports`, or in all of it.
    pub fn under(&self, folder: &str) -> impl Iterator<Item = &Entry> {
        self.entries.iter().filter(move |e| folder.is_empty() || e.rec.file.strip_prefix(folder).is_some_and(|f| f.starts_with('/')))
    }

    /// How many of them the design has moved on from.
    pub fn old(&self, folder: &str) -> usize {
        self.under(folder).filter(|e| self.is_old(e)).count()
    }

    pub fn is_old(&self, e: &Entry) -> bool {
        matches!(self.stand(e), Stand::Old(..) | Stand::Gone)
    }

    /// Whether there is a drive to copy to.
    pub fn plugged(&self) -> bool {
        !self.usb.drives.is_empty()
    }

    /// Keep asking what is plugged in, for a tab that offers to copy to it.
    pub fn watch_drives(&mut self, ctx: &egui::Context) {
        self.usb.poll(ctx);
    }

    /// Copy to USB comes up, with those picked.
    fn offer(&mut self, files: BTreeSet<String>, first: Option<Kind>) {
        self.usb.new = None;
        let to = self.usb.drives.first().map(|d| (d.name.clone(), d.device.clone()));
        self.usb.card = Some(Card { picks: files, to, copy: None, first });
    }

    fn of_kind(&self, k: Kind) -> impl Iterator<Item = &Entry> {
        self.entries.iter().filter(move |e| e.rec.kind == k)
    }

    fn kinds(&self) -> Vec<Kind> {
        Kind::ALL.into_iter().filter(|k| self.of_kind(*k).next().is_some()).collect()
    }

    /// How a file stands to the design as it is now.
    pub fn stand(&self, e: &Entry) -> Stand {
        // (An archive is what is in it.)
        if let Some(what) = e.rec.key.strip_prefix("zip/") {
            let of: Vec<&Entry> = self.entries.iter().filter(|x| x.rec.kind != Kind::Zip && (what.is_empty() || x.rec.kind.title() == what)).collect();
            if of.iter().any(|x| x.rec.made > e.rec.made) {
                return Stand::Old("Its files were exported again since".into(), "This still has them as they were.".into());
            }
            return match of.iter().filter(|x| matches!(self.stand(x), Stand::Old(..) | Stand::Gone)).count() {
                0 if self.now.is_none() => Stand::Unknown,
                0 => Stand::Fresh,
                n => Stand::Old("The design has changed since".into(), format!("{} in it {} out of date.", files_word(n), if n == 1 { "is" } else { "are" })),
            };
        }
        match self.now.as_ref().and_then(|n| n.1.get(&e.rec.key)) {
            None => Stand::Unknown,
            Some(None) => Stand::Gone,
            Some(Some(s)) => e.rec.stamp.against(s),
        }
    }

    /// The keys of what is out of date there and can be made again from here.
    pub fn stale(&self, folder: &str) -> Vec<String> {
        let of = self.under(folder).filter(|e| e.rec.key != crate::simulation::REPORT && !e.rec.key.starts_with("zip/"));
        of.filter(|e| matches!(self.stand(e), Stand::Old(..))).map(|e| e.rec.key.clone()).collect()
    }

    /// What is exported just now. (What is made again is so until it is found in the folder.)
    pub fn exporting(&mut self, job: Option<&crate::export::Job>) {
        self.busy = job.is_some();
        match job {
            Some(j) => self.making.clone_from(&j.again),
            None if self.written => {}
            None => self.making.clear(),
        }
    }

    /// Export again (or `label`) at `at`, `pill` being how it looks: at work while `keys` are
    /// made again. True when clicked.
    pub fn again(&self, ui: &mut Ui, label: &str, keys: &[String], pill: impl Fn(Pill) -> Pill, at: egui::Pos2, align: Align2) -> egui::Response {
        let making = self.is_making(keys);
        let still = pill(Pill::new(label));
        let b = if making { pill(Pill::new("Exporting…")).busy(true) } else { pill(Pill::new(label)).enabled(!self.busy) };
        // (It stays as wide as it is.)
        let r = align.anchor_size(at, vec2(still.width(ui).max(b.width(ui)), b.height));
        b.show_in(ui, r)
    }

    /// Whether those are all being exported again.
    pub fn is_making(&self, keys: &[String]) -> bool {
        keys.iter().all(|k| self.making.contains(k))
    }

    pub fn drop_look(&mut self, app: &mut App) {
        if let Some(l) = self.look.take() {
            l.drop(app.rs.as_ref(), app.renderer.as_mut());
        }
    }
}

fn files_word(n: usize) -> String {
    format!("{n} file{}", if n == 1 { "" } else { "s" })
}

/// Look in the folder of the design that is open now and then, and see what its files would be of
/// now: also while the tab is not open, which is there only when something is.
pub fn keep_up(app: &mut App, ctx: &egui::Context) {
    let Some((id, path)) = app.active.and_then(|id| Some((id, app.docs.get(&id)?.path.clone()))) else {
        app.editor.exports.entries.clear();
        return;
    };
    let now = ctx.input(|i| i.time);
    let open = app.editor.tab == "files";
    if app.editor.exports.of.as_ref() != Some(&path) {
        let mut old = std::mem::take(&mut app.editor.exports);
        old.drop_look(app);
        old.thumbs.clear(app.rs.as_ref());
        // (Saved somewhere else, it is still open where it was.)
        app.editor.exports = ExportsState { of: Some(path.clone()), asked: old.asked, usb: old.usb, ..Default::default() };
    }
    let st = &mut app.editor.exports;
    if let Some(got) = st.scan.as_ref().and_then(|rx| rx.try_recv().ok()) {
        st.scan = None;
        st.entries = got;
        st.written = false;
    }
    let every = if open { 2.0 } else { 6.0 };
    if st.scan.is_none() && st.scanned.is_none_or(|s| now - s > every) {
        st.scanned = Some(now);
        let (tx, rx) = mpsc::channel();
        let (dir, c, was) = (record::folder(&path), ctx.clone(), st.entries.clone());
        let _ = std::thread::Builder::new().name("ploceus-exports".into()).spawn(move || {
            let got = record::scan(&dir, &was);
            let new = got != was;
            let _ = tx.send(got);
            if new {
                c.request_repaint();
            }
        });
        st.scan = Some(rx);
        if open {
            ctx.request_repaint_after_secs(every as f32 + 0.1);
        }
    }
    if let Some((of, got)) = st.work.as_ref().and_then(|(of, rx)| Some((of.clone(), rx.try_recv().ok()?))) {
        st.work = None;
        st.now = Some((of, got));
    }
    // What the design is by now. (Only of one that is whole: what failed is not gone from it.)
    let keys: BTreeSet<String> = st.entries.iter().map(|e| e.rec.key.clone()).filter(|k| !k.is_empty() && !k.starts_with("zip/")).collect();
    if keys.is_empty() || !open {
        return;
    }
    let Some(p) = app.projects.iter().find(|p| p.id == id) else { return };
    let (model, theme) = (p.model, p.theme);
    let Some(b) = crate::real::get(model).filter(|b| !b.partial && b.model.is_some()) else { return };
    let kept = app.editor.assemble.kept(&path).clone();
    let st = &mut app.editor.exports;
    let of = format!("{model:?} {:?} {:?} {} {theme:?} {keys:?}", kept.bed, kept.color, kept.stl);
    if b.errors > 0 {
        st.now = None;
        return;
    }
    if st.work.is_none() && st.now.as_ref().is_none_or(|n| n.0 != of) {
        let (tx, rx) = mpsc::channel();
        let c = ctx.clone();
        let _ = std::thread::Builder::new().name("ploceus-stale".into()).spawn(move || {
            let got = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let plan = plan::make(&b)?;
                Some(Order::of(Want::All, b.clone(), &plan, &kept, theme).stamps(keys.iter().map(String::as_str)))
            }));
            let _ = tx.send(got.ok().flatten().unwrap_or_default());
            c.request_repaint();
        });
        st.work = Some((of, rx));
    }
}

/// An export of `design` ended: its files are to be found, and are new.
pub fn made(app: &mut App, design: u32, done: &crate::export::Done) {
    let open = app.editor.tab == "files" && app.active == Some(design);
    let Some(st) = app.editor.exports_of(design) else { return };
    st.scanned = None;
    // (One look that began before is not to be the last.)
    st.scan = None;
    st.written = !st.making.is_empty();
    if std::mem::take(&mut st.to_usb) {
        st.offer(done.files.iter().map(|f| f.file.clone()).collect(), done.files.first().map(|f| f.kind));
    }
    st.fresh |= !open;
    if !open {
        return;
    }
    // Made again from here it stays open, though it may be called something else now.
    let was = app.editor.explorer.shown().and_then(|p| app.editor.exports.entry(p)).map(|e| (e.rec.key.clone(), e.rec.file.clone()));
    let now = was.as_ref().and_then(|(key, _)| done.files.iter().find(|f| !key.is_empty() && f.key == *key)).map(|f| f.file.clone());
    app.editor.explorer.stale();
    if let Some(file) = now.filter(|f| was.is_some_and(|w| w.1 != *f)) {
        app.editor.explorer.go(format!("exports/{file}"));
    }
}

/// Where Open goes after an export: to its file, or to the folder that all of its files are in.
pub fn place(files: &[Record]) -> Option<String> {
    let (first, rest) = files.split_first()?;
    if rest.is_empty() {
        return Some(first.file.clone());
    }
    let folder = |f: &Record| f.file.rsplit_once('/').map_or(String::new(), |f| f.0.to_string());
    Some(if rest.iter().all(|f| folder(f) == folder(first)) { folder(first) } else { String::new() })
}

/// Go to a file, or a folder of them (all of them: "").
pub fn go(app: &mut App, ctx: &egui::Context, design: u32, file: String) {
    if app.active != Some(design) {
        if !app.projects.iter().any(|p| p.id == design) {
            return;
        }
        app.navigate(ctx, crate::app::Nav::Open(design));
        app.editor.switch_to(design);
    }
    app.editor.tab = "files";
    app.editor.hidden.remove("files");
    app.editor.explorer.go(format!("exports/{file}"));
    let st = &mut app.editor.exports;
    (st.scanned, st.scan) = (None, None);
    ctx.request_repaint();
}

/// `PLOCEUS_ACT`: `exports:write` (makes everything), `exports:open=Sheet cut/Leg x4.step` (or a
/// folder), `exports:usb=Sheet cut`, `exports:copy` (what is picked there), `exports:zip`, `exports:again`.
pub fn act(app: &mut App, ctx: &egui::Context, arg: &str) {
    let (a, b) = arg.split_once('=').unwrap_or((arg, ""));
    match a {
        "write" => {
            if let Some(id) = app.active {
                crate::export::begin(app, ctx, id, Want::All);
            }
        }
        "open" => {
            app.editor.tab = "files";
            app.editor.explorer.go(format!("exports/{b}"));
        }
        _ => {
            app.editor.exports.asked.push((a.to_string(), b.to_string()));
            app.editor.tab = "files";
        }
    }
    ctx.request_repaint();
}

/// What is asked for of the files, in the tree and over a file.
pub enum Do {
    Again(Vec<String>),
    Checks,
    Zip(Option<Kind>),
    /// The folder a file is in.
    Folder(PathBuf),
    Open(PathBuf),
    Usb(Vec<String>),
    /// A file or a whole folder.
    Trash(PathBuf),
}

/// The tab is drawn: what was asked for in a scene, and what is plugged in by now.
pub fn begin(st: &mut ExportsState, ctx: &egui::Context, asks: &mut Vec<Do>) {
    st.fresh = false;
    if !st.any() {
        return;
    }
    st.usb.poll(ctx);
    for (a, b) in std::mem::take(&mut st.asked) {
        match a.as_str() {
            "usb" => asks.push(Do::Usb(st.under(&b).map(|e| e.rec.file.clone()).collect())),
            "copy" => st.usb.go = true,
            "zip" => asks.push(Do::Zip(Kind::ALL.into_iter().find(|k| k.title() == b))),
            // (Once it is known what is out of date.)
            "again" if st.now.is_none() => st.asked.push((a, b)),
            "again" => asks.push(Do::Again(st.stale(&b))),
            _ => {}
        }
    }
}

/// What is in the file `e`, in `r`, under what the design has changed since.
#[allow(clippy::too_many_arguments)]
pub fn look(ui: &mut Ui, t: &Theme, st: &mut ExportsState, e: &Entry, r: Rect, rs: &egui_wgpu::RenderState, renderer: &mut crate::viewer::Renderer, asks: &mut Vec<Do>) {
    if st.look.as_ref().is_none_or(|l| !l.of(e)) {
        if let Some(l) = st.look.take() {
            l.drop(Some(rs), Some(renderer));
        }
        st.look = Some(look::Look::new(ui.ctx(), e));
    }
    let y = changed(ui, t, st, e, r, asks);
    if let Some(l) = &mut st.look {
        l.show(ui, t, r.with_min_y(y), rs, renderer);
    }
}

/// A file to look at that is no export of this design: one that was put in its folder.
pub fn plain(path: &Path) -> Option<Entry> {
    let m = std::fs::metadata(path).ok()?;
    let file = path.file_name()?.to_string_lossy().into_owned();
    Some(Entry { rec: Record { file, bytes: m.len(), ..Default::default() }, path: path.into(), modified: m.modified().ok()?, told: false })
}

/// Whether a file is shown by [`look`]: solids, patterns and archives.
pub fn seen(path: &Path) -> bool {
    let name = path.to_string_lossy();
    look::drawn(&name) || record::ext(&name) == "zip"
}

/// Over the tab: that a drive was plugged in, and Copy to USB. `main`: where the open file is.
pub fn over(app: &mut App, ui: &mut Ui, t: &Theme, st: &mut ExportsState, rect: Rect, main: Rect, asks: &mut Vec<Do>) {
    if !st.any() {
        return;
    }
    notice(ui, t, st, main, asks);
    copying(app, ui, t, st, rect);
}

/// Copy to USB over a tab, while it is up.
pub fn copying(app: &mut App, ui: &mut Ui, t: &Theme, st: &mut ExportsState, rect: Rect) {
    // (Files that were only just written are still to be found in the folder.)
    if st.usb.card.as_ref().is_some_and(|c| c.picks.is_empty() || st.entries.iter().any(|e| c.picks.contains(&e.rec.file)))
        && let (Some(rs), Some(renderer)) = (app.rs.clone(), app.renderer.as_mut())
    {
        st.thumbs.poll(ui.ctx(), &rs, renderer, &st.entries, t.dark);
        card(ui, t, st, rect, app.current().map(|p| p.title.clone()).unwrap_or_default());
    }
}

/// Do what was asked for.
pub fn settle(app: &mut App, ctx: &egui::Context, st: &mut ExportsState, asks: Vec<Do>) {
    let Some(id) = app.active else { return };
    for a in asks {
        match a {
            Do::Again(keys) => {
                crate::export::begin(app, ctx, id, Want::Again(keys));
            }
            Do::Checks => app.editor.go("checks"),
            Do::Zip(k) => zip(app, ctx, id, st, k),
            // (With the file in sight there where the system can: else its folder.)
            Do::Folder(p) => crate::history::open_external(&p.parent().unwrap_or(&p).display().to_string()),
            Do::Open(p) => crate::history::open_external(&p.display().to_string()),
            Do::Usb(files) => {
                let first = st.entries.iter().find(|e| files.contains(&e.rec.file)).map(|e| e.rec.kind);
                st.offer(files.into_iter().collect(), first);
            }
            Do::Trash(p) => match trash(&p) {
                Ok(()) => {
                    app.notify(format!("{} is in the trash", p.file_name().unwrap_or_default().to_string_lossy()));
                    (st.scanned, st.scan) = (None, None);
                    st.entries.retain(|e| !e.path.starts_with(&p));
                    app.editor.explorer.gone(&p);
                }
                Err(why) => app.notify(why),
            },
        }
        ctx.request_repaint();
    }
}

pub fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

/// "3MF", "DXF, STEP and PDF".
fn what_in(of: &[Entry]) -> String {
    let mut all: Vec<String> = vec![];
    for e in of {
        let f = e.format();
        if !all.contains(&f) {
            all.push(f);
        }
    }
    match all.split_last() {
        Some((last, rest)) if !rest.is_empty() => format!("{} and {last}", rest.join(", ")),
        _ => all.concat(),
    }
}

/// A file in a list: its picture, its name and what is in it, and `end` at the right.
fn file_row(ui: &mut Ui, t: &Theme, thumbs: &mut look::Thumbs, e: &Entry, r: Rect, inset: f32, end: impl FnOnce(&mut Ui, egui::Pos2) -> Rect) {
    let y = r.center().y;
    let pic = Rect::from_center_size(pos2(r.left() + inset + 20.0, y), vec2(40.0, 40.0));
    ui.painter().rect_filled(pic, cr(9.0), t.tile);
    thumbs.show(ui, t, e, pic.shrink(4.0));
    let to = end(ui, pos2(r.right(), y)).left() - 10.0;
    let x = pic.right() + 11.0;
    if e.rec.note.is_empty() {
        put(ui.painter(), pos2(x, y), Align2::LEFT_CENTER, galley_elide(ui, file_name(&e.rec.file), sans(13.5, 580), t.text, to - x));
    } else {
        put(ui.painter(), pos2(x, y - 8.5), Align2::LEFT_CENTER, galley_elide(ui, file_name(&e.rec.file), sans(13.5, 580), t.text, to - x));
        put(ui.painter(), pos2(x, y + 9.0), Align2::LEFT_CENTER, galley_elide(ui, &e.rec.note, sans(12.0, 460), t.text2, to - x));
    }
}

// ---------------------------------------------------------------- one file

fn file_name(file: &str) -> &str {
    file.rsplit('/').next().unwrap_or(file)
}

/// What has changed since it was exported, across the top of `r`, and to export it again. It slides
/// in, and away once it is as the design is. Where what is under it starts.
pub fn changed(ui: &mut Ui, t: &Theme, st: &mut ExportsState, e: &Entry, r: Rect, asks: &mut Vec<Do>) -> f32 {
    let stand = st.stand(e);
    let said = match &stand {
        Stand::Old(what, how) => Some((what.clone(), how.clone())),
        Stand::Gone => Some(("The design does not have this any more".into(), "It is as it was when it was exported.".into())),
        _ => None,
    };
    let k = widgets::tween(ui.ctx(), Id::NULL.with(("out-of-date", &e.path)), if said.is_some() { 1.0 } else { 0.0 }, 0.32, widgets::ease);
    let mut act = None;
    if let Some((what, how)) = said {
        act = match () {
            _ if stand == Stand::Gone => None,
            _ if e.rec.key == crate::simulation::REPORT => Some(("Open Checks", icons::ACTIVITY, Do::Checks)),
            _ if e.rec.key.starts_with("zip/") => {
                let k = st.kinds().into_iter().find(|k| Some(k.title()) == e.rec.key.strip_prefix("zip/"));
                Some(("Make it again", icons::ROTATE_CW, Do::Zip(k)))
            }
            _ => Some(("Export again", icons::ROTATE_CW, Do::Again(vec![e.rec.key.clone()]))),
        };
        st.strip = Some(Strip { path: e.path.clone(), what, how, act: act.as_ref().map(|a| (a.0, a.1)), making: st.is_making(std::slice::from_ref(&e.rec.key)) });
    } else if k <= 0.0 {
        st.strip = None;
    }
    let Some(s) = st.strip.as_ref().filter(|s| s.path == e.path && k > 0.0) else { return r.top() };
    let w = s.act.map_or(0.0, |a| Pill::new(a.0).icon(a.1).height(32.0).width(ui) + 14.0);
    // (Its button is under what it says where there is no room beside it.)
    let beside = r.width() - w > 300.0;
    let words = r.width() - 62.0 - if beside { w } else { 0.0 };
    let (a, b) = (widgets::galley_lh(ui, &s.what, sans(13.5, 600), t.text, words, 19.0, 2), widgets::galley_lh(ui, &s.how, sans(12.5, 470), t.text2, words, 18.0, 3));
    let h = 24.0 + a.size().y + b.size().y + if beside || s.act.is_none() { 0.0 } else { 42.0 };
    // It goes up out of sight, and what is under it follows.
    let low = r.top() + h * k;
    let mut c = widgets::child(ui, r.with_max_y(low), "out-of-date");
    c.multiply_opacity(k);
    let r = Rect::from_min_size(pos2(r.left(), low - h), vec2(r.width(), h));
    c.painter().rect_filled(r, 0.0, t.warn_bg);
    icons::paint(c.painter(), icons::TRIANGLE_ALERT, pos2(r.left() + 27.0, r.top() + 22.0), 16.0, t.warn);
    let y = put(c.painter(), r.min + vec2(46.0, 12.0), Align2::LEFT_TOP, a).bottom();
    put(c.painter(), pos2(r.left() + 46.0, y), Align2::LEFT_TOP, b);
    if let Some((label, icon)) = s.act {
        let (at, align) = if beside { (pos2(r.right() - 14.0, r.center().y), Align2::RIGHT_CENTER) } else { (pos2(r.left() + 46.0, r.bottom() - 12.0), Align2::LEFT_BOTTOM) };
        match act {
            Some((.., what)) => {
                if st.again(&mut c, label, std::slice::from_ref(&e.rec.key), |p| p.icon(icon).primary().height(32.0), at, align).clicked() {
                    asks.push(what);
                }
            }
            // (On its way out its button is as it was, and does nothing.)
            None => {
                let b = Pill::new(if s.making { "Exporting…" } else { label }).icon(icon).primary().height(32.0);
                b.busy(s.making).show_at(&mut c, at, align);
            }
        }
    }
    low
}

/// What is known of a file, a line each.
pub fn about(e: &Entry) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = [
        ("Type", e.format()),
        ("File size", crate::files::size_label(e.rec.bytes)),
        (if e.told { "Exported" } else { "Changed" }, capital(&crate::history::said(e.rec.made))),
    ]
    .map(|(k, v)| (k.to_string(), v))
    .into();
    out.extend(e.rec.version.iter().map(|v| ("Version".to_string(), v.0.clone())));
    out.extend(e.rec.facts.iter().cloned());
    out
}

/// A box that is ticked or not. How much of the tick shows.
fn tick(ui: &Ui, t: &Theme, at: egui::Pos2, id: Id, on: bool) -> f32 {
    let k = widgets::anim(ui, id.with("on"), on, 0.18);
    let b = Rect::from_center_size(at, vec2(18.0, 18.0));
    ui.painter().rect(b, cr(5.5), lerp_color(t.surface, t.accent, k), Stroke::new(1.3, lerp_color(t.muted, t.accent, k)), StrokeKind::Inside);
    if k > 0.0 {
        icons::paint(ui.painter(), icons::icon(icons::CHECK).stroke(3.0), b.center(), 12.0, alpha(t.on_accent, k));
    }
    k
}

// ---------------------------------------------------------------- to send, and away

/// Put the files that are for `k` (or all) in one, to send.
fn zip(app: &mut App, ctx: &egui::Context, id: u32, st: &ExportsState, k: Option<Kind>) {
    if app.editor.export.is_some() {
        return app.notify("An export is still running".into());
    }
    let Some((path, design)) = st.of.clone().zip(app.docs.get(&id).map(|d| d.latest.as_ref().and_then(|b| b.design.clone()))) else { return };
    let of: Vec<Entry> = st.entries.iter().filter(|e| e.rec.kind != Kind::Zip && k.is_none_or(|k| e.rec.kind == k)).cloned().collect();
    let mut job = crate::export::Job::start(ctx, id, move || make_zip(&path, crate::export::name(design.as_ref(), &path), &of, k));
    job.again = vec![format!("zip/{}", k.map_or("", Kind::title))];
    app.editor.export = Some(job);
}

fn make_zip(path: &Path, design: String, of: &[Entry], k: Option<Kind>) -> Result<crate::export::Done, String> {
    if of.is_empty() {
        return Err("There is nothing to send yet".into());
    }
    let mut data = vec![];
    for e in of {
        data.push(std::fs::read(&e.path).map_err(|x| format!("Couldn't read {}: {x}", file_name(&e.rec.file)))?);
    }
    // (One kind has no folder of its own in there.)
    let names: Vec<&str> = of.iter().map(|e| if k.is_some() { file_name(&e.rec.file) } else { e.rec.file.as_str() }).collect();
    let files: Vec<(&str, &[u8])> = names.iter().zip(&data).map(|(n, d)| (*n, d.as_slice())).collect();
    let what = k.map_or("Everything", Kind::title);
    let mut rec = Record {
        kind: Kind::Zip,
        key: format!("zip/{}", k.map_or("", Kind::title)),
        title: what.into(),
        note: files_word(of.len()),
        facts: vec![("Files".into(), of.len().to_string()), ("Holds".into(), what_in(of))],
        version: crate::assemble::files::version(path),
        made: crate::agent::unix_now(),
        design: design.clone(),
        ..Default::default()
    };
    let data = record::put("zip", ploceus_kernel::threemf::zip(&files), &rec.note());
    let name = if k.is_some() { format!("{design} {}", what.to_lowercase()) } else { design };
    (rec.file, rec.bytes) = (format!("{}/{}.zip", Kind::Zip.title(), crate::export::clean(&name)), data.len() as u64);
    let dir = record::folder(path);
    record::write(&dir, &rec.file, &data)?;
    record::keep(&dir, std::slice::from_ref(&rec), "")?;
    Ok(crate::export::Done { said: format!("{} {} in a ZIP to send", files_word(of.len()), if of.len() == 1 { "is" } else { "are" }), files: vec![rec] })
}

/// Put a file in the system's trash, where it can be had back from.
fn trash(path: &Path) -> Result<(), String> {
    let done = if cfg!(target_os = "macos") {
        let to = std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".Trash").join(path.file_name().unwrap_or_default()));
        to.filter(|t| !t.exists()).is_some_and(|t| std::fs::rename(path, t).is_ok())
    } else {
        std::process::Command::new("gio").arg("trash").arg("--").arg(path).output().is_ok_and(|o| o.status.success())
    };
    if done { Ok(()) } else { Err("It couldn't be moved to the trash. Delete it in its folder".into()) }
}

// ---------------------------------------------------------------- to a drive

impl Usb {
    /// Ask now and then what is plugged in, while the tab is open.
    fn poll(&mut self, ctx: &egui::Context) {
        let now = ctx.input(|i| i.time);
        if let Some(got) = self.asking.as_ref().and_then(|rx| rx.try_recv().ok()) {
            self.asking = None;
            let new = got.iter().find(|d| !self.drives.iter().any(|x| x.device == d.device && x.name == d.name));
            // (What was there before the tab was opened is no news.)
            if let Some(d) = new
                && self.told
                && self.card.is_none()
            {
                self.new = Some((d.clone(), now));
            }
            (self.drives, self.told) = (got, true);
            if self.new.as_ref().is_some_and(|n| !self.drives.iter().any(|d| d.device == n.0.device)) {
                self.new = None;
            }
            ctx.request_repaint();
        }
        // (A copy knows more of its drive than this could ask.)
        let busy = self.card.as_ref().is_some_and(|c| c.copy.is_some());
        if self.asking.is_none() && !busy && self.asked.is_none_or(|a| now - a > 2.0) {
            self.asked = Some(now);
            let (tx, rx) = mpsc::channel();
            let c = ctx.clone();
            let was = self.drives.clone();
            let _ = std::thread::Builder::new().name("ploceus-drives".into()).spawn(move || {
                let got = usb::drives();
                let new = got != was;
                let _ = tx.send(got);
                if new {
                    c.request_repaint();
                }
            });
            self.asking = Some(rx);
        }
        ctx.request_repaint_after_secs(2.1);
    }
}

/// A drive was plugged in: what can be done with it.
fn notice(ui: &mut Ui, t: &Theme, st: &mut ExportsState, rect: Rect, asks: &mut Vec<Do>) {
    let ctx = ui.ctx().clone();
    let id = ui.scope_id().with("usb-notice");
    let Some((d, at)) = st.usb.new.clone() else { return };
    let age = widgets::now(ui) - at;
    if age > 12.0 && widgets::freeze().is_none() {
        st.usb.new = None;
        return;
    }
    let k = widgets::play(&ctx, at, 0.0, 0.4, widgets::spring);
    ctx.request_repaint_after_secs((12.0 - age).max(0.1) as f32);
    let g = galley_elide(ui, &format!("{} is plugged in", d.name), sans(13.5, 540), t.on_accent, (rect.width() - 210.0).clamp(60.0, 170.0));
    let b = galley(ui, "Copy files", sans(12.5, 600), t.accent);
    let size = vec2(g.size().x + b.size().x + 86.0, 46.0);
    let x = rect.center().x;
    let r = Rect::from_center_size(pos2(x, rect.bottom() - 48.0 + 16.0 * (1.0 - k)), size);
    let mut c = widgets::child(ui, rect, "usb-notice");
    c.multiply_opacity(k.clamp(0.0, 1.0));
    widgets::shadows(c.painter(), r, cr(23.0), &t.shadow_lg());
    c.painter().rect_filled(r, cr(23.0), t.accent);
    cover(&c, r, "usb-notice");
    icons::paint(c.painter(), icons::USB, pos2(r.left() + 25.0, r.center().y), 16.0, t.on_accent);
    let x = put(c.painter(), pos2(r.left() + 44.0, r.center().y), Align2::LEFT_CENTER, g).right();
    let q = Rect::from_min_max(pos2(x + 14.0, r.top() + 8.0), pos2(r.right() - 8.0, r.bottom() - 8.0));
    let resp = c.interact(q, id, Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Copy files"));
    let lit = widgets::hover_css(&c, &resp);
    c.painter().rect_filled(q, cr(15.0), lerp_color(t.on_accent, t.bg2, lit * 0.6));
    put(c.painter(), q.center(), Align2::CENTER_CENTER, b);
    if resp.clicked() {
        asks.push(Do::Usb(st.entries.iter().filter(|e| e.rec.kind != Kind::Zip).map(|e| e.rec.file.clone()).collect()));
    }
}

/// Copy to USB: which files and to what, how far it is, and that it may be unplugged.
fn card(ui: &mut Ui, t: &Theme, st: &mut ExportsState, rect: Rect, design: String) {
    let ctx = ui.ctx().clone();
    let id = ui.scope_id().with("usb-card");
    let mut usb = std::mem::take(&mut st.usb);
    let Some(mut c) = usb.card.take() else { return st.usb = usb };
    let mut close = false;
    let k = widgets::appeared(&ctx, id, true).map_or(1.0, |at| widgets::play(&ctx, at, 0.0, 0.22, widgets::ease));
    // Nothing under it is to be pressed.
    ui.painter().rect_filled(rect, 0.0, t.scrim.gamma_multiply(k));
    let under = ui.interact(rect, id.with("under"), Sense::click_and_drag());
    let at = c.copy.as_ref().map(|x| x.at());
    let running = matches!(at, Some(usb::At::File(..) | usb::At::Last));
    let w = (rect.width() - 2.0 * EDGE).min(420.0);
    let known = ctx.data(|d| d.get_temp::<f32>(id)).unwrap_or(200.0);
    let done = matches!(at, Some(usb::At::Done { .. } | usb::At::Failed(_)));
    let (head, foot) = (54.0, 68.0);
    let over = if done { 0.0 } else if running { 88.0 } else { 70.0 };
    let body = if done { 178.0 } else { known.min((rect.height() - 2.0 * EDGE - head - foot - over).max(80.0)) };
    let r = Rect::from_center_size(rect.center() + vec2(0.0, 10.0 * (1.0 - k)), vec2(w, head + over + body + foot));
    let mut cui = widgets::child(ui, rect, "usb-card");
    cui.multiply_opacity(k);
    let ui = &mut cui;
    widgets::card(ui.painter(), r, 18.0, t.surface, Some(t.line), &t.shadow_lg());
    cover(ui, r, "usb-card");
    let (x, right) = (r.left() + 20.0, r.right() - 20.0);
    put(ui.painter(), pos2(x, r.top() + head / 2.0), Align2::LEFT_CENTER, galley(ui, "Copy to USB", sans(15.0, 640), t.text));
    if !running {
        close |= IconBtn::new(icons::X).ghost().show(ui, pos2(right - 8.0, r.top() + head / 2.0), "usb-close").on_hover_text("Close").clicked();
        close |= under.clicked() || ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
    }
    widgets::hline(ui.painter(), r.left(), r.right(), r.top() + head - 0.5, t.line);
    let mut y = r.top() + head;
    let picks: Vec<(String, PathBuf, u64)> = st.entries.iter().filter(|e| c.picks.contains(&e.rec.file)).map(|e| (e.rec.file.clone(), e.path.clone(), e.rec.bytes)).collect();
    let need: u64 = picks.iter().map(|p| p.2).sum();
    let mut to = c.to.as_ref().and_then(|x| usb.drives.iter().find(|d| (&d.name, &d.device) == (&x.0, &x.1))).or(usb.drives.first()).cloned();
    if running && let Some(x) = &c.copy {
        to = Some(x.to.clone());
    }
    let short = to.as_ref().and_then(|d| d.free).is_some_and(|f| f < need + (64 << 10));
    let mut start = false;
    if done {
        let mid = pos2(r.center().x, y + body / 2.0);
        let (icon, ink, title, says) = match (&at, &c.copy) {
            (Some(usb::At::Failed(why)), _) => (icons::TRIANGLE_ALERT, t.bad, "It was not copied".to_string(), format!("{why}. Try again")),
            (Some(usb::At::Done { safe }), Some(x)) => {
                let what = format!("{} {} on {}, in the folder {}", files_word(x.files.len()), if x.files.len() == 1 { "is" } else { "are" }, x.to.name, x.folder);
                if *safe { (icons::CIRCLE_CHECK, t.ok, "Safe to unplug".into(), what) } else { (icons::CIRCLE_CHECK, t.ok, "Copied".into(), format!("{what}. Eject it before you unplug it")) }
            }
            _ => (icons::CIRCLE_CHECK, t.ok, String::new(), String::new()),
        };
        icons::paint(ui.painter(), icon, mid - vec2(0.0, 48.0), 32.0, ink);
        put(ui.painter(), mid - vec2(0.0, 8.0), Align2::CENTER_CENTER, galley(ui, title, sans(16.0, 640), t.text));
        let g = widgets::galley_lh(ui, &says, sans(13.5, 460), t.text2, w - 60.0, 20.0, 3);
        put(ui.painter(), mid + vec2(0.0, 12.0), Align2::CENTER_TOP, g);
        y += body;
    } else {
        // ---- the drive
        let line = Rect::from_min_size(pos2(r.left(), y), vec2(w, 70.0));
        let tile = Rect::from_center_size(pos2(x + 20.0, line.center().y), vec2(40.0, 40.0));
        ui.painter().rect_filled(tile, cr(10.0), t.bg2);
        icons::paint(ui.painter(), icons::USB, tile.center(), 18.0, t.text);
        let (name, says, ink) = match (&to, &at) {
            (Some(d), Some(usb::At::File(i, _))) => (d.name.clone(), format!("Copying {} of {}", i + 1, picks.len()), t.text2),
            (Some(d), Some(usb::At::Last)) => (d.name.clone(), "Finishing".into(), t.text2),
            (Some(d), _) => (d.name.clone(), d.free.map_or("Plugged in".into(), |f| if short { format!("Only {} free", crate::files::size_label(f)) } else { format!("{} free", crate::files::size_label(f)) }), if short { t.bad } else { t.text2 }),
            (None, _) => ("No USB drive".into(), "Plug one in".into(), t.text2),
        };
        let many = usb.drives.len() > 1 && !running;
        let room = right - tile.right() - 14.0 - if many { 60.0 } else { 0.0 };
        put(ui.painter(), pos2(tile.right() + 12.0, line.center().y - 9.0), Align2::LEFT_CENTER, galley_elide(ui, &name, sans(14.0, 600), t.text, room));
        put(ui.painter(), pos2(tile.right() + 12.0, line.center().y + 10.0), Align2::LEFT_CENTER, galley_elide(ui, &says, sans(12.5, 460), ink, room));
        // (Another one, where there are several.)
        if many && let Some(d) = &to {
            let n = usb.drives.iter().position(|x| x == d).unwrap_or(0);
            if Pill::new("Other").height(28.0).show_at(ui, pos2(right, line.center().y), Align2::RIGHT_CENTER).on_hover_text("The next drive").clicked() {
                let next = &usb.drives[(n + 1) % usb.drives.len()];
                c.to = Some((next.name.clone(), next.device.clone()));
            }
        }
        if running {
            let part = match &at {
                Some(usb::At::File(i, f)) => {
                    let gone: u64 = picks.iter().take(*i).map(|p| p.2).sum();
                    (gone as f32 + picks.get(*i).map_or(0.0, |p| p.2 as f32) * f) / need.max(1) as f32
                }
                _ => 1.0,
            };
            let bar = Rect::from_min_max(pos2(x, line.bottom()), pos2(right, line.bottom() + 6.0));
            ui.painter().rect_filled(bar, cr(3.0), t.bg3);
            let part = widgets::tween(&ctx, id.with("part"), part, 0.25, widgets::ease);
            ui.painter().rect_filled(bar.with_max_x(bar.left() + bar.width() * part.max(0.02)), cr(3.0), t.accent);
        }
        y += over;
        widgets::hline(ui.painter(), r.left(), r.right(), y - 0.5, t.line);
        // ---- the files
        let list = Rect::from_min_size(pos2(r.left() + 1.0, y), vec2(w - 2.0, body));
        let mut lui = widgets::child(ui, list, "usb-list");
        lui.style_mut().spacing.item_spacing = egui::Vec2::ZERO;
        let mut kinds = st.kinds();
        kinds.sort_by_key(|k| Some(*k) != c.first);
        let out = egui::ScrollArea::vertical().auto_shrink([false, false]).show(&mut lui, |ui| {
            let from = ui.cursor().top();
            ui.add_space(6.0);
            for k in kinds {
                let of: Vec<Entry> = st.of_kind(k).filter(|e| !running || c.picks.contains(&e.rec.file)).cloned().collect();
                if of.is_empty() {
                    continue;
                }
                let r = row(ui, 34.0);
                icons::paint(ui.painter(), k.icon(), pos2(r.left() + 13.0, r.center().y), 15.0, t.text2);
                put(ui.painter(), pos2(r.left() + 29.0, r.center().y), Align2::LEFT_CENTER, galley(ui, k.title(), sans(12.5, 560), t.text2));
                // All of them at once.
                if !running && of.len() > 1 {
                    let all = of.iter().all(|e| c.picks.contains(&e.rec.file));
                    let g = galley(ui, if all { "None" } else { "All" }, sans(12.5, 560), t.text2);
                    let q = Rect::from_center_size(pos2(r.right() - g.size().x / 2.0 - 5.0, r.center().y), g.size() + vec2(16.0, 8.0));
                    if pressable(ui, q, ("all", k), t).clicked() {
                        for e in &of {
                            if all { c.picks.remove(&e.rec.file) } else { c.picks.insert(e.rec.file.clone()) };
                        }
                    }
                    put(ui.painter(), q.center(), Align2::CENTER_CENTER, g);
                }
                for e in of {
                    let r = row(ui, 52.0);
                    let r = Rect::from_min_max(r.min + vec2(5.0, 0.0), r.max - vec2(5.0, 0.0));
                    let mut inset = 0.0;
                    if !running {
                        let on = c.picks.contains(&e.rec.file);
                        let resp = pressable(ui, r.expand2(vec2(8.0, -2.0)), ("pick", &e.rec.file), t);
                        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, on, &e.rec.title));
                        if resp.clicked() && !c.picks.remove(&e.rec.file) {
                            c.picks.insert(e.rec.file.clone());
                        }
                        tick(ui, t, pos2(r.left() + 9.0, r.center().y), resp.id, on);
                        inset = 30.0;
                    }
                    let n = picks.iter().position(|p| p.0 == e.rec.file);
                    file_row(ui, t, &mut st.thumbs, &e, r, inset, |ui, right| {
                        let word = match (&at, n) {
                            (Some(usb::At::File(i, _)), Some(n)) if n > *i => "Waiting".to_string(),
                            (Some(usb::At::File(i, f)), Some(n)) if n == *i => format!("{:.0}%", f * 100.0),
                            (Some(usb::At::File(..) | usb::At::Last), _) => {
                                icons::paint(ui.painter(), icons::CHECK, right - vec2(9.0, 0.0), 16.0, t.ok);
                                return Rect::from_center_size(right - vec2(9.0, 0.0), vec2(16.0, 16.0));
                            }
                            _ => crate::files::size_label(e.rec.bytes),
                        };
                        put(ui.painter(), right, Align2::RIGHT_CENTER, galley(ui, word, sans(12.0, 500), t.muted))
                    });
                }
            }
            if short && !running {
                let r = row(ui, 34.0);
                put(ui.painter(), pos2(r.left() + 5.0, r.center().y), Align2::LEFT_CENTER, galley_elide(ui, &format!("These need {}. Free some space, or pick fewer", crate::files::size_label(need)), sans(12.5, 480), t.text2, r.width() - 10.0));
            }
            ui.add_space(6.0);
            ui.min_rect().bottom() - from
        });
        if (out.inner - known).abs() > 0.5 {
            ctx.data_mut(|d| d.insert_temp(id, out.inner));
            ctx.request_repaint();
        }
        y += body;
    }
    // ---- its buttons
    widgets::hline(ui.painter(), r.left(), r.right(), y + 0.5, t.line);
    let line = Rect::from_min_max(pos2(x, y + 16.0), pos2(right, y + 52.0));
    if running {
        if Pill::new("Cancel").height(36.0).show_in(ui, line).clicked()
            && let Some(x) = &c.copy
        {
            x.stop();
        }
    } else if done {
        let half = (line.width() - 9.0) / 2.0;
        if Pill::new("Copy more").height(36.0).show_in(ui, line.with_max_x(line.left() + half)).clicked() {
            c.copy = None;
            usb.asked = None;
        }
        let failed = matches!(at, Some(usb::At::Failed(_)));
        if Pill::new(if failed { "Try again" } else { "Done" }).primary().height(36.0).show_in(ui, line.with_min_x(line.right() - half)).clicked() {
            if failed { start = true } else { close = true }
        }
    } else {
        let label = if picks.is_empty() { "Pick files to copy".into() } else { format!("Copy {}, {}", files_word(picks.len()), crate::files::size_label(need)) };
        start = Pill::new(&label).primary().height(36.0).enabled(!picks.is_empty() && !short && to.is_some()).show_in(ui, line).clicked();
        if matches!(at, Some(usb::At::Stopped)) {
            c.copy = None;
        }
        start |= !picks.is_empty() && to.is_some() && std::mem::take(&mut usb.go);
    }
    if start && let Some(d) = to {
        let folder = crate::export::clean(&design);
        c.copy = Some(usb::Copy::start(&ctx, d, if folder.is_empty() { "Ploceus".into() } else { folder }, picks.into_iter().map(|p| (p.0, p.1)).collect()));
    }
    if close {
        widgets::appeared(&ctx, id, false);
        // (Ejected, it is not there to be asked for again; plugged in once more it is new.)
        usb.asked = None;
    } else {
        usb.card = Some(c);
    }
    st.usb = usb;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_archive_is_as_its_files_are() {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("a.weave");
        let dir = record::folder(&path);
        let stamp = |n: &str| Stamp { also: vec![n.into()], ..Default::default() };
        let mut rec = Record { file: "Sheet cut/leg.dxf".into(), kind: Kind::Cut, key: "part/leg/dxf".into(), title: "Leg".into(), stamp: stamp("5 mm"), made: 5, bytes: 3, ..Default::default() };
        record::write(&dir, &rec.file, b"abc").unwrap();
        record::keep(&dir, std::slice::from_ref(&rec), "").unwrap();
        let entries = record::scan(&dir, &[]);
        let done = make_zip(&path, "A thing".into(), &entries, Some(Kind::Cut)).unwrap();
        assert_eq!((done.said.as_str(), done.files[0].file.as_str()), ("1 file is in a ZIP to send", "To send/A thing sheet cut.zip"));
        let now = |s: &str| Some((String::new(), HashMap::from([("part/leg/dxf".to_string(), Some(stamp(s)))])));
        let mut st = ExportsState { entries: record::scan(&dir, &entries), now: now("5 mm"), ..Default::default() };
        let of = |st: &ExportsState| st.entries.iter().map(|e| (e.rec.kind, matches!(st.stand(e), Stand::Fresh))).collect::<Vec<_>>();
        assert_eq!(of(&st), [(Kind::Cut, true), (Kind::Zip, true)]);
        assert!(st.stale("").is_empty());
        // The part changes: both are out of date, and the part's is what can be exported again.
        st.now = now("6 mm");
        assert_eq!(of(&st), [(Kind::Cut, false), (Kind::Zip, false)]);
        assert_eq!(st.stale(""), ["part/leg/dxf"]);
        // Exported again, the archive still has the last one.
        (rec.made, rec.stamp) = (i64::MAX, stamp("6 mm"));
        record::keep(&dir, std::slice::from_ref(&rec), "").unwrap();
        st.entries = record::scan(&dir, &[]);
        assert_eq!(of(&st), [(Kind::Cut, true), (Kind::Zip, false)]);
    }

    #[test]
    fn open_goes_to_the_file_or_to_the_folder_of_them_all() {
        let of = |files: &[&str]| place(&files.iter().map(|f| Record { file: f.to_string(), ..Default::default() }).collect::<Vec<_>>());
        assert_eq!(of(&[]), None);
        assert_eq!(of(&["Drawings/All drawings.pdf"]).as_deref(), Some("Drawings/All drawings.pdf"));
        assert_eq!(of(&["Sheet cut/a.dxf", "Sheet cut/a.step"]).as_deref(), Some("Sheet cut"));
        assert_eq!(of(&["Sheet cut/a.dxf", "3D printed/b.3mf"]).as_deref(), Some(""));
        // What is in a folder is not what is in one that starts as it does.
        let entry = |f: &str| Entry { rec: Record { file: f.into(), ..Default::default() }, path: f.into(), modified: std::time::SystemTime::UNIX_EPOCH, told: true };
        let st = ExportsState { entries: ["Sheet cut/a.dxf", "Sheet cut 2/a.dxf"].map(entry).into(), ..Default::default() };
        assert_eq!((st.under("Sheet cut").count(), st.under("").count()), (1, 2));
    }
}
