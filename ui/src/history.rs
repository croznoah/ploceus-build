//! History stage tab: the design's versions, kept in git ([`crate::vcs`]).
//!
//! The 3D view is fitted to the room beside the panel (over it, in a narrow window), seen from
//! the side the Model tab has it. The panel says which repository and branch the design is on,
//! with what there is to push or pull, then lists what isn't committed yet and the versions:
//! newest first, grouped by day, each a card with its picture, beside a ruler whose marker points
//! at the one picked. Picking a version builds it (from git, unpacked in the user's cache) and
//! shows it in the view. The panel's foot says who made it (and with which
//! agent), what changed and in which files, and compares or restores it: a line over the view,
//! dragged from side to side, has the version at its left and the current design at
//! its right. Every git action is a button: commit, push and pull, start a branch or go to one,
//! restore a version, start the history, open the folder.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc;

use egui::{Align2, Color32, CursorIcon, Key, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};

use crate::app::App;
use crate::home::Thumb;
use crate::data::ModelKind;
use crate::icons;
use crate::model_view::{deck, fit::{self, Fit}};
use crate::theme::{Theme, mono, sans};
use crate::vcs::{self, Changed, Repo, Version, What};
use crate::viewer::{Camera, RenderOpts, View};
use crate::widgets::{self, MenuItem, Pill, cr, galley, galley_lh, put, theme};

/// Bumped whenever a version is saved anywhere: every History reloads its log.
static GENERATION: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

/// A version was saved (or restored): History reads the log again.
pub fn bump() {
    GENERATION.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
}

fn generation() -> u64 {
    GENERATION.load(std::sync::atomic::Ordering::Relaxed)
}

/// An old version's build.
enum VBuild {
    Running(mpsc::Receiver<std::result::Result<crate::real::Build, String>>),
    Ready(ModelKind),
    Failed(String),
}

#[derive(Default)]
pub struct HistoryState {
    /// The version previewed, by commit id (none: the current design).
    selected: Option<String>,
    /// While previewing: the version and the current design are side by side.
    compare: bool,
    /// Where the line between them is, across the open part of the view (0..1), and when it came.
    split: f32,
    compare_at: f64,
    /// The view, what it was fitted to, and what it was fitted round: the design shown, and the
    /// one compared with it.
    view: View,
    fits: Vec<Fit>,
    framed: Option<(ModelKind, Option<ModelKind>)>,
    /// The frame it was last drawn in: it is fitted again as the tab comes into view.
    view_pass: u64,
    /// The view drawing the version at the line's left.
    before: View,
    /// The version whose whole message the panel's foot shows.
    expanded: Option<String>,
    /// When it was opened: the list keeps the version's card in sight as it gets shorter.
    expanded_at: f64,
    cube_drag: Option<(Pos2, bool)>,
    tween: Option<(f64, Camera, Camera)>,
    /// The version the open context menu is for, with its actions.
    menu_for: Option<(usize, Vec<Act>)>,
    /// What the lines of the open branch menu do.
    menu_branch: Vec<BranchAct>,
    /// When the version list (re)mounted, for the rise animation.
    enter_at: f64,
    list_for: Option<u32>,
    last_pass: u64,

    // ---- git
    /// The folder read, the generation and when (the log is read again on a new
    /// generation, and every few seconds for commits made outside Ploceus).
    folder: Option<PathBuf>,
    /// The folder whose versions `builds` and the rest are of.
    built_for: Option<PathBuf>,
    read_at: (u64, f64),
    repo: Option<Repo>,
    log: Vec<Version>,
    /// The files each version looked at changed.
    changed_in: HashMap<String, Vec<Changed>>,
    /// A version to preview once the log is read (screenshot scenes): index and comparison.
    pending: Option<(usize, bool)>,
    /// The branch the design is on (none: on no branch), and every one there is.
    branch: Option<String>,
    branches: Vec<String>,
    /// The `origin` remote, commits to push to it and to pull (none: it isn't known to have the
    /// branch), and what is going to or from it.
    origin: Option<String>,
    apart: Option<(usize, usize)>,
    syncing: Option<(Sync, mpsc::Receiver<vcs::Result<()>>)>,
    /// The origin is only played, for the tour: nothing goes to it, and it is nowhere to be opened.
    pub(crate) played: bool,
    /// What is being typed under the header.
    form: Option<(Form, String)>,
    /// Who saves versions here.
    me: Option<(String, String)>,
    /// Old versions' builds and thumbnails, by commit id.
    builds: HashMap<String, VBuild>,
    thumbs: HashMap<String, crate::thumb_cache::Pic>,
    /// Versions whose picture was looked for in the disk cache (found or not).
    looked: std::collections::HashSet<String>,
}

/// What goes between here and the origin.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Sync {
    Fetch,
    Push,
    Pull,
}

/// What the form under the header asks for: the origin's address, or a new branch's name, which
/// starts at a version or where the design is.
#[derive(Clone, PartialEq)]
enum Form {
    Origin,
    Branch(Option<String>),
}

#[derive(Clone, PartialEq)]
enum BranchAct {
    None,
    Switch(String),
    New,
    Fetch,
    Origin,
    CopyOrigin,
    OpenOrigin,
    RemoveOrigin,
}

#[derive(Clone, Copy, PartialEq)]
enum Act {
    Preview,
    Compare,
    Restore,
    Branch,
    OpenChat,
    OpenOnline,
    CopyMessage,
    CopyId,
}

/// The panel's header, from its edges to what is in it, and the list's foot.
const HEAD: f32 = 58.0;
/// The line about the repository, under it.
const REPO: f32 = 62.0;
/// The least height under it that has room for all that is said of a version, and the list.
const TIGHT: f32 = 330.0;
const PAD: f32 = 24.0;
/// From the panel's left edge to the ruler's right end, and to the cards; and the cards to its right edge.
const RAIL: f32 = 35.0;
const CARDS: f32 = 46.0;
const CARDS_R: f32 = 18.0;
/// Between two of the ruler's lines.
const TICK: f32 = 12.0;
const HEAD_LH: f32 = 18.0;
const LINE: f32 = 20.0;
/// Versions shown at most, and how many of the newest get built for thumbnails.
const MAX_VERSIONS: usize = 200;
const BUILD_AHEAD: usize = 24;
/// Height version thumbnails are rendered at, in points.
const THUMB_PT: f32 = 84.0;

/// Old versions built at once: a few, leaving cores for the app and the agent.
fn parallel_builds() -> usize {
    std::thread::available_parallelism().map_or(2, |n| (n.get() / 2).clamp(1, 4))
}

/// The disk-cache key of version `commit`'s picture.
fn thumb_key(commit: &str, entry: &Path, theme: Color32, ppp: f32) -> String {
    let px = ((THUMB_PT * ppp).round() as u32).to_le_bytes();
    crate::thumb_cache::key(&[b"version", commit.as_bytes(), entry.to_string_lossy().as_bytes(), &theme.to_array(), &px])
}

/// Pictures of the newest versions (and the previewed one) already on disk:
/// those need no build to be shown.
fn load_cached(st: &mut HistoryState, entry: &Path, theme: Color32, ctx: &egui::Context) {
    let ppp = crate::thumb_cache::ppp(ctx);
    let ids: Vec<String> = st
        .selected
        .iter()
        .cloned()
        .chain(st.log.iter().take(BUILD_AHEAD).map(|v| v.id.clone()))
        .filter(|id| !st.thumbs.contains_key(id) && !st.looked.contains(id))
        .collect();
    for id in ids {
        if let Some(pic) = crate::thumb_cache::load(ctx, &thumb_key(&id, entry, theme, ppp), THUMB_PT) {
            st.thumbs.insert(id.clone(), pic);
        }
        st.looked.insert(id);
    }
}

pub fn end_preview(app: &mut App) {
    let st = &mut app.editor.history;
    st.selected = None;
    st.expanded = None;
}

/// Compare version `i` with the current design; of the newest, which is the current design
/// (the newest is the current design: the one before it).
fn compare(st: &mut HistoryState, i: usize, now: f64) {
    let i = if i == 0 { 1 } else { i };
    let Some(v) = st.log.get(i) else { return };
    st.selected = Some(v.id.clone());
    st.compare = true;
    st.split = 0.5;
    st.compare_at = now;
}

/// Open the origin's address form with `text` typed (screenshot scenes).
pub fn edit_origin(app: &mut App, text: &str) {
    app.editor.history.form = Some((Form::Origin, text.to_string()));
}

/// Preview the `i`th version (screenshot scenes), when the design has that many.
pub fn preview(app: &mut App, i: usize, compare: bool) {
    app.editor.history.pending = Some((i, compare));
}

// ---------------------------------------------------------------- reading git

/// The design's folder: the one its file is in.
fn folder_of(app: &App) -> Option<PathBuf> {
    app.current().and_then(|p| p.file.as_ref()).and_then(|f| f.parent()).map(Path::to_path_buf)
}

/// Read the log when the design or the generation changes,
/// and every few seconds (for commits made outside Ploceus).
fn refresh(st: &mut HistoryState, folder: Option<&Path>, now: f64, shown: bool) {
    let g = generation();
    let moved = st.folder.as_deref() != folder;
    if !moved && st.repo.is_some() && st.read_at.0 == g && now - st.read_at.1 < if shown { 3.0 } else { 15.0 } {
        return;
    }
    if moved {
        st.form = None;
        st.selected = None;
        st.me = None;
    }
    st.folder = folder.map(Path::to_path_buf);
    st.read_at = (g, now);
    let Some(folder) = folder else {
        st.repo = None;
        st.log.clear();
        return;
    };
    let repo = vcs::status(folder);
    if repo == Repo::Own {
        st.log = vcs::log(folder, MAX_VERSIONS).unwrap_or_default();
        st.origin = vcs::origin(folder);
        st.apart = st.origin.as_ref().and_then(|_| vcs::apart(folder));
        (st.branch, st.branches) = vcs::branches(folder);
        if st.me.is_none() {
            st.me = Some(vcs::identity(folder));
        }
    } else {
        st.log.clear();
        st.origin = None;
    }
    st.repo = Some(repo);
    if let Some((i, cmp)) = st.pending.take_if(|_| !st.log.is_empty()) {
        st.selected = st.log.get(i).map(|v| v.id.clone());
        if cmp {
            compare(st, i, now);
        }
    }
    if st.selected.as_ref().is_some_and(|s| !st.log.iter().any(|v| &v.id == s)) {
        st.selected = None;
    }
}

/// Build old versions in the background, one at a time: the previewed one first,
/// then the newest not built yet.
fn pump_builds(st: &mut HistoryState, entry: &Path, ctx: &egui::Context) {
    for b in st.builds.values_mut() {
        if let VBuild::Running(rx) = b {
            match rx.try_recv() {
                Ok(Ok(build)) => *b = VBuild::Ready(crate::real::register(build)),
                Ok(Err(e)) => *b = VBuild::Failed(e),
                Err(mpsc::TryRecvError::Empty) => {}
                Err(mpsc::TryRecvError::Disconnected) => *b = VBuild::Failed("the build stopped".into()),
            }
        }
    }
    let running = st.builds.values().filter(|b| matches!(b, VBuild::Running(_))).count();
    if running > 0 {
        ctx.request_repaint_after(std::time::Duration::from_millis(100));
    }
    for _ in running..parallel_builds() {
        if !start_build(st, entry, ctx) {
            break;
        }
    }
}

