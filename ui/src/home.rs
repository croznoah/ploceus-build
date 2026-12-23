//! Home: the start page. The logo and a line about the app, Open design as the
//! main action with New design, Tutorial and Settings beside it, and the
//! designs opened recently (remembered between runs) under it.

use std::path::{Path, PathBuf};

use egui::{Align2, Color32, CursorIcon, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};

use crate::app::{App, HeroOld, HeroTarget, Nav};
use crate::chrome;
use crate::data::Project;
use crate::icons;
use crate::theme::{Theme, alpha, mix, mono, sans};
use crate::widgets::{self, Pill, anim, cr, galley, galley_elide, galley_wrap, put, theme};

#[derive(Default)]
pub struct HomeState {
    /// When Home was entered (its rise).
    pub start: Option<f64>,
    /// Each shown design's `design-hero` element (its thumbnail), this frame.
    pub hero_rects: Vec<(u32, HeroOld)>,
    /// The recent designs, loaded on first show.
    recent: Option<Vec<PathBuf>>,
    /// Renders of recent designs that aren't open, by file and its change time.
    thumbs: std::collections::HashMap<PathBuf, (Option<std::time::SystemTime>, RecentThumb)>,
    /// Renders of files that changed, shown until their new render is in.
    stale: std::collections::HashMap<PathBuf, crate::thumb_cache::Pic>,
    /// Files (as of a change time) looked for in the disk cache.
    looked: std::collections::HashSet<(PathBuf, Option<std::time::SystemTime>)>,
    /// The recent list's renders were asked for.
    primed: bool,
    /// For loading renders from the disk cache, and their pixels per point.
    ctx: Option<egui::Context>,
    ppp: f32,
}

enum RecentThumb {
    Building,
    /// A render, drawn here or loaded from the disk cache.
    Ready(crate::thumb_cache::Pic),
    /// Nothing to draw (no parts, or it doesn't build): the placeholder.
    Empty,
}

/// How a design is pictured: its render, the placeholder glyph, or
/// that glyph pulsing while the render is on its way.
#[derive(Clone, Copy)]
pub enum Thumb {
    Image(egui::TextureId, egui::Vec2),
    Placeholder,
    Loading,
}

/// Recent designs built off the main thread, waiting to be rendered.
static BUILT: std::sync::Mutex<Vec<(PathBuf, Option<crate::real::Build>)>> = std::sync::Mutex::new(Vec::new());

/// Height recent designs are rendered at, in points.
const RECENT_PT: f32 = 64.0;

fn modified(path: &Path) -> Option<std::time::SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

/// The disk-cache key of the render of `path` as it was at `when`.
fn recent_key(path: &Path, when: Option<std::time::SystemTime>, ppp: f32) -> String {
    let stamp = when.and_then(|w| w.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_nanos()).unwrap_or(0);
    let theme = crate::theme::design_theme(path).to_array();
    let px = ((RECENT_PT * ppp).round() as u32).to_le_bytes();
    crate::thumb_cache::key(&[b"recent", path.to_string_lossy().as_bytes(), &stamp.to_le_bytes(), &theme, &px])
}

/// How to picture the design at `path`: the open design's live render, else a
/// render of the file (from the disk cache, or built in the background the first
/// time it is asked for and after the file changed), else the placeholder.
pub fn recent_thumb(app: &mut App, path: &Path) -> Thumb {
    let open = app.projects.iter().find(|pr| pr.file.as_deref() == Some(path));
    if let Some((tex, size)) = open.and_then(crate::drive_thumbs::get) {
        return Thumb::Image(tex, size);
    }
    let when = modified(path);
    // An open design's own build is on its way: show the last render of its file
    // meanwhile (even if the file has changed since), never a second build.
    if open.is_some() {
        if let Some((_, RecentThumb::Ready(pic))) = app.home.thumbs.get(path) {
            return Thumb::Image(pic.tex, pic.size);
        }
    }
    match app.home.thumbs.get(path) {
        Some((w, RecentThumb::Ready(pic))) if *w == when => return Thumb::Image(pic.tex, pic.size),
        Some((w, RecentThumb::Building)) if *w == when => return app.home.stale.get(path).map_or(Thumb::Loading, |p| Thumb::Image(p.tex, p.size)),
        Some((w, RecentThumb::Empty)) if *w == when => return Thumb::Placeholder,
        _ => {}
    }
    let ppp = if app.home.ppp > 0.0 { app.home.ppp } else { 1.5 };
    if let Some(ctx) = app.home.ctx.clone()
        && app.home.looked.insert((path.to_path_buf(), when))
        && let Some(pic) = crate::thumb_cache::load(&ctx, &recent_key(path, when, ppp), RECENT_PT)
    {
        let out = Thumb::Image(pic.tex, pic.size);
        app.home.thumbs.insert(path.to_path_buf(), (when, RecentThumb::Ready(pic)));
        return out;
    }
    if open.is_some() {
        return Thumb::Loading;
    }
    // Keep showing the old render while the changed file builds.
    let old = match app.home.thumbs.remove(path) {
        Some((_, RecentThumb::Ready(pic))) => Some(pic),
        _ => None,
    };
    let out = old.as_ref().map_or(Thumb::Loading, |p| Thumb::Image(p.tex, p.size));
    app.home.thumbs.insert(path.to_path_buf(), (when, RecentThumb::Building));
    if let Some(pic) = old {
        app.home.stale.insert(path.to_path_buf(), pic);
    }
    let path = path.to_path_buf();
    std::thread::spawn(move || {
        let build = std::fs::read_to_string(&path).ok().and_then(|src| std::panic::catch_unwind(|| crate::real::build(&src, &path)).ok());
        BUILT.lock().unwrap().push((path, build));
    });
    out
}

