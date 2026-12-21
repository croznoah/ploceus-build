//! History stage tab: the design's versions, kept in git ([`crate::vcs`]).
//!
//! The 3D view is the Model tab's own (same camera, same render settings), with
//! the versions in a panel floating on the right: newest first, grouped by day,
//! each with who made it (and with which agent), its thumbnail, and a rail
//! connecting the dots. Picking a version builds it (from git, unpacked in the
//! user's cache) and shows it in the view under a bar: this version, the
//! current design, or both overlaid, and Restore. Every git action is a button:
//! save a version, restore one, start the history, open the folder.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc;

use egui::{Align2, Color32, CursorIcon, Key, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};

use crate::app::App;
use crate::home::Thumb;
use crate::data::ModelKind;
use crate::icons;
use crate::theme::{Theme, hex, sans};
use crate::vcs::{self, Repo, Version};
use crate::viewer::{Camera, RenderOpts, View};
use crate::widgets::{self, MenuItem, SegOpt, cr, galley, galley_lh, put, theme};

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
    /// While previewing: 0 this version, 1 the current design, 2 both overlaid.
    compare: usize,
    /// The view drawing the current design over the version (Overlay).
    ghost: View,
    cube_drag: Option<(Pos2, bool)>,
    tween: Option<(f64, Camera, Camera)>,
    /// The version the preview bar shows (kept while it closes).
    bar_for: Option<usize>,
    /// The version the open context menu is for, with its actions.
    menu_for: Option<(usize, Vec<Act>)>,
    /// When the version list (re)mounted, for the rise animation.
    enter_at: f64,
    list_for: Option<u32>,
    last_pass: u64,

    // ---- git
    /// The folder read, the generation and when (the log is read again on a new
    /// generation, and every few seconds for commits made outside Ploceus).
    folder: Option<PathBuf>,
    read_at: (u64, f64),
    repo: Option<Repo>,
    log: Vec<Version>,
    /// Files changed since the last version.
    changes: Vec<String>,
    /// A version to preview once the log is read (screenshot scenes): index and comparison.
    pending: Option<(usize, usize)>,
    /// The `origin` remote, and the address being typed to set it.
    origin: Option<String>,
    origin_edit: Option<String>,
    /// When the tab came into view: the model slides clear of the panel from then.
    shift_at: f64,
    shift_pass: u64,
    /// Who saves versions here.
    me: Option<(String, String)>,
    /// Old versions' builds and thumbnails, by commit id.
    builds: HashMap<String, VBuild>,
    thumbs: HashMap<String, crate::thumb_cache::Pic>,
    /// Versions whose picture was looked for in the disk cache (found or not).
    looked: std::collections::HashSet<String>,
}

#[derive(Clone, Copy, PartialEq)]
enum Act {
    Preview,
    Compare,
    Restore,
    OpenChat,
    CopyMessage,
    CopyId,
}

const PAD: [f32; 3] = [6.0, 10.0, 16.0]; // top, sides, bottom
const HEAD_LH: f32 = 18.0;
const LINE: f32 = 13.5 * 1.4;
/// Versions shown at most, and how many of the newest get built for thumbnails.
const MAX_VERSIONS: usize = 200;
const BUILD_AHEAD: usize = 24;
/// Height version thumbnails are rendered at, in points.
const THUMB_PT: f32 = 64.0;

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

struct Laid {
    top: f32,
    h: f32,
    headline: std::sync::Arc<egui::Galley>,
    linked: bool,
}

const GHOST: Color32 = hex(0x609aff);
const COMPARE: [&str; 3] = ["This version", "Current", "Overlay"];

pub fn end_preview(app: &mut App) {
    app.editor.history.selected = None;
}

/// Open the origin's address form with `text` typed (screenshot scenes).
pub fn edit_origin(app: &mut App, text: &str) {
    app.editor.history.origin_edit = Some(text.to_string());
}

/// Preview the `i`th version (screenshot scenes), when the design has that many.
pub fn preview(app: &mut App, _id: u32, i: usize, compare: usize) {
    app.editor.history.pending = Some((i, compare));
}

// ---------------------------------------------------------------- reading git

/// The design's folder: the one its file is in.
fn folder_of(app: &App) -> Option<PathBuf> {
    app.current().and_then(|p| p.file.as_ref()).and_then(|f| f.parent()).map(Path::to_path_buf)
}

