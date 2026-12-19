//! Drive: the home screen (`Drive.svelte`). Header with search, the template
//! gallery, then every design as a card (grid) or a row (list).

use egui::{Align2, Color32, CursorIcon, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};

use std::collections::HashMap;

use crate::app::{App, HeroOld, HeroTarget, MenuFor, Nav};
use crate::data::{Project, templates};
use crate::icons::{self, icon};
use crate::theme::{Theme, alpha, hex, mix, mono, sans};
use crate::widgets::{self, IconBtn, Pill, SegOpt, anim, cr, ease, galley, galley_elide, galley_ls, galley_wrap, put, theme};
use crate::chrome;

#[derive(Default)]
pub struct DriveState {
    pub query: String,
    /// 0 grid, 1 list
    pub view: usize,
    /// 0 last modified, 1 date created, 2 name
    pub sort: usize,
    /// When Drive was entered (its cards' staggered rise).
    pub start: Option<f64>,
    /// Each shown card's `design-hero` element (thumb or list mini), this frame.
    pub hero_rects: Vec<(u32, HeroOld)>,
    /// A star was toggled: cards fly between the sections (`MOVE_MS` 520, cubicOut).
    flip: Option<Flip>,
    /// Where each card was drawn last frame, relative to the page's content origin.
    last_rects: HashMap<u32, Rect>,
    /// The Starred section's height (with its margin) while it last showed.
    starred_h: f32,
}

struct Flip {
    id: u32,
    start: f64,
    from: HashMap<u32, Rect>,
}

/// Starring moves a card between Starred and My designs over 520ms.
const MOVE: f32 = 0.52;

impl DriveState {
    /// About to toggle the star of `id`: the cards will move from where they are now.
    pub fn star(&mut self, ctx: &egui::Context, id: u32) {
        self.flip = Some(Flip { id, start: ctx.input(|i| i.time), from: self.last_rects.clone() });
    }
}

const INK: Color32 = hex(0x24252a);

pub fn show(app: &mut App, ui: &mut Ui) {
    let t = theme(ui.ctx());
    let full = ui.max_rect();
    ui.painter().rect_filled(full, 0.0, t.h_bg);
    let now = widgets::now(ui);
    let start = *app.drive.start.get_or_insert(now);
    app.drive.hero_rects.clear();

    // ------------------------------------------------ header
    let header = Rect::from_min_size(full.min, vec2(full.width(), 80.0));
    chrome::drag_region(ui, header, "drive");
    let p = ui.painter().clone();
    p.rect_filled(header, 0.0, t.h_bg);
    widgets::hline(&p, header.left(), header.right(), header.bottom() - 0.5, t.h_line);
    let cy = header.center().y;

    // Brand at a 4% inset (clears macOS's traffic lights).
    let mut bx = header.left() + (full.width() * 0.04).max(14.0);
    if chrome::is_mac() {
        bx = bx.max(header.left() + chrome::LIGHTS);
    }
    icons::logo(&p, Rect::from_center_size(pos2(bx + 18.0, cy), vec2(36.0, 36.0)), 56.0);
    let g = galley_ls(ui, "Panda Build", sans(21.0, 500), t.h_muted, -0.04);
    put(&p, pos2(bx + 46.0, cy), Align2::LEFT_CENTER, g);

    // Search, centred: grid `1fr minmax(220px, 520px) 1fr` with 26px gaps.
    let sw = (full.width() - 28.0 - 52.0).clamp(220.0, 520.0).min(520.0);
    let sr = Rect::from_center_size(pos2(header.center().x, cy), vec2(sw, 46.0));
    let search_id = ui.scope_id().with("drive-search");
    let focused = ui.ctx().memory(|m| m.has_focus(search_id));
    let f = anim(ui, search_id.with("ring"), focused, 0.18);
    if f > 0.0 {
        p.rect_filled(sr.expand(2.0), cr(25.0), alpha(t.accent, f));
    }
    p.rect_filled(sr, cr(23.0), t.h_soft);
    icons::paint(&p, icons::SEARCH, pos2(sr.left() + 18.0 + 9.5, cy), 19.0, t.h_muted);
    let mut input = Rect::from_min_max(pos2(sr.left() + 18.0 + 19.0 + 10.0, sr.top()), pos2(sr.right() - 10.0, sr.bottom()));
    if !app.drive.query.is_empty() {
        input.max.x -= 34.0;
        let c = pos2(sr.right() - 10.0 - 14.0, cy);
        if IconBtn::new(icons::X).size(28.0).icon_size(15.0).color(t.h_muted).hover_bg(t.h_soft).hover_color(t.h_ink).instant().show(ui, c, "clear").clicked() {
            app.drive.query.clear();
        }
    }
    {
        let edit = egui::TextEdit::singleline(&mut app.drive.query)
            .id(search_id)
            .frame(egui::Frame::NONE)
            .font(sans(15.0, 500))
            .text_color(t.h_ink)
            .hint_text(egui::RichText::new("Search projects").color(t.h_muted).font(sans(15.0, 500)))
            .align(egui::Align2::LEFT_CENTER)
            .margin(egui::Margin::ZERO);
        ui.put(input, edit);
    }

    // Actions: help, settings, then window controls.
    let right = chrome::window_controls(ui, header.right() - 14.0, cy);
    let ghost = |ui: &mut Ui, x: f32, ic: &'static str, salt: &str| {
        IconBtn::new(ic).size(36.0).icon_size(18.0).color(t.h_muted).hover_bg(t.h_soft).hover_color(t.h_ink).ghost().show(ui, pos2(x, cy), salt)
    };
    let x_settings = right - 18.0;
    if ghost(ui, x_settings, icons::SETTINGS, "settings").on_hover_text("Settings (Ctrl+,)").clicked() {
        app.settings = Some(Default::default());
    }
    if ghost(ui, x_settings - 40.0, icons::CIRCLE_HELP, "help").on_hover_text("Replay tutorial").clicked() {
        app.tutorial = Some(Default::default());
    }

    // ------------------------------------------------ body (scrolls)
    let body = Rect::from_min_max(pos2(full.left(), header.bottom()), full.max);
    let mut child = widgets::child(ui, body, "drive-body");
    egui::ScrollArea::vertical().id_salt("drive-scroll").auto_shrink([false, false]).show(&mut child, |ui| {
        body_ui(app, ui, &t, start, now);
    });
}