/// Render the recent designs whose builds came in (each once), and start on the
/// recent list the first time, so the renders are ready when they're shown.
pub fn pump_thumbs(app: &mut App, ctx: &egui::Context) {
    app.home.ctx.get_or_insert_with(|| ctx.clone());
    app.home.ppp = crate::thumb_cache::ppp(ctx);
    if !app.home.primed {
        app.home.primed = true;
        for (path, _) in recent(app).into_iter().take(10) {
            recent_thumb(app, &path);
        }
    }
    let done = std::mem::take(&mut *BUILT.lock().unwrap());
    if done.is_empty() {
        if app.home.thumbs.values().any(|(_, t)| matches!(t, RecentThumb::Building)) {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }
        return;
    }
    let ppp = app.home.ppp;
    for (path, build) in done {
        let Some(when) = app.home.thumbs.get(&path).map(|s| s.0) else { continue };
        let kind = build.filter(|b| b.parts.iter().any(|q| !q.reference)).map(crate::real::register);
        let thumb = match (kind, app.renderer.as_mut(), app.rs.as_ref()) {
            (Some(k), Some(renderer), Some(rs)) => {
                let (target, size) = renderer.thumbnail(rs, k, crate::theme::design_theme(&path), RECENT_PT, ppp);
                crate::thumb_cache::store(rs, &target, &recent_key(&path, when, ppp));
                // Only the picture is kept: the model's meshes are not needed again.
                renderer.forget(k);
                crate::real::Doc::forget(k);
                crate::thumb_cache::Pic::from_target(target, size).map_or(RecentThumb::Empty, RecentThumb::Ready)
            }
            _ => RecentThumb::Empty,
        };
        app.home.stale.remove(&path);
        if let Some(slot) = app.home.thumbs.get_mut(&path) {
            slot.1 = thumb;
        }
    }
    ctx.request_repaint();
}

/// How to picture design `pr`: its live render, else its file's.
pub fn design_thumb(app: &mut App, pr: &Project) -> Thumb {
    if let Some((tex, size)) = crate::drive_thumbs::get(pr) {
        return Thumb::Image(tex, size);
    }
    match &pr.file {
        Some(f) => recent_thumb(app, &f.clone()),
        None if matches!(pr.model, crate::data::ModelKind::Empty) => Thumb::Placeholder,
        None => Thumb::Loading,
    }
}