/// Read the log (and what changed) when the design or the generation changes,
/// and every few seconds (for commits made outside Ploceus).
fn refresh(st: &mut HistoryState, folder: Option<&Path>, now: f64) {
    let g = generation();
    let moved = st.folder.as_deref() != folder;
    if !moved && st.repo.is_some() && st.read_at.0 == g && now - st.read_at.1 < 3.0 {
        return;
    }
    if moved {
        st.builds.clear();
        st.thumbs.clear();
        st.looked.clear();
        st.selected = None;
        st.me = None;
    }
    st.folder = folder.map(Path::to_path_buf);
    st.read_at = (g, now);
    let Some(folder) = folder else {
        st.repo = None;
        st.log.clear();
        st.changes.clear();
        return;
    };
    let repo = vcs::status(folder);
    if repo == Repo::Own {
        st.log = vcs::log(folder, MAX_VERSIONS).unwrap_or_default();
        st.origin = vcs::origin(folder);
        st.changes = vcs::changes(folder);
        if st.me.is_none() {
            st.me = Some(vcs::identity(folder));
        }
    } else {
        st.log.clear();
        st.changes.clear();
        st.origin = None;
    }
    st.repo = Some(repo);
    if let Some((i, cmp)) = st.pending.take_if(|_| !st.log.is_empty()) {
        st.selected = st.log.get(i).map(|v| v.id.clone());
        st.compare = cmp;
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

const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
const DAYS: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];

/// "Today", "Yesterday", or "Wednesday, December 16" (with the year when it isn't this one).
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

/// "Claude Sonnet 5.5" → "Sonnet 5.5".
fn agent_name(a: &str) -> &str {
    a.strip_prefix("Claude ").unwrap_or(a)
}

fn initials(name: &str) -> String {
    let mut words = name.split_whitespace().filter_map(|w| w.chars().next()).map(|c| c.to_uppercase().to_string());
    let a = words.next().unwrap_or_else(|| "?".into());
    a + &words.next().unwrap_or_default()
}

/// A steady colour per person.
fn person_color(email: &str) -> Color32 {
    let h = email.bytes().fold(2166136261u32, |h, b| (h ^ b as u32).wrapping_mul(16777619));
    const C: [u32; 8] = [0x4a6fa1, 0x7a5aa6, 0x2f8f83, 0xb0603a, 0x8a6d1f, 0xa84d6b, 0x3f7fbf, 0x5b8a3a];
    hex(C[(h % 8) as usize])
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
    refresh(&mut app.editor.history, folder.as_deref(), now);
    if let Some(entry) = project.file.clone() {
        load_cached(&mut app.editor.history, &entry, project.theme, ui.ctx());
        pump_builds(&mut app.editor.history, &entry, ui.ctx());
    }
    let width = 372f32.min(rect.width() * 0.42).round();
    let panel = widgets::floating_rect(rect, width);
    let free = Rect::from_min_max(rect.min, pos2(panel.left() - widgets::FLOAT_GAP, rect.bottom()));

    // Keys while previewing: Escape ends it, the arrows flip what is compared.
    let st = &mut app.editor.history;
    let mut selected = st.selected.as_ref().and_then(|s| st.log.iter().position(|v| &v.id == s));
    let idle = app.menu.is_none() && app.settings.is_none() && ui.ctx().memory(|m| m.focused().is_none());
    if selected.is_some() && idle {
        let (esc, l, r) = ui.input(|i| (i.key_pressed(Key::Escape), i.key_pressed(Key::ArrowLeft), i.key_pressed(Key::ArrowRight)));
        if esc {
            st.selected = None;
            selected = None;
        } else if l || r {
            st.compare = (st.compare + if r { 1 } else { 2 }) % 3;
        }
    }
    if selected.is_none() {
        st.compare = 0;
    }
    let compare = st.compare;
    // What the view shows: the version (once built), or the current design.
    let version_kind = selected.and_then(|i| ready(st, &st.log[i].id));
    let kind = match (selected, compare) {
        (Some(_), 0 | 2) => version_kind.unwrap_or(ModelKind::Empty),
        _ => project.model,
    };
    let ghost = selected.is_some() && compare == 2 && version_kind.is_some();

    // ---- the 3D view: the Model tab's own view and camera, drawn the same way.
    let bed = crate::model_view::bed3(&project);
    let resp = ui.interact(rect, ui.scope_id().with("history-viewport"), Sense::click_and_drag());
    if let (Some(renderer), Some(rs)) = (app.renderer.as_mut(), app.rs.clone()) {
        let st = &mut app.editor.history;
        let ms = &mut app.editor.model;
        let view = ms.views.entry(project.id).or_default();
        renderer.model(&rs.device, project.model, project.theme);
        if kind != project.model {
            renderer.model(&rs.device, kind, project.theme);
        }
        // Framed as the Model tab frames it: once, and again when a file's first build lands.
        let parts = has_parts(project.model);
        if !view.fitted || (parts && !ms.framed_parts.contains(&project.id)) {
            view.cam = match renderer.bounds(project.model, project.theme).filter(|_| parts) {
                Some((lo, hi)) => crate::model_view::frame_box(lo, hi, Camera::iso().dir()),
                None => view.framed(renderer, project.model, project.theme, rect.width() / rect.height().max(1.0), Camera::iso().dir(), bed),
            };
            view.fitted = true;
            if parts {
                ms.framed_parts.insert(project.id);
                ms.framed_for.insert(project.id, 0);
            }
        }
        // View cube turns: 480 ms smoothstep to the face.
        if let Some((t0, from, to)) = st.tween {
            let k = ((now - t0) as f32 / 0.48).min(1.0);
            let e = widgets::smoothstep(k);
            let pi = std::f32::consts::PI;
            let turn = (to.yaw - from.yaw + pi).rem_euclid(std::f32::consts::TAU) - pi;
            let cam = &mut view.cam;
            cam.yaw = from.yaw + turn * e;
            cam.pitch = from.pitch + (to.pitch - from.pitch) * e;
            cam.dist = from.dist + (to.dist - from.dist) * e;
            cam.target = from.target.lerp(to.target, e);
            if k >= 1.0 {
                st.tween = None;
            } else {
                ui.ctx().request_repaint();
            }
        }
        if resp.dragged() {
            st.tween = None;
        }
        // The model slides left, clear of the panel, as the tab comes into view (the
        // camera itself stays the Model tab's: the shift is undone after drawing).
        let pass = ui.ctx().cumulative_pass_nr();
        if st.shift_pass + 1 < pass || st.shift_pass == 0 {
            st.shift_at = now;
        }
        st.shift_pass = pass;
        let k = motion::keyframe(ui, st.shift_at, 0.45, motion::ease);
        if k < 1.0 {
            ui.ctx().request_repaint();
        }
        let shift = -(rect.right() - free.right()) / 2.0 * k;
        view.cam.pan(shift, 0.0, rect.height());
        let o = RenderOpts { background: Some(t.viewer), grid: project.bed, dark: t.dark, edges: app.editor.edges, bed, ..Default::default() };
        view.show(ui, renderer, &rs, rect, &resp, kind, project.theme, o);
        // Overlay: the current design drawn over the version as a blue ghost.
        if ghost {
            let names: Vec<&'static str> = renderer.parts_info(&rs.device, project.model, project.theme).iter().map(|p| p.0).collect();
            st.ghost.cam = view.cam;
            st.ghost.fitted = true;
            st.ghost.backdrop = false;
            let og = RenderOpts {
                dark: t.dark,
                tints: names.iter().map(|n| (*n, GHOST, 0.6)).collect(),
                opacity: names.iter().map(|n| (*n, 0.45)).collect(),
                bed,
                ..Default::default()
            };
            let none = ui.interact(Rect::NOTHING, ui.scope_id().with("history-ghost"), Sense::hover());
            st.ghost.show(ui, renderer, &rs, rect, &none, project.model, project.theme, og);
        }
        view.cam.pan(-shift, 0.0, rect.height());
        // `.canvas { animation: fade 0.5s }` as the tab opens.
        let fade = widgets::play(ui.ctx(), app.editor.mounted_at, 0.0, 0.5, widgets::ease);
        if fade < 1.0 {
            ui.painter().rect_filled(rect, 0.0, t.bg.gamma_multiply(1.0 - fade));
        }
        // View cube, top right of the open part of the view.
        let view = app.editor.model.views.entry(project.id).or_default();
        let st = &mut app.editor.history;
        let c = pos2(free.right() - 16.0 - 59.0, free.top() + 16.0 + 54.0);
        if let Some(face) = crate::simulation::view_cube(ui, &mut view.cam, c, &t, &mut st.cube_drag, &mut st.tween) {
            let mut to = view.cam;
            to.face(face);
            st.tween = Some((now, view.cam, to));
        }
    }
    // A version still building (or that failed) says so in the middle of the view.
    if let Some(i) = selected.filter(|_| compare != 1) {
        let st = &app.editor.history;
        let note = match st.builds.get(&st.log[i].id) {
            Some(VBuild::Failed(e)) => Some(format!("Couldn't build this version: {e}.")),
            Some(VBuild::Ready(k)) if !has_parts(*k) => Some("This version has no parts.".to_string()),
            Some(VBuild::Ready(_)) => None,
            _ => Some("Building this version…".to_string()),
        };
        if let Some(note) = note {
            widgets::text(ui, ui.painter(), free.center(), Align2::CENTER_CENTER, &note, sans(13.0, 520), t.muted);
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(200));
        }
    }

    // ---- preview bar, floating at the bottom of the view
    preview_bar(app, ui, free, selected, &t);

    // ---- the versions, in the floating panel
    let mut pui = widgets::child(ui, panel, "history-panel");
    widgets::floating_panel(&mut pui, panel, &t, "history-panel-card");
    let inner = panel.shrink(1.0);
    let head = Rect::from_min_size(inner.min, vec2(inner.width(), 54.0));
    let p = pui.painter().clone();
    widgets::text(&pui, &p, pos2(head.left() + 18.0, head.center().y), Align2::LEFT_CENTER, "History", sans(15.0, 650), t.text);
    let mut body = Rect::from_min_max(pos2(inner.left(), head.bottom() + 1.0), inner.max - vec2(0.0, 6.0));
    if app.editor.history.repo == Some(Repo::Own) {
        origin_button(app, &mut pui, head, &t);
        if app.editor.history.origin_edit.is_some() {
            body.min.y = origin_form(app, &mut pui, body, &t);
        }
    }
    widgets::hline(&p, inner.left(), inner.right(), head.bottom() + 0.5, t.line);
    versions_list(app, &mut pui, body);
}