/// Start building the next version: the previewed one first, then the newest
/// with neither a build nor a picture. False when there is none.
fn start_build(st: &mut HistoryState, entry: &Path, ctx: &egui::Context) -> bool {
    let Some(folder) = st.folder.clone() else { return false };
    let next = st
        .selected
        .clone()
        .filter(|s| !st.builds.contains_key(s))
        .or_else(|| st.log.iter().take(BUILD_AHEAD).find(|v| !st.builds.contains_key(&v.id) && !st.thumbs.contains_key(&v.id)).map(|v| v.id.clone()));
    let Some(id) = next else { return false };
    let rel = entry.strip_prefix(&folder).map(Path::to_path_buf).unwrap_or_else(|_| entry.file_name().map(PathBuf::from).unwrap_or_default());
    let (tx, rx) = mpsc::channel();
    let c = ctx.clone();
    let commit = id.clone();
    std::thread::Builder::new()
        .name("ploceus-version".into())
        .spawn(move || {
            let dir = versions_dir(&folder).join(&commit[..commit.len().min(12)]);
            let res = (|| {
                if !dir.join(&rel).exists() {
                    let _ = std::fs::remove_dir_all(&dir);
                    vcs::extract(&folder, &commit, &dir)?;
                }
                let file = dir.join(&rel);
                let src = std::fs::read_to_string(&file).map_err(|_| format!("this version has no {}", rel.display()))?;
                std::panic::catch_unwind(|| crate::real::build(&src, &file)).map_err(|_| "the build crashed".to_string())
            })();
            let _ = tx.send(res);
            c.request_repaint();
        })
        .expect("spawn version build");
    st.builds.insert(id, VBuild::Running(rx));
    true
}

/// Drop what was unpacked of a folder that is no more.
pub(crate) fn forget_versions(folder: &Path) {
    let _ = std::fs::remove_dir_all(versions_dir(folder));
}

/// Where old versions are unpacked to be built: the user's cache, outside the
/// design's folder (so the agent, working there, never finds stale copies).
fn versions_dir(folder: &Path) -> PathBuf {
    let env = |k: &str| std::env::var_os(k).filter(|v| !v.is_empty()).map(PathBuf::from);
    let base = if cfg!(windows) {
        env("LOCALAPPDATA")
    } else if cfg!(target_os = "macos") {
        env("HOME").map(|h| h.join("Library/Caches"))
    } else {
        env("XDG_CACHE_HOME").or_else(|| env("HOME").map(|h| h.join(".cache")))
    }
    .unwrap_or_else(std::env::temp_dir);
    let key = folder.to_string_lossy().bytes().fold(0xcbf29ce484222325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100000001b3));
    base.join("ploceus-build").join("versions").join(format!("{key:016x}"))
}

fn ready(st: &HistoryState, id: &str) -> Option<ModelKind> {
    match st.builds.get(id) {
        Some(VBuild::Ready(k)) => Some(*k),
        _ => None,
    }
}

fn has_parts(kind: ModelKind) -> bool {
    crate::real::get(kind).is_some_and(|b| !b.parts.is_empty())
}

// ---------------------------------------------------------------- times and people

fn clock(unix: i64) -> String {
    let t = crate::agent::Local::at(unix);
    let (h12, ampm) = if t.hour >= 12 { (if t.hour == 12 { 12 } else { t.hour - 12 }, "PM") } else { (if t.hour == 0 { 12 } else { t.hour }, "AM") };
    format!("{h12}:{:02} {ampm}", t.minute)
}

const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
const DAYS: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];

/// "Today", "Yesterday", or "Wednesday, Dec 16" (with the year when it isn't this one).
fn day(unix: i64) -> String {
    let now = crate::agent::Local::at(crate::agent::unix_now());
    let t = crate::agent::Local::at(unix);
    let (wd, mo) = (DAYS[t.weekday as usize % 7], MONTHS[(t.month as usize + 11) % 12]);
    match now.days - t.days {
        0 => "Today".into(),
        1 => "Yesterday".into(),
        _ if t.year == now.year => format!("{wd}, {mo} {}", t.day),
        _ => format!("{wd}, {mo} {}, {}", t.day, t.year),
    }
}

/// "Tuesday, Dec 29, 2026 at 1:49 AM", for what is read some other day.
pub fn date(unix: i64) -> String {
    let t = crate::agent::Local::at(unix);
    format!("{}, {} {}, {} at {}", DAYS[t.weekday as usize % 7], MONTHS[(t.month as usize + 11) % 12], t.day, t.year, clock(unix))
}

/// "today at 1:49 AM", "Dec 16 at 1:49 AM".
pub fn said(unix: i64) -> String {
    match day(unix) {
        d if d == "Today" || d == "Yesterday" => format!("{} at {}", d.to_lowercase(), clock(unix)),
        d => format!("{} at {}", d.split_once(", ").map_or(d.as_str(), |x| x.1), clock(unix)),
    }
}

/// When a file was last changed, as Home says it: "Edited today at 1:49 AM", "Edited Wednesday
/// at 8:11 PM" within the week, then only the date: "Edited Dec 16".
pub fn edited(unix: i64) -> String {
    let ago = crate::agent::Local::at(crate::agent::unix_now()).days - crate::agent::Local::at(unix).days;
    let d = day(unix);
    match ago {
        0 | 1 => format!("Edited {} at {}", d.to_lowercase(), clock(unix)),
        2..=6 => format!("Edited {} at {}", d.split(',').next().unwrap_or(&d), clock(unix)),
        _ => format!("Edited {}", d.split_once(", ").map_or(d.as_str(), |(_, date)| date)),
    }
}

/// "Claude Sonnet 5.5" → "Sonnet 5.5".
fn agent_name(a: &str) -> &str {
    a.strip_prefix("Claude ").unwrap_or(a)
}

fn initials(name: &str) -> String {
    let mut words = name.split_whitespace().filter_map(|w| w.chars().next()).map(|c| c.to_uppercase().to_string());
    let a = words.next().unwrap_or_else(|| "?".into());
    a + &words.next().unwrap_or_default()
}

/// When a version was made, short: "12:40 PM", after its day unless that is today.
fn when(v: &Version) -> String {
    let d = day(v.time);
    match d.as_str() {
        "Today" => clock(v.time),
        // ("Monday, Dec 21": the date says which Monday.)
        d => format!("{}, {}", d.split(", ").last().unwrap_or(d), clock(v.time)),
    }
}