/// Draw `thumb` fitted in `rect` (`glyph`: the placeholder's size). Every
/// preview in the app is drawn through here: never on a tile, just the design, which
/// fills `rect` (its shadow falls outside).
pub fn paint_thumb(p: &egui::Painter, thumb: Thumb, rect: Rect, glyph: f32) {
    match thumb {
        Thumb::Image(tex, ts) => {
            p.image(tex, crate::viewer::thumb_rect(ts, rect), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        }
        Thumb::Placeholder => placeholder(p, rect, glyph),
        Thumb::Loading => {
            // A slow breath while the render is on its way.
            let now = p.ctx().input(|i| i.time);
            let k = 0.55 + 0.25 * (1.0 + (now * std::f64::consts::TAU / 1.6).cos() as f32) / 2.0;
            let mut lp = p.clone();
            lp.multiply_opacity(k);
            placeholder(&lp, rect, glyph);
            p.ctx().request_repaint();
        }
    }
}

/// The placeholder glyph of a design with nothing to show yet: the same gray for every
/// design, one that stands out on light and dark alike.
pub fn placeholder(p: &egui::Painter, rect: Rect, glyph: f32) {
    use crate::theme::hex;
    let size = glyph.min(rect.height()).min(rect.width());
    let r = Rect::from_center_size(rect.center(), vec2(size, size));
    icons::object_glyph(p, r, hex(0xdcdee2), hex(0xbfc2c8), hex(0xa3a7af), hex(0x7d818a));
}

/// The column's width, as in the page it is modelled on.
const COL: f32 = 560.0;
/// How many recent designs show.
const SHOWN: usize = 6;

pub fn show(app: &mut App, ui: &mut Ui) {
    let t = theme(ui.ctx());
    let full = ui.max_rect();
    ui.painter().rect_filled(full, cr(widgets::page_radius(ui.ctx())), t.h_bg);
    let now = widgets::now(ui);
    let start = *app.home.start.get_or_insert(now);
    app.home.hero_rects.clear();
    let recent = app.home.recent.get_or_insert_with(load).clone();

    // The window's top strip: draggable, with the window controls.
    let bar = Rect::from_min_size(full.min, vec2(full.width(), 52.0));
    chrome::drag_region(ui, bar, "home");
    chrome::window_controls(ui, bar.right() - 14.0, bar.center().y);

    // `rise`: the column fades in and settles 8px, 0.5s --ease.
    let q = widgets::play(ui.ctx(), start, 0.0, 0.5, widgets::ease);
    let col_w = COL.min(full.width() - 48.0);
    let rows = recent.len().min(SHOWN);
    let list_h = if rows == 0 { 64.0 } else { rows as f32 * 56.0 + 8.0 };
    let setup_h = setup_card_height(ui, col_w);
    let total = 52.0 + 22.0 + 26.0 + 26.0 + 48.0 + 12.0 + 42.0 + 48.0 + 24.0 + list_h + setup_h;
    let left = full.center().x - col_w / 2.0;
    let mut y = (full.center().y - total / 2.0 + 30.0).max(bar.bottom() + 24.0) + 8.0 * (1.0 - q);
    let mut ui = widgets::child(ui, full, "home-col");
    ui.multiply_opacity(q);
    let ui = &mut ui;
    let p = ui.painter().clone();

    if setup_h > 0.0 {
        setup_card(ui, Rect::from_min_size(pos2(left, y), vec2(col_w, setup_h - 24.0)), &t);
        y += setup_h;
    }

    // ------------------------------------------------ logo and line
    let logo = Rect::from_min_size(pos2(left, y), vec2(52.0, 52.0));
    icons::logo(&p, logo, t.dark);
    y += 52.0 + 22.0;
    put(&p, pos2(left, y), Align2::LEFT_TOP, galley(ui, "Design printable parts with agents", sans(17.0, 600), t.h_ink));
    y += 26.0 + 26.0;

    // ------------------------------------------------ actions
    let open = Rect::from_min_size(pos2(left, y), vec2(col_w, 48.0));
    if button(ui, &t, open, "home-open", icons::FOLDER_OPEN, "Open design…", true).clicked() {
        pick_file(app, false);
    }
    y += 48.0 + 12.0;
    let bw = (col_w - 2.0 * 12.0) / 3.0;
    let acts: [(&str, &'static str); 3] = [(icons::PLUS, "New design"), (icons::CIRCLE_HELP, "Tutorial"), (icons::SETTINGS, "Settings")];
    for (i, (ic, label)) in acts.iter().enumerate() {
        let r = Rect::from_min_size(pos2(left + i as f32 * (bw + 12.0), y), vec2(bw, 42.0));
        if button(ui, &t, r, ("home-act", i), ic, label, false).clicked() {
            match i {
                0 => pick_file(app, true),
                1 => app.tutorial = Some(Default::default()),
                _ => app.settings = Some(Default::default()),
            }
        }
    }
    y += 42.0 + 48.0;

    // ------------------------------------------------ recent
    put(&p, pos2(left, y + 12.0), Align2::LEFT_CENTER, galley(ui, "Recent", sans(13.0, 600), t.h_muted));
    if !recent.is_empty() {
        let r = widgets::text(ui, &p, pos2(left + col_w, y + 12.0), Align2::RIGHT_CENTER, "Clear", sans(13.0, 600), t.accent);
        if widgets::click_area(ui, r.expand(4.0), "home-clear").on_hover_text("Forget the recent designs (the files stay)").clicked() {
            save(&[]);
            app.home.recent = Some(vec![]);
        }
    }
    y += 24.0 + 10.0;
    let card = Rect::from_min_size(pos2(left, y), vec2(col_w, list_h));
    p.rect(card, cr(14.0), alpha(t.h_soft, 0.7), Stroke::new(1.0, t.h_line), StrokeKind::Inside);
    if rows == 0 {
        put(&p, card.center(), Align2::CENTER_CENTER, galley(ui, "Designs you open show up here.", sans(13.5, 500), t.h_muted));
        return;
    }
    let mut ry = card.top() + 4.0;
    let mut forget = None;
    // Faint rules between the rows, from the text's edge (drawn first: a hovered
    // row's highlight covers them).
    for i in 1..rows {
        let y = ry + 56.0 * i as f32;
        let x0 = card.left() + 4.0 + 10.0 + 38.0 + 12.0;
        widgets::hline(&p, x0, card.right() - 14.0, y.round() + 0.5, alpha(t.h_line, 0.7));
    }
    for path in recent.iter().take(SHOWN) {
        let r = Rect::from_min_size(pos2(card.left() + 4.0, ry), vec2(card.width() - 8.0, 56.0));
        match recent_row(app, ui, &t, r, path) {
            Some(RowAct::Open) => match app.open_file(path, false) {
                Ok(id) => {
                    remember(app, path);
                    app.navigate(ui.ctx(), Nav::Open(id));
                }
                Err(e) => {
                    app.notify(e);
                    forget = Some(path.clone());
                }
            },
            Some(RowAct::Forget) => forget = Some(path.clone()),
            None => {}
        }
        ry += 56.0;
    }
    if let Some(f) = forget {
        let list: Vec<PathBuf> = recent.into_iter().filter(|p| *p != f).collect();
        save(&list);
        app.home.recent = Some(list);
    }
}

enum RowAct {
    Open,
    Forget,
}

/// One recent design: its thumbnail (once it is loaded), name and folder.
fn recent_row(app: &mut App, ui: &mut Ui, t: &Theme, r: Rect, path: &Path) -> Option<RowAct> {
    let p = ui.painter().clone();
    let id = ui.scope_id().with(("recent", path));
    let resp = ui.interact(r, id, Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    let h = anim(ui, id.with("hover"), resp.hovered(), 0.15);
    if h > 0.0 {
        p.rect_filled(r, cr(10.0), alpha(t.h_bg, h));
    }
    let project: Option<Project> = app.projects.iter().find(|pr| pr.file.as_deref() == Some(path)).cloned();
    let open = project.as_ref().is_some_and(|pr| app.tabs.contains(&pr.id));
    let thumb = Rect::from_min_size(pos2(r.left() + 10.0, r.center().y - 19.0), vec2(38.0, 38.0));
    let hero = project.as_ref().and_then(|pr| {
        app.home.hero_rects.push((pr.id, HeroOld { rect: thumb, cover: t.h_bg, radius: 9.0 }));
        app.vt_hero_layer(ui.ctx(), HeroTarget::Card(pr.id), thumb).map(|(layer, clip, op)| {
            let mut hp = egui::Painter::new(ui.ctx().clone(), layer, clip);
            hp.multiply_opacity(op);
            hp
        })
    });
    let tp = hero.as_ref().unwrap_or(&p);
    let pic = recent_thumb(app, path);
    paint_thumb(tp, pic, thumb, 26.0);
    let title = project.as_ref().map(|pr| pr.title.clone()).unwrap_or_else(|| file_title(path));
    let folder = path.parent().map(|d| tilde(d)).unwrap_or_default();
    let tx = thumb.right() + 12.0;
    let right = r.right() - 44.0 - if open { 60.0 } else { 0.0 };
    put(&p, pos2(tx, r.center().y - 1.0), Align2::LEFT_BOTTOM, galley_elide(ui, &title, sans(14.5, 600), t.h_ink, right - tx));
    put(&p, pos2(tx, r.center().y + 1.0), Align2::LEFT_TOP, galley_elide(ui, &folder, mono(11.5, 400), t.h_muted, right - tx));
    if open {
        let g = galley(ui, "Open", sans(11.5, 600), t.on_accent);
        let chip = Rect::from_min_size(pos2(r.right() - 44.0 - 50.0, r.center().y - 11.0), vec2(g.size().x + 18.0, 22.0));
        p.rect_filled(chip, cr(11.0), t.accent);
        put(&p, chip.center(), Align2::CENTER_CENTER, g);
    }
    // Forget it (shown on hover).
    let x = pos2(r.right() - 22.0, r.center().y);
    let xr = Rect::from_center_size(x, vec2(28.0, 28.0));
    let xresp = ui.interact(xr, id.with("forget"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand).on_hover_text("Remove from Recent");
    let xh = anim(ui, id.with("xh"), xresp.hovered(), 0.15);
    let shown = h.max(xh);
    if shown > 0.0 {
        if xh > 0.0 {
            p.rect_filled(xr, cr(8.0), alpha(t.h_soft, xh));
        }
        icons::paint(&p, icons::X, x, 14.0, alpha(t.h_muted, shown));
    }
    if xresp.clicked() {
        return Some(RowAct::Forget);
    }
    resp.clicked().then_some(RowAct::Open)
}

/// `/home/me/Documents/x` as `~/Documents/x`.
fn tilde(d: &Path) -> String {
    let s = d.display().to_string();
    match std::env::var("HOME") {
        Ok(h) if !h.is_empty() && s.starts_with(&h) => format!("~{}", &s[h.len()..]),
        _ => s,
    }
}

/// A button: the main one filled with the accent, the others quiet with a hairline.
fn button(ui: &mut Ui, t: &Theme, r: Rect, salt: impl std::hash::Hash + std::fmt::Debug, ic: &'static str, label: &str, main: bool) -> egui::Response {
    let resp = ui.interact(r, ui.scope_id().with(salt), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    let h = anim(ui, resp.id.with("hover"), resp.hovered(), 0.15);
    let p = ui.painter();
    let (fg, x0) = if main {
        p.rect_filled(r, cr(10.0), widgets::lerp_color(t.accent, t.accent_hover, h));
        (t.on_accent, r.left() + 16.0)
    } else {
        p.rect(r, cr(10.0), widgets::lerp_color(t.surface, mix(t.h_soft, 0.6, t.surface), h), Stroke::new(1.0, t.h_line), StrokeKind::Inside);
        (t.h_ink, r.left() + 14.0)
    };
    icons::paint(p, ic, pos2(x0 + 8.0, r.center().y), 16.0, fg);
    widgets::text(ui, p, pos2(x0 + 26.0, r.center().y), Align2::LEFT_CENTER, label, sans(if main { 14.5 } else { 13.5 }, 600), fg);
    resp
}

/// Open design… (`save` false) or New design (`save` true, asking for the new
/// design's folder: its name and where it goes): the system's file picker where there is one (zenity or kdialog on
/// Linux, the Finder on macOS), else the typed-path prompt for opening and a new
/// design in Ploceus's own folder for saving. The picker runs on its own thread;
/// `poll_pick` takes its answer.
fn pick_file(app: &mut App, save: bool) {
    let folder = crate::agent::new_design_folder().parent().map(Path::to_path_buf).unwrap_or_default();
    let _ = std::fs::create_dir_all(&folder);
    // A free name for the new design's folder.
    let fresh = (1..).map(|n| if n == 1 { "New design".to_string() } else { format!("New design {n}") }).find(|n| !folder.join(n).exists()).unwrap_or_default();
    let start = folder.join(&fresh).display().to_string();
    let cmd: Option<(&str, Vec<String>)> = if cfg!(target_os = "macos") {
        let script = if save {
            format!("POSIX path of (choose file name with prompt \"Name the new design's folder\" default name \"{fresh}\" default location POSIX file \"{}\")", folder.display())
        } else {
            "POSIX path of (choose file with prompt \"Open a Ploceus design\")".to_string()
        };
        Some(("osascript", vec!["-e".into(), script]))
    } else if cfg!(unix) && which("zenity") {
        let mut a: Vec<String> = vec!["--file-selection".into()];
        if save {
            a.extend(["--save".into(), "--title=New design: name its folder".into(), format!("--filename={start}")]);
        } else {
            a.extend(["--title=Open a Ploceus design".into(), "--file-filter=Ploceus designs | *.weave".into(), "--file-filter=All files | *".into()]);
        }
        Some(("zenity", a))
    } else if cfg!(unix) && which("kdialog") {
        let op = if save { "--getsavefilename" } else { "--getopenfilename" };
        Some(("kdialog", vec![op.into(), if save { start.clone() } else { folder.display().to_string() }, "*.weave|Ploceus designs".into()]))
    } else {
        None
    };
    let Some((exe, args)) = cmd else {
        if save {
            // No picker: a new design in its own folder, as the agent would make it.
            create_design(app, &folder.join(&fresh));
        } else {
            app.open_prompt = Some(String::new());
        }
        return;
    };
    let exe = exe.to_string();
    let slot = PICKED.get_or_init(Default::default).clone();
    std::thread::spawn(move || {
        let out = std::process::Command::new(exe).args(args).output();
        let picked = match out {
            Ok(o) if o.status.success() => Pick::File(PathBuf::from(String::from_utf8_lossy(&o.stdout).trim()), save),
            Ok(_) => Pick::Cancelled,
            Err(_) => Pick::Failed(save),
        };
        *slot.lock().unwrap() = Some(picked);
    });
}

/// File ▸ New design…: the picker for the new design's folder.
pub fn new_design(app: &mut App) {
    pick_file(app, true);
}

/// File ▸ Open…: the picker for a design to open.
pub fn open_design(app: &mut App) {
    pick_file(app, false);
}

/// The recent designs, newest first, each with the title it is shown by.
pub fn recent(app: &mut App) -> Vec<(PathBuf, String)> {
    let list = app.home.recent.get_or_insert_with(load).clone();
    list.into_iter()
        .map(|path| {
            let title = app
                .projects
                .iter()
                .find(|pr| pr.file.as_deref() == Some(path.as_path()))
                .map(|pr| pr.title.clone())
                .unwrap_or_else(|| file_title(&path));
            (path, title)
        })
        .collect()
}

/// The name of a design's own file in its folder; the others there are pieces of it.
pub const ENTRY: &str = "design.weave";

/// The designs in a folder: its `design.weave` alone, else every `.weave` file but the shared
/// params, the one named after the folder first.
pub fn designs_in(folder: &Path) -> Vec<PathBuf> {
    let entry = folder.join(ENTRY);
    if entry.is_file() {
        return vec![entry];
    }
    let mut files: Vec<PathBuf> = std::fs::read_dir(folder)
        .map(|rd| rd.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "weave") && p.is_file()).collect())
        .unwrap_or_default();
    files.retain(|p| p.file_name().is_some_and(|n| n != "params.weave"));
    files.sort_by_key(|p| (p.file_stem() != folder.file_name(), p.clone()));
    files
}

/// A design file's title, from its `design name "Title"` line (else its file name, or its
/// folder's for a `design.weave`).
pub fn file_title(path: &Path) -> String {
    // Read once per change of the file: it is asked for every frame.
    thread_local! {
        static TITLES: std::cell::RefCell<std::collections::HashMap<PathBuf, (Option<std::time::SystemTime>, String)>> = Default::default();
    }
    let when = modified(path);
    if let Some(t) = TITLES.with(|c| c.borrow().get(path).filter(|e| e.0 == when).map(|e| e.1.clone())) {
        return t;
    }
    let title = read_title(path);
    TITLES.with(|c| c.borrow_mut().insert(path.to_path_buf(), (when, title.clone())));
    title
}

fn read_title(path: &Path) -> String {
    let from_file = std::fs::read_to_string(path).ok().and_then(|src| {
        src.lines().map(str::trim).find(|l| l.starts_with("design ")).and_then(|l| {
            let a = l.find('"')?;
            let b = l[a + 1..].find('"')? + a + 1;
            Some(l[a + 1..b].trim().to_string()).filter(|t| !t.is_empty())
        })
    });
    from_file.unwrap_or_else(|| {
        let own = if path.file_name().is_some_and(|n| n == ENTRY) { path.parent().and_then(Path::file_name) } else { path.file_stem() };
        own.map(|s| s.to_string_lossy().replace(['_', '-'], " ")).unwrap_or_default()
    })
}

/// Open a design by its path (File ▸ Open recent).
pub fn open_recent(app: &mut App, ctx: &egui::Context, path: &Path) {
    open_path(app, ctx, path);
}

/// A folder written short, with `~` for the home folder.
pub fn short_path(d: &Path) -> String {
    tilde(d)
}

enum Pick {
    /// The file chosen, and whether it is a new design to save there.
    File(PathBuf, bool),
    Cancelled,
    Failed(bool),
}

type Slot = std::sync::Arc<std::sync::Mutex<Option<Pick>>>;
static PICKED: std::sync::OnceLock<Slot> = std::sync::OnceLock::new();

/// Take the file picker's answer, if it came: open the file (making it first for
/// a new design), or fall back when the picker could not run.
pub fn poll_pick(app: &mut App, ctx: &egui::Context) {
    let Some(slot) = PICKED.get() else { return };
    let Some(pick) = slot.lock().unwrap().take() else { return };
    match pick {
        Pick::File(f, true) if !f.as_os_str().is_empty() => {
            let f = if f.extension().is_some_and(|e| e == "weave") { f.with_extension("") } else { f };
            if let Some(id) = create_design(app, &f) {
                app.navigate(ctx, Nav::Open(id));
            }
        }
        Pick::File(f, false) if !f.as_os_str().is_empty() => open_path(app, ctx, &f),
        Pick::Failed(true) => {
            let dir = crate::agent::new_design_folder();
            if let Some(id) = create_design(app, &dir) {
                app.navigate(ctx, Nav::Open(id));
            }
        }
        Pick::Failed(false) => app.open_prompt = Some(String::new()),
        _ => {}
    }
}

fn open_path(app: &mut App, ctx: &egui::Context, f: &Path) {
    match app.open_file(f, false) {
        Ok(id) => {
            if let Some(path) = app.projects.iter().find(|p| p.id == id).and_then(|p| p.file.clone()) {
                remember(app, &path);
            }
            app.navigate(ctx, Nav::Open(id));
        }
        Err(e) => app.notify(e),
    }
}

/// Make a new design in `folder`: the folder, `design.weave` in it (its `design`
/// line named after the folder) and a git repository holding that first version;
/// then add it and remember it. A folder that already holds a design is opened
/// as it is (nothing is overwritten).
fn create_design(app: &mut App, folder: &Path) -> Option<u32> {
    let stem = folder.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "design".into());
    let mut name: String = stem.chars().map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '_' }).collect();
    let name = {
        while name.contains("__") {
            name = name.replace("__", "_");
        }
        let n = name.trim_matches('_').to_string();
        if n.is_empty() || n.starts_with(|c: char| c.is_ascii_digit()) { format!("design_{n}").trim_end_matches('_').to_string() } else { n }
    };
    if folder.is_file() {
        app.notify(format!("{} is a file: pick a name for a new folder.", folder.display()));
        return None;
    }
    let path = match designs_in(folder).into_iter().next() {
        Some(p) => p,
        None => {
            let path = folder.join(ENTRY);
            let title = stem.replace(['_', '-'], " ");
            let title = title.trim();
            let text = format!("design {name} \"{}\"\n", if title.is_empty() { "New design" } else { title }.replace('"', "'"));
            if let Err(e) = std::fs::create_dir_all(folder).and_then(|_| std::fs::write(&path, text)) {
                app.notify(format!("Couldn't create {}: {e}", path.display()));
                return None;
            }
            path
        }
    };
    // Its history: a repository of its own (never inside another one).
    if crate::vcs::status(folder) == crate::vcs::Repo::None
        && let Err(e) = crate::vcs::init(folder, Some("Start the design"))
    {
        app.notify(format!("Couldn't start the design's history: {e}"));
    }
    match app.open_file(&path, false) {
        Ok(id) => {
            if let Some(p) = app.projects.iter().find(|p| p.id == id).and_then(|p| p.file.clone()) {
                remember(app, &p);
            }
            Some(id)
        }
        Err(e) => {
            app.notify(e);
            None
        }
    }
}

fn which(exe: &str) -> bool {
    std::env::var_os("PATH").is_some_and(|p| std::env::split_paths(&p).any(|d| d.join(exe).is_file()))
}

// ---------------------------------------------------------------- recent designs

fn recent_file() -> Option<PathBuf> {
    crate::app::config_dir().map(|d| d.join("recent.json"))
}

/// The recent designs, newest first, that are still on disk.
fn load() -> Vec<PathBuf> {
    let Some(text) = recent_file().and_then(|f| std::fs::read_to_string(f).ok()) else { return vec![] };
    let list: Vec<String> = serde_json::from_str(&text).unwrap_or_default();
    list.into_iter().map(PathBuf::from).filter(|p| p.is_file()).collect()
}

fn save(list: &[PathBuf]) {
    let Some(f) = recent_file() else { return };
    if let Some(dir) = f.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let v: Vec<String> = list.iter().map(|p| p.display().to_string()).collect();
    let _ = std::fs::write(f, serde_json::to_string_pretty(&v).unwrap_or_default());
}

/// A design was opened (or got its file): it goes to the top of Recent. Screenshot
/// runs leave the list alone.
pub fn remember(app: &mut App, path: &Path) {
    if std::env::var_os("PLOCEUS_SHOT").is_some() {
        return;
    }
    let mut list = app.home.recent.take().unwrap_or_else(load);
    list.retain(|p| p != path);
    list.insert(0, path.to_path_buf());
    list.truncate(30);
    save(&list);
    app.home.recent = Some(list);
}

// ---------------------------------------------------------------- browser setup

/// The research browser's first-launch download, while it runs or if it failed.
/// Height including its 24px bottom margin, 0 when hidden.
fn setup_card_height(ui: &Ui, w: f32) -> f32 {
    use crate::browser_setup::Status;
    match crate::browser_setup::status() {
        Status::Installing { .. } => 14.0 + 18.0 + 2.0 + 18.0 + 10.0 + 4.0 + 14.0 + 24.0,
        Status::Failed(e) => {
            let g = galley_wrap(ui, &e, mono(11.0, 400), Color32::WHITE, w - 36.0);
            14.0 + 18.0 + 2.0 + 18.0 + 10.0 + g.size().y.min(11.0 * 1.4 * 4.0) + 14.0 + 24.0
        }
        _ => 0.0,
    }
}

fn setup_card(ui: &mut Ui, r: Rect, t: &Theme) {
    use crate::browser_setup::Status;
    let status = crate::browser_setup::status();
    let failed = matches!(status, Status::Failed(_));
    let (bg, fg) = if failed { (t.bad_bg, t.bad) } else { (t.warn_bg, t.warn) };
    let p = ui.painter().clone();
    p.rect_filled(r, cr(16.0), bg);
    let x = r.left() + 18.0;
    let y = r.top() + 14.0;
    let mb = |b: u64| (b as f64 / 1e6).round() as u64;
    let (title, small) = match &status {
        Status::Installing { done, total, .. } if *total > 0 => (
            format!("Setting up the research browser… {} of {} MB", mb(*done), mb(*total)),
            "The agent uses it to look up parts and their dimensions. It downloads once.".to_string(),
        ),
        Status::Installing { .. } => ("Setting up the research browser…".to_string(), "Connecting…".to_string()),
        _ => ("The research browser didn't finish setting up".to_string(), "Check your internet connection and try again.".to_string()),
    };
    put(&p, pos2(x, y), Align2::LEFT_TOP, galley(ui, &title, sans(13.0, 700), fg));
    put(&p, pos2(x, y + 18.0 + 2.0), Align2::LEFT_TOP, galley(ui, &small, sans(13.0, 400), fg.gamma_multiply(0.85)));
    let below = y + 18.0 + 2.0 + 18.0 + 10.0;
    match &status {
        Status::Installing { done, total, .. } => {
            let bar = Rect::from_min_size(pos2(x, below), vec2(r.width() - 36.0, 4.0));
            p.rect_filled(bar, cr(4.0), fg.gamma_multiply(0.18));
            let k = if *total > 0 { (*done as f32 / *total as f32).clamp(0.0, 1.0) } else { 0.0 };
            let k = crate::files::motion::value(ui.ctx(), ui.scope_id().with("setup-bar"), k, 0.3, crate::files::motion::EASE);
            p.rect_filled(Rect::from_min_size(bar.min, vec2(bar.width() * k, 4.0)), cr(4.0), fg);
        }
        Status::Failed(e) => {
            let g = galley_wrap(ui, e, mono(11.0, 400), fg.gamma_multiply(0.8), r.width() - 36.0);
            let clip = Rect::from_min_size(pos2(x, below), vec2(r.width() - 36.0, 11.0 * 1.4 * 4.0));
            ui.painter().with_clip_rect(clip).galley(clip.min, g, fg);
            let pill = Pill::new("Try again").icon(icons::ROTATE_CW);
            if pill.show_at(ui, pos2(r.right() - 18.0, r.top() + 14.0), Align2::RIGHT_TOP).clicked() {
                crate::browser_setup::install();
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folders_design_is_its_design_file() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("bird_feeder");
        std::fs::create_dir_all(folder.join("parts")).unwrap();
        let names = |f: &Path| designs_in(f).iter().map(|p| p.file_name().unwrap().to_string_lossy().into_owned()).collect::<Vec<_>>();
        assert!(names(&folder).is_empty());
        // Named before `design.weave` was the name: the one called what the folder is, first.
        for f in ["params.weave", "arm.weave", "bird_feeder.weave", "notes.md"] {
            std::fs::write(folder.join(f), "").unwrap();
        }
        assert_eq!(names(&folder), ["bird_feeder.weave", "arm.weave"]);
        std::fs::write(folder.join(ENTRY), "").unwrap();
        assert_eq!(names(&folder), [ENTRY]);
        // With no `design` line it is called what its folder is.
        assert_eq!(file_title(&folder.join(ENTRY)), "bird feeder");
        assert_eq!(file_title(&folder.join("arm.weave")), "arm");
    }
}