/// The header's right side: "Add origin" when the design isn't shared anywhere
/// yet; else the origin's address, with a menu to change, copy or remove it.
fn origin_button(app: &mut App, ui: &mut Ui, head: Rect, t: &Theme) {
    let st = &app.editor.history;
    let h = 30.0;
    let font = sans(12.5, 560);
    let pill = match &st.origin {
        Some(url) => {
            let label = vcs::origin_label(url);
            let max = head.width() - 18.0 - 110.0;
            let label = widgets::galley_elide(ui, &label, font.clone(), t.text, max - 50.0).text().to_string();
            widgets::Pill::new(Box::leak(label.into_boxed_str())).icon(icons::GLOBE).icon_right(icons::CHEVRON_DOWN).height(h).pad(11.0).font(font).icon_size(13.0)
        }
        None => widgets::Pill::new("Add origin").icon(icons::PLUS).height(h).pad(11.0).font(font).icon_size(13.0),
    };
    let w = pill.width(ui);
    let r = Rect::from_min_size(pos2(head.right() - 14.0 - w, head.center().y - h / 2.0), vec2(w, h));
    let tip = match &st.origin {
        Some(url) => format!("origin: {url}"),
        None => "Set where this design is shared: a git repository on GitHub or any other host".into(),
    };
    let resp = pill.show_in(ui, r).on_hover_text(tip);
    if resp.clicked() {
        if st.origin.is_some() {
            let items = vec![
                MenuItem::new(icons::PENCIL, "Change origin"),
                MenuItem::new(icons::COPY, "Copy address"),
                MenuItem::new(icons::EXTERNAL_LINK, "Open in browser"),
                MenuItem::new(icons::TRASH2, "Remove origin").danger(),
            ];
            app.open_custom_menu(ui.ctx(), "history-origin", items, r.left_bottom() + vec2(0.0, 6.0), false);
        } else {
            app.editor.history.origin_edit = Some(String::new());
        }
    }
    if let Some(k) = app.take_pick("history-origin") {
        let st = &mut app.editor.history;
        let (Some(folder), Some(url)) = (st.folder.clone(), st.origin.clone()) else { return };
        match k {
            0 => st.origin_edit = Some(url),
            1 => ui.ctx().copy_text(url),
            2 => {
                open_external(&format!("https://{}", vcs::origin_label(&url)));
            }
            3 => match vcs::set_origin(&folder, None) {
                Ok(()) => bump(),
                Err(e) => app.notify(format!("Couldn't remove the origin: {e}")),
            },
            _ => {}
        }
    }
}

