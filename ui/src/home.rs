//! Home: the start page. Down its middle the logo beside the app's name, a line about it,
//! and New, Open and Import; then the designs opened recently (remembered between runs) as
//! tiles. Tour and Settings are in the menu at the top right.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

use egui::{Align2, Color32, CursorIcon, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};

use crate::app::{App, HeroOld, HeroTarget, Nav};
use crate::chrome;
use crate::data::Project;
use crate::icons;
use crate::theme::{Theme, alpha, mix, sans};
use crate::widgets::{self, MenuItem, anim, cr, galley, galley_elide, put, theme};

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
    /// How far through the recent designs it is.
    slide: Slide,
    /// The recent design whose menu was opened last.
    menu_for: Option<PathBuf>,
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
        for (path, _) in recent(app).into_iter().take(SHOWN) {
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

/// The column's width.
const COL: f32 = 704.0;
/// How many recent designs there are to go through at most.
const SHOWN: usize = 12;
/// How many are side by side.
const COLS: usize = 4;
/// A recent design's tile: its picture, and its name and date under it.
const TILE: f32 = 152.0;
const TILE_TEXT: f32 = 46.0;
/// Between tiles.
const GAP: f32 = 12.0;
/// How high the logo, the name and the actions are together.
const TOP: f32 = 274.0;
/// The logo's side.
const LOGO: f32 = 36.0;
/// New, Open and Import, one under the other.
const BUTTON: egui::Vec2 = vec2(220.0, 42.0);
const BUTTON_GAP: f32 = 8.0;
/// The menu of a recent design.
const ROW_MENU: &str = "home-row";
/// The menu at the top right: Tour and Settings.
const MORE_MENU: &str = "home-more";

/// How far a row of tiles, that comes to rest on one, has moved.
#[derive(Default)]
struct Slide {
    at: f32,
    /// Where it is on its way to.
    to: Option<f32>,
    /// When it was last scrolled by hand.
    scrolled: f64,
}

impl Slide {
    /// Follow the wheel or the fingers over `area`, then come to rest on a multiple of `step`.
    fn run(&mut self, ui: &Ui, area: Rect, step: f32, max: f32) {
        let (now, dt) = ui.input(|i| (i.time, i.stable_dt.min(0.05)));
        let d = ui.input(|i| i.smooth_scroll_delta());
        // (A wheel only turns up and down: it goes across too.)
        let d = if d.x.abs() > d.y.abs() { d.x } else { d.y };
        self.at = self.at.clamp(0.0, max);
        if d != 0.0 && max > 0.0 && ui.rect_contains_pointer(area) {
            self.at = (self.at - d).clamp(0.0, max);
            self.to = None;
            self.scrolled = now;
        }
        let rest = ((self.at / step).round() * step).min(max);
        if self.to.is_none() && self.at != rest {
            if now - self.scrolled > 0.12 {
                self.to = Some(rest);
            }
            ui.ctx().request_repaint();
        }
        if let Some(to) = self.to.map(|x| x.clamp(0.0, max)) {
            self.at += (to - self.at) * (1.0 - (-14.0 * dt).exp());
            if (to - self.at).abs() < 0.4 {
                (self.at, self.to) = (to, None);
            }
            ui.ctx().request_repaint();
        }
    }
    /// Where it is, or will be.
    fn goal(&self) -> f32 {
        self.to.unwrap_or(self.at)
    }
}

/// `r` goes from the page's colour, at its left (-1) or right (1), to nothing.
fn fade(p: &egui::Painter, r: Rect, from: f32, color: Color32) {
    let mut m = egui::Mesh::default();
    for q in [r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom()] {
        m.colored_vertex(q, alpha(color, if (q.x - r.center().x) * from > 0.0 { 1.0 } else { 0.0 }));
    }
    m.add_triangle(0, 1, 2);
    m.add_triangle(0, 2, 3);
    p.add(m);
}

pub fn show(app: &mut App, ui: &mut Ui) {
    let t = theme(ui.ctx());
    let full = ui.max_rect();
    ui.painter().rect_filled(full, cr(widgets::page_radius(ui.ctx())), t.h_bg);
    let now = widgets::now(ui);
    if app.home.start.is_none() {
        app.home.slide = Default::default();
    }
    let start = *app.home.start.get_or_insert(now);
    app.home.hero_rects.clear();
    let recent = app.home.recent.get_or_insert_with(load).clone();

    // The window's top strip: draggable, with the window controls.
    let bar = Rect::from_min_size(full.min, vec2(full.width(), 52.0));
    chrome::drag_region(ui, bar, "home");
    let right = chrome::window_controls(ui, bar.right() - 14.0, bar.center().y);
    let mut more = widgets::IconBtn::new(icons::ELLIPSIS).ghost().icon_size(18.0);
    more.active = app.menu_open(MORE_MENU);
    let more = more.show(ui, pos2(right - 17.0, bar.center().y), "home-more");
    more.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "More"));
    if more.clicked() {
        let items = vec![MenuItem::new(icons::CIRCLE_HELP, "Tour"), MenuItem::new(icons::SETTINGS, "Settings")];
        app.open_custom_menu(ui.ctx(), MORE_MENU, items, more.rect.right_bottom() + vec2(0.0, 6.0), true);
    }
    match app.take_pick(MORE_MENU) {
        Some(0) => app.tutorial = Some(Default::default()),
        Some(_) => app.settings = Some(Default::default()),
        None => {}
    }

    // `rise`: the column fades in and settles 8px, 0.5s --ease.
    let q = widgets::play(ui.ctx(), start, 0.0, 0.5, widgets::ease);
    let col_w = COL.min(full.width() - 48.0);
    // The logo, name and actions, and the Recent line; then the tiles, and the dots under them.
    let (head, foot) = (TOP + 37.0, 34.0);
    let count = recent.len().min(SHOWN);
    let left = (full.center().x - col_w / 2.0).round();
    let top = (full.center().y - (head + TILE + foot) / 2.0).max(full.top() + 20.0).round() + 8.0 * (1.0 - q);
    let mut ui = widgets::child(ui, full, "home-col");
    ui.multiply_opacity(q);
    let ui = &mut ui;
    let p = ui.painter().clone();

    // ------------------------------------------------ logo, name and actions
    let mid = left + col_w / 2.0;
    let seen = app.tutorial.is_none() && app.settings.is_none();
    let name = galley(ui, "Ploceus", sans(28.0, 560), t.h_ink);
    let x = mid - (LOGO + 12.0 + name.size().x) / 2.0;
    icons::logo(&p, Rect::from_center_size(pos2(x + LOGO / 2.0, top + 20.0), vec2(LOGO, LOGO)), t.dark);
    put(&p, pos2(x + LOGO + 12.0, top + 20.0), Align2::LEFT_CENTER, name);
    put(&p, pos2(mid, top + 54.0), Align2::CENTER_CENTER, galley(ui, "Design real parts by describing them", sans(14.5, 400), t.h_muted));
    let mut at = pos2((mid - BUTTON.x / 2.0).round(), top + 92.0);
    let mut next = |ui: &mut Ui, salt: &str, ic: &'static str, label: &str, main: bool| {
        let resp = button(ui, &t, at, salt, ic, label, main);
        at.y += BUTTON.y + BUTTON_GAP;
        resp.clicked()
    };
    if next(ui, "home-new", icons::PLUS, "New", true) {
        app.new_design(ui.ctx());
    }
    if next(ui, "home-open", icons::FOLDER_OPEN, "Open", false) {
        open_design();
    }
    if next(ui, "home-import", icons::IMPORT, "Import", false) {
        crate::import::open(app, ui.ctx(), vec![]);
    }
    // Files dropped here come in too; a design opens.
    if seen && app.import.is_none() {
        let dropped: Vec<PathBuf> = ui.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_owned()).collect());
        match dropped.as_slice() {
            [] => {}
            [one] if one.extension().is_some_and(|e| e == "weave") || !designs_in(one).is_empty() => open_path(app, ui.ctx(), one),
            _ => crate::import::open(app, ui.ctx(), dropped),
        }
    }

    let y = top + TOP;

    // ------------------------------------------------ recent
    put(&p, pos2(left, y + 11.0), Align2::LEFT_CENTER, widgets::caps(ui, "Recent", &t));
    let view = Rect::from_min_size(pos2(left, top + head), vec2(col_w, TILE));
    if count == 0 {
        p.rect_filled(view, cr(12.0), t.h_soft);
        put(&p, view.center(), Align2::CENTER_CENTER, galley(ui, "Designs you open show up here.", sans(13.5, 500), t.h_muted));
        return;
    }
    let tile_w = (col_w - GAP * (COLS - 1) as f32) / COLS as f32;
    let step = tile_w + GAP;
    let max = step * count.saturating_sub(COLS) as f32;
    // Tiles on their way fade out in the room beside the ones in view.
    let seen_in = view.expand2(vec2(GAP, 0.0));
    app.home.slide.run(ui, seen_in, step, max);
    let at = app.home.slide.at;
    let mut forget = None;
    let mut tiles = widgets::child(ui, seen_in, "home-tiles");
    for (i, path) in recent.iter().take(count).enumerate() {
        let place = i as f32 * step;
        let r = Rect::from_min_size(view.min + vec2(place - at, 0.0), vec2(tile_w, TILE));
        let (act, focused) = recent_tile(app, &mut tiles, &t, r, path);
        // Reached with the keyboard: it comes into view.
        if focused && !view.expand(1.0).contains_rect(r) && app.home.slide.to.is_none() {
            app.home.slide.to = Some(if place < at { place } else { place + step - (col_w + GAP) }.clamp(0.0, max));
            ui.ctx().request_repaint();
        }
        match act {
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
            Some(RowAct::Menu(at)) => {
                app.home.menu_for = Some(path.clone());
                let items = vec![MenuItem::new(icons::FOLDER, "Show in folder"), MenuItem::new(icons::X, "Remove from Recent")];
                app.open_custom_menu(ui.ctx(), ROW_MENU, items, at, true);
            }
            None => {}
        }
    }
    // What is past either end fades out.
    if at > 0.0 {
        fade(&p, seen_in.with_max_x(view.left()), -1.0, t.h_bg);
    }
    if at < max {
        fade(&p, seen_in.with_min_x(view.right()), 1.0, t.h_bg);
    }
    if max > 0.0 {
        let page = step * COLS as f32;
        let goal = app.home.slide.goal();
        // An arrow at each side that there is more on, level with the pictures.
        let cy = view.top() + (TILE - TILE_TEXT) / 2.0;
        for (x, icon, by, name) in [(view.left(), icons::CHEVRON_LEFT, -page, "Newer"), (view.right(), icons::CHEVRON_RIGHT, page, "Older")] {
            let more = if by < 0.0 { goal > 0.5 } else { goal < max - 0.5 };
            if !more {
                continue;
            }
            let c = pos2(x + by.signum() * 22.0, cy);
            let r = Rect::from_center_size(c, vec2(32.0, 32.0));
            p.rect(r, cr(16.0), t.surface, Stroke::new(1.0, t.h_line), StrokeKind::Inside);
            let resp = widgets::IconBtn::new(icon).size(32.0).icon_size(17.0).show(ui, c, name);
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
            if resp.clicked() {
                app.home.slide.to = Some((goal + by).clamp(0.0, max));
                ui.ctx().request_repaint();
            }
        }
        // A dot for each four.
        let pages = count.div_ceil(COLS);
        let on = if goal > max - 0.5 { pages - 1 } else { (goal / page).round() as usize };
        for i in 0..pages {
            let c = pos2(mid + (i as f32 - (pages - 1) as f32 / 2.0) * 16.0, view.bottom() + 24.0);
            let resp = widgets::click_area(ui, Rect::from_center_size(c, vec2(16.0, 20.0)), ("home-page", i));
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Page {}", i + 1)));
            let k = anim(ui, resp.id.with("on"), i == on, 0.2).max(0.5 * anim(ui, resp.id.with("hover"), resp.hovered(), 0.15));
            p.circle_filled(c, 3.0, widgets::lerp_color(t.line2, t.h_muted, k));
            widgets::ring(&p, &resp, Rect::from_center_size(c, vec2(14.0, 14.0)), 7.0, t.accent);
            if resp.clicked() {
                app.home.slide.to = Some((i as f32 * page).min(max));
                ui.ctx().request_repaint();
            }
        }
    }
    if let Some(i) = app.take_pick(ROW_MENU)
        && let Some(path) = app.home.menu_for.take()
    {
        match i {
            0 => {
                if let Some(folder) = path.parent() {
                    crate::history::open_external(&folder.display().to_string());
                }
            }
            _ => forget = Some(path),
        }
    }
    if let Some(f) = forget {
        let list: Vec<PathBuf> = recent.into_iter().filter(|p| *p != f).collect();
        save(&list);
        app.home.recent = Some(list);
    }
}