/// The start of what the agent said about a version, as plain words: its first
/// paragraph, without Markdown's marks.
fn gist(body: &str) -> String {
    let para = body.split("\n\n").map(str::trim).find(|b| !b.is_empty() && !b.starts_with(['#', '|', '-', '>', '`']) && !b.starts_with("* ")).unwrap_or("");
    let mut out = String::new();
    let mut rest = para;
    // `[words](address)` keeps its words.
    while let Some(i) = rest.find('[') {
        let link = rest[i..].find("](").and_then(|m| rest[i + m..].find(')').map(|e| (i + m, i + m + e)));
        let Some((m, e)) = link else { break };
        out += &rest[..i];
        out += &rest[i + 1..m];
        rest = &rest[e + 1..];
    }
    out += rest;
    out.replace("**", "").replace('`', "").split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Open a folder or an address with the system's handler.
pub(crate) fn open_external(target: &str) {
    let exe = if cfg!(target_os = "macos") {
        "open"
    } else if cfg!(windows) {
        "explorer"
    } else {
        "xdg-open"
    };
    let _ = std::process::Command::new(exe).arg(target).spawn();
}

/// The chat a version's agent turn ran in.
fn chat_of(v: &Version) -> Option<u64> {
    v.agent.as_ref().and(v.chat)
}

// ---------------------------------------------------------------- the tab

pub fn show(app: &mut App, ui: &mut Ui, rect: Rect) {
    let t = theme(ui.ctx());
    let Some(project) = app.current().cloned() else { return };
    let now = widgets::now(ui);
    let folder = folder_of(app);
    // What the user changed by hand since they last looked is a commit too.
    if let Some(id) = app.active {
        keep_version(app, id);
    }
    app.editor.history.played = app.editor.tour;
    refresh(&mut app.editor.history, folder.as_deref(), now, true);
    // (What was built of another design's versions goes once this one's are looked at.)
    let st = &mut app.editor.history;
    if st.built_for != folder {
        st.built_for = folder.clone();
        st.builds.clear();
        st.thumbs.clear();
        st.looked.clear();
        st.changed_in.clear();
    }
    if let Some(entry) = project.file.clone() {
        load_cached(&mut app.editor.history, &entry, project.theme, ui.ctx());
        pump_builds(&mut app.editor.history, &entry, ui.ctx());
    }
    finish_sync(app, ui.ctx());
    // The view beside the panel, or over it where there isn't the width for both.
    let stacked = rect.width() < 640.0;
    let card = app.editor.tour && !stacked;
    let (free, panel) = if stacked {
        let y = rect.top() + (rect.height() * 0.4).clamp(150.0, 340.0).round();
        (rect.with_max_y(y), rect.with_min_y(y))
    } else {
        // (In the tour it is a card over the view.)
        let edge = if card { deck::EDGE } else { 0.0 };
        let x = rect.right() - edge - (rect.width() * 0.42).clamp(300.0, 400.0).round();
        (rect.with_max_x(x), Rect::from_min_max(pos2(x, rect.top() + edge), rect.right_bottom() - egui::Vec2::splat(edge)))
    };

    // Keys while previewing: Escape goes a step back, the arrows move the line.
    let st = &mut app.editor.history;
    let mut selected = st.selected.as_ref().and_then(|s| st.log.iter().position(|v| &v.id == s));
    let idle = app.menu.is_none() && app.settings.is_none() && ui.ctx().memory(|m| m.focused().is_none());
    if selected.is_some() && idle {
        let (esc, l, r) = ui.input(|i| (i.key_pressed(Key::Escape), i.key_pressed(Key::ArrowLeft), i.key_pressed(Key::ArrowRight)));
        if esc {
            if st.expanded.take().is_some() {
                // (Its message is folded again.)
            } else if st.compare {
                st.compare = false;
            } else {
                st.selected = None;
                selected = None;
            }
        } else if l || r {
            st.split = (st.split + if r { 0.04 } else { -0.04 }).clamp(0.0, 1.0);
        }
    }
    if selected.is_none() {
        st.compare = false;
    }
    let comparing = st.compare;
    // What the view shows: the version (once built), or the current design.
    let version_kind = selected.and_then(|i| ready(st, &st.log[i].id));
    let kind = if selected.is_some() && !comparing { version_kind.unwrap_or(ModelKind::Empty) } else { project.model };
    // Where the line is: it comes in from the left, and stops with its circle inside the view.
    let line_x = comparing.then(|| {
        let k = motion::keyframe(ui, st.compare_at, 0.5, motion::ease);
        (free.left() + free.width() * st.split * k).clamp(free.left() + KNOB, (free.right() - KNOB).max(free.left() + KNOB))
    });

    // ---- the 3D view, drawn as the Model tab's is.
    let resp = ui.interact(free, ui.scope_id().with("history-viewport"), Sense::click_and_drag());
    if let (Some(renderer), Some(rs)) = (app.renderer.as_mut(), app.rs.clone()) {
        let st = &mut app.editor.history;
        let ms = &mut app.editor.model;
        renderer.model(&rs.device, project.model, project.theme);
        if kind != project.model {
            renderer.model(&rs.device, kind, project.theme);
        }
        // Fitted to the room there is: as the tab comes into view, from the side the Model tab
        // has it, and as what is shown changes, unless it was turned or zoomed since.
        let pass = ui.ctx().cumulative_pass_nr();
        let entered = st.view_pass + 1 < pass || st.view_pass == 0;
        st.view_pass = pass;
        let room = deck::room(free, if stacked { deck::EDGE } else { deck::EDGE + deck::TOOLS + deck::GAP }).translate(-free.min.to_vec2());
        let size = free.size();
        let shows = (kind, version_kind.filter(|_| comparing && line_x.is_some()));
        let parts = has_parts(kind);
        let frame = |side: &Camera| Fit::new(fit::outermost(&[Some(shows.0), shows.1].into_iter().flatten().collect::<Vec<_>>(), side.dir()), side, size, room, 0.04, 40.0);
        if entered {
            let side = ms.views.get(&project.id).filter(|v| v.fitted).map_or(Camera::iso(), |v| v.cam);
            st.fits.clear();
            st.tween = None;
            st.view.stop_tween();
            st.view.fitted = true;
            st.view.cam = if parts { fit::add(&mut st.fits, frame(&side)) } else { st.view.framed(renderer, kind, project.theme, side.dir()) };
            st.framed = parts.then_some(shows);
        } else if parts && st.framed != Some(shows) {
            let at = st.tween.map_or(st.view.cam, |g| g.2);
            if st.framed.is_none() || fit::fitted(&st.fits, &at) {
                let to = fit::add(&mut st.fits, frame(&at));
                st.tween = Some((now, st.view.cam, to));
            }
            st.framed = Some(shows);
        }
        // A turn to a side of the view cube, or to a new fit: 480 ms smoothstep.
        if let Some((t0, from, to)) = &mut st.tween {
            fit::keep(&mut st.fits, to, size, room);
            let (t0, from, to) = (*t0, *from, *to);
            let k = ((now - t0) as f32 / 0.48).min(1.0);
            st.view.cam = Camera { shift: st.view.cam.shift, ..crate::model_view::glide_at(&from, &to, k) };
            st.view.stop_tween();
            if k >= 1.0 {
                st.view.cam = to;
                st.tween = None;
            } else {
                ui.ctx().request_repaint();
            }
        } else {
            fit::keep(&mut st.fits, &mut st.view.cam, size, room);
        }
        if resp.dragged() {
            st.tween = None;
        }
        // (As on the Model tab. The line, the cube and the panel set their own after it.)
        if resp.dragged() || resp.is_pointer_button_down_on() {
            ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
        } else if resp.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::Grab);
        }
        st.view.cam.shift = Camera::shift_to(size, room);
        let o = RenderOpts { background: Some(t.viewer), dark: t.dark, edges: app.editor.edges, ..Default::default() };
        st.view.show(ui, renderer, &rs, free, &resp, kind, project.theme, o.clone());
        // Compared: the version, seen the same way, over the view left of the line.
        if let Some(x) = line_x {
            let left = free.with_max_x(x);
            let mut bui = widgets::child(ui, free, "history-before");
            bui.set_clip_rect(left.intersect(ui.clip_rect()));
            if let Some(k) = version_kind {
                st.before.cam = st.view.cam;
                st.before.fitted = true;
                st.before.backdrop = false;
                let none = bui.interact(Rect::NOTHING, bui.scope_id().with("history-before"), Sense::hover());
                st.before.show(&mut bui, renderer, &rs, free, &none, k, project.theme, o);
            } else {
                bui.painter().rect_filled(left, 0.0, t.viewer);
            }
        }
        // `.canvas { animation: fade 0.5s }` as the tab opens.
        let fade = widgets::play(ui.ctx(), app.editor.mounted_at, 0.0, 0.5, widgets::ease);
        if fade < 1.0 {
            ui.painter().rect_filled(free, 0.0, t.bg.gamma_multiply(1.0 - fade));
        }
        if let Some(x) = line_x {
            divider(app, ui, free, x, selected, &t);
        }
        // All of it in view again, in the pill the Model tab has its tools in.
        let st = &mut app.editor.history;
        let at = if stacked { free.max - egui::Vec2::splat(deck::EDGE + deck::TOOLS / 2.0) } else { pos2(free.center().x, free.bottom() - deck::EDGE - deck::TOOLS / 2.0) };
        let pill = Rect::from_center_size(at, egui::Vec2::splat(deck::TOOLS));
        widgets::tools_ground(ui.painter(), &t, pill);
        let again = widgets::IconBtn::new(icons::FIT).size(36.0).icon_size(18.0).show(ui, at, "history-fit").on_hover_text("Fit in view").clicked();
        let mut refit = again.then_some(st.view.cam);
        // View cube, top right of the view.
        let c = pos2(free.right() - 16.0 - 59.0, free.top() + 16.0 + 54.0);
        if let Some(face) = crate::simulation::view_cube(ui, &mut st.view, c, &t, &mut st.cube_drag, &mut st.tween) {
            let mut to = st.view.cam;
            to.face(face);
            refit = Some(to);
        }
        if let Some(side) = refit {
            let to = if parts { fit::add(&mut st.fits, frame(&side)) } else { side };
            st.tween = Some((now, st.view.cam, to));
        }
    }
    // A version still building (or that failed) says so in the middle of the view.
    if let Some(i) = selected {
        let st = &app.editor.history;
        let note = match st.builds.get(&st.log[i].id) {
            Some(VBuild::Failed(e)) => Some(format!("Couldn't build this version: {e}.")),
            Some(VBuild::Ready(k)) if !has_parts(*k) => Some("This version has no parts.".to_string()),
            Some(VBuild::Ready(_)) => None,
            _ => Some("Building this version…".to_string()),
        };
        if let Some(note) = note {
            let side = line_x.map_or(free, |x| free.with_max_x(x - KNOB)).shrink2(vec2(16.0, 0.0));
            let g = galley_lh(ui, &note, sans(13.0, 520), t.muted, side.width().max(60.0), 19.0, 6);
            if side.width() >= 110.0 {
                put(ui.painter(), side.center(), Align2::CENTER_CENTER, g);
            }
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(200));
        }
    }

    // ---- the versions, in the panel
    let mut pui = widgets::child(ui, panel, "history-panel");
    // (It takes the pointer, so drags and scrolls on it don't reach the view.)
    pui.interact(panel, pui.scope_id().with("history-panel-bg"), Sense::click_and_drag());
    let p = pui.painter().clone();
    p.rect_filled(panel, if card { 14.0 } else { 0.0 }, t.bg);
    if card {
        // (Its line goes over what is in it.)
    } else if stacked {
        widgets::hline(&p, panel.left(), panel.right(), panel.top() + 0.5, t.line);
    } else {
        p.vline(panel.left() + 0.5, panel.y_range(), Stroke::new(1.0, t.line));
    }
    let st = &app.editor.history;
    let own = st.repo == Some(Repo::Own);
    let versions = own && !st.log.is_empty();
    let head = Rect::from_min_size(panel.min, vec2(panel.width(), HEAD));
    widgets::text(&pui, &p, pos2(head.left() + PAD, head.center().y + 2.0), Align2::LEFT_CENTER, "Version history", sans(17.0, 650), t.text);
    let mut body = Rect::from_min_max(pos2(panel.left() + 1.0, head.bottom()), panel.max);
    if own {
        body.min.y = repository(app, &mut pui, body, &t);
        if app.editor.history.form.is_some() {
            body.min.y = form(app, &mut pui, body, &t);
        }
    }
    // (With little room the list has it, until a version is picked.)
    if let Some(i) = selected.or((body.height() >= TIGHT).then_some(0)).filter(|_| versions) {
        body.max.y = foot(app, &mut pui, body, i, &t);
    }
    versions_list(app, &mut pui, body);
    if card {
        // (The list is square.)
        crate::editor::round_corners(&p, panel, 14.0, t.viewer);
        p.rect_stroke(panel, 14.0, Stroke::new(1.0, t.line), StrokeKind::Inside);
    }
}

/// The circle on the line between the versions compared.
const KNOB: f32 = 21.0;

/// The line between the versions compared, at `x`: drag it (or its circle) to show more of
/// one or the other. Each side is named at the foot of the view.
fn divider(app: &mut App, ui: &mut Ui, free: Rect, x: f32, selected: Option<usize>, t: &Theme) {
    let st = &mut app.editor.history;
    let id = ui.scope_id().with("history-line");
    let grab = Rect::from_center_size(pos2(x, free.center().y), vec2(2.0 * KNOB, free.height()));
    let resp = ui.interact(grab, id, Sense::click_and_drag()).on_hover_and_drag_cursor(CursorIcon::ResizeHorizontal);
    if resp.dragged()
        && let Some(at) = resp.interact_pointer_pos()
    {
        st.compare_at = f64::NEG_INFINITY;
        // (The line stays where in the circle it was taken.)
        let off = ui.input(|i| i.pointer.press_origin()).filter(|_| resp.drag_started()).map(|o| o.x - x);
        let off = ui.data_mut(|d| {
            let o = d.get_temp_mut_or(id, 0.0f32);
            *o = off.unwrap_or(*o);
            *o
        });
        st.split = ((at.x - off - free.left()) / free.width()).clamp(0.0, 1.0);
        ui.ctx().request_repaint();
    }
    if resp.double_clicked() {
        st.split = 0.5;
    }
    let p = ui.painter().with_clip_rect(free.intersect(ui.clip_rect()));
    let lit = widgets::anim_with(ui, id.with("lit"), resp.hovered() || resp.dragged(), 0.16, widgets::css_ease);

    // Which side is which, while there is room for its name.
    let left = selected.and_then(|i| st.log.get(i)).map(when).unwrap_or_default();
    for (label, side) in [(left.as_str(), free.with_max_x(x)), ("Current", free.with_min_x(x))] {
        let g = galley(ui, label, sans(12.5, 600), t.text);
        let size = vec2(g.size().x + 24.0, 30.0);
        let k = ((side.width() - KNOB - size.x - 24.0) / 24.0).clamp(0.0, 1.0);
        if k <= 0.0 {
            continue;
        }
        let cx = if side.left() == x { side.right() - 16.0 - size.x / 2.0 } else { side.left() + 16.0 + size.x / 2.0 };
        let r = Rect::from_center_size(pos2(cx, free.bottom() - 16.0 - size.y / 2.0), size);
        let mut lp = p.clone();
        lp.multiply_opacity(k);
        widgets::card(&lp, r, size.y / 2.0, t.raised, Some(t.line), &t.shadow_sm());
        put(&lp, r.center(), Align2::CENTER_CENTER, g);
    }

    // White in both themes, with a soft edge that keeps it clear of a light view.
    let line = Rect::from_center_size(pos2(x, free.center().y), vec2(3.0, free.height()));
    for (grow, a) in [(3.0, 10), (2.0, 14), (1.0, 26)] {
        p.rect_filled(line.expand2(vec2(grow, 0.0)), 0.0, Color32::from_black_alpha(a));
    }
    p.rect_filled(line, 0.0, Color32::WHITE);
    let c = pos2(x, free.center().y);
    let r = KNOB - 2.0 + lit;
    let knob = Rect::from_center_size(c, egui::Vec2::splat(2.0 * r));
    widgets::shadows(&p, knob, cr(r), &t.shadow());
    p.circle(c, r, Color32::WHITE, Stroke::new(1.0, Color32::from_black_alpha(26)));
    icons::paint(&p, icons::CHEVRONS_LEFT_RIGHT, c, 19.0, Color32::from_rgb(0x16, 0x17, 0x18));
}

const BRANCH: &str = "history-branch";

/// How the design's own repository stands: the branch it is on, and its remote.
pub struct Stand {
    pub branch: Option<String>,
    /// It has a remote.
    pub shared: bool,
    /// Commits to push (none: the remote isn't known to have the branch), and to pull.
    pub up: Option<usize>,
    pub down: usize,
    /// What is going on between them, in words.
    pub syncing: Option<&'static str>,
}