fn body_ui(app: &mut App, ui: &mut Ui, t: &Theme, start: f64, now: f64) {
    let _ = now;
    let avail = ui.available_width();
    let w = (avail * 0.91).min(1208.0);
    let left = ui.max_rect().left() + (avail - w) / 2.0;
    let top = ui.max_rect().top();
    let mut y = top + 44.0;
    let searching = !app.drive.query.trim().is_empty();

    // Order and filter.
    let q = app.drive.query.trim().to_lowercase();
    let mut shown: Vec<Project> = app.projects.iter().filter(|p| q.is_empty() || p.title.to_lowercase().contains(&q)).cloned().collect();
    match app.drive.sort {
        2 => shown.sort_by(|a, b| a.title.to_lowercase().cmp(&b.title.to_lowercase())),
        1 => shown.sort_by(|a, b| a.created_rank.cmp(&b.created_rank)),
        _ => shown.sort_by_key(|p| p.edited_min),
    }
    let starred: Vec<Project> = if searching { vec![] } else { shown.iter().filter(|p| p.starred).cloned().collect() };
    let others: Vec<Project> = if searching { shown.clone() } else { shown.iter().filter(|p| !p.starred).cloned().collect() };

    // First measure the content height so the scroll area knows it.
    let gallery_h = if searching { 0.0 } else { 21.0 * 1.5 + 20.0 + ((w - 19.0 * 4.0) / 5.0) / 1.1 + 50.0 };
    let cols = grid_cols(w);
    let view = app.drive.view;
    let grid_h = |n: usize| -> f32 {
        if n == 0 {
            return 0.0;
        }
        if view == 0 {
            let rows = n.div_ceil(cols);
            rows as f32 * CARD_H + (rows - 1) as f32 * 19.0
        } else {
            n as f32 * 68.0 + (n - 1) as f32 * 6.0
        }
    };
    // The Starred section opens and closes by its height (`grow`) only right
    // after a star is toggled; otherwise it is there or not.
    let present = !starred.is_empty();
    if present {
        app.drive.starred_h = 34.0 + 22.0 + grid_h(starred.len()) + 44.0;
    }
    let ctx = ui.ctx().clone();
    let moving = app.drive.flip.as_ref().is_some_and(|f| widgets::elapsed(&ctx, f.start) < MOVE);
    let gid = ui.scope_id().with("starred-grow");
    let grow = if moving {
        widgets::tween(&ctx, gid, if present { 1.0 } else { 0.0 }, MOVE, widgets::cubic_out)
    } else {
        widgets::tween_set(&ctx, gid, if present { 1.0 } else { 0.0 });
        if present { 1.0 } else { 0.0 }
    };
    let starred_h = grow * app.drive.starred_h;
    let others_h = if others.is_empty() { 212.0 } else { grid_h(others.len()) };
    // The research browser's first-launch download, while it runs or if it failed.
    let setup_h = setup_card_height(ui, w);
    let total = 44.0 + setup_h + gallery_h + starred_h + 39.0 + 22.0 + others_h + 64.0;
    let (alloc, _) = ui.allocate_exact_size(vec2(avail, total), Sense::hover());
    let _ = alloc;
    let p = ui.painter().clone();

    if setup_h > 0.0 {
        setup_card(ui, Rect::from_min_size(pos2(left, y), vec2(w, setup_h - 28.0)), t);
        y += setup_h;
    }

    // ------------------------------------------------ Start a design
    if !searching {
        let g = galley_ls(ui, "Start a design", sans(21.0, 700), t.h_ink, -0.03);
        put(&p, pos2(left, y), Align2::LEFT_TOP, g);
        y += 21.0 * 1.5 + 20.0;
        let cw = (w - 19.0 * 4.0) / 5.0;
        let ch = cw / 1.1;
        // The split slot: New design over Import file.
        let half = (ch - 12.0) / 2.0;
        let slots = [("New design", "Start from scratch", icons::PLUS, 24.0), ("Open file", "A .panda design on disk", icons::UPLOAD, 21.0)];
        for (i, (title, sub, ic, isz)) in slots.iter().enumerate() {
            let r = Rect::from_min_size(pos2(left, y + i as f32 * (half + 12.0)), vec2(cw, half));
            let resp = ui.interact(r, ui.scope_id().with(("blank", i)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
            // `box-shadow 0.2s var(--ease)`; the round icon `transform 0.22s var(--ease)` to 1.1.
            let h = anim(ui, resp.id.with("shadow"), resp.hovered(), 0.2);
            let zoom = anim(ui, resp.id.with("zoom"), resp.hovered(), 0.22);
            if h > 0.0 {
                let s: Vec<_> = t.h_shadow().into_iter().map(|mut s| { s.color = alpha(s.color, h); s }).collect();
                widgets::shadows(&p, r, cr(17.0), &s);
            }
            p.rect_filled(r, cr(17.0), t.h_soft);
            widgets::dashed_rect(&p, r, 17.0, mix(t.h_muted, 0.4, Color32::TRANSPARENT));
            let cy = r.center().y;
            let tg = galley(ui, *title, sans(15.0, 650), t.h_ink);
            let sg = galley(ui, *sub, sans(12.0, 500), t.h_muted);
            let th = tg.size().y + 2.0 + sg.size().y;
            put(&p, pos2(r.left() + 18.0, cy - th / 2.0), Align2::LEFT_TOP, tg);
            put(&p, pos2(r.left() + 18.0, cy + th / 2.0), Align2::LEFT_BOTTOM, sg);
            let pc = pos2(r.right() - 14.0 - 21.0, cy);
            let rad = 21.0 * (1.0 + 0.1 * zoom);
            widgets::shadows(&p, Rect::from_center_size(pc, vec2(rad * 2.0, rad * 2.0)), cr(rad), &t.shadow_sm());
            let (bg, fg) = if i == 0 { (t.accent, t.on_accent) } else { (t.h_ink, t.h_soft) };
            p.circle_filled(pc, rad, bg);
            icons::paint(&p, *ic, pc, isz * (1.0 + 0.1 * zoom), fg);
            if resp.clicked() {
                if i == 0 {
                    let id = app.projects.iter().map(|p| p.id).max().unwrap_or(0) + 1;
                    app.projects.insert(0, Project {
                        id,
                        title: "New design".into(),
                        theme: crate::theme::hex(crate::theme::SWATCHES[id as usize % 8].1),
                        edited_min: 0,
                        created_rank: 0,
                        starred: false,
                        working: false,
                        model: crate::data::ModelKind::Empty,
                        canvas: [220.0, 220.0, 250.0],
                        bed: false,
                        file: None,
                    });
                    app.navigate(ui.ctx(), Nav::Open(id));
                } else {
                    // Open a `.panda` file by path (no native file dialog yet).
                    app.open_prompt = Some(String::new());
                }
            }
        }
        // Templates.
        for (i, tpl) in templates().iter().enumerate() {
            let r = Rect::from_min_size(pos2(left + (i + 1) as f32 * (cw + 19.0), y), vec2(cw, ch));
            let resp = ui.interact(r, ui.scope_id().with(("tpl", i)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
            // `box-shadow 0.2s var(--ease)`; the picture `transform 0.22s var(--ease)` to 1.05.
            let h = anim(ui, resp.id.with("shadow"), resp.hovered(), 0.2);
            let zoom = anim(ui, resp.id.with("zoom"), resp.hovered(), 0.22);
            if h > 0.0 {
                let s: Vec<_> = t.h_shadow().into_iter().map(|mut s| { s.color = alpha(s.color, h); s }).collect();
                widgets::shadows(&p, r, cr(17.0), &s);
            }
            p.rect_filled(r, cr(17.0), mix(tpl.tint, 0.86, Color32::WHITE));
            // Image fills the space above the label (padding 12 15 14, gap 5).
            let label_h = 15.0 * 1.5;
            let img_r = Rect::from_min_max(pos2(r.left() + 15.0, r.top() + 12.0), pos2(r.right() - 15.0, r.bottom() - 14.0 - label_h - 5.0));
            let tex = &app.template_tex[i];
            let pad = crate::app::TEMPLATE_PAD as f32;
            let ts = tex.resolution_vec2() - vec2(pad, pad) * 2.0;
            let s = (img_r.width() / ts.x).min(img_r.height() / ts.y) * (1.0 + 0.05 * zoom);
            let ir = Rect::from_center_size(img_r.center(), ts * s).expand(pad * s);
            p.image(tex.id(), ir, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
            let ly = r.bottom() - 14.0 - label_h / 2.0;
            put(&p, pos2(r.left() + 17.0, ly), Align2::LEFT_CENTER, galley(ui, tpl.name, sans(15.0, 600), INK));
            icons::paint(&p, icons::ARROW_UP_RIGHT, pos2(r.right() - 17.0 - 8.0, ly), 16.0, INK);
            if resp.clicked() {
                // A new design from the template, with its (dummy) model.
                let id = app.projects.iter().map(|p| p.id).max().unwrap_or(0) + 1;
                app.projects.insert(0, Project {
                    id,
                    title: tpl.name.into(),
                    theme: tpl.theme,
                    edited_min: 0,
                    created_rank: 0,
                    starred: false,
                    working: false,
                    model: tpl.model,
                    canvas: [220.0, 220.0, 250.0],
                    bed: false,
                    file: None,
                });
                app.navigate(ui.ctx(), Nav::Open(id));
            }
        }
        y += ch + 50.0;
    }

    // ------------------------------------------------ Starred
    let origin = pos2(left, top);
    let mut cards: Vec<(Project, Rect, f32)> = vec![];
    if grow > 0.0 {
        // `--open: t²` fades the heading while the height changes.
        let mut hp = p.clone();
        hp.multiply_opacity(grow * grow);
        toolbar(app, ui, &hp, t, left, w, y, "Starred", false);
        designs(app, left, w, y + 34.0 + 22.0, &starred, start, &ctx, &mut cards);
    }
    y += starred_h;

    // ------------------------------------------------ My designs
    toolbar(app, ui, &p, t, left, w, y, if searching { "Search results" } else { "My designs" }, true);
    y += 39.0 + 22.0;
    if others.is_empty() {
        let r = Rect::from_min_size(pos2(left, y), vec2(w, 212.0));
        // `.empty { animation: fade 0.4s var(--ease) }` as it appears.
        let at = widgets::appeared(&ctx, ui.scope_id().with("empty"), true).unwrap_or(now);
        let mut p = p.clone();
        p.multiply_opacity(widgets::play(&ctx, at, 0.0, 0.4, ease));
        p.rect_filled(r, cr(18.0), t.h_soft);
        let cx = r.center().x;
        let mut yy = r.top() + 60.0;
        icons::paint(&p, icon(icons::BOX).stroke(1.4), pos2(cx, yy + 17.5), 35.0, t.h_muted);
        yy += 35.0 + 6.0 + 8.0;
        let (title, sub) = if searching {
            ("No matching projects", "")
        } else if !starred.is_empty() {
            ("Everything is starred", "Unstarred designs show up here.")
        } else {
            ("No projects yet", "Start from scratch, import a file or pick a template above.")
        };
        let g = galley(ui, title, sans(18.0, 600), t.h_ink);
        let gh = g.size().y;
        put(&p, pos2(cx, yy), Align2::CENTER_TOP, g);
        yy += gh + 6.0;
        if searching {
            let rr = widgets::text(ui, &p, pos2(cx, yy), Align2::CENTER_TOP, "Clear search", sans(15.0, 600), t.accent);
            if widgets::click_area(ui, rr, "clear-search").clicked() {
                app.drive.query.clear();
            }
        } else {
            widgets::text(ui, &p, pos2(cx, yy), Align2::CENTER_TOP, sub, sans(15.0, 500), t.h_muted);
        }
    } else {
        widgets::appeared(&ctx, ui.scope_id().with("empty"), false);
        designs(app, left, w, y, &others, start, &ctx, &mut cards);
    }

    // Cards fly from where they were when the star was toggled (`flip` and the
    // send/receive pair: translate and scale from the old box, cubicOut).
    let flip_k = app.drive.flip.as_ref().map(|f| (widgets::elapsed(&ctx, f.start) / MOVE).clamp(0.0, 1.0));
    if flip_k.is_some_and(|k| k < 1.0) {
        ctx.request_repaint();
    }
    let e = widgets::cubic_out(flip_k.unwrap_or(1.0));
    let flying = app.drive.flip.as_ref().map(|f| f.id);
    let mut last = HashMap::new();
    let mut shown: Vec<(Project, Rect, f32)> = cards
        .into_iter()
        .map(|(pr, r, k)| {
            let from = app.drive.flip.as_ref().and_then(|f| f.from.get(&pr.id)).map(|o| o.translate(origin.to_vec2()));
            let r = match (from, flip_k) {
                (Some(o), Some(_)) => Rect::from_min_max(o.min.lerp(r.min, e), o.max.lerp(r.max, e)),
                _ => r,
            };
            last.insert(pr.id, r.translate(-origin.to_vec2()));
            (pr, r, k)
        })
        .collect();
    if flip_k.is_some_and(|k| k >= 1.0) {
        app.drive.flip = None;
    }
    app.drive.last_rects = last;
    // The moving card passes over the others (`z-index: 5`).
    shown.sort_by_key(|(pr, ..)| Some(pr.id) == flying);
    let open_ids = app.tabs.clone();
    for (pr, rect, k) in shown {
        if !ui.is_rect_visible(rect) {
            continue;
        }
        // The whole card fades with its rise, buttons included.
        let mut cui = ui.new_child(egui::UiBuilder::new().max_rect(ui.max_rect()).id_salt(("design", pr.id)));
        cui.multiply_opacity(k);
        let cp = cui.painter().clone();
        if app.drive.view == 0 {
            design_card(app, &mut cui, &cp, t, rect, &pr, open_ids.contains(&pr.id), 1.0);
        } else {
            design_row(app, &mut cui, &cp, t, rect, &pr, open_ids.contains(&pr.id), 1.0);
        }
    }
}

const CARD_H: f32 = 261.0;

fn grid_cols(w: f32) -> usize {
    (((w + 19.0) / (300.0 + 19.0)).floor() as usize).max(1)
}

#[allow(clippy::too_many_arguments)]
fn toolbar(app: &mut App, ui: &mut Ui, p: &egui::Painter, t: &Theme, left: f32, w: f32, y: f32, title: &str, controls: bool) {
    let cy = y + 39.0 / 2.0;
    let g = galley_ls(ui, title, sans(26.0, 700), t.h_ink, -0.03);
    put(p, pos2(left, cy), Align2::LEFT_CENTER, g);
    if !controls {
        return;
    }
    // View toggle (segmented sm) at the right, sort button before it.
    let mut view = app.drive.view;
    let seg = widgets::segmented(
        ui,
        pos2(left + w, cy),
        Align2::RIGHT_CENTER,
        "drive-view",
        &[SegOpt::icon(icons::LAYOUT_GRID), SegOpt::icon(icons::LIST)],
        &mut view,
        true,
    );
    app.drive.view = view;
    let labels = ["Last modified", "Date created", "Name"];
    let open = matches!(app.menu, Some((_, MenuFor::Sort)));
    // `.sort svg { transition: transform 0.2s var(--ease) }`: the chevron turns over while the menu is open.
    let rot = anim(ui, ui.scope_id().with("sort-chev"), open, 0.2) * std::f32::consts::PI;
    let pill = Pill::new(labels[app.drive.sort]).icon_right(icons::CHEVRON_DOWN).icon_right_rot(rot).pad(13.0).font(sans(12.5, 560)).shadow().active(open);
    let resp = pill.show_at(ui, pos2(seg.left() - 10.0, cy), Align2::RIGHT_CENTER);
    if resp.clicked() {
        let pos = pos2(resp.rect.right(), resp.rect.bottom() + 6.0);
        app.open_menu(ui.ctx(), MenuFor::Sort, pos, true);
    }
}

/// The entrance animation (`.rise`: `rise 0.45s var(--ease) both`, delayed
/// 35ms a card (up to 12) in the grid, 20ms a row (up to 16) in the list).
fn rise(ctx: &egui::Context, start: f64, i: usize, grid: bool) -> f32 {
    let delay = if grid { i.min(12) as f32 * 0.035 } else { i.min(16) as f32 * 0.02 };
    widgets::play(ctx, start, delay, 0.45, ease)
}

/// Lay out a list of designs from `y`: (design, rect, rise progress).
#[allow(clippy::too_many_arguments)]
fn designs(app: &App, left: f32, w: f32, y: f32, list: &[Project], start: f64, ctx: &egui::Context, out: &mut Vec<(Project, Rect, f32)>) {
    if app.drive.view == 0 {
        let cols = grid_cols(w);
        let cw = (w - 19.0 * (cols - 1) as f32) / cols as f32;
        for (i, pr) in list.iter().enumerate() {
            let (c, r) = (i % cols, i / cols);
            let k = rise(ctx, start, i, true);
            let rect = Rect::from_min_size(pos2(left + c as f32 * (cw + 19.0), y + r as f32 * (CARD_H + 19.0) + (1.0 - k) * 8.0), vec2(cw, CARD_H));
            out.push((pr.clone(), rect, k));
        }
    } else {
        for (i, pr) in list.iter().enumerate() {
            let k = rise(ctx, start, i, false);
            let rect = Rect::from_min_size(pos2(left, y + i as f32 * 74.0 + (1.0 - k) * 8.0), vec2(w, 68.0));
            out.push((pr.clone(), rect, k));
        }
    }
}

fn tint(theme: Color32) -> Color32 {
    mix(theme, 0.16, Color32::WHITE)
}

#[allow(clippy::too_many_arguments)]
fn design_card(app: &mut App, ui: &mut Ui, p: &egui::Painter, t: &Theme, rect: Rect, pr: &Project, open: bool, k: f32) {
    let mut pp = p.clone();
    pp.multiply_opacity(k);
    let p = &pp;
    let resp = ui.interact(rect, ui.scope_id().with(("card", pr.id)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    // `.card { transition: box-shadow 0.2s var(--ease) }`; its picture zooms to 1.04
    // over 0.22s.
    let h = anim(ui, resp.id.with("shadow"), resp.hovered(), 0.2);
    let zoom = 1.0 + 0.04 * anim(ui, resp.id.with("zoom"), resp.hovered(), 0.22);
    if h > 0.0 {
        let s: Vec<_> = t.h_shadow().into_iter().map(|mut s| { s.color = alpha(s.color, h); s }).collect();
        widgets::shadows(p, rect, cr(17.0), &s);
    }
    p.rect_filled(rect, cr(17.0), tint(pr.theme));
    // Thumb: 190px tall, padding 16 12 8. It is the `design-hero` that flies
    // to the editor's stage and back.
    let thumb = Rect::from_min_size(pos2(rect.left() + 15.0, rect.top() + 12.0), vec2(rect.width() - 30.0, 190.0));
    app.drive.hero_rects.push((pr.id, HeroOld { rect: thumb, cover: tint(pr.theme), radius: 0.0 }));
    let hero = app.vt_hero_layer(ui.ctx(), HeroTarget::Card(pr.id), thumb).map(|(layer, clip, op)| {
        let mut hp = egui::Painter::new(ui.ctx().clone(), layer, clip);
        hp.multiply_opacity(op);
        hp
    });
    let tp = hero.as_ref().unwrap_or(p);
    let img = Rect::from_min_max(thumb.min + vec2(12.0, 16.0), thumb.max - vec2(12.0, 8.0));
    draw_thumb(tp, pr, Rect::from_center_size(img.center(), img.size() * zoom), 150.0 * zoom);
    // Status chips at the thumb's top-left.
    let mut cx = thumb.left() - 3.0;
    let cy = thumb.top() - 2.0 + 12.0;
    if open {
        cx = chip(ui, tp, cx, cy, icons::PANEL_TOP, "Open", INK, Color32::WHITE) + 6.0;
    }
    if pr.working {
        chip(ui, tp, cx, cy, icons::GRID3_X3, "Working", INK, Color32::WHITE);
    }
    // Star: shown on card hover or when starred (`transition: opacity 0.18s,
    // color 0.18s, background 0.18s`).
    let sc = pos2(thumb.right() + 7.0 - 16.0, thumb.top() - 4.0 + 16.0);
    let srect = Rect::from_center_size(sc, vec2(32.0, 32.0));
    let sresp = ui.interact(srect, ui.scope_id().with(("star", pr.id)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    let vis = widgets::anim_with(ui, sresp.id.with("vis"), pr.starred || resp.hovered() || sresp.hovered(), 0.18, widgets::css_ease);
    let bg = widgets::tween_color(ui.ctx(), sresp.id.with("bg"), if sresp.hovered() { alpha(INK, 0.06) } else { Color32::TRANSPARENT }, 0.18, widgets::css_ease);
    let col = if pr.starred { mix(pr.theme, 0.75, INK) } else if sresp.hovered() { INK } else { alpha(INK, 0.6) };
    let col = widgets::tween_color(ui.ctx(), sresp.id.with("fg"), col, 0.18, widgets::css_ease);
    if vis > 0.0 {
        tp.rect_filled(srect, cr(16.0), alpha(bg, vis));
        let ic = if pr.starred { icon(icons::STAR).filled() } else { icon(icons::STAR) };
        icons::paint(tp, ic, sc, 16.0, alpha(col, vis));
    }
    if sresp.clicked() {
        app.drive.star(ui.ctx(), pr.id);
        if let Some(x) = app.projects.iter_mut().find(|x| x.id == pr.id) {
            x.starred = !x.starred;
        }
        return;
    }
    // Info row.
    let info_top = thumb.bottom() + 6.0;
    let text_w = rect.width() - 30.0 - 2.0 - 6.0 - 36.0 + 7.0;
    let tg = galley_elide(ui, &pr.title, sans(15.0, 600), INK, text_w);
    put(p, pos2(rect.left() + 17.0, info_top + 11.25), Align2::LEFT_CENTER, tg);
    let sg = galley(ui, format!("Edited {}", pr.edited()), sans(12.5, 500), alpha(INK, 0.6));
    put(p, pos2(rect.left() + 17.0, info_top + 22.5 + 9.4), Align2::LEFT_CENTER, sg);
    let more_c = pos2(rect.right() - 15.0 + 7.0 - 18.0, info_top + 41.25 / 2.0);
    let more = IconBtn::new(icons::MORE_HORIZONTAL).size(36.0).icon_size(17.0).color(alpha(INK, 0.6)).hover_bg(alpha(INK, 0.06)).hover_color(INK).ghost().show(ui, more_c, ("more", pr.id));
    if more.clicked() {
        app.open_menu(ui.ctx(), MenuFor::Card(pr.id), pos2(more.rect.right(), more.rect.bottom() + 6.0), true);
    } else if resp.secondary_clicked() {
        let pos = ui.ctx().pointer_interact_pos().unwrap_or(rect.center());
        app.open_menu(ui.ctx(), MenuFor::Card(pr.id), pos, false);
    } else if resp.clicked() {
        app.navigate(ui.ctx(), Nav::Open(pr.id));
    }
}

#[allow(clippy::too_many_arguments)]
fn design_row(app: &mut App, ui: &mut Ui, p: &egui::Painter, t: &Theme, rect: Rect, pr: &Project, open: bool, k: f32) {
    let mut pp = p.clone();
    pp.multiply_opacity(k);
    let p = &pp;
    let resp = ui.interact(rect, ui.scope_id().with(("row", pr.id)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    // `transition: box-shadow 0.2s var(--ease), border-color 0.2s var(--ease)`.
    let h = anim(ui, resp.id.with("lit"), resp.hovered(), 0.2);
    if h > 0.0 {
        let s: Vec<_> = t.h_shadow().into_iter().map(|mut s| { s.color = alpha(s.color, h); s }).collect();
        widgets::shadows(p, rect, cr(16.0), &s);
    }
    p.rect(rect, cr(16.0), t.h_bg, Stroke::new(1.0, widgets::lerp_color(t.h_line, t.h_muted, h)), StrokeKind::Inside);
    let mini = Rect::from_min_size(rect.min + vec2(7.0, 7.0), vec2(58.0, 54.0));
    app.drive.hero_rects.push((pr.id, HeroOld { rect: mini, cover: t.h_bg, radius: 11.0 }));
    let hero = app.vt_hero_layer(ui.ctx(), HeroTarget::Card(pr.id), mini).map(|(layer, clip, op)| {
        let mut hp = egui::Painter::new(ui.ctx().clone(), layer, clip);
        hp.multiply_opacity(op);
        hp
    });
    let mp = hero.as_ref().unwrap_or(p);
    mp.rect_filled(mini, cr(11.0), tint(pr.theme));
    draw_thumb(mp, pr, mini.shrink(6.0), 30.0);
    let tx = mini.right() + 14.0;
    let cy = rect.center().y;
    put(p, pos2(tx, cy + 1.0), Align2::LEFT_BOTTOM, galley(ui, pr.title.clone(), sans(15.0, 600), t.h_ink));
    put(p, pos2(tx, cy + 1.0), Align2::LEFT_TOP, galley(ui, format!("Edited {}", pr.edited()), sans(12.5, 500), t.h_muted));
    let more_c = pos2(rect.right() - 9.0 - 18.0, cy);
    let star_c = more_c - vec2(50.0, 0.0);
    let more = IconBtn::new(icons::MORE_HORIZONTAL).size(36.0).icon_size(17.0).color(t.h_muted).hover_bg(t.h_soft).hover_color(t.h_ink).ghost().show(ui, more_c, ("rmore", pr.id));
    let ic = if pr.starred { icon(icons::STAR).filled() } else { icon(icons::STAR) };
    let star = IconBtn::new(ic).size(36.0).icon_size(16.0).color(if pr.starred { t.accent } else { t.h_muted }).hover_bg(t.h_soft).hover_color(if pr.starred { t.accent } else { t.h_ink }).ghost().show(ui, star_c, ("rstar", pr.id));
    let mut x = star_c.x - 18.0 - 14.0;
    if pr.working {
        x = chip_right(ui, p, x, cy, icons::GRID3_X3, "Working", t.accent, t.on_accent) - 6.0;
    }
    if open {
        chip_right(ui, p, x, cy, icons::PANEL_TOP, "Open", t.accent, t.on_accent);
    }
    if star.clicked() {
        app.drive.star(ui.ctx(), pr.id);
        if let Some(x) = app.projects.iter_mut().find(|x| x.id == pr.id) {
            x.starred = !x.starred;
        }
    } else if more.clicked() {
        app.open_menu(ui.ctx(), MenuFor::Card(pr.id), pos2(more.rect.right(), more.rect.bottom() + 6.0), true);
    } else if resp.secondary_clicked() {
        let pos = ui.ctx().pointer_interact_pos().unwrap_or(rect.center());
        app.open_menu(ui.ctx(), MenuFor::Card(pr.id), pos, false);
    } else if resp.clicked() {
        app.navigate(ui.ctx(), Nav::Open(pr.id));
    }
}

/// `.chip`: a 24px dark pill with an icon. Returns its right edge.
#[allow(clippy::too_many_arguments)]
fn chip(ui: &Ui, p: &egui::Painter, x: f32, cy: f32, ic: &'static str, label: &str, bg: Color32, fg: Color32) -> f32 {
    let g = galley(ui, label, sans(11.5, 600), fg);
    let w = 10.0 + 13.0 + 6.0 + g.size().x + 10.0;
    let r = Rect::from_min_size(pos2(x, cy - 12.0), vec2(w, 24.0));
    p.rect_filled(r, cr(12.0), bg);
    icons::paint(p, ic, pos2(r.left() + 10.0 + 6.5, cy), 13.0, fg);
    put(p, pos2(r.left() + 29.0, cy), Align2::LEFT_CENTER, g);
    r.right()
}

#[allow(clippy::too_many_arguments)]
fn chip_right(ui: &Ui, p: &egui::Painter, right: f32, cy: f32, ic: &'static str, label: &str, bg: Color32, fg: Color32) -> f32 {
    let w = 10.0 + 13.0 + 6.0 + widgets::text_width(ui, label, sans(11.5, 600)) + 10.0;
    chip(ui, p, right - w, cy, ic, label, bg, fg);
    right - w
}

/// A design's thumbnail, or the themed placeholder glyph.
pub fn draw_thumb(p: &egui::Painter, pr: &Project, rect: Rect, glyph: f32) {
    let th = pr.theme;
    let surface = mix(th, 0.06, Color32::WHITE);
    let bg3 = mix(th, 0.32, Color32::WHITE);
    let muted = mix(th, 0.80, INK);
    if let Some((tex, ts)) = crate::drive_thumbs::get(pr) {
        let s = (rect.width() / ts.x).min(rect.height() / ts.y);
        let r = Rect::from_center_size(rect.center(), ts * s);
        p.image(tex, r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        return;
    }
    let size = glyph.min(rect.height()).min(rect.width());
    let r = Rect::from_center_size(rect.center(), vec2(size, size));
    icons::object_glyph(p, r, surface, bg3, mix(bg3, 0.7, muted), mix(bg3, 0.5, muted), alpha(muted, 0.7));
}

#[allow(dead_code)]
fn unused(_: Pos2) {}

/// The research browser's setup (`RuntimeSetup.svelte`'s look: `.setup`, 14px
/// 18px padding, 16px corners, warn colours; `.failed` in bad colours), with a
/// real progress bar. Height including its 28px bottom margin, 0 when hidden.
fn setup_card_height(ui: &Ui, w: f32) -> f32 {
    use crate::browser_setup::Status;
    match crate::browser_setup::status() {
        Status::Installing { .. } => 14.0 + 18.0 + 2.0 + 18.0 + 10.0 + 4.0 + 14.0 + 28.0,
        Status::Failed(e) => {
            let g = galley_wrap(ui, &e, mono(11.0, 400), Color32::WHITE, w - 36.0);
            14.0 + 18.0 + 2.0 + 18.0 + 10.0 + g.size().y.min(11.0 * 1.4 * 4.0) + 14.0 + 28.0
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
            "The agent uses it to look up parts and their dimensions. It downloads once; you can keep using the app.".to_string(),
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