/// Typing the origin's address, under the header: the field, Save and Cancel.
/// Returns where the list starts.
fn origin_form(app: &mut App, ui: &mut Ui, body: Rect, t: &Theme) -> f32 {
    let top = body.top() + 12.0;
    let x0 = body.left() + 16.0;
    let w = body.width() - 32.0;
    widgets::text(ui, ui.painter(), pos2(x0, top + 8.0), Align2::LEFT_CENTER, "Repository address", sans(12.0, 600), t.text2);
    let field = Rect::from_min_size(pos2(x0, top + 22.0), vec2(w, 34.0));
    ui.painter().rect(field, cr(10.0), t.bg, Stroke::new(1.0, t.line2), StrokeKind::Inside);
    let st = &mut app.editor.history;
    let Some(text) = st.origin_edit.as_mut() else { return body.top() };
    let id = ui.scope_id().with("origin-field");
    let mut fui = widgets::child(ui, field.shrink2(vec2(12.0, 0.0)), "origin-field-ui");
    let edit = egui::TextEdit::singleline(text)
        .id(id)
        .frame(egui::Frame::NONE)
        .font(sans(13.0, 500))
        .text_color(t.text)
        .hint_text("git@github.com:you/design.git")
        .desired_width(field.width() - 24.0)
        .vertical_align(egui::Align::Center)
        .min_size(vec2(0.0, 34.0));
    let resp = fui.add(edit);
    if !resp.has_focus() && !ui.ctx().memory(|m| m.focused().is_some()) {
        resp.request_focus();
    }
    let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
    let esc = ui.input(|i| i.key_pressed(Key::Escape));
    let by = field.bottom() + 10.0;
    let save = widgets::Pill::new("Save").primary().height(30.0).pad(13.0).font(sans(12.5, 600));
    let sw = save.width(ui);
    let cancel = widgets::Pill::new("Cancel").height(30.0).pad(13.0).font(sans(12.5, 560));
    let cw = cancel.width(ui);
    let saved = save.show_in(ui, Rect::from_min_size(pos2(x0 + w - sw, by), vec2(sw, 30.0))).clicked();
    let cancelled = cancel.show_in(ui, Rect::from_min_size(pos2(x0 + w - sw - 8.0 - cw, by), vec2(cw, 30.0))).clicked();
    let bottom = by + 30.0 + 14.0;
    widgets::hline(ui.painter(), body.left(), body.right(), bottom - 0.5, t.line);
    let st = &mut app.editor.history;
    if cancelled || esc {
        st.origin_edit = None;
    } else if saved || enter {
        let url = st.origin_edit.take().unwrap_or_default();
        let Some(folder) = st.folder.clone() else { return bottom };
        let res = if url.trim().is_empty() { vcs::set_origin(&folder, None) } else { vcs::set_origin(&folder, Some(&url)) };
        match res {
            Ok(()) => bump(),
            Err(e) => {
                app.editor.history.origin_edit = Some(url);
                app.notify(format!("Couldn't set the origin: {e}"));
            }
        }
    }
    bottom
}