impl Stand {
    pub fn tip(&self, branch: &str) -> String {
        let apart = match (self.shared, self.up) {
            (false, _) => "on this computer only".into(),
            (_, up) => standing(up.map(|up| (up, self.down))).0.to_lowercase(),
        };
        format!("Branch {branch}: {apart}")
    }
}

/// None: it has no repository of its own, or that was not read yet.
pub fn stand(app: &App) -> Option<Stand> {
    let st = &app.editor.history;
    if st.repo != Some(Repo::Own) || st.folder != folder_of(app) {
        return None;
    }
    let (up, down) = st.apart.map_or((None, 0), |a| (Some(a.0), a.1));
    // (With no version yet there is nothing to send.)
    let shared = st.origin.is_some() && !st.log.is_empty();
    Some(Stand { branch: st.branch.clone(), shared, up, down, syncing: st.syncing.as_ref().map(|s| doing(s.0)) })
}

/// Keep the repository read while another tab than History is shown.
pub fn look(app: &mut App, ctx: &egui::Context) {
    picked(app, ctx, BRANCH);
    if app.editor.tab == "history" || app.editor.tour {
        return;
    }
    let folder = folder_of(app);
    let now = ctx.input(|i| i.time);
    refresh(&mut app.editor.history, folder.as_deref(), now, false);
    finish_sync(app, ctx);
}

/// Push, or pull.
pub fn sync(app: &mut App, ctx: &egui::Context, push: bool) {
    start_sync(&mut app.editor.history, if push { Sync::Push } else { Sync::Pull }, ctx);
}

/// What was saved by hand is a commit of its own. (Not under an agent's hands: its files may be
/// half done.)
pub fn keep_version(app: &mut App, design: u32) {
    let Some(folder) = app.docs.get(&design).and_then(|d| d.path.parent()).map(Path::to_path_buf) else { return };
    if app.editor.chat.working_on(design) {
        return;
    }
    match vcs::keep_edits(&folder) {
        Ok(Some(_)) => bump(),
        Ok(None) => {}
        Err(e) => app.notify(format!("Couldn't commit your changes: {e}")),
    }
}

/// The menu of the branch the design is on, from `at`: the others, a new one, and the remote.
pub fn branch_menu(app: &mut App, ctx: &egui::Context, at: Pos2) {
    // (Not under an agent's hands: it would find other files than it left.)
    let busy = app.active.is_some_and(|d| app.editor.chat.working_on(d));
    let st = &app.editor.history;
    let mut acts: Vec<BranchAct> = vec![];
    let mut items: Vec<MenuItem> = vec![];
    for b in &st.branches {
        let on = st.branch.as_ref() == Some(b);
        items.push(MenuItem::new(icons::GIT_BRANCH, b).checked(on).disabled(busy && !on));
        acts.push(if on { BranchAct::None } else { BranchAct::Switch(b.clone()) });
    }
    if !st.log.is_empty() {
        items.extend([MenuItem::Sep, MenuItem::new(icons::PLUS, "New branch").disabled(busy)]);
        acts.extend([BranchAct::None, BranchAct::New]);
    }
    if !app.editor.tour {
        items.push(MenuItem::Sep);
        acts.push(BranchAct::None);
        if st.origin.is_some() {
            items.push(MenuItem::new(icons::ROTATE_CW, "Check the remote").disabled(st.syncing.is_some()));
            acts.push(BranchAct::Fetch);
        } else {
            items.push(MenuItem::new(icons::GLOBE, "Add remote"));
            acts.push(BranchAct::Origin);
        }
    }
    app.open_custom_menu(ctx, BRANCH, items, at, false);
    // (By what the menu showed: the repository may have been read again by the time one is picked.)
    app.editor.history.menu_branch = acts;
}

/// Do what was picked in the menu `key`: the branch's, or the remote's.
fn picked(app: &mut App, ctx: &egui::Context, key: &'static str) {
    let Some(k) = app.take_pick(key) else { return };
    let st = &mut app.editor.history;
    let Some(folder) = st.folder.clone() else { return };
    let act = std::mem::take(&mut st.menu_branch).into_iter().nth(k);
    // (What is typed for these is typed there.)
    if matches!(act, Some(BranchAct::New | BranchAct::Origin)) {
        app.editor.tab = "history";
    }
    let st = &mut app.editor.history;
    match (act.unwrap_or(BranchAct::None), st.origin.clone()) {
        (BranchAct::Switch(b), _) => switch_branch(app, &folder, &b),
        (BranchAct::New, _) => st.form = Some((Form::Branch(None), String::new())),
        (BranchAct::Origin, url) => st.form = Some((Form::Origin, url.unwrap_or_default())),
        (BranchAct::CopyOrigin, Some(url)) => ctx.copy_text(url),
        (BranchAct::Fetch, _) => start_sync(st, Sync::Fetch, ctx),
        (BranchAct::OpenOrigin, Some(url)) => open_external(&format!("https://{}", vcs::origin_label(&url))),
        (BranchAct::RemoveOrigin, _) => match vcs::set_origin(&folder, None) {
            Ok(()) => bump(),
            Err(e) => app.notify(format!("Couldn't remove the remote: {e}")),
        },
        _ => {}
    }
}

// ---------------------------------------------------------------- the repository

/// Send to the origin, or bring from it, off the UI thread.
fn start_sync(st: &mut HistoryState, what: Sync, ctx: &egui::Context) {
    let (Some(folder), Some(branch), None) = (st.folder.clone(), st.branch.clone(), &st.syncing) else { return };
    let (tx, rx) = mpsc::channel();
    let c = ctx.clone();
    let played = st.played;
    std::thread::Builder::new()
        .name("ploceus-git".into())
        .spawn(move || {
            if played {
                std::thread::sleep(std::time::Duration::from_millis(800));
            }
            let _ = tx.send(match what {
                Sync::Fetch if played => Ok(()),
                Sync::Push if played => vcs::play_origin(&folder, &branch, None),
                Sync::Pull if played => vcs::play_to(&folder, &branch, None),
                Sync::Fetch => vcs::fetch(&folder),
                Sync::Push => vcs::push(&folder, &branch),
                Sync::Pull => vcs::pull(&folder, &branch),
            });
            c.request_repaint();
        })
        .expect("spawn git");
    st.syncing = Some((what, rx));
}

/// Press Push, or Pull (the tour).
pub(crate) fn play_sync(app: &mut App, ctx: &egui::Context, push: bool) {
    app.editor.history.played = app.editor.tour;
    start_sync(&mut app.editor.history, if push { Sync::Push } else { Sync::Pull }, ctx);
}

fn finish_sync(app: &mut App, ctx: &egui::Context) {
    let Some((what, rx)) = &app.editor.history.syncing else { return };
    let done = match rx.try_recv() {
        Err(mpsc::TryRecvError::Empty) => return ctx.request_repaint_after(std::time::Duration::from_millis(100)),
        Err(mpsc::TryRecvError::Disconnected) => Err("git stopped".to_string()),
        Ok(done) => done,
    };
    let what = *what;
    app.editor.history.syncing = None;
    bump();
    match (what, done) {
        (Sync::Pull, Ok(())) => {
            // The open files are read again at once.
            for d in app.docs.values_mut() {
                d.touch();
            }
        }
        (_, Ok(())) => {}
        (Sync::Push, Err(e)) => app.notify(format!("Couldn't push: {e}.")),
        (Sync::Pull, Err(e)) => app.notify(format!("Couldn't pull: {e}.")),
        (Sync::Fetch, Err(e)) => app.notify(format!("Couldn't check the remote: {e}.")),
    }
}

fn doing(what: Sync) -> &'static str {
    match what {
        Sync::Fetch => "Checking…",
        Sync::Push => "Pushing…",
        Sync::Pull => "Pulling…",
    }
}

/// "2 commits".
pub fn commits(n: usize) -> String {
    format!("{n} commit{}", if n == 1 { "" } else { "s" })
}

/// How the branch stands with its remote, and the one thing to do about it.
fn standing(apart: Option<(usize, usize)>) -> (String, Option<Sync>) {
    match apart {
        None => ("Not pushed yet".into(), Some(Sync::Push)),
        Some((0, 0)) => ("Up to date".into(), None),
        Some((up, 0)) => (format!("{} to push", commits(up)), Some(Sync::Push)),
        Some((0, down)) => (format!("{} to pull", commits(down)), Some(Sync::Pull)),
        Some((up, down)) => (format!("{} to pull, {up} to push", commits(down)), Some(Sync::Pull)),
    }
}

