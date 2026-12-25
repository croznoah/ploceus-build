//! Home: the start page. The logo, the app's name and a line about it, with Open design
//! and New design under them and a drawing of parts beside them; then the designs opened
//! recently (remembered between runs), and Tutorial and Settings at the foot.

use std::path::{Path, PathBuf};

use egui::{Align2, Color32, CursorIcon, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};

use crate::app::{App, HeroOld, HeroTarget, Nav};
use crate::chrome;
use crate::data::Project;
use crate::icons;
use crate::theme::{Theme, alpha, mix, mono, sans};
use crate::widgets::{self, MenuItem, Pill, anim, cr, galley, galley_elide, galley_wrap, put, theme};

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

/// The column's width.
const COL: f32 = 704.0;
/// How many recent designs show at most (fewer in a short window).
const SHOWN: usize = 6;
/// A recent design's row.
const ROW: f32 = 70.0;
/// From a row's left edge to its text, past the thumbnail.
const ROW_TEXT: f32 = 68.0;
/// The drawing beside the name: its size, and how far it reaches past the column's right edge.
const ART: egui::Vec2 = vec2(330.0, 260.0);
const ART_OUT: f32 = 29.0;
/// The menu of a recent design.
const ROW_MENU: &str = "home-row";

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
    let setup_h = setup_card_height(ui, col_w);
    // The drawing, the Recent line, and the links at the foot; the list takes what is left.
    let (head, foot) = (ART.y + 37.0, 45.0);
    let around = head + setup_h + 8.0 + foot;
    let fit = ((full.height() - 40.0 - around) / ROW).floor().max(1.0) as usize;
    let rows = recent.len().min(SHOWN).min(fit);
    let list_h = rows.max(1) as f32 * ROW + 8.0;
    let left = (full.center().x - col_w / 2.0).round();
    let top = (full.center().y - (around - 8.0 + list_h) / 2.0).max(full.top() + 20.0).round() + 8.0 * (1.0 - q);
    let mut ui = widgets::child(ui, full, "home-col");
    ui.multiply_opacity(q);
    let ui = &mut ui;
    let p = ui.painter().clone();

    // ------------------------------------------------ name, actions and drawing
    art(&p, Rect::from_min_size(pos2(left + col_w + ART_OUT - ART.x, top), ART), t.dark);
    let logo = Rect::from_min_size(pos2(left, top + 52.0), vec2(44.0, 44.0));
    icons::logo(&p, logo, t.dark);
    put(&p, pos2(logo.right() + 15.0, logo.center().y), Align2::LEFT_CENTER, galley(ui, "Ploceus Build", sans(33.0, 700), t.h_ink));
    put(&p, pos2(left, top + 121.0), Align2::LEFT_CENTER, galley(ui, "Design real parts by describing them", sans(17.0, 500), t.h_muted));
    let y = top + 157.0;
    let new = button(ui, &t, pos2(left, y), "home-new", icons::PLUS, "New design", true);
    if new.clicked() {
        pick_file(app, true);
    }
    if button(ui, &t, pos2(new.rect.right() + 10.0, y), "home-open", icons::FOLDER_OPEN, "Open design…", false).clicked() {
        pick_file(app, false);
    }

    let mut y = top + ART.y;
    if setup_h > 0.0 {
        setup_card(ui, Rect::from_min_size(pos2(left, y), vec2(col_w, setup_h - 24.0)), &t);
        y += setup_h;
    }

    // ------------------------------------------------ recent
    put(&p, pos2(left, y + 11.0), Align2::LEFT_CENTER, widgets::caps(ui, "Recent designs", &t));
    if !recent.is_empty() && quiet(ui, &t, pos2(left + col_w, y + 11.0), Align2::RIGHT_CENTER, "home-clear", None, "Clear").on_hover_text("Forget the recent designs (the files stay)").clicked() {
        save(&[]);
        app.home.recent = Some(vec![]);
    }
    y = y - ART.y + head;
    let card = Rect::from_min_size(pos2(left, y), vec2(col_w, list_h));
    // The window's own colour, with the picked tab's border and a shadow that stays close:
    // `t.shadow()` with less than half its blur and drop.
    let mut shadow = t.shadow();
    shadow[0].offset[1] = 3;
    shadow[0].blur = 10;
    widgets::card(&p, card, 20.0, t.h_bg, Some(t.line2), &shadow);

    // ------------------------------------------------ tutorial and settings
    let fy = card.bottom() + foot - 11.0;
    if quiet(ui, &t, pos2(left, fy), Align2::LEFT_CENTER, "home-tutorial", Some(icons::CIRCLE_HELP), "Tour").clicked() {
        app.tutorial = Some(Default::default());
    }
    if quiet(ui, &t, pos2(left + col_w, fy), Align2::RIGHT_CENTER, "home-settings", Some(icons::SETTINGS), "Settings").clicked() {
        app.settings = Some(Default::default());
    }

    if rows == 0 {
        put(&p, card.center(), Align2::CENTER_CENTER, galley(ui, "Designs you open show up here.", sans(13.5, 500), t.h_muted));
        return;
    }
    let mut ry = card.top() + 4.0;
    let mut forget = None;
    // Faint rules between the rows, from the text's edge (drawn first: a hovered
    // row's highlight covers them).
    for i in 1..rows {
        let y = ry + ROW * i as f32;
        widgets::hline(&p, card.left() + 4.0 + ROW_TEXT, card.right() - 20.0, y.round() + 0.5, t.h_line);
    }
    for path in recent.iter().take(rows) {
        let r = Rect::from_min_size(pos2(card.left() + 4.0, ry), vec2(card.width() - 8.0, ROW));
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
            Some(RowAct::Menu(at)) => {
                app.home.menu_for = Some(path.clone());
                let items = vec![MenuItem::new(icons::FOLDER, "Show in folder"), MenuItem::new(icons::X, "Remove from Recent")];
                app.open_custom_menu(ui.ctx(), ROW_MENU, items, at, true);
            }
            None => {}
        }
        ry += ROW;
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