/// The bar over the view while a version is previewed: what is shown, the
/// A/B/overlay switch, Restore and close. It floats at the bottom of the view,
/// rising and fading in, and back out when the preview ends.
fn preview_bar(app: &mut App, ui: &mut Ui, free: Rect, selected: Option<usize>, t: &Theme) {
    let st = &mut app.editor.history;
    if selected.is_some() {
        st.bar_for = selected;
    }
    let Some(k) = widgets::transition(ui.ctx(), ui.scope_id().with("history-bar"), selected.is_some(), 0.3, widgets::ease) else {
        st.bar_for = None;
        return;
    };
    let Some(v) = st.bar_for.and_then(|i| st.log.get(i)).cloned() else { return };
    let mut compare = st.compare;

    let font = sans(13.0, 500);
    let bold = sans(13.0, 650);
    // Overlay names only the version: the swatch after it names the ghost.
    let lead = ["Previewing", "Current design vs.", ""][compare];
    let d = day(v.time);
    let d = d.split(',').next().unwrap_or(&d).to_string();
    let time = clock(v.time);
    let when = if (d == "Today" || d == "Yesterday") && !lead.is_empty() { format!("{} {time}", d.to_lowercase()) } else { format!("{d} {time}") };
    let seg_font = sans(12.5, 560);
    let seg_w: f32 = COMPARE.iter().map(|l| widgets::text_width(ui, l, seg_font.clone()) + 22.0).sum::<f32>() + 6.0;
    let restore = widgets::Pill::new("Restore").primary().icon(icons::ROTATE_CCW).height(30.0).pad(13.0).font(sans(12.5, 600)).icon_size(13.0);
    let restore_w = restore.width(ui);
    let legend_w = if compare == 2 { 10.0 + 18.0 + widgets::text_width(ui, "Current design", sans(12.0, 510)) } else { 0.0 };
    let fixed = 16.0 + 15.0 + 9.0 + 6.0 + 14.0 + seg_w + 8.0 + restore_w + 7.0 + legend_w;
    let room = free.width() - 32.0;
    let text_w = widgets::text_width(ui, lead, font.clone()) + 4.0 + widgets::text_width(ui, &when, bold.clone()) + 6.0;
    let text_w = text_w.min((room - fixed).max(60.0));
    let w = (fixed + text_w).min(room);
    let h = 44.0;
    let dy = 10.0 * (1.0 - k);
    let bar = Rect::from_center_size(pos2(free.center().x, free.bottom() - 20.0 - h / 2.0 + dy), vec2(w, h));

    let mut bui = widgets::child(ui, bar.expand(24.0), "history-bar-ui");
    bui.multiply_opacity(k);
    bui.interact(bar, bui.scope_id().with("bar-bg"), Sense::click_and_drag());
    let p = bui.painter().clone();
    widgets::card_blur(&p, bar, h / 2.0, t.bg.gamma_multiply(0.9), Some(t.line), &t.shadow(), 24.0);
    let mut x = bar.left() + 16.0;
    let cy = bar.center().y;
    icons::paint(&p, icons::icon(icons::EYE).stroke(round_stroke(15.0)), pos2(x + 7.5, cy), 15.0, t.text2);
    x += 15.0 + 9.0;
    let mut job = egui::text::LayoutJob::default();
    job.append(lead, 0.0, egui::TextFormat::simple(font, t.text2));
    job.append(&when, if lead.is_empty() { 0.0 } else { 4.0 }, egui::TextFormat::simple(bold, t.text));
    job.wrap = egui::text::TextWrapping::truncate_at_width(text_w);
    let g = bui.fonts_mut(|f| f.layout_job(job));
    p.galley(pos2(x, cy - g.size().y / 2.0), g, t.text);
    x += text_w;
    if compare == 2 {
        x += 10.0;
        let sw = Rect::from_center_size(pos2(x + 5.0, cy), vec2(10.0, 10.0));
        p.rect(sw, cr(3.0), GHOST.gamma_multiply(0.4), Stroke::new(1.0, GHOST), StrokeKind::Inside);
        widgets::text(&bui, &p, pos2(x + 18.0, cy), Align2::LEFT_CENTER, "Current design", sans(12.0, 510), t.muted);
    }
    // Right to left: Restore, the switch. (Esc, or picking the current version, ends the preview.)
    let rr = Rect::from_min_size(pos2(bar.right() - 7.0 - restore_w, cy - 15.0), vec2(restore_w, 30.0));
    let restored = restore.show_in(&mut bui, rr).on_hover_text("Bring this version's files back, as a new version").clicked();
    let opts: Vec<SegOpt> = COMPARE.iter().map(|l| SegOpt::label(l)).collect();
    widgets::segmented(&mut bui, pos2(rr.left() - 8.0, cy), Align2::RIGHT_CENTER, "history-compare", &opts, &mut compare, true);

    let st = &mut app.editor.history;
    if selected.is_some() {
        st.compare = compare;
    }
    if restored && selected.is_some() {
        restore_version(app, &v);
    }
}

/// Restore `v`: its files come back as a new version, and the preview ends.
fn restore_version(app: &mut App, v: &Version) {
    let st = &mut app.editor.history;
    st.selected = None;
    let Some(folder) = st.folder.clone() else { return };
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
        }
        Err(e) => app.notify(format!("Couldn't restore that version: {e}")),
    }
}