/// The line about the repository, drawn as the answers in Checks are: where it is shared and how
/// it stands, and the button that pushes or pulls. A click on it adds a remote, or has all there
/// is to do with the one there is. Returns where it ends.
fn repository(app: &mut App, ui: &mut Ui, body: Rect, t: &Theme) -> f32 {
    const KEY: &str = "history-remote";
    let busy = app.active.is_some_and(|d| app.editor.chat.working_on(d));
    let unsaved = held_back(app).is_some();
    let st = &mut app.editor.history;
    let r = Rect::from_min_max(pos2(body.left() + PAD - 1.0, body.top()), pos2(body.right() - CARDS_R, body.top() + REPO));
    let cy = r.center().y;
    let resp = ui.interact(r.expand2(vec2(9.0, -2.0)), ui.scope_id().with("history-repo"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    let lit = widgets::hover_css(ui, &resp);
    let p = ui.painter().clone();
    p.rect_filled(r.expand2(vec2(9.0, -2.0)), cr(13.0), crate::theme::alpha(t.bg2, 0.6 * lit));

    let label = st.origin.as_deref().map(vcs::origin_label);
    let hub = label.as_deref().and_then(|l| l.strip_prefix("github.com/")).map(str::to_string);
    let icon = match (&label, &hub) {
        (_, Some(_)) => icons::brand(crate::brands::GITHUB),
        (Some(_), _) => icons::icon(icons::GLOBE),
        _ => icons::icon(icons::GIT_BRANCH),
    };
    let tile = Rect::from_min_size(pos2(r.left(), cy - 15.5), egui::Vec2::splat(31.0));
    p.rect_filled(tile, cr(10.0), widgets::lerp_color(t.bg2, t.bg3, lit));
    icons::paint(&p, icon, tile.center(), 15.0, widgets::lerp_color(t.text2, t.text, 0.4 + 0.6 * lit));
    icons::paint(&p, icons::CHEVRON_RIGHT, pos2(r.right() - 6.0 + 2.0 * lit, cy), 13.0, widgets::lerp_color(t.muted, t.text, lit));

    let mut right = r.right() - 25.0;
    let (title, says) = if label.is_none() {
        let g = galley(ui, "Add remote", sans(11.5, 560), t.text2);
        let tag = Rect::from_min_max(pos2(right - g.size().x - 16.0, cy - 10.5), pos2(right, cy + 10.5));
        p.rect_filled(tag, cr(10.5), widgets::lerp_color(t.bg2, t.bg3, lit));
        put(&p, tag.center(), Align2::CENTER_CENTER, g);
        right = tag.left();
        ("Git repository".to_string(), "On this computer only".to_string())
    } else {
        let (mut says, todo) = standing(st.apart);
        if let Some((what, _)) = &st.syncing {
            says = doing(*what).into();
            widgets::spinner(ui, pos2(right - 10.0, cy), 15.0, t.text2);
            right -= 22.0;
        } else if let Some(what) = todo.filter(|_| !st.log.is_empty()) {
            let pill = |label| Pill::new(label).height(28.0).pad(11.0).font(sans(12.5, 600)).icon_size(13.0);
            let (b, tip) = match what {
                Sync::Pull => (pill("Pull").icon(icons::ARROW_DOWN).enabled(!busy && !unsaved), if unsaved { "Save your changes first" } else { "Bring the remote's new commits here" }),
                _ => (pill("Push").icon(icons::ARROW_UP), "Send your commits to the remote"),
            };
            let w = b.width(ui);
            if b.show_in(ui, Rect::from_min_size(pos2(right - w, cy - 14.0), vec2(w, 28.0))).on_hover_text(tip).clicked() {
                start_sync(st, what, ui.ctx());
            }
            right -= w;
        }
        (hub.or(label.clone()).unwrap_or_default(), says)
    };
    let x = r.left() + 41.0;
    let room = (right - 8.0 - x).max(20.0);
    put(&p, pos2(x, cy - 9.5), Align2::LEFT_CENTER, widgets::galley_elide(ui, &title, sans(13.0, 600), t.text, room));
    put(&p, pos2(x, cy + 9.5), Align2::LEFT_CENTER, widgets::galley_elide(ui, &says, sans(12.5, 400), t.text2, room));
    widgets::hline(&p, body.left(), body.right(), r.bottom() + 5.5, t.line);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{title}: {says}")));
    if resp.clicked() && !st.played {
        if st.origin.is_some() {
            let items = vec![
                MenuItem::new(icons::ROTATE_CW, "Check for new commits").disabled(st.syncing.is_some()),
                MenuItem::new(icons::EXTERNAL_LINK, "Open in browser"),
                MenuItem::new(icons::COPY, "Copy address"),
                MenuItem::Sep,
                MenuItem::new(icons::PENCIL, "Change remote"),
                MenuItem::new(icons::TRASH2, "Remove remote").danger(),
            ];
            st.menu_branch = vec![BranchAct::Fetch, BranchAct::OpenOrigin, BranchAct::CopyOrigin, BranchAct::None, BranchAct::Origin, BranchAct::RemoveOrigin];
            app.open_custom_menu(ui.ctx(), KEY, items, pos2(r.right() + 9.0, r.bottom() + 2.0), true);
        } else {
            st.form = Some((Form::Origin, String::new()));
        }
    }
    picked(app, ui.ctx(), KEY);
    r.bottom() + 6.0 + 14.0
}

/// Put the design on `branch`: its files become that branch's.
fn switch_branch(app: &mut App, folder: &Path, branch: &str) {
    if let Some(e) = held_back(app) {
        return app.notify(e);
    }
    let entry = app.current().and_then(|p| p.file.clone());
    let rel = entry.as_deref().and_then(|f| f.strip_prefix(folder).ok()).map(Path::to_path_buf);
    match vcs::switch(folder, branch, rel.as_deref()) {
        Ok(()) => {
            end_preview(app);
            bump();
            // The open files are read again at once.
            for d in app.docs.values_mut() {
                d.touch();
            }
        }
        Err(e) => app.notify(format!("Couldn't switch to {branch}: {e}")),
    }
}

/// The panel's foot, about version `i`: who made it, what changed, and what can be
/// done with it. Returns its top.
fn foot(app: &mut App, ui: &mut Ui, body: Rect, i: usize, t: &Theme) -> f32 {
    let now = widgets::now(ui);
    let st = &mut app.editor.history;
    let Some(v) = st.log.get(i).cloned() else { return body.bottom() };
    let (x0, x1) = (body.left() + PAD - 1.0, body.right() - PAD);
    let w = x1 - x0;
    let newest = i == 0;
    // What was done: the start of the message (one line in a short window, which keeps its room
    // for the list), and all of it once opened, scrolled when it is long.
    let tight = body.height() < TIGHT;
    let text = if tight { String::new() } else { gist(&v.body) };
    let lines = if body.height() < 460.0 { 1 } else { 3 };
    let about = (!text.is_empty()).then(|| galley_lh(ui, &text, sans(13.5, 450), t.text2, w, 21.0, lines));
    let more = !tight && about.as_ref().map_or(!v.body.trim().is_empty(), |g| g.elided || v.body.trim().contains("\n\n"));
    let open = more && st.expanded.as_ref() == Some(&v.id);
    let k = widgets::tween(ui.ctx(), ui.scope_id().with(("history-more", &v.id)), if open { 1.0 } else { 0.0 }, 0.3, widgets::ease);
    let short_h = about.as_ref().map_or(0.0, |g| g.size().y);
    let full_h = if k > 0.0 { crate::chat::md_measure(ui, w - 6.0, &v.body, 13.5, 21.0 / 13.5) } else { 0.0 };
    // The files it changed, the first few by name.
    if !st.changed_in.contains_key(&v.id)
        && let Some(folder) = &st.folder
    {
        let of = vcs::changed_in(folder, &v.id).unwrap_or_default();
        st.changed_in.insert(v.id.clone(), of);
    }
    let files = st.changed_in.get(&v.id).cloned().unwrap_or_default();
    let named = if body.height() < 460.0 { 0 } else { 3 };
    let files_h = if tight { 0.0 } else { files_height(&files, named) };
    let fixed = 18.0 + 30.0 + 14.0 + if more { 26.0 } else { 0.0 } + if files_h > 0.0 { files_h + OVER_FILES + UNDER_LINE } else { 0.0 } + 16.0 + 36.0 + 16.0;
    // (The list keeps room for a card.)
    let long_h = full_h.min(body.height() - fixed - 160.0).max(short_h);
    let text_h = short_h + (long_h - short_h) * k;
    let h = fixed + text_h - if text_h == 0.0 && !more { 14.0 } else { 0.0 };
    let top = body.bottom() - h;
    let p = ui.painter().clone();
    widgets::hline(&p, body.left(), body.right(), top + 0.5, t.line);

    // Who: their initials, their name, and the agent. (Its id is on its card, and in the menu.)
    let cy = top + 18.0 + 15.0;
    p.circle_filled(pos2(x0 + 13.0, cy), 13.0, t.bg2);
    put(&p, pos2(x0 + 13.0, cy), Align2::CENTER_CENTER, galley(ui, initials(&v.author), sans(10.5, 700), t.text));
    let you = st.me.as_ref().is_some_and(|m| !m.1.is_empty() && m.1 == v.email);
    let mut job = egui::text::LayoutJob::default();
    job.append(if you { "You" } else { &v.author }, 0.0, egui::TextFormat::simple(sans(13.5, 620), t.text));
    if let Some(a) = &v.agent {
        job.append(&format!("with {}", agent_name(a)), 6.0, egui::TextFormat::simple(sans(13.5, 480), t.muted));
    }
    job.wrap = egui::text::TextWrapping::truncate_at_width((x1 - (x0 + 34.0)).max(20.0));
    let g = ui.fonts_mut(|f| f.layout_job(job));
    put(&p, pos2(x0 + 34.0, cy), Align2::LEFT_CENTER, g);
    let mut y = top + 18.0 + 30.0;
    if text_h > 0.0 || more {
        y += 14.0;
    }
    let area = Rect::from_min_size(pos2(x0, y), vec2(w, text_h));
    if k > 0.0 {
        let mut mui = widgets::child(ui, area.with_max_x(x1 + 12.0), "history-message");
        mui.set_clip_rect(mui.max_rect().intersect(ui.clip_rect()));
        egui::ScrollArea::vertical().id_salt(("history-message", &v.id)).auto_shrink([false, false]).show(&mut mui, |ui| {
            let at = ui.max_rect().min;
            let p = ui.painter().clone();
            crate::chat::md(ui, &p, at, w - 6.0, &v.body, 13.5, 21.0 / 13.5, t.text2);
            ui.allocate_rect(Rect::from_min_size(at, vec2(w, full_h)), Sense::hover());
        });
    } else if let Some(g) = about {
        put(&p, area.min, Align2::LEFT_TOP, g);
    }
    y += text_h;
    if more {
        let g = galley(ui, if open { "Show less" } else { "Read more" }, sans(13.5, 600), t.text);
        let r = Rect::from_min_size(pos2(x0, y + 5.0), vec2(g.size().x, 21.0));
        let resp = widgets::click_area(ui, r.expand2(vec2(6.0, 3.0)), "history-read-more");
        put(&p, r.left_center(), Align2::LEFT_CENTER, g);
        if widgets::hover(ui, &resp) > 0.0 {
            p.hline(r.x_range(), r.bottom() - 1.0, Stroke::new(1.0, t.text.gamma_multiply(widgets::hover(ui, &resp))));
        }
        if resp.clicked() {
            st.expanded = (!open).then(|| v.id.clone());
            st.expanded_at = now;
        }
        y += 26.0;
    }

    if files_h > 0.0 {
        // (Parted from what was said of it.)
        y += OVER_FILES;
        widgets::hline(&p, x0, x1, y + 0.5, t.line);
        y += UNDER_LINE;
        files_list(ui, t, Rect::from_min_size(pos2(x0, y), vec2(w, files_h)), &files, named);
        y += files_h;
    }

    // Compare and Restore, sharing the row with the rest there is to do. The newest is what the
    // design is: there is nothing to bring back, only what it changed.
    y += 16.0;
    let wide = w - 9.0 - 36.0;
    let half = (w - 9.0 - 40.0) / 2.0;
    let at = pos2(x1 - 16.0, y + 18.0);
    let rest = widgets::IconBtn::new(icons::ELLIPSIS).size(36.0).show(ui, at, "history-more").on_hover_text("More");
    let comparing = st.compare;
    let first = if comparing { Pill::new("Done").icon(icons::CHECK) } else { Pill::new(if newest { "Compare with previous" } else { "Compare" }).icon(icons::SQUARE_SPLIT) };
    let first = first.enabled(comparing || !newest || st.log.len() > 1).height(36.0);
    let first = first.show_in(ui, Rect::from_min_size(pos2(x0, y), vec2(if newest { wide } else { half }, 36.0)));
    let first = first.on_hover_text(if comparing { "Stop comparing" } else if newest { "See what this version changed" } else { "Compare this version with the current design" });
    let second = (!newest).then(|| {
        let b = Pill::new("Restore").primary().icon(icons::ROTATE_CCW).height(36.0);
        b.show_in(ui, Rect::from_min_size(pos2(x0 + half + 9.0, y), vec2(half, 36.0))).on_hover_text("Bring this version's files back, as a new version")
    });
    if first.clicked() {
        if comparing {
            st.compare = false;
        } else {
            compare(st, i, now);
        }
    }
    if second.is_some_and(|r| r.clicked()) {
        restore_version(app, &v);
    }
    if rest.clicked() {
        version_menu(app, ui.ctx(), i, pos2(x1, y - 6.0), true);
    }
    top
}

const FILE: f32 = 22.0;
/// The room over the line above the files, and under it (a file's own row has some too).
const OVER_FILES: f32 = 15.0;
const UNDER_LINE: f32 = 11.0;

fn files_height(files: &[Changed], named: usize) -> f32 {
    FILE * if files.len() > named && (named == 0 || files.len() > named + 1) { named + 1 } else { files.len() } as f32
}

/// The files changed, a line each: the first `named` by name, and how many more there are.
fn files_list(ui: &Ui, t: &Theme, r: Rect, files: &[Changed], named: usize) {
    let p = ui.painter();
    let rows = (r.height() / FILE).round() as usize;
    let whole = rows == files.len() && named > 0;
    for (i, y) in (0..rows).map(|i| (i, r.top() + (i as f32 + 0.5) * FILE)) {
        let rest = &files[i..];
        let more = !whole && i + 1 == rows;
        let of = if more { rest } else { &rest[..1] };
        let sum = |f: fn((usize, usize)) -> usize| of.iter().filter_map(|c| c.lines).map(f).sum::<usize>();
        let (added, removed) = (sum(|l| l.0), sum(|l| l.1));
        let mut x = r.right();
        if !more && of[0].what == What::Removed {
            x = put(p, pos2(x, y), Align2::RIGHT_CENTER, galley(ui, "Deleted", sans(12.0, 500), t.muted)).left() - 10.0;
        } else {
            for (n, sign, c) in [(removed, '−', t.bad), (added, '+', t.ok)] {
                if n > 0 {
                    x = put(p, pos2(x, y), Align2::RIGHT_CENTER, galley(ui, format!("{sign}{n}"), mono(12.0, 500), c)).left() - 7.0;
                }
            }
        }
        let name = match (more, i) {
            (false, _) => of[0].path.clone(),
            (_, 0) => format!("{} file{} changed", of.len(), if of.len() == 1 { "" } else { "s" }),
            _ => format!("{} more", of.len()),
        };
        let name = widgets::galley_elide(ui, &name, sans(13.0, 500), if more { t.muted } else { t.text2 }, (x - 4.0 - r.left()).max(20.0));
        put(p, pos2(r.left(), y), Align2::LEFT_CENTER, name);
    }
}

/// All there is to do with version `i`, in a menu.
fn version_menu(app: &mut App, ctx: &egui::Context, i: usize, at: Pos2, right: bool) {
    let busy = app.active.is_some_and(|d| app.editor.chat.working_on(d));
    let st = &app.editor.history;
    let Some(v) = st.log.get(i) else { return };
    let mut acts = vec![];
    if i != 0 {
        acts.extend([Act::Preview, Act::Compare, Act::Restore]);
    }
    acts.push(Act::Branch);
    if chat_of(v).is_some() {
        acts.push(Act::OpenChat);
    }
    if online(st, i).is_some() {
        acts.push(Act::OpenOnline);
    }
    acts.extend([Act::CopyMessage, Act::CopyId]);
    let items = acts
        .iter()
        .map(|a| match a {
            Act::Preview => MenuItem::new(icons::EYE, "Preview"),
            Act::Compare => MenuItem::new(icons::SQUARE_SPLIT, "Compare with current"),
            Act::Restore => MenuItem::new(icons::ROTATE_CCW, "Restore this version"),
            Act::Branch => MenuItem::new(icons::GIT_BRANCH, "New branch from here").disabled(busy),
            Act::OpenChat => MenuItem::new(icons::MESSAGE_SQUARE, "Open the chat"),
            Act::OpenOnline => MenuItem::new(icons::EXTERNAL_LINK, "View on GitHub"),
            Act::CopyMessage => MenuItem::new(icons::COPY, "Copy message"),
            Act::CopyId => MenuItem::new(icons::COPY, "Copy commit id"),
        })
        .collect();
    app.open_custom_menu(ctx, "history-version", items, at, right);
    app.editor.history.menu_for = Some((i, acts));
}

/// Version `i`'s page on GitHub, once it has been pushed there.
fn online(st: &HistoryState, i: usize) -> Option<String> {
    let label = vcs::origin_label(st.origin.as_deref().filter(|_| !st.played)?);
    let pushed = st.apart.is_some_and(|(up, _)| i >= up);
    (pushed && label.starts_with("github.com/")).then(|| format!("https://{label}/commit/{}", st.log[i].id))
}

/// Show the chat version `v` was made in.
fn show_chat(app: &mut App, v: &Version) {
    let Some(id) = app.active else { return };
    if chat_of(v).is_some_and(|thread| app.editor.chat.open_thread(id, thread)) {
        app.editor.side_open = true;
    } else {
        app.notify("That chat isn't on this computer.".into());
    }
}

/// What is typed under the header, the origin's address or a new branch's name: the field, and
/// its buttons. Returns where the list starts.
fn form(app: &mut App, ui: &mut Ui, body: Rect, t: &Theme) -> f32 {
    let top = body.top();
    let x0 = body.left() + PAD - 1.0;
    let w = body.right() - CARDS_R - x0;
    let Some((what, _)) = app.editor.history.form.clone() else { return body.top() };
    let (title, hint, does) = match what {
        Form::Origin => ("Remote repository address", "git@github.com:you/design.git", "Save"),
        Form::Branch(None) => ("New branch", "wider-arm", "Create"),
        Form::Branch(Some(_)) => ("New branch from this version", "wider-arm", "Create"),
    };
    widgets::text(ui, ui.painter(), pos2(x0, top + 8.0), Align2::LEFT_CENTER, title, sans(12.0, 600), t.text2);
    let field = Rect::from_min_size(pos2(x0, top + 22.0), vec2(w, 34.0));
    ui.painter().rect(field, cr(10.0), t.bg, Stroke::new(1.0, t.line2), StrokeKind::Inside);
    let st = &mut app.editor.history;
    let Some((_, text)) = st.form.as_mut() else { return body.top() };
    let id = ui.scope_id().with("history-field");
    let mut fui = widgets::child(ui, field.shrink2(vec2(12.0, 0.0)), "history-field-ui");
    let edit = egui::TextEdit::singleline(text)
        .id(id)
        .frame(egui::Frame::NONE)
        .font(sans(13.0, 500))
        .text_color(t.text)
        .hint_text(hint)
        .desired_width(field.width() - 24.0)
        .align(egui::Align2::LEFT_CENTER)
        .min_size(vec2(0.0, 34.0));
    let resp = fui.add(edit);
    if !resp.has_focus() && !ui.ctx().memory(|m| m.focused().is_some()) {
        resp.request_focus();
    }
    let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
    let esc = ui.input(|i| i.key_pressed(Key::Escape));
    let by = field.bottom() + 10.0;
    let save = widgets::Pill::new(does).primary().height(30.0).pad(13.0).font(sans(12.5, 600));
    let sw = save.width(ui);
    let cancel = widgets::Pill::new("Cancel").height(30.0).pad(13.0).font(sans(12.5, 560));
    let cw = cancel.width(ui);
    let saved = save.show_in(ui, Rect::from_min_size(pos2(x0 + w - sw, by), vec2(sw, 30.0))).clicked();
    let cancelled = cancel.show_in(ui, Rect::from_min_size(pos2(x0 + w - sw - 8.0 - cw, by), vec2(cw, 30.0))).clicked();
    let bottom = by + 30.0 + 14.0;
    widgets::hline(ui.painter(), body.left(), body.right(), bottom - 0.5, t.line);
    let bottom = bottom + 14.0;
    let st = &mut app.editor.history;
    if cancelled || esc {
        st.form = None;
    } else if saved || enter {
        let Some((what, text)) = st.form.take() else { return bottom };
        let Some(folder) = st.folder.clone() else { return bottom };
        let done = match &what {
            Form::Origin => vcs::set_origin(&folder, Some(text.trim()).filter(|t| !t.is_empty())).map_err(|e| format!("Couldn't set the remote: {e}")),
            Form::Branch(at) => new_branch(app, &folder, &vcs::branch_name(&text), at.as_deref()).map_err(|e| format!("Couldn't start the branch: {e}.")),
        };
        match done {
            Ok(()) => bump(),
            Err(e) => {
                app.editor.history.form = Some((what, text));
                app.notify(e);
            }
        }
    }
    bottom
}

/// Why the design's files cannot be others now: its edits, which are not in them, would be lost. (One
/// that is saved nowhere has all of them in its own.)
fn held_back(app: &App) -> Option<String> {
    let id = app.active?;
    (app.unsaved(id) && !app.is_nowhere(id)).then(|| "Save your changes first: the files are about to be other ones".into())
}

/// Start a branch, at version `at` or where the design is, and go to it.
fn new_branch(app: &mut App, folder: &Path, name: &str, at: Option<&str>) -> vcs::Result<()> {
    if at.is_some() && let Some(e) = held_back(app) {
        return Err(e);
    }
    let entry = app.current().and_then(|p| p.file.clone());
    let rel = entry.as_deref().and_then(|f| f.strip_prefix(folder).ok());
    vcs::start_branch(folder, name, at, rel)?;
    if at.is_some() {
        end_preview(app);
        // The open files are read again at once.
        for d in app.docs.values_mut() {
            d.touch();
        }
    }
    Ok(())
}

/// What the chat asks for of the design's versions.
pub fn from_chat(app: &mut App, act: crate::chat::Versions) {
    use crate::chat::Versions;
    let Some(folder) = folder_of(app) else { return };
    let log = vcs::log(&folder, MAX_VERSIONS).unwrap_or_default();
    let show = |app: &mut App, id: &str| {
        if let Some(i) = log.iter().position(|v| v.id == id) {
            preview(app, i, true);
            bump();
            app.editor.go("history");
        } else {
            app.notify("That version is not in this design's history anymore".into());
        }
    };
    match act {
        Versions::Compare(id) => show(app, &id),
        Versions::Back { design, thread, is, to } => {
            // Taking a turn back would take with it what was done since. (The app's own data is not
            // that, in a repository that does not ignore it.)
            let touched = vcs::changes(&folder).iter().any(|c| !c.path.starts_with(".ploceus/"));
            if log.first().is_none_or(|v| v.id != is && v.restored.as_ref() != Some(&is)) || touched {
                app.notify("The design has changed since. Here is how it was: restore it if you still want to".into());
                show(app, &to);
            } else if let Some(v) = log.iter().find(|v| v.id == to).cloned() {
                app.editor.history.folder = Some(folder);
                if restore_version(app, &v) {
                    app.editor.chat.undid(design, thread);
                }
            }
        }
    }
}

/// Restore `v`: its files come back as a new version, and the preview ends.
fn restore_version(app: &mut App, v: &Version) -> bool {
    let st = &mut app.editor.history;
    st.selected = None;
    st.expanded = None;
    let Some(folder) = st.folder.clone() else { return false };
    // (What an agent did is in the files, and can go back.)
    if app.active.and_then(|id| app.docs.get(&id)).is_some_and(|d| d.dirty()) {
        app.notify("Save your changes first: restoring would write over them.".into());
        return false;
    }
    let d = day(v.time);
    let d = d.split(',').next().unwrap_or("");
    let label = match d {
        "Today" => clock(v.time),
        "Yesterday" => format!("yesterday {}", clock(v.time)),
        d => format!("{d} {}", clock(v.time)),
    };
    match vcs::restore(&folder, &v.id, &label) {
        Ok(_) => {
            bump();
            // The open files are read again at once.
            for d in app.docs.values_mut() {
                d.touch();
            }
            true
        }
        Err(e) => {
            app.notify(format!("Couldn't restore that version: {e}"));
            false
        }
    }
}

fn versions_list(app: &mut App, ui: &mut Ui, rect: Rect) {
    let t = theme(ui.ctx());
    let Some(project) = app.current().cloned() else { return };
    let now = widgets::now(ui);

    // `.version { animation: rise }` plays when the list mounts.
    let st = &mut app.editor.history;
    let pass = ui.ctx().cumulative_pass_nr();
    let continuous = st.last_pass + 1 >= pass && st.last_pass != 0;
    let tab_fade = ui.opacity() < 0.999;
    let entered = match st.list_for {
        Some(id) if id == project.id => !continuous && !tab_fade,
        Some(_) => continuous || !tab_fade,
        None => !tab_fade,
    };
    if entered || motion::debug_enter(ui) {
        st.enter_at = now;
    }
    st.list_for = Some(project.id);
    st.last_pass = pass;
    let enter_at = st.enter_at;

    let mut ui = widgets::child(ui, rect, "history-pane");
    let why = match st.repo.clone() {
        Some(Repo::Own) if !st.log.is_empty() => None,
        Some(Repo::Own) => Some(Empty::NoVersions),
        Some(Repo::Inside(top)) => Some(Empty::Inside(top)),
        Some(Repo::None) => Some(Empty::Off),
        None => Some(Empty::NoFolder),
    };
    if let Some(why) = why {
        empty(app, &mut ui, rect, &t, why);
        return;
    }

    // Thumbnails of the versions built so far (drawn once each).
    if let (Some(renderer), Some(rs), Some(entry)) = (app.renderer.as_mut(), app.rs.as_ref(), project.file.as_deref()) {
        let ppp = crate::thumb_cache::ppp(ui.ctx());
        let st = &mut app.editor.history;
        let todo: Vec<(String, ModelKind)> = st
            .builds
            .iter()
            .filter_map(|(id, b)| match b {
                VBuild::Ready(k) if !st.thumbs.contains_key(id) && has_parts(*k) => Some((id.clone(), *k)),
                _ => None,
            })
            .collect();
        for (id, k) in todo {
            let (target, size) = renderer.thumbnail(rs, k, project.theme, THUMB_PT, ppp);
            crate::thumb_cache::store(rs, &target, &thumb_key(&id, entry, project.theme, ppp));
            // Only a previewed version's model is drawn again; the rest are rebuilt
            // into the renderer if they ever are.
            if st.selected.as_deref() != Some(id.as_str()) {
                renderer.forget(k);
            }
            if let Some(pic) = crate::thumb_cache::Pic::from_target(target, size) {
                st.thumbs.insert(id, pic);
            }
        }
    }

    let st = &app.editor.history;
    let list = st.log.clone();
    let selected = st.selected.as_ref().and_then(|s| list.iter().position(|v| &v.id == s));
    let mut clicked: Option<(usize, Option<Act>)> = None;
    let mut menu_req: Option<(usize, Pos2)> = None;

    // rise: opacity 0 → 1, translateY(8px) → none, 0.35s --ease, fill both.
    let rise = motion::keyframe(&ui, enter_at, 0.35, motion::ease);
    let days: Vec<String> = list.iter().map(|v| day(v.time)).collect();

    // A card's height, the middle of its picture, and where its words start.
    const CARD_H: f32 = 108.0;
    const PIC_X: f32 = 47.0;
    const TEXT_X: f32 = 96.0;
    const GAP: f32 = 12.0;
    egui::ScrollArea::vertical().id_salt("history-scroll").auto_shrink([false, false]).show(&mut ui, |ui| {
        let origin = ui.max_rect().min;
        let (left, right) = (origin.x - 1.0 + CARDS, origin.x + rect.width() - CARDS_R);
        let dy = 8.0 * (1.0 - rise);
        let p = ui.painter().clone();
        let mut rp = p.clone();
        rp.multiply_opacity(rise);

        // Where everything is: a heading for each day, its cards, and a ruler beside them.
        let mut y = origin.y + 2.0;
        let mut cards: Vec<(usize, Rect)> = vec![];
        let mut days_at: Vec<(f32, f32)> = vec![];
        for i in 0..list.len() {
            if i == 0 || days[i - 1] != days[i] {
                y += if i == 0 { 0.0 } else { 10.0 };
                put(&p, pos2(origin.x - 1.0 + PAD, y + HEAD_LH / 2.0), Align2::LEFT_CENTER, widgets::caps(ui, &days[i], &t));
                y += HEAD_LH + 14.0;
                days_at.push((y, y));
            }
            cards.push((i, Rect::from_min_max(pos2(left, y + dy), pos2(right, y + dy + CARD_H))));
            if let Some(d) = days_at.last_mut() {
                d.1 = y + CARD_H;
            }
            y += CARD_H + GAP;
        }
        ui.allocate_rect(Rect::from_min_max(origin, pos2(ui.max_rect().right(), y + 8.0)), Sense::hover());

        // The ruler: a line every so often, each fifth a long one.
        let rail = origin.x - 1.0 + RAIL;
        for (a, b) in days_at {
            for n in 0..((b - a - 8.0) / TICK) as usize + 1 {
                let ty = a + 5.0 + n as f32 * TICK;
                let (len, c) = if n % 5 == 4 { (13.0, t.muted) } else { (6.5, t.line2) };
                rp.hline(rail - len..=rail, ty, Stroke::new(1.0, c));
            }
        }
        // Its marker, at the version picked (the newest when none is).
        let picked = cards.iter().find(|c| c.0 == selected.unwrap_or(0)).map(|c| c.1);
        if let Some(r) = picked {
            let my = origin.y + widgets::tween(ui.ctx(), ui.scope_id().with("history-marker"), r.center().y - dy - origin.y, 0.32, widgets::ease);
            let (x0, x1, h) = (rail - 16.0, rail + 3.0, 7.0);
            // (Past its corners the page shows, so that no line touches it.)
            rp.rect_filled(Rect::from_min_max(pos2(x0 - 1.0, my - h - 2.0), pos2(x1 + 1.0, my + h + 2.0)), 0.0, t.bg);
            widgets::ruler_marker(&rp, pos2(x1, my), vec2(1.0, 0.0), t.accent);
        }

        for (i, r) in cards {
            let v = &list[i];
            let id = ui.scope_id().with(("version", &v.id));
            let resp = ui.interact(r, id, Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
            if resp.clicked() {
                clicked = Some((i, None));
            }
            if resp.secondary_clicked() {
                menu_req = Some((i, resp.interact_pointer_pos().unwrap_or(r.center())));
            }
            let st = &app.editor.history;
            if st.expanded.as_ref() == Some(&v.id) && now - st.expanded_at < 0.5 {
                ui.scroll_to_rect_animation(r.expand(12.0), None, egui::style::ScrollAnimation::none());
            }
            if !ui.is_rect_visible(r.expand(20.0)) {
                continue;
            }
            let chosen = selected.unwrap_or(0) == i;
            let hovered = ui.rect_contains_pointer(r) || motion::debug_hover(ui, i);
            let ring = motion::scalar(ui, id.with("ring"), if chosen { 1.0 } else { 0.0 }, 0.2, motion::ease);
            let bg = motion::color(ui, id.with("bg"), if hovered && !chosen { t.bg1 } else { t.bg }, 0.16, motion::ease);
            let round = cr(20.0);
            rp.rect(r, round, bg, Stroke::new(1.0 + ring, widgets::lerp_color(t.line2, t.text, ring)), StrokeKind::Inside);

            // The picture: the design alone. The current version's is the live render.
            let st = &app.editor.history;
            let at = Rect::from_center_size(pos2(r.left() + PIC_X, r.center().y), egui::Vec2::splat(THUMB_PT));
            let live = (i == 0).then(|| crate::drive_thumbs::get(&project)).flatten();
            let thumb = match (st.thumbs.get(&v.id), live, st.builds.get(&v.id)) {
                (Some(pic), _, _) => Some(Thumb::Image(pic.tex, pic.size)),
                (None, Some((tex, size)), _) => Some(Thumb::Image(tex, size)),
                (None, None, Some(VBuild::Ready(_) | VBuild::Failed(_))) => None,
                _ if i < BUILD_AHEAD || selected == Some(i) => Some(Thumb::Loading),
                _ => None,
            };
            match thumb {
                Some(th) => crate::home::paint_thumb(&rp, th, at, THUMB_PT * 0.5),
                None => icons::paint(&rp, icons::icon(icons::BOX).stroke(1.6), at.center(), 26.0, t.muted),
            }

            // When, whether it is the current one, and what was done.
            let x = r.left() + TEXT_X;
            let w = r.right() - 14.0 - x;
            let title = clamp2(ui, &v.summary, sans(14.5, 600), t.text, w);
            let row = 18.0;
            let block = row + 3.0 + title.size().y;
            let ty = r.center().y - block / 2.0;
            let c = ty + row / 2.0;
            let mut tr = widgets::text(ui, &rp, pos2(x, c), Align2::LEFT_CENTER, &clock(v.time), sans(13.0, 500), t.muted);
            if i == 0 {
                rp.vline(tr.right() + 10.0, c - 6.0..=c + 6.0, Stroke::new(1.0, t.line2));
                tr = widgets::text(ui, &rp, pos2(tr.right() + 20.0, c), Align2::LEFT_CENTER, "Current", sans(13.0, 580), t.text);
            }
            // (In a narrow card there may be no room for its id beside them: it is in the menu.)
            let id = galley(ui, &v.id[..v.id.len().min(7)], mono(11.5, 450), t.muted);
            if tr.right() + 8.0 + id.size().x <= r.right() - 14.0 {
                put(&rp, pos2(r.right() - 14.0, c), Align2::RIGHT_CENTER, id);
            }
            put(&rp, pos2(x, ty + row + 3.0), Align2::LEFT_TOP, title);
        }
    });

    // Context menu.
    if let Some((i, pos)) = menu_req {
        version_menu(app, ui.ctx(), i, pos, false);
    }
    if let Some(k) = app.take_pick("history-version")
        && let Some((i, acts)) = app.editor.history.menu_for.take()
        && let Some(v) = list.get(i)
    {
        match acts.get(k) {
            Some(Act::CopyMessage) => ui.ctx().copy_text(if v.body.is_empty() { v.summary.clone() } else { format!("{}\n\n{}", v.summary, v.body) }),
            Some(Act::CopyId) => ui.ctx().copy_text(v.id.clone()),
            Some(Act::Restore) => _ = restore_version(app, v),
            Some(Act::Branch) => {
                let at = (i > 0).then(|| v.id.clone());
                app.editor.history.form = Some((Form::Branch(at), String::new()));
            }
            Some(Act::OpenOnline) => {
                if let Some(url) = online(&app.editor.history, i) {
                    open_external(&url);
                }
            }
            Some(a) => clicked = Some((i, Some(*a))),
            None => {}
        }
    }

    if let Some((i, act)) = clicked {
        // The newest version is the current design.
        let pick = if i == 0 { None } else { Some(list[i].id.clone()) };
        let st = &mut app.editor.history;
        match act {
            None => {
                st.selected = pick;
            }
            Some(Act::Preview) => {
                st.selected = pick;
                st.compare = false;
            }
            Some(Act::Compare) => compare(st, i, now),
            Some(Act::OpenChat) => show_chat(app, &list[i]),
            _ => {}
        }
    }
}

/// `-webkit-line-clamp: 2`: two rows, the second cut at a word with an ellipsis.
fn clamp2(ui: &Ui, text: &str, font: egui::FontId, color: Color32, width: f32) -> std::sync::Arc<egui::Galley> {
    let full = galley_lh(ui, text, font.clone(), color, width, LINE, usize::MAX);
    if full.rows.len() <= 2 {
        return full;
    }
    let mut cuts: Vec<usize> = text.char_indices().filter(|(_, c)| *c == ' ').map(|(i, _)| i).collect();
    cuts.extend(text.char_indices().filter(|(_, c)| *c == '-').map(|(i, _)| i + 1));
    cuts.sort_unstable();
    if cuts.is_empty() {
        return galley_lh(ui, text, font, color, width, LINE, 2);
    }
    let cand = |n: usize| format!("{}…", text[..cuts[n]].trim_end());
    let fits = |n: usize| galley_lh(ui, &cand(n), font.clone(), color, width, LINE, usize::MAX).rows.len() <= 2;
    let (mut lo, mut hi) = (0usize, cuts.len());
    while lo + 1 < hi {
        let mid = (lo + hi) / 2;
        if fits(mid) {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    galley_lh(ui, &cand(lo), font, color, width, LINE, 2)
}

enum Empty {
    /// A design with no file yet.
    NoFolder,
    /// The folder isn't a repository.
    Off,
    /// The folder is inside another repository (its top).
    Inside(PathBuf),
    /// A repository with no versions yet.
    NoVersions,
}

/// What History is for, when it has nothing to show, with a button where there is something to do.
fn empty(app: &mut App, ui: &mut Ui, rect: Rect, t: &Theme, why: Empty) {
    let folder = app.editor.history.folder.clone();
    let p = ui.painter().clone();
    let top = rect.top() + 6.0 + 50.0;
    icons::paint(&p, icons::icon(icons::HISTORY).stroke(1.5), pos2(rect.center().x, top + 13.0), 26.0, t.muted);
    let text = match &why {
        Empty::NoFolder => "This design has no folder yet. Once it is saved, every change the agent makes is a commit here.".to_string(),
        Empty::Off => format!(
            "Ploceus keeps a design's versions with git, in its folder. Start a repository in {}, and every change the agent makes is a commit here, with a message it writes.",
            folder.as_ref().map(|f| f.display().to_string()).unwrap_or_default()
        ),
        Empty::Inside(top) => format!("This design's folder is part of the git repository at {}. Ploceus keeps history only for designs in a folder of their own, so it leaves that repository alone.", top.display()),
        Empty::NoVersions => "No commits yet. Every change the agent makes is a commit here, with a message it writes.".to_string(),
    };
    let mut job = egui::text::LayoutJob::default();
    job.append(&text, 0.0, egui::TextFormat { font_id: sans(13.0, 500), color: t.muted, line_height: Some(13.0 * 1.55), ..Default::default() });
    job.wrap.max_width = rect.width() - 20.0 - 36.0;
    job.halign = egui::Align::Center;
    let g = ui.fonts_mut(|f| f.layout_job(job));
    let gh = g.size().y;
    p.galley(pos2(rect.center().x, top + 26.0 + 10.0), g, t.muted);
    let by = top + 26.0 + 10.0 + gh + 18.0;
    let (label, icon, turn_on) = match why {
        Empty::Off => ("Start a git repository", icons::GIT_BRANCH, true),
        Empty::NoVersions => ("Commit", icons::CHECK, false),
        _ => return,
    };
    let Some(folder) = folder else { return };
    let b = widgets::Pill::new(label).primary().icon(icon).height(34.0).pad(15.0).font(sans(13.0, 600)).icon_size(14.0);
    let w = b.width(ui);
    if b.show_in(ui, Rect::from_min_size(pos2(rect.center().x - w / 2.0, by), vec2(w, 34.0))).clicked() {
        let res = if turn_on { vcs::init(&folder, Some("Start keeping history")) } else { vcs::commit_all(&folder, "Save the design\n").map(|_| ()) };
        match res {
            Ok(()) => bump(),
            Err(e) => app.notify(format!("Couldn't commit: {e}")),
        }
    }
}

/// CSS timing: cubic-bezier curves, transitions (retargeting from the current
/// value, with the CSS reversing-shortening rule) and keyframe progress.
/// `PLOCEUS_ANIM_FREEZE=<secs>` stops every animation that many seconds in, for
/// screenshots mid-animation; `PLOCEUS_ANIM_ENTER=1` replays the mount animations
/// and `PLOCEUS_ANIM_POKE=1` hovers/toggles things a few frames in.
pub(crate) mod motion {
    use egui::{Color32, Id, Ui};
    use std::sync::OnceLock;

    /// `cubic-bezier(x1, y1, x2, y2)` at progress `x`.
    pub fn bezier(x1: f32, y1: f32, x2: f32, y2: f32, x: f32) -> f32 {
        if x <= 0.0 {
            return 0.0;
        }
        if x >= 1.0 {
            return 1.0;
        }
        let c = |a: f32, b: f32, s: f32| 3.0 * a * s * (1.0 - s) * (1.0 - s) + 3.0 * b * s * s * (1.0 - s) + s * s * s;
        let dc = |a: f32, b: f32, s: f32| 3.0 * a * (1.0 - s) * (1.0 - s) + 6.0 * (b - a) * s * (1.0 - s) + 3.0 * (1.0 - b) * s * s;
        // Newton, falling back to bisection.
        let mut s = x;
        for _ in 0..8 {
            let d = dc(x1, x2, s);
            if d.abs() < 1e-6 {
                break;
            }
            s -= (c(x1, x2, s) - x) / d;
        }
        if !(0.0..=1.0).contains(&s) || (c(x1, x2, s) - x).abs() > 1e-4 {
            let (mut lo, mut hi) = (0.0f32, 1.0f32);
            for _ in 0..30 {
                s = (lo + hi) / 2.0;
                if c(x1, x2, s) < x {
                    lo = s;
                } else {
                    hi = s;
                }
            }
        }
        c(y1, y2, s)
    }

    /// `--ease`: cubic-bezier(0.22, 1, 0.36, 1).
    pub fn ease(x: f32) -> f32 {
        bezier(0.22, 1.0, 0.36, 1.0, x)
    }
    fn env_f(name: &str) -> Option<f32> {
        std::env::var(name).ok().and_then(|v| v.parse().ok())
    }
    fn freeze() -> Option<f32> {
        static F: OnceLock<Option<f32>> = OnceLock::new();
        *F.get_or_init(|| env_f("PLOCEUS_ANIM_FREEZE"))
    }
    /// The time the first debug trigger fired; only animations started since freeze.
    static EPOCH: std::sync::Mutex<Option<f64>> = std::sync::Mutex::new(None);
    fn mark(now: f64) {
        let mut e = EPOCH.lock().unwrap();
        if e.is_none() {
            *e = Some(now);
        }
    }
    /// Seconds since `start` (held at the freeze point for debug-triggered animations).
    pub fn age(now: f64, start: f64) -> f32 {
        let a = (now - start) as f32;
        match (freeze(), *EPOCH.lock().unwrap()) {
            (Some(f), Some(e)) if start >= e => a.min(f),
            _ => a,
        }
    }
    /// Whether a debug freeze (`PLOCEUS_ANIM_FREEZE`) holds this animation still.
    /// (Comparing `age` with the f64 elapsed time instead misfired about half
    /// the time from f32 rounding, so animations stopped asking for frames and
    /// stalled mid-way until the next input.)
    fn frozen(now: f64, start: f64) -> bool {
        match (freeze(), *EPOCH.lock().unwrap()) {
            (Some(f), Some(e)) if start >= e => (now - start) as f32 >= f,
            _ => false,
        }
    }
    fn flag(name: &str) -> bool {
        std::env::var(name).is_ok()
    }
    /// Debug (`PLOCEUS_ANIM_ENTER`): replay the mount animations on frame 3.
    pub fn debug_enter(ui: &Ui) -> bool {
        static E: OnceLock<bool> = OnceLock::new();
        let on = *E.get_or_init(|| flag("PLOCEUS_ANIM_ENTER")) && ui.ctx().cumulative_pass_nr() == 3;
        if on {
            mark(ui.input(|i| i.time));
        }
        on
    }
    /// Debug (`PLOCEUS_ANIM_POKE`): from frame 10 on, hover/toggle things.
    pub fn poke(ui: &Ui) -> bool {
        static P: OnceLock<bool> = OnceLock::new();
        let on = *P.get_or_init(|| flag("PLOCEUS_ANIM_POKE")) && ui.ctx().cumulative_pass_nr() >= 10;
        if on {
            mark(ui.input(|i| i.time));
        }
        on
    }
    pub fn debug_hover(ui: &Ui, i: usize) -> bool {
        poke(ui) && i == 1
    }

    /// Keyframe progress (0 → 1, eased by `curve`) of an animation started at `start`.
    pub fn keyframe(ui: &Ui, start: f64, dur: f32, curve: fn(f32) -> f32) -> f32 {
        let a = age(ui.input(|i| i.time), start);
        if a < dur {
            if !frozen(ui.input(|i| i.time), start) {
                ui.ctx().request_repaint();
            }
            return curve((a / dur).max(0.0));
        }
        1.0
    }

    #[derive(Clone)]
    struct Tr {
        from: Vec<f32>,
        to: Vec<f32>,
        start: f64,
        dur: f32,
        /// CSS "reversing-adjusted start value" and "reversing shortening factor".
        rev_start: Vec<f32>,
        factor: f32,
    }

    impl Tr {
        fn at(&self, now: f64, curve: fn(f32) -> f32) -> (Vec<f32>, f32, bool) {
            let a = age(now, self.start);
            let p = if self.dur <= 0.0 { 1.0 } else { (a / self.dur).clamp(0.0, 1.0) };
            let e = curve(p);
            let v = self.from.iter().zip(&self.to).map(|(f, t)| f + (t - f) * e).collect();
            (v, e, p < 1.0)
        }
    }

    /// A CSS `transition` of a value with any number of channels towards `target`.
    pub fn transition(ui: &Ui, id: Id, target: &[f32], dur: f32, curve: fn(f32) -> f32) -> Vec<f32> {
        let now = ui.input(|i| i.time);
        let ctx = ui.ctx();
        let Some(mut tr) = ctx.data(|d| d.get_temp::<Tr>(id)) else {
            let tr = Tr { from: target.to_vec(), to: target.to_vec(), start: now - 1e3, dur, rev_start: target.to_vec(), factor: 1.0 };
            ctx.data_mut(|d| d.insert_temp(id, tr));
            return target.to_vec();
        };
        if tr.to != target {
            let (cur, e, running) = tr.at(now, curve);
            let (factor, rev) = if running && tr.rev_start == target {
                (((e * tr.factor) + (1.0 - tr.factor)).clamp(0.0, 1.0), tr.to.clone())
            } else {
                (1.0, cur.clone())
            };
            tr = Tr { from: cur, to: target.to_vec(), start: now, dur: dur * factor, rev_start: rev, factor };
            ctx.data_mut(|d| d.insert_temp(id, tr.clone()));
        }
        let (v, _, running) = tr.at(now, curve);
        if running && !frozen(now, tr.start) {
            ctx.request_repaint();
        }
        v
    }

    pub fn scalar(ui: &Ui, id: Id, target: f32, dur: f32, curve: fn(f32) -> f32) -> f32 {
        transition(ui, id, &[target], dur, curve)[0]
    }

    /// Colours interpolate premultiplied, as CSS does (so fading from transparent keeps the hue).
    pub fn color(ui: &Ui, id: Id, target: Color32, dur: f32, curve: fn(f32) -> f32) -> Color32 {
        let c = target.to_array().map(|v| v as f32);
        let v = transition(ui, id, &c, dur, curve);
        let b = |x: f32| x.round().clamp(0.0, 255.0) as u8;
        Color32::from_rgba_premultiplied(b(v[0]), b(v[1]), b(v[2]), b(v[3]))
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_gist_is_the_first_paragraph_in_plain_words() {
        assert_eq!(super::gist("# Done\n\nMade **two** `M4` holes,\nsee [the page](https://a.b).\n\n- more"), "Made two M4 holes, see the page.");
        assert_eq!(super::gist("**Bold** start [open"), "Bold start [open");
        assert_eq!(super::gist("- only\n- a list"), "");
    }

    #[test]
    fn an_edit_is_told_by_its_day_then_by_its_date() {
        const DAY: i64 = 86_400;
        let now = crate::agent::unix_now();
        assert!(super::edited(now).starts_with("Edited today at "));
        // (Midday, so that a change of the clocks doesn't move it to another day.)
        let noon = now - (crate::agent::Local::at(now).hour as i64 - 12) * 3600;
        assert!(super::edited(noon - DAY).starts_with("Edited yesterday at "));
        let days = |n: i64| super::edited(noon - n * DAY);
        assert!(super::DAYS.iter().any(|d| days(6).starts_with(&format!("Edited {d} at "))), "{}", days(6));
        assert!(super::MONTHS.iter().any(|m| days(7).starts_with(&format!("Edited {m} "))), "{}", days(7));
        assert!(!days(7).contains(" at "));
    }
}