/// The drawing beside the name (`assets/home-art.svg`), its metal and lines in the theme's greys.
fn art(p: &egui::Painter, rect: Rect, dark: bool) {
    const FILE: &str = include_str!("../assets/home-art.svg");
    // Name, light, dark. The gear is the logo's yellow in both.
    const COLOURS: [(&str, &str, &str); 11] = [
        ("top0", "#fcfdfe", "#666c78"),
        ("top1", "#e2e6ee", "#484d57"),
        ("side0", "#eef1f6", "#5d636f"),
        ("side1", "#c3c9d4", "#3c4049"),
        ("side2", "#98a1b1", "#292c33"),
        ("edge", "#858c9a", "#949ba8"),
        ("gold", "#a86c00", "#8a5800"),
        ("rule", "#a9b0bf", "#6f7682"),
        ("grid", "#e2e5ec", "#383a3f"),
        ("shade", "#aeb6c6", "#000000"),
        ("socket", "#4f5766", "#17191d"),
    ];
    fn doc(dark: bool) -> String {
        COLOURS.iter().fold(FILE.to_string(), |d, (name, l, k)| d.replace(&format!("var(--{name})"), if dark { k } else { l }))
    }
    thread_local! {
        static DOCS: (String, String) = (doc(false), doc(true));
    }
    DOCS.with(|(l, d)| icons::paint_svg(p, if dark { "home-art-dark" } else { "home-art" }, if dark { d } else { l }, rect, Color32::WHITE));
}

enum RowAct {
    Open,
    /// Open its menu, its top right corner here.
    Menu(egui::Pos2),
}