/// The 1.4-weight stroke used across the app's icons, for an icon drawn `size` points.
fn round_stroke(size: f32) -> f32 {
    ((1.4 * 24.0 / size) * 20.0).round() / 20.0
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
    let dirty = !st.changes.is_empty();
    let me = st.me.clone().unwrap_or_default();
    let selected = st.selected.as_ref().and_then(|s| list.iter().position(|v| &v.id == s));
    let mut clicked: Option<(usize, Option<Act>)> = None;
    let mut menu_req: Option<(usize, Pos2)> = None;

    // rise: opacity 0 → 1, translateY(8px) → none, 0.35s --ease, fill both.
    let rise = motion::keyframe(&ui, enter_at, 0.35, motion::ease);
    let days: Vec<String> = list.iter().map(|v| day(v.time)).collect();

    egui::ScrollArea::vertical().id_salt("history-scroll").auto_shrink([false, false]).show(&mut ui, |ui| {
        let width = rect.width();
        let left = ui.max_rect().left() + PAD[1];
        let vw = width - PAD[1] * 2.0;
        let mut y = ui.max_rect().top() + PAD[0];
        let dy = 8.0 * (1.0 - rise);

        // Layout pass.
        let mut heads: Vec<(f32, &str)> = vec![];
        let mut laid: Vec<Laid> = vec![];
        for (i, v) in list.iter().enumerate() {
            if i == 0 || days[i - 1] != days[i] {
                y += 16.0;
                heads.push((y, &days[i]));
                y += HEAD_LH + 6.0;
            }
            let sys = v.restored.is_some() || (v.root && v.agent.is_none());
            let thumb = if sys { 44.0 } else { 64.0 };
            let body_w = vw - 8.0 - 14.0 - 10.0 - thumb - 12.0 - 10.0;
            let (font, color) = if sys { (sans(13.0, 500), t.text2) } else { (sans(13.5, 560), t.text) };
            let headline = clamp2(ui, &v.summary, font, color, body_w);
            let body_h = headline.size().y.max(LINE) + 3.0 + 20.0 + 2.0 + 20.0;
            let h = 10.0 + body_h.max(thumb) + 11.0;
            let linked = days.get(i + 1).is_some_and(|n| *n == days[i]);
            laid.push(Laid { top: y + dy, h, headline, linked });
            y += h;
        }
        y += PAD[2];
        let total = Rect::from_min_max(ui.max_rect().min, pos2(ui.max_rect().right(), y));
        ui.allocate_rect(total, Sense::hover());

        let p = ui.painter().clone();
        for (hy, d) in heads {
            widgets::text(ui, &p, pos2(left + 8.0, hy + HEAD_LH / 2.0), Align2::LEFT_CENTER, d, sans(12.0, 650), t.muted);
        }
        let mut p = p;
        p.multiply_opacity(rise);

        // Interaction + backgrounds first, so the connectors sit on top of every row.
        let mut hovers = vec![];
        for (i, l) in laid.iter().enumerate() {
            let r = Rect::from_min_size(pos2(left, l.top), vec2(vw, l.h));
            let id = ui.scope_id().with(("version", &list[i].id));
            let resp = ui.interact(r, id, Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
            let chosen = selected.map_or(i == 0, |s| s == i);
            let hovered = ui.rect_contains_pointer(r) || motion::debug_hover(ui, i);
            let target = if chosen { t.bg2 } else if hovered { t.bg1 } else { Color32::TRANSPARENT };
            let bg = motion::color(ui, id.with("bg"), target, 0.2, motion::ease);
            if bg.a() > 0 {
                p.rect_filled(r, cr(16.0), bg);
            }
            if resp.clicked() {
                clicked = Some((i, None));
            }
            if resp.secondary_clicked() {
                menu_req = Some((i, resp.interact_pointer_pos().unwrap_or(r.center())));
            }
            hovers.push((hovered, chosen));
        }
        for l in &laid {
            if l.linked {
                let x = left + 14.0;
                let seg = Rect::from_min_max(pos2(x, l.top + 30.0), pos2(x + 2.0, l.top + l.h + 11.0));
                p.rect_filled(seg, cr(1.0), t.line2);
            }
        }

        // Contents.
        for (i, (v, l)) in list.iter().zip(&laid).enumerate() {
            let (hovered, _) = hovers[i];
            let current = i == 0;
            let sys = v.restored.is_some() || (v.root && v.agent.is_none());
            let r = Rect::from_min_size(pos2(left, l.top), vec2(vw, l.h));
            let top = r.top() + 10.0;
            let rail_c = r.left() + 8.0 + 7.0;
            let c = pos2(rail_c, top + 5.0 + 4.5);
            if current {
                p.circle_filled(c, 4.5, t.text);
            } else {
                p.circle(c, 3.5, t.bg, Stroke::new(2.0, t.muted));
            }

            // The rendering, at the left (no tile: just the design), then the message,
            // when, and who made it (with which agent).
            let ts = if sys { 44.0 } else { 64.0 };
            let th = Rect::from_min_size(pos2(r.left() + 8.0 + 14.0 + 10.0 + (64.0 - ts) / 2.0, top), vec2(ts, ts));
            let bx = r.left() + 8.0 + 14.0 + 10.0 + 64.0 + 12.0;
            put(&p, pos2(bx, top), Align2::LEFT_TOP, l.headline.clone());
            let sub_top = top + l.headline.size().y.max(LINE) + 3.0;
            let sub_c = sub_top + 10.0;
            let sub_max = r.right() - 10.0 - bx;
            // The time, with the Current tag (Edited: changed since).
            let tr = widgets::text(ui, &p, pos2(bx, sub_c), Align2::LEFT_CENTER, &clock(v.time), sans(12.0, 500), t.muted);
            if current {
                let (label, fill, fg, line) = if dirty { ("Edited since", t.bg, t.text2, t.line2) } else { ("Current", t.accent, t.on_accent, t.accent) };
                let g = galley(ui, label, sans(11.0, 620), fg);
                let tag = Rect::from_min_size(pos2(tr.right() + 8.0, sub_top), vec2(g.size().x + 16.0, 20.0));
                p.rect(tag, cr(10.0), fill, Stroke::new(1.0, line), StrokeKind::Inside);
                put(&p, pos2(tag.left() + 8.0, tag.center().y), Align2::LEFT_CENTER, g);
            }
            // Who made it: their initials on their colour, their name, and the agent.
            let wc = sub_c + 22.0;
            p.circle_filled(pos2(bx + 8.0, wc), 8.0, person_color(&v.email));
            put(&p, pos2(bx + 8.0, wc), Align2::CENTER_CENTER, galley(ui, initials(&v.author), sans(7.5, 700), Color32::WHITE));
            let who = if !me.1.is_empty() && v.email == me.1 { "You".to_string() } else { v.author.clone() };
            let mut job = egui::text::LayoutJob::default();
            job.append(&who, 0.0, egui::TextFormat::simple(sans(12.0, 600), t.text2));
            if let Some(a) = &v.agent {
                job.append(" with ", 0.0, egui::TextFormat::simple(sans(12.0, 500), t.muted));
                job.append(agent_name(a), 0.0, egui::TextFormat::simple(sans(12.0, 600), t.text2));
            }
            job.wrap = egui::text::TextWrapping::truncate_at_width((sub_max - 22.0).max(20.0));
            let g = ui.fonts_mut(|f| f.layout_job(job));
            put(&p, pos2(bx + 22.0, wc), Align2::LEFT_CENTER, g);

            // The rendering.
            let mut pt = p.with_clip_rect(th.intersect(p.clip_rect()));
            if sys {
                pt.multiply_opacity(0.85);
            }
            // The same picture as everywhere else: the design alone, no tile; the
            // current version is the live render when nothing changed since.
            let st = &app.editor.history;
            let live = (current && !dirty).then(|| crate::drive_thumbs::get(&project)).flatten();
            let glyph = ts * 0.6;
            let pic = match (st.thumbs.get(&v.id), live, st.builds.get(&v.id)) {
                (Some(pic), _, _) => Some(Thumb::Image(pic.tex, pic.size)),
                (None, Some((tex, size)), _) => Some(Thumb::Image(tex, size)),
                (None, None, Some(VBuild::Ready(_) | VBuild::Failed(_))) => Some(Thumb::Placeholder(project.theme)),
                _ if i < BUILD_AHEAD || selected == Some(i) => Some(Thumb::Loading(project.theme)),
                _ => Some(Thumb::Placeholder(project.theme)),
            };
            if let Some(pic) = pic {
                crate::home::paint_thumb(&pt, pic, th, glyph);
            }

            // Hover shortcuts, over the rendering's foot.
            let acts: Vec<Act> = [(!current || dirty).then_some(Act::Compare), chat_of(v).map(|_| Act::OpenChat)].into_iter().flatten().collect();
            if !acts.is_empty() {
                let shown = motion::scalar(ui, ui.scope_id().with(("acts", &v.id)), if hovered { 1.0 } else { 0.0 }, 0.15, motion::ease);
                if shown > 0.0 {
                    let n = acts.len() as f32;
                    let w = 1.0 + 2.0 + n * 26.0 + (n - 1.0) * 2.0 + 2.0 + 1.0;
                    let bar = Rect::from_min_size(pos2(th.center().x - w / 2.0, th.bottom() - 26.0 - 2.0 * (1.0 - shown)), vec2(w, 32.0));
                    let mut pa = p.clone();
                    pa.multiply_opacity(shown);
                    widgets::shadows(&pa, bar, cr(10.0), &t.shadow_sm());
                    pa.rect(bar, cr(10.0), t.surface, Stroke::new(1.0, t.line), StrokeKind::Inside);
                    for (k, a) in acts.iter().enumerate() {
                        let b = Rect::from_min_size(pos2(bar.left() + 3.0 + k as f32 * 28.0, bar.top() + 3.0), vec2(26.0, 26.0));
                        let (ic, tip) = match a {
                            Act::Compare => (icons::GIT_COMPARE_ARROWS, "Compare with current"),
                            _ => (icons::MESSAGE_SQUARE, "Open the chat"),
                        };
                        let sense = if hovered { Sense::click() } else { Sense::hover() };
                        let bresp = ui.interact(b, ui.scope_id().with(("act", &v.id, k)), sense);
                        let bh = hovered && bresp.hovered();
                        let bresp = if hovered { bresp.on_hover_cursor(CursorIcon::PointingHand).on_hover_text(tip) } else { bresp };
                        if bh {
                            pa.rect_filled(b, cr(8.0), t.bg2);
                        }
                        icons::paint(&pa, ic, b.center(), 14.0, if bh { t.text } else { t.text2 });
                        if bresp.clicked() {
                            clicked = Some((i, Some(*a)));
                        }
                    }
                }
            }
        }
    });

    // Context menu.
    if let Some((i, pos)) = menu_req {
        let v = &list[i];
        let mut acts = vec![];
        if i != 0 || dirty {
            acts.extend([Act::Preview, Act::Compare, Act::Restore]);
        }
        if chat_of(v).is_some() {
            acts.push(Act::OpenChat);
        }
        acts.extend([Act::CopyMessage, Act::CopyId]);
        let items = acts
            .iter()
            .map(|a| match a {
                Act::Preview => MenuItem::new(icons::EYE, "Preview"),
                Act::Compare => MenuItem::new(icons::GIT_COMPARE_ARROWS, "Compare with current"),
                Act::Restore => MenuItem::new(icons::ROTATE_CCW, "Restore this version"),
                Act::OpenChat => MenuItem::new(icons::MESSAGE_SQUARE, "Open the chat"),
                Act::CopyMessage => MenuItem::new(icons::COPY, "Copy message"),
                Act::CopyId => MenuItem::new(icons::COPY, "Copy commit id"),
            })
            .collect();
        app.open_custom_menu(ui.ctx(), "history-version", items, pos, false);
        app.editor.history.menu_for = Some((i, acts));
    }
    if let Some(k) = app.take_pick("history-version")
        && let Some((i, acts)) = app.editor.history.menu_for.take()
        && let Some(v) = list.get(i)
    {
        match acts.get(k) {
            Some(Act::CopyMessage) => ui.ctx().copy_text(if v.body.is_empty() { v.summary.clone() } else { format!("{}\n\n{}", v.summary, v.body) }),
            Some(Act::CopyId) => ui.ctx().copy_text(v.id.clone()),
            Some(Act::Restore) => restore_version(app, v),
            Some(a) => clicked = Some((i, Some(*a))),
            None => {}
        }
    }

    if let Some((i, act)) = clicked {
        // The newest version is the current design, unless there are unsaved changes.
        let pick = if i == 0 && !dirty { None } else { Some(list[i].id.clone()) };
        let st = &mut app.editor.history;
        match act {
            None | Some(Act::Preview) => st.selected = pick,
            Some(Act::Compare) => {
                st.selected = pick;
                st.compare = 2;
            }
            Some(Act::OpenChat) => {
                if let Some(thread) = chat_of(&list[i])
                    && app.editor.chat.open_thread(project.id, thread)
                {
                    app.editor.side_open = true;
                } else {
                    app.notify("That chat isn't on this computer.".into());
                }
            }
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
        Empty::NoFolder => "This design has no folder yet. Once Ploceus saves it, every time Ploceus finishes working the design is saved here as a version.".to_string(),
        Empty::Off => format!(
            "Ploceus keeps a design's versions with git, in its folder. Turn it on to start a repository in {}; then every time Ploceus finishes working, the design is saved here.",
            folder.as_ref().map(|f| f.display().to_string()).unwrap_or_default()
        ),
        Empty::Inside(top) => format!("This design's folder is part of the git repository at {}. Ploceus keeps history only for designs in a folder of their own, so it leaves that repository alone.", top.display()),
        Empty::NoVersions => "No versions yet. Each time Ploceus finishes working, the design is saved here. You can save your own changes too.".to_string(),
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
        Empty::Off => ("Turn on history", icons::HISTORY, true),
        Empty::NoVersions => ("Save version", icons::CHECK, false),
        _ => return,
    };
    let Some(folder) = folder else { return };
    let b = widgets::Pill::new(label).primary().icon(icon).height(34.0).pad(15.0).font(sans(13.0, 600)).icon_size(14.0);
    let w = b.width(ui);
    if b.show_in(ui, Rect::from_min_size(pos2(rect.center().x - w / 2.0, by), vec2(w, 34.0))).clicked() {
        let res = if turn_on { vcs::init(&folder, Some("Start keeping history")) } else { vcs::commit_all(&folder, "Save the design\n").map(|_| ()) };
        match res {
            Ok(()) => bump(),
            Err(e) => app.notify(format!("Couldn't save a version: {e}")),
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
    /// `--spring`: cubic-bezier(0.34, 1.4, 0.64, 1), overshoots.
    pub fn spring(x: f32) -> f32 {
        bezier(0.34, 1.4, 0.64, 1.0, x)
    }
    /// svelte/easing `cubicOut`.
    pub fn cubic_out(x: f32) -> f32 {
        let f = x.clamp(0.0, 1.0) - 1.0;
        f * f * f + 1.0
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
    /// The frame the pokes start.
    pub fn poke_once(ui: &Ui) -> bool {
        poke(ui) && ui.ctx().cumulative_pass_nr() == 10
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