enum RowAct {
    Open,
    /// Open its menu, its top right corner here.
    Menu(egui::Pos2),
}

/// One recent design: its picture on a tile, with its name and the day it was last edited under it, and
/// its menu while the pointer is there. What was done with it, and whether the keyboard just got to it.
fn recent_tile(app: &mut App, ui: &mut Ui, t: &Theme, r: Rect, path: &Path) -> (Option<RowAct>, bool) {
    let p = ui.painter().clone();
    let id = ui.scope_id().with(("recent", path));
    let resp = ui.interact(r, id, Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    let menu_open = app.menu_open(ROW_MENU) && app.home.menu_for.as_deref() == Some(path);
    let mr = Rect::from_min_size(pos2(r.right() - 32.0, r.top() + 6.0), vec2(26.0, 26.0));
    let mresp = ui.interact(mr, id.with("menu"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    mresp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "More"));
    let h = anim(ui, id.with("hover"), resp.hovered() || mresp.hovered() || mresp.has_focus() || menu_open, 0.15);
    let pic_area = r.with_max_y(r.bottom() - TILE_TEXT);
    p.rect_filled(pic_area, cr(12.0), widgets::lerp_color(t.h_soft, t.h_line, h * 0.7));
    let project: Option<Project> = app.projects.iter().find(|pr| pr.file.as_deref() == Some(path)).cloned();
    let open = project.as_ref().is_some_and(|pr| app.tabs.contains(&pr.id));
    let thumb = Rect::from_center_size(pic_area.center(), vec2(90.0, 64.0));
    // (One that is out of view has nowhere to grow from.)
    let hero = project.as_ref().filter(|_| p.clip_rect().contains_rect(thumb)).and_then(|pr| {
        app.home.hero_rects.push((pr.id, HeroOld { rect: thumb, cover: t.h_soft, radius: 9.0 }));
        app.vt_hero_layer(ui.ctx(), HeroTarget::Card(pr.id), thumb).map(|(layer, clip, op)| {
            let mut hp = egui::Painter::new(ui.ctx().clone(), layer, clip);
            hp.multiply_opacity(op);
            hp
        })
    });
    let pic = recent_thumb(app, path);
    paint_thumb(hero.as_ref().unwrap_or(&p), pic, thumb, 44.0);
    let title = project.as_ref().map(|pr| pr.title.clone()).unwrap_or_else(|| file_title(path));
    // Titles often go on to describe the design ("Coat hook: slim plate, …"): its name is enough here.
    let name = title.split_once(": ").map_or(title.as_str(), |(name, _)| name);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
    let edited = modified(path).and_then(|w| w.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| crate::history::edited(d.as_secs() as i64)).unwrap_or_default();
    // The day is enough here; the time is with the rest of it, over the tile.
    let day = edited.strip_prefix("Edited ").unwrap_or(&edited).split(" at ").next().unwrap_or_default();
    let day = if open { "Open".to_string() } else { day.get(..1).unwrap_or_default().to_uppercase() + day.get(1..).unwrap_or_default() };
    let x = r.left() + 2.0;
    put(&p, pos2(x, pic_area.bottom() + 8.0), Align2::LEFT_TOP, galley_elide(ui, name, sans(13.0, 500), mix(t.h_ink, 0.88, t.h_bg), r.width() - 4.0));
    put(&p, pos2(x, pic_area.bottom() + 27.0), Align2::LEFT_TOP, galley(ui, day, sans(12.0, 450), t.h_muted));
    if h > 0.0 {
        let mh = anim(ui, id.with("mh"), mresp.hovered() || menu_open, 0.15);
        if mh > 0.0 {
            p.rect_filled(mr, cr(8.0), alpha(t.line2, mh * 0.7));
        }
        icons::paint(&p, icons::ELLIPSIS, mr.center(), 16.0, alpha(widgets::lerp_color(t.h_muted, t.h_ink, mh), h));
    }
    widgets::ring(&p, &resp, pic_area, 12.0, t.accent);
    widgets::ring(&p, &mresp, mr, 8.0, t.accent);
    let focused = resp.gained_focus() || mresp.gained_focus();
    let resp = resp.on_hover_text(format!("{name}\n{edited}\n{}", tilde(path)));
    let act = if mresp.clicked() || resp.secondary_clicked() {
        Some(RowAct::Menu(mr.right_bottom() + vec2(0.0, 6.0)))
    } else {
        resp.clicked().then_some(RowAct::Open)
    };
    (act, focused)
}

/// `/home/me/Documents/x` as `~/Documents/x`.
fn tilde(d: &Path) -> String {
    let s = d.display().to_string();
    match std::env::var("HOME") {
        Ok(h) if !h.is_empty() && s.starts_with(&h) => format!("~{}", &s[h.len()..]),
        _ => s,
    }
}

/// A pill button with its left top corner at `at`, its words in the middle and its icon at the left: the main one filled with the accent, the
/// other quiet with a hairline.
fn button(ui: &mut Ui, t: &Theme, at: egui::Pos2, salt: &str, ic: &'static str, label: &str, main: bool) -> egui::Response {
    let g = galley(ui, label, sans(14.5, 600), if main { t.on_accent } else { t.h_ink });
    let r = Rect::from_min_size(at, BUTTON);
    let resp = ui.interact(r, ui.scope_id().with(salt), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    let h = anim(ui, resp.id.with("hover"), resp.hovered(), 0.15);
    let p = ui.painter();
    let round = cr(r.height() / 2.0);
    widgets::shadows(p, r, round, &t.shadow_sm());
    let fg = if main {
        p.rect_filled(r, round, widgets::lerp_color(t.accent, t.accent_hover, h));
        t.on_accent
    } else {
        p.rect(r, round, widgets::lerp_color(t.surface, mix(t.h_soft, 0.6, t.surface), h), Stroke::new(1.0, t.line2), StrokeKind::Inside);
        t.h_ink
    };
    icons::paint(p, ic, pos2(r.left() + 20.0 + 8.5, r.center().y), 17.0, fg);
    put(p, r.center(), Align2::CENTER_CENTER, g);
    widgets::ring(p, &resp, r, r.height() / 2.0, t.accent);
    resp
}

/// The macOS panel to open a design with, for `osascript`: it takes a file or a folder, where
/// AppleScript's own `choose file` takes files only. Cancelled, it fails, as that does.
const OPEN_PANEL: &str = "
ObjC.import('AppKit');
const app = $.NSApplication.sharedApplication;
app.setActivationPolicy($.NSApplicationActivationPolicyAccessory);
const panel = $.NSOpenPanel.openPanel;
panel.canChooseFiles = true;
panel.canChooseDirectories = true;
panel.allowsMultipleSelection = false;
panel.allowedFileTypes = $(['weave']);
panel.message = 'Open a Ploceus design or its folder';
app.activateIgnoringOtherApps(true);
if (panel.runModal != 1) throw 'cancelled';
panel.URL.path.js;
";

/// What a place is picked for.
#[derive(Clone, Copy)]
enum For {
    /// A design to open.
    Open,
    /// The folder design `id` is saved in.
    Save(u32),
}

/// Windows' own window to open a design, and to save one: `PLOCEUS_START` is what it starts with.
const OPEN_WINDOW: &str = "Add-Type -AssemblyName System.Windows.Forms; $d = New-Object System.Windows.Forms.OpenFileDialog; $d.Title = 'Open a Ploceus design'; $d.Filter = 'Ploceus designs|*.weave'; $d.InitialDirectory = $env:PLOCEUS_START; if ($d.ShowDialog() -eq 'OK') { [Console]::OutputEncoding = [Text.UTF8Encoding]::new(); $d.FileName }";
const SAVE_WINDOW: &str = "Add-Type -AssemblyName System.Windows.Forms; $d = New-Object System.Windows.Forms.SaveFileDialog; $d.Title = 'Save the design: name its folder'; $d.InitialDirectory = Split-Path $env:PLOCEUS_START; $d.FileName = Split-Path -Leaf $env:PLOCEUS_START; if ($d.ShowDialog() -eq 'OK') { [Console]::OutputEncoding = [Text.UTF8Encoding]::new(); $d.FileName }";

/// The system's own window to pick a file: the Finder's, Windows', and on Linux zenity's or
/// kdialog's, or else the desktop's by its portal. It starts in the home folder; `name` is what a
/// design to save is called. It runs on its own thread; `poll_pick` takes its answer.
fn pick_file(what: For, name: &str) {
    if PICKING.swap(true, Relaxed) {
        return;
    }
    let folder = home_folder();
    let start = folder.join(name).display().to_string();
    let save = matches!(what, For::Save(_));
    let title = if save { "Save the design: name its folder" } else { "Open a Ploceus design" };
    let cmd: Option<(&str, Vec<String>)> = if cfg!(target_os = "macos") {
        Some(("osascript", if save {
            vec!["-e".into(), format!("POSIX path of (choose file name with prompt \"{title}\" default name \"{}\")", name.replace(['"', '\\'], ""))]
        } else {
            vec!["-l".into(), "JavaScript".into(), "-e".into(), OPEN_PANEL.into()]
        }))
    } else if cfg!(windows) {
        Some(("powershell", ["-NoProfile", "-STA", "-Command", if save { SAVE_WINDOW } else { OPEN_WINDOW }].map(String::from).into()))
    } else if which("zenity") {
        let mut a: Vec<String> = vec!["--file-selection".into(), format!("--title={title}")];
        if save {
            a.extend(["--save".into(), format!("--filename={start}")]);
        } else {
            a.push("--file-filter=Ploceus designs | *.weave".into());
        }
        Some(("zenity", a))
    } else if which("kdialog") {
        Some(("kdialog", if save { vec!["--getsavefilename".into(), start.clone()] } else { vec!["--getopenfilename".into(), folder.display().to_string(), "*.weave|Ploceus designs".into()] }))
    } else {
        None
    };
    let slot = PICKED.get_or_init(Default::default).clone();
    #[cfg(target_os = "linux")]
    let name = name.to_string();
    std::thread::spawn(move || {
        let picked = match cmd {
            Some((exe, args)) => match std::process::Command::new(exe).args(args).env("PLOCEUS_START", if save { PathBuf::from(start) } else { folder.clone() }).output() {
                Ok(o) if o.status.success() => Pick::File(PathBuf::from(String::from_utf8_lossy(&o.stdout).trim()), what),
                Ok(_) => Pick::Cancelled,
                Err(_) => Pick::Failed(what),
            },
            #[cfg(target_os = "linux")]
            None => match crate::portal::pick_file(title, &folder, save.then_some(&*name)) {
                Ok(Some(p)) => Pick::File(p, what),
                Ok(None) => Pick::Cancelled,
                Err(_) => Pick::Failed(what),
            },
            #[cfg(not(target_os = "linux"))]
            None => Pick::Failed(what),
        };
        *slot.lock().unwrap() = Some(picked);
    });
}

fn home_folder() -> PathBuf {
    std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from).unwrap_or_default()
}

/// File ▸ Open…: the picker for a design to open.
pub fn open_design() {
    pick_file(For::Open, "");
}

/// Ask where design `id`, called `title`, is to be saved.
pub fn pick_place(id: u32, title: &str) {
    let name: String = title.chars().map(|c| if c.is_control() || "/\\:*?\"<>|".contains(c) { '-' } else { c }).collect();
    pick_file(For::Save(id), name.trim().trim_start_matches('.'));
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
    File(PathBuf, For),
    Cancelled,
    /// It could not be shown.
    Failed(For),
}

type Slot = std::sync::Arc<std::sync::Mutex<Option<Pick>>>;
static PICKED: std::sync::OnceLock<Slot> = std::sync::OnceLock::new();
/// One is open.
static PICKING: AtomicBool = AtomicBool::new(false);

/// Take the file picker's answer, if it came: open the file, or save the design there.
pub fn poll_pick(app: &mut App, ctx: &egui::Context) {
    let Some(slot) = PICKED.get() else { return };
    let Some(pick) = slot.lock().unwrap().take() else {
        if PICKING.load(Relaxed) {
            ctx.request_repaint_after(std::time::Duration::from_millis(150));
        }
        return;
    };
    PICKING.store(false, Relaxed);
    match pick {
        Pick::File(f, For::Save(id)) if !f.as_os_str().is_empty() => app.save_as(id, &f, ctx.input(|i| i.time)),
        Pick::File(f, For::Open) if !f.as_os_str().is_empty() => open_path(app, ctx, &f),
        Pick::Failed(what) => {
            let window = if matches!(what, For::Open) { "open" } else { "save" };
            let help = if cfg!(target_os = "linux") { " Install zenity or kdialog, and try again." } else { "" };
            app.notify(format!("Couldn't show your system's {window} window.{help}"));
            app.not_picked();
        }
        _ => app.not_picked(),
    }
}

fn open_path(app: &mut App, ctx: &egui::Context, f: &Path) {
    // A folder: the design in it. Of several, the first, which is the one named after the folder.
    if f.is_dir() {
        let found = designs_in(f);
        let Some(first) = found.first() else {
            app.notify(format!("No design in {}: pick a folder with a .weave file in it.", tilde(f)));
            return;
        };
        if found.len() > 1 {
            app.notify(format!("Opened {}, one of {} designs in this folder.", first.file_name().unwrap_or_default().to_string_lossy(), found.len()));
        }
        return open_path(app, ctx, first);
    }
    if f.extension().is_none_or(|e| e != "weave") {
        app.notify(format!("{} is not a Ploceus design. To bring in a file from another program, use Import.", f.file_name().unwrap_or_default().to_string_lossy()));
        return;
    }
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

fn which(exe: &str) -> bool {
    std::env::var_os("PATH").is_some_and(|p| std::env::split_paths(&p).any(|d| d.join(exe).is_file()))
}

// ---------------------------------------------------------------- recent designs

fn recent_file() -> Option<PathBuf> {
    crate::app::config_dir().map(|d| d.join("recent.json"))
}

/// The recent designs, newest first, that are still on disk.
pub fn load() -> Vec<PathBuf> {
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
/// runs leave the list alone, and one that is saved nowhere is not in it.
pub fn remember(app: &mut App, path: &Path) {
    if cfg!(test) || std::env::var_os("PLOCEUS_SHOT").is_some() || crate::saving::nowhere(path) {
        return;
    }
    let mut list = app.home.recent.take().unwrap_or_else(load);
    list.retain(|p| p != path);
    list.insert(0, path.to_path_buf());
    list.truncate(30);
    save(&list);
    app.home.recent = Some(list);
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