/// One recent design: its thumbnail (once it is loaded), name, last edit and menu.
fn recent_row(app: &mut App, ui: &mut Ui, t: &Theme, r: Rect, path: &Path) -> Option<RowAct> {
    let p = ui.painter().clone();
    let id = ui.scope_id().with(("recent", path));
    let resp = ui.interact(r, id, Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    let menu_open = app.menu_open(ROW_MENU) && app.home.menu_for.as_deref() == Some(path);
    let h = anim(ui, id.with("hover"), resp.hovered() || menu_open, 0.15);
    if h > 0.0 {
        p.rect_filled(r, cr(16.0), alpha(t.h_soft, h));
    }
    let project: Option<Project> = app.projects.iter().find(|pr| pr.file.as_deref() == Some(path)).cloned();
    let open = project.as_ref().is_some_and(|pr| app.tabs.contains(&pr.id));
    let thumb = Rect::from_min_size(pos2(r.left() + 10.0, r.center().y - 23.0), vec2(44.0, 46.0));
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
    paint_thumb(tp, pic, thumb, 30.0);
    let title = project.as_ref().map(|pr| pr.title.clone()).unwrap_or_else(|| file_title(path));
    // Titles often go on to describe the design ("Coat hook: slim plate, …"): its name is enough here.
    let title = title.split_once(": ").map_or(title.as_str(), |(name, _)| name);
    let edited = modified(path).and_then(|w| w.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| crate::history::edited(d.as_secs() as i64)).unwrap_or_default();
    let tx = r.left() + ROW_TEXT;
    let right = r.right() - 56.0 - if open { 60.0 } else { 0.0 };
    put(&p, pos2(tx, r.center().y), Align2::LEFT_BOTTOM, galley_elide(ui, title, sans(14.5, 600), t.h_ink, right - tx));
    let line = put(&p, pos2(tx, r.center().y + 2.0), Align2::LEFT_TOP, galley_elide(ui, &edited, sans(12.5, 500), t.h_muted, right - tx));
    // Where the file is, over the line.
    ui.interact(line, id.with("edited"), Sense::hover()).on_hover_text(tilde(path));
    if open {
        let g = galley(ui, "Open", sans(11.5, 600), t.on_accent);
        let chip = Rect::from_min_size(pos2(r.right() - 56.0 - 50.0, r.center().y - 11.0), vec2(g.size().x + 18.0, 22.0));
        p.rect_filled(chip, cr(11.0), t.accent);
        put(&p, chip.center(), Align2::CENTER_CENTER, g);
    }
    // Its menu.
    let mr = Rect::from_center_size(pos2(r.right() - 27.0, r.center().y), vec2(32.0, 32.0));
    let mresp = ui.interact(mr, id.with("menu"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    mresp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "More"));
    let mh = anim(ui, id.with("mh"), mresp.hovered() || menu_open, 0.15);
    if mh > 0.0 {
        p.rect_filled(mr, cr(10.0), alpha(t.h_line, mh));
    }
    icons::paint(&p, icons::ELLIPSIS, mr.center(), 17.0, widgets::lerp_color(t.h_muted, t.h_ink, mh));
    if mresp.clicked() || resp.secondary_clicked() {
        return Some(RowAct::Menu(mr.right_bottom() + vec2(0.0, 6.0)));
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

/// A pill button with its left top corner at `at`: the main one filled with the accent, the
/// other quiet with a hairline.
fn button(ui: &mut Ui, t: &Theme, at: egui::Pos2, salt: &str, ic: &'static str, label: &str, main: bool) -> egui::Response {
    let g = galley(ui, label, sans(14.5, 600), if main { t.on_accent } else { t.h_ink });
    let r = Rect::from_min_size(at, vec2(20.0 + 17.0 + 10.0 + g.size().x + 20.0, 42.0));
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
    put(p, pos2(r.left() + 20.0 + 17.0 + 10.0, r.center().y), Align2::LEFT_CENTER, g);
    resp
}

/// Words that act when clicked, with an icon before them or none: grey, ink when hovered.
fn quiet(ui: &mut Ui, t: &Theme, at: egui::Pos2, align: Align2, salt: &str, ic: Option<&'static str>, label: &str) -> egui::Response {
    let lead = if ic.is_some() { 24.0 } else { 0.0 };
    let font = sans(13.5, 560);
    let r = align.anchor_size(at, vec2(lead + widgets::text_width(ui, label, font.clone()), 22.0));
    let resp = widgets::click_area(ui, r.expand(6.0), salt);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    let fg = widgets::lerp_color(t.h_muted, t.h_ink, anim(ui, resp.id.with("hover"), resp.hovered(), 0.15));
    let p = ui.painter();
    if let Some(ic) = ic {
        icons::paint(p, ic, pos2(r.left() + 8.5, r.center().y), 16.0, fg);
    }
    widgets::text(ui, p, pos2(r.left() + lead, r.center().y), Align2::LEFT_CENTER, label, font, fg);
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
            "POSIX path of (choose file with prompt \"Open a Ploceus design or a STEP file\")".to_string()
        };
        Some(("osascript", vec!["-e".into(), script]))
    } else if cfg!(unix) && which("zenity") {
        let mut a: Vec<String> = vec!["--file-selection".into()];
        if save {
            a.extend(["--save".into(), "--title=New design: name its folder".into(), format!("--filename={start}")]);
        } else {
            a.extend(["--title=Open a Ploceus design or a STEP file".into(), "--file-filter=Designs and STEP files | *.weave *.step *.stp *.STEP *.STP".into(), "--file-filter=All files | *".into()]);
        }
        Some(("zenity", a))
    } else if cfg!(unix) && which("kdialog") {
        let op = if save { "--getsavefilename" } else { "--getopenfilename" };
        Some(("kdialog", vec![op.into(), if save { start.clone() } else { folder.display().to_string() }, if save { "*.weave|Ploceus designs" } else { "*.weave *.step *.stp *.STEP *.STP|Designs and STEP files" }.into()]))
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
    let imported = std::mem::take(&mut *IMPORTED.lock().unwrap_or_else(|e| e.into_inner()));
    for made in imported {
        match made {
            Ok(folder) => {
                if let Some(id) = create_design(app, &folder) {
                    app.navigate(ctx, Nav::Open(id));
                }
            }
            Err(e) => app.notify(e),
        }
    }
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

/// A STEP file read on its own thread: the folder of the design made from it, or why not.
type Imports = std::sync::Mutex<Vec<Result<PathBuf, String>>>;
static IMPORTED: Imports = Imports::new(Vec::new());

/// Open a STEP file: a new design in a folder of its own, holding a copy of the file and a
/// part for each of its solids. Read on its own thread (a big assembly takes many seconds);
/// `poll_pick` opens it when it is ready.
pub fn open_step(app: &mut App, ctx: &egui::Context, f: &Path) {
    let name = f.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    app.notify(format!("Reading {name}…"));
    let designs = crate::agent::new_design_folder().parent().map(Path::to_path_buf).unwrap_or_default();
    let (ctx, f) = (ctx.clone(), f.to_path_buf());
    std::thread::spawn(move || {
        let made = std::panic::catch_unwind(|| design_from_step(&f, &designs)).unwrap_or_else(|_| Err(format!("Can't read {name}: something in it stopped the reader.")));
        IMPORTED.lock().unwrap_or_else(|e| e.into_inner()).push(made);
        ctx.request_repaint();
    });
}

/// Write the design a STEP file makes into a folder of `designs` named after it. The folder
/// made from the same file before is used again, as it is now (its design may have been
/// worked on since); another folder of that name is left alone.
fn design_from_step(file: &Path, designs: &Path) -> Result<PathBuf, String> {
    let name = file.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let stem = file.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let title = stem.replace(['_', '-', '"'], " ").split_whitespace().collect::<Vec<_>>().join(" ");
    let title = if title.is_empty() { "Imported design".to_string() } else { title };
    let same = |copy: &Path| {
        let size = |p: &Path| std::fs::metadata(p).map(|m| m.len()).ok();
        size(copy).is_some() && size(copy) == size(file) && std::fs::read(copy).ok() == std::fs::read(file).ok()
    };
    let mut folder = designs.join(&title);
    for n in 2.. {
        if !folder.exists() {
            break;
        }
        if folder.join(ENTRY).is_file() && same(&folder.join(&name)) {
            return Ok(folder);
        }
        folder = designs.join(format!("{title} {n}"));
    }
    let imp = ploceus_eval::import::read(file).map_err(|e| {
        let fix = e.fix.map(|f| format!(" To fix it: {f}.")).unwrap_or_default();
        crate::american::american(&format!("Can't open {name}: {}.{fix}", e.message)).into_owned()
    })?;
    let parts = ploceus_eval::import::as_design(&imp, &name, &stem);
    let what = if imp.parts.len() == 1 { "1 solid".to_string() } else { format!("{} solids, each a part where the file puts it", imp.parts.len()) };
    let text = format!("design {} \"{title}\"\n\n// From {name}: {what}.\n\n{}", design_name(&stem), parts.replace("}\npart ", "}\n\npart "));
    let written = std::fs::create_dir_all(&folder).and_then(|_| std::fs::copy(file, folder.join(&name))).and_then(|_| std::fs::write(folder.join(ENTRY), text));
    written.map_err(|e| format!("Couldn't create {}: {e}", folder.display()))?;
    Ok(folder)
}

/// A folder's or file's name as a design's: `Bird feeder` is `bird_feeder`.
fn design_name(stem: &str) -> String {
    let mut name: String = stem.chars().map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '_' }).collect();
    while name.contains("__") {
        name = name.replace("__", "_");
    }
    let n = name.trim_matches('_').to_string();
    if n.is_empty() || n.starts_with(|c: char| c.is_ascii_digit()) { format!("design_{n}").trim_end_matches('_').to_string() } else { n }
}

fn open_path(app: &mut App, ctx: &egui::Context, f: &Path) {
    if ploceus_eval::import::is_step(&f.to_string_lossy()) && f.is_file() {
        open_step(app, ctx, f);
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

/// Make a new design in `folder`: the folder, `design.weave` in it (its `design`
/// line named after the folder) and a git repository holding that first version;
/// then add it and remember it. A folder that already holds a design is opened
/// as it is (nothing is overwritten).
fn create_design(app: &mut App, folder: &Path) -> Option<u32> {
    let stem = folder.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "design".into());
    let name = design_name(&stem);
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

    /// Opening a STEP file makes a design of its own with a part for each solid; opening it
    /// again finds that design, with the work done on it since.
    #[test]
    fn a_step_file_opens_as_a_design_of_its_parts() {
        let dir = tempfile::tempdir().unwrap();
        let designs = dir.path().join("designs");
        let step = dir.path().join("Pin-holder.STEP");
        std::fs::write(&step, include_str!("../../crates/ploceus-kernel/tests/dialects/onshape_assembly_m.step")).unwrap();
        let folder = design_from_step(&step, &designs).unwrap();
        assert_eq!(folder, designs.join("Pin holder"));
        let src = std::fs::read_to_string(folder.join(ENTRY)).unwrap();
        let m = ploceus_eval::evaluate_in(&src, Some(&folder));
        // (The file does not say what they are made of: that is all that is missing.)
        let errors: Vec<_> = m.diags.iter().filter(|d| d.severity == ploceus_lang::Severity::Error).map(|d| d.message.as_str()).collect();
        assert_eq!(errors, ["`block_1`, `block_2` and `pin` have no material"]);
        assert_eq!(m.parts.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["block_1", "block_2", "pin"]);
        assert_eq!(file_title(&folder.join(ENTRY)), "Pin holder");
        // The same file again: the same design, its changes kept.
        std::fs::write(folder.join(ENTRY), format!("{src}// mine\n")).unwrap();
        assert_eq!(design_from_step(&step, &designs).unwrap(), folder);
        assert!(std::fs::read_to_string(folder.join(ENTRY)).unwrap().ends_with("// mine\n"));
        // Another file of that name: a folder beside it.
        std::fs::write(&step, include_str!("../../crates/ploceus-kernel/tests/dialects/listed_twice.step")).unwrap();
        assert_eq!(design_from_step(&step, &designs).unwrap(), designs.join("Pin holder 2"));
        // One that cannot be read leaves nothing behind.
        std::fs::write(&step, "not a STEP file").unwrap();
        assert!(design_from_step(&step, &designs).unwrap_err().starts_with("Can't open Pin-holder.STEP"));
        assert!(!designs.join("Pin holder 3").exists());
    }
}
