//! The editor (`Editor.svelte` + `Panel.svelte`): a header with the open design
//! tabs and actions, the side card (the chat) with the composer under it, a
//! resizable divider, and the stage card (Model, Hardware, Simulation, Browser,
//! Files, History, Properties).

use egui::{Align2, Color32, CursorIcon, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};

use crate::app::App;
use crate::icons;
use crate::theme::{alpha, mix, sans};
use crate::widgets::{self, IconBtn, MenuItem, Pill, SegOpt, anim, cr, galley_elide, lerp_color, put, theme};
use crate::{browser, chat, chrome, code, files, hardware, history, model_view, properties, simulation};

pub struct EditorState {
    pub side_open: bool,
    pub side_width: f32,
    /// Stage tab: model, hardware, simulation, browser, files, history or properties.
    pub tab: &'static str,
    /// Show feature edges on the model (Properties toggles it).
    pub edges: bool,
    /// Horizontal scroll of the design-tab strip.
    pub strip_scroll: f32,
    pub chat: chat::ChatState,
    pub history: history::HistoryState,
    pub properties: properties::PropertiesState,
    pub model: model_view::ModelState,
    pub simulation: simulation::SimulationState,
    pub browser: browser::BrowserState,
    pub files: files::FilesState,
    pub hardware: hardware::HardwareState,
    /// The Code tab (designs opened from `.panda` files).
    pub code: code::CodeState,
    /// The screenshot scene this editor was opened for, if any.
    pub scene: Option<String>,
    /// When this editor was entered (a design opened or its tab switched to):
    /// the old app remounted the editor then, replaying mount animations.
    pub mounted_at: f64,
    /// The stage card's rect last frame (the `design-hero`).
    pub stage_rect: Option<Rect>,
    /// The chat list toggled (the chat column's slide-in restarts).
    chat_list: Option<(bool, f64)>,
    /// The divider is being dragged (no width transitions meanwhile).
    dragging: bool,
    /// The Simulation pane has been opened in this editor (it mounts shown, so
    /// its first appearance doesn't fade).
    sim_opened: bool,
    shown_tab: &'static str,
    /// The design whose views the fields above hold; every other open design's
    /// are kept here, so each design tab keeps its own stage tab and views.
    for_design: Option<u32>,
    stash: std::collections::HashMap<u32, Views>,
}

/// One design's own views: the stage tab it was on and its Model, Code, History
/// and Simulation panes (camera, layout, section, open panels, picks …).
#[derive(Default)]
struct Views {
    tab: &'static str,
    shown_tab: &'static str,
    model: model_view::ModelState,
    code: code::CodeState,
    history: history::HistoryState,
    simulation: simulation::SimulationState,
    sim_opened: bool,
}

impl EditorState {
    /// Show `design`'s views: put the current design's away and take `design`'s out.
    pub fn switch_to(&mut self, design: u32) {
        if self.for_design == Some(design) {
            return;
        }
        // The first design shown takes the views as they are (a scene may have set them).
        if self.for_design.is_none() {
            self.for_design = Some(design);
            return;
        }
        let mut next = self.stash.remove(&design).unwrap_or_else(|| Views { tab: "model", shown_tab: "model", ..Default::default() });
        std::mem::swap(&mut self.tab, &mut next.tab);
        std::mem::swap(&mut self.shown_tab, &mut next.shown_tab);
        std::mem::swap(&mut self.model, &mut next.model);
        std::mem::swap(&mut self.code, &mut next.code);
        std::mem::swap(&mut self.history, &mut next.history);
        std::mem::swap(&mut self.simulation, &mut next.simulation);
        std::mem::swap(&mut self.sim_opened, &mut next.sim_opened);
        if let Some(old) = self.for_design.replace(design) {
            self.stash.insert(old, next);
        }
    }

    /// Every design's Model pane state, with the design it belongs to.
    pub fn models_mut(&mut self) -> impl Iterator<Item = (Option<u32>, &mut model_view::ModelState)> {
        std::iter::once((self.for_design, &mut self.model)).chain(self.stash.iter_mut().map(|(id, v)| (Some(*id), &mut v.model)))
    }
}

impl Default for EditorState {
    fn default() -> Self {
        Self {
            side_open: true,
            side_width: 420.0,
            tab: "model",
            edges: true,
            strip_scroll: 0.0,
            chat: Default::default(),
            history: Default::default(),
            properties: Default::default(),
            model: Default::default(),
            simulation: Default::default(),
            browser: Default::default(),
            files: Default::default(),
            hardware: Default::default(),
            code: Default::default(),
            scene: None,
            mounted_at: f64::NEG_INFINITY,
            stage_rect: None,
            chat_list: None,
            dragging: false,
            sim_opened: false,
            shown_tab: "model",
            for_design: None,
            stash: Default::default(),
        }
    }
}

/// `--inset`: the editor's padding at the window edges.
const INSET: f32 = 12.0;
/// The gap between the side card and the stage.
const SPLIT: f32 = 10.0;

pub fn show(app: &mut App, ui: &mut Ui) {
    let t = theme(ui.ctx());
    let full = ui.max_rect();
    ui.painter().rect_filled(full, cr(widgets::page_radius(ui.ctx())), t.bg1);

    if ui.input(|i| i.modifiers.command && i.key_pressed(egui::Key::B)) {
        app.editor.side_open = !app.editor.side_open;
    }

    header(app, ui, Rect::from_min_size(full.min, vec2(full.width(), 60.0)));
    let Some(active) = app.active else {
        return;
    };
    app.editor.switch_to(active);

    // ------------------------------------------------ body
    let body = Rect::from_min_max(pos2(full.left() + INSET, full.top() + 60.0), pos2(full.right() - INSET, full.bottom() - 12.0));
    // `.side, .divider { transition: width 0.28s var(--ease) }`, off while dragging.
    let oid = ui.scope_id().with("side-open");
    let target = if app.editor.side_open { 1.0 } else { 0.0 };
    let open = if app.editor.dragging {
        widgets::tween_set(ui.ctx(), oid, target);
        target
    } else {
        widgets::tween(ui.ctx(), oid, target, 0.28, widgets::ease)
    };
    let side_w = app.editor.side_width * open;
    let side = Rect::from_min_size(body.min, vec2(side_w, body.height()));
    let split = SPLIT * open;
    let stage = Rect::from_min_max(pos2(side.right() + split, body.top()), body.max);

    if side_w > 0.5 {
        side_panel(app, ui, side);
    }
    divider(app, ui, Rect::from_min_max(pos2(side.right(), body.top()), pos2(side.right() + split, body.bottom())), body.left());
    app.editor.stage_rect = Some(stage);
    // During a page transition the stage is the `design-hero`: painted in the
    // transition's layer, flying between the Drive card and its place.
    match app.vt_hero_layer(ui.ctx(), crate::app::HeroTarget::Stage, stage) {
        Some((layer, clip, op)) => {
            let mut hui = ui.new_child(egui::UiBuilder::new().layer_id(layer).max_rect(stage).id_salt("stage-hero"));
            hui.set_clip_rect(clip);
            hui.multiply_opacity(op);
            stage_card(app, &mut hui, stage, false);
        }
        None => {
            let mut hui = ui.new_child(egui::UiBuilder::new().max_rect(stage).id_salt("stage-hero"));
            stage_card(app, &mut hui, stage, true);
        }
    }
}

/// `PANDA_ACT` actions inside the editor (screenshots of motion).
pub fn act(app: &mut App, ctx: &egui::Context, name: &str, arg: &str) {
    let e = &mut app.editor;
    match name {
        "side" => e.tab = if arg == "2" { "properties" } else { "history" },
        "collapse" => e.side_open = !e.side_open,
        "tab" => {
            e.tab = match arg {
                "hardware" => "hardware",
                "simulation" => "simulation",
                "browser" => "browser",
                "files" => "code",
                "history" => "history",
                "properties" => "properties",
                "code" => "code",
                _ => "model",
            }
        }
        "list" => e.chat.list = !e.chat.list,
        "close" => {
            if let Some(id) = app.active {
                app.navigate(ctx, crate::app::Nav::CloseTab(id));
            }
        }
        _ => model_view::act(app, ctx, name, arg),
    }
}

// ---------------------------------------------------------------- header

fn header(app: &mut App, ui: &mut Ui, rect: Rect) {
    let t = theme(ui.ctx());
    chrome::drag_region(ui, rect, "editor");
    let cy = rect.center().y;
    let p = ui.painter().clone();

    // Actions, right to left: window controls, Export, More, sidebar toggle.
    let wc_left = chrome::window_controls(ui, rect.right() - 14.0, cy);
    let export_right = if chrome::is_mac() { rect.right() - 14.0 } else { wc_left - 6.0 };
    let export = Pill::new("Export").primary().icon(icons::DOWNLOAD).icon_right(icons::CHEVRON_DOWN);
    let ew = export.width(ui);
    let export_rect = Rect::from_min_size(pos2(export_right - ew, cy - 17.0), vec2(ew, 34.0));
    let resp = export.show_in(ui, export_rect);
    if resp.clicked() {
        let items = vec![
            MenuItem::new(icons::BOX, "STL").note("For printing, one file per part"),
            MenuItem::new(icons::LAYERS, "3MF").note("One slicer plate with every part"),
            MenuItem::Sep,
            MenuItem::new(icons::FILE_BOX, "STEP").note("SOLIDWORKS, Fusion, Onshape, any CAD"),
            MenuItem::new(icons::FILE_BOX, "IGES").note("Older CAD and CAM tools"),
            MenuItem::new(icons::FILE_BOX, "BREP").note("FreeCAD and Open CASCADE"),
            MenuItem::Sep,
            MenuItem::new(icons::GLOBE, "glTF").note("Web, slides and AR viewers"),
            MenuItem::new(icons::SHAPES, "OBJ").note("Blender and rendering"),
            MenuItem::new(icons::SHAPES, "PLY").note("Mesh with colours"),
            MenuItem::Sep,
            MenuItem::new(icons::DRAFTING_COMPASS, "Drawings").note("PDF sheets and 1:1 DXF"),
            MenuItem::new(icons::LIST_CHECKS, "Bill of materials").note("Parts and hardware, CSV"),
        ];
        app.open_custom_menu(ui.ctx(), "export", items, pos2(export_rect.right(), export_rect.bottom() + 10.0), true);
    }
    if let Some(i) = app.take_pick("export") {
        let names = ["STL", "3MF", "", "STEP", "IGES", "BREP", "", "glTF", "OBJ", "PLY", "", "Drawings", "Bill of materials"];
        app.notify(format!("Export to {} isn't wired up yet: this build shows dummy data.", names.get(i).copied().unwrap_or("")));
    }

    let more_c = pos2(export_rect.left() - 10.0 - 17.0, cy);
    let more_open = app.menu_open("more");
    if IconBtn::new(icons::MORE_HORIZONTAL).icon_size(18.0).active(more_open).show(ui, more_c, "more").clicked() {
        let items = vec![
            MenuItem::new(icons::COPY, "Make a copy"),
            MenuItem::new(icons::FOLDER_OPEN, "Show in folder"),
            MenuItem::Sep,
            MenuItem::new(icons::SETTINGS, "Settings"),
        ];
        app.open_custom_menu(ui.ctx(), "more", items, pos2(more_c.x + 17.0, cy + 27.0), true);
    }
    match app.take_pick("more") {
        Some(3) => app.settings = Some(Default::default()),
        Some(0) => {
            if let Some(id) = app.active {
                app.copy_design(id);
            }
        }
        Some(_) => app.notify("Not wired up yet: this build shows dummy data.".into()),
        None => {}
    }

    let side_c = pos2(more_c.x - 38.0, cy);
    let tip = if app.editor.side_open { "Hide panel (Ctrl+B)" } else { "Show panel (Ctrl+B)" };
    // `.panel-fill { transition: opacity 0.18s var(--ease) }`: the icon's panel fills in while open.
    let fill = anim(ui, ui.scope_id().with("sidebar-fill"), app.editor.side_open, 0.18);
    let btn = IconBtn::new(icons::icon(icons::SIDEBAR).stroke(1.9)).icon_size(19.0).overlay(icons::icon(icons::SIDEBAR_OPEN).stroke(1.9), fill);
    if btn.show(ui, side_c, "sidebar").on_hover_text(tip).clicked() {
        app.editor.side_open = !app.editor.side_open;
    }
    let actions_left = side_c.x - 17.0;

    // Back to all designs.
    let mut x = rect.left() + INSET;
    if chrome::is_mac() {
        x = x.max(rect.left() + chrome::LIGHTS);
    }
    let back = Rect::from_center_size(pos2(x + 19.0, cy), vec2(38.0, 38.0));
    let id = ui.scope_id().with("back");
    let resp = ui.interact(back, id, Sense::click()).on_hover_cursor(CursorIcon::PointingHand).on_hover_text("All designs");
    // `.icon-btn`: background 0.18s `--ease`, `:active` scale(0.92).
    let bg = widgets::tween_color(ui.ctx(), id.with("bg"), if resp.hovered() { t.bg2 } else { t.bg }, 0.18, widgets::ease);
    let press = anim(ui, id.with("press"), resp.is_pointer_button_down_on(), 0.18);
    widgets::scaled(ui, back.center(), 1.0 - 0.08 * press, |ui| {
        let p = ui.painter();
        widgets::shadows(p, back, cr(19.0), &t.shadow_sm());
        p.rect(back, cr(19.0), bg, Stroke::new(1.0, t.line), StrokeKind::Inside);
        icons::paint(p, icons::ARROW_LEFT, back.center(), 19.0, t.text);
    });
    let _ = &p;
    if resp.clicked() {
        app.navigate(ui.ctx(), crate::app::Nav::Home);
        return;
    }

    // The strip of open designs, scrolled sideways when it overflows.
    let strip = Rect::from_min_max(pos2(back.right() + 8.0, rect.top()), pos2(actions_left - 16.0, rect.bottom()));
    design_tabs(app, ui, strip);
}

fn design_tabs(app: &mut App, ui: &mut Ui, strip: Rect) {
    let t = theme(ui.ctx());
    let cy = strip.center().y;
    let font = sans(13.5, 560);
    // Measure each tab: 1 border + 10 pad + 22 favicon + 7 gap + title + 3 + 24 close + 6 + 1.
    let chrome_w = 1.0 + 10.0 + 22.0 + 7.0 + 3.0 + 24.0 + 6.0 + 1.0;
    let tabs: Vec<(u32, String, crate::data::Project, f32)> = app
        .tabs
        .iter()
        .filter_map(|id| app.projects.iter().find(|p| p.id == *id))
        .map(|p| {
            let w = (widgets::text_width(ui, &p.title, font.clone()) + chrome_w).min(280.0);
            (p.id, p.title.clone(), p.clone(), w)
        })
        .collect();
    let total: f32 = tabs.iter().map(|x| x.3).sum::<f32>() + 4.0 * tabs.len().saturating_sub(1) as f32 + 6.0;
    let room = strip.width().max(0.0);
    let max_scroll = (total - room).max(0.0);
    let strip_resp = ui.interact(strip, ui.scope_id().with("strip"), Sense::hover());
    if strip_resp.hovered() {
        let d = ui.input(|i| if i.smooth_scroll_delta.y.abs() > i.smooth_scroll_delta.x.abs() { i.smooth_scroll_delta.y } else { i.smooth_scroll_delta.x });
        app.editor.strip_scroll -= d;
    }
    app.editor.strip_scroll = app.editor.strip_scroll.clamp(0.0, max_scroll);

    let clip = Rect::from_min_max(pos2(strip.left(), strip.top()), pos2(strip.left() + room.min(total), strip.bottom()));
    let mut cui = ui.new_child(egui::UiBuilder::new().max_rect(clip));
    cui.set_clip_rect(clip.intersect(ui.clip_rect()));
    let p = cui.painter().clone();

    let mut x = strip.left() + 3.0 - app.editor.strip_scroll;
    let mut hovered: Vec<bool> = vec![];
    let mut rects = vec![];
    for (id, _, _, w) in &tabs {
        let r = Rect::from_min_size(pos2(x, cy - 19.0), vec2(*w, 38.0));
        let resp = cui.interact(r, cui.scope_id().with(("dtab", id)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        hovered.push(resp.hovered());
        rects.push((r, resp));
        x += w + 4.0;
    }
    let mut close = None;
    let mut activate = None;
    for (i, ((r, resp), (id, title, project, _))) in rects.iter().zip(&tabs).enumerate() {
        let active = app.active == Some(*id);
        // `.design-tab:hover` has no transition.
        let h = if resp.hovered() { 1.0 } else { 0.0 };
        if active {
            widgets::shadows(&p, *r, cr(12.0), &t.shadow_sm());
            p.rect(*r, cr(12.0), t.bg, Stroke::new(1.0, t.line), StrokeKind::Inside);
        } else if h > 0.0 {
            p.rect_filled(*r, cr(12.0), alpha(t.bg2, h));
        }
        // Dividers between two inactive, unhovered tabs.
        if i > 0 {
            let prev_active = app.active == Some(tabs[i - 1].0);
            if !active && !prev_active && !hovered[i] && !hovered[i - 1] {
                let dx = r.left() - 2.0;
                p.line_segment([pos2(dx, cy - 9.0), pos2(dx, cy + 9.0)], Stroke::new(1.0, t.line2));
            }
        }
        let fg = if active { t.text } else { lerp_color(t.muted, t.text, h) };
        // Favicon: the design's thumbnail.
        let fav = Rect::from_center_size(pos2(r.left() + 1.0 + 10.0 + 11.0, cy), vec2(22.0, 22.0));
        crate::home::draw_thumb(&p, project, fav, 22.0);
        let title_w = r.width() - chrome_w;
        let g = galley_elide(&cui, title, font.clone(), fg, title_w);
        put(&p, pos2(fav.right() + 7.0, cy), Align2::LEFT_CENTER, g);
        // Close.
        let cr_ = Rect::from_center_size(pos2(r.right() - 1.0 - 6.0 - 12.0, cy), vec2(24.0, 24.0));
        let cresp = cui.interact(cr_, cui.scope_id().with(("dclose", id)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand).on_hover_text("Close tab");
        let ch = if cresp.hovered() { 1.0 } else { 0.0 };
        if ch > 0.0 {
            p.rect_filled(cr_, cr(7.0), alpha(if active { t.bg2 } else { t.bg3 }, ch));
        }
        icons::paint(&p, icons::X, cr_.center(), 14.0, lerp_color(fg, t.text, ch));
        if cresp.clicked() {
            close = Some(*id);
        } else if resp.clicked() {
            activate = Some(*id);
        }
        if resp.hovered() {
            resp.clone().on_hover_text(title.as_str());
        }
    }
    if let Some(id) = close {
        app.navigate(ui.ctx(), crate::app::Nav::CloseTab(id));
    } else if let Some(id) = activate {
        app.active = Some(id);
    }
}

// ---------------------------------------------------------------- side

fn side_panel(app: &mut App, ui: &mut Ui, side: Rect) {
    let t = theme(ui.ctx());
    let ctx = ui.ctx().clone();
    let width = app.editor.side_width;
    // The inner column keeps its width while the panel slides shut (`justify-content: flex-end`).
    let inner = Rect::from_min_size(pos2(side.right() - width, side.top()), vec2(width, side.height()));
    let mut sui = ui.new_child(egui::UiBuilder::new().max_rect(inner));
    sui.set_clip_rect(side.intersect(ui.clip_rect()));

    // The composer floats as its own card under the panel, while the chat shows.
    // `.composer-slot`: its row eases 1fr ↔ 0fr over 0.24s `--ease` (the composer
    // slides off the bottom intact); opacity 0.17s ease-out after 0.04s coming
    // in, 0.14s ease-in going out.
    let composing = !app.editor.chat.list;
    let (rows, op) = chat::composer_slot(&sui, composing);
    let composer_h = if rows > 0.0 || op > 0.0 {
        let h = chat::composer_height(app, &sui, width);
        let used = (h + 6.0) * rows;
        let r = Rect::from_min_size(pos2(inner.left(), inner.bottom() - used + 6.0), vec2(width, h));
        if op > 0.0 {
            let mut cui = sui.new_child(egui::UiBuilder::new().max_rect(r));
            cui.set_clip_rect(Rect::from_min_max(pos2(side.left(), inner.bottom() - used), side.max).intersect(sui.clip_rect()));
            cui.multiply_opacity(op);
            chat::composer(app, &mut cui, r);
        }
        used
    } else {
        0.0
    };

    let card = Rect::from_min_max(inner.min, pos2(inner.right(), inner.bottom() - composer_h));
    let p = sui.painter().clone();
    p.rect(card, cr(20.0), t.bg, Stroke::new(1.0, t.line), StrokeKind::Inside);

    // The panel holds only the chat; its own header lines up with the stage's tabs.
    let body = card.shrink(1.0);
    // `.chat-col`: `show-chat` (from x+12) as it mounts, `show-list` (from x−12)
    // when the chat list opens, `show-chat` again when it closes; 0.22s `--ease`.
    let list = app.editor.chat.list;
    let mounted = app.editor.mounted_at;
    let at = match app.editor.chat_list {
        Some((l, at)) if l == list && at >= mounted => at,
        Some((l, _)) if l != list => ctx.input(|i| i.time),
        _ => mounted,
    };
    app.editor.chat_list = Some((list, at));
    let col = widgets::play(&ctx, at, 0.0, 0.22, widgets::ease);
    let pane = body.translate(vec2(if list { -12.0 } else { 12.0 } * (1.0 - col), 0.0));
    let mut pui = sui.new_child(egui::UiBuilder::new().max_rect(pane).id_salt("side-chat"));
    pui.set_clip_rect(body.intersect(sui.clip_rect()));
    pui.multiply_opacity(col);
    chat::show(app, &mut pui, pane);
    let _ = mix;
}

fn divider(app: &mut App, ui: &mut Ui, rect: Rect, body_left: f32) {
    let t = theme(ui.ctx());
    // The gap is narrow, so the grab area reaches a few px over each card's edge;
    // with the panel hidden it covers the window's edge inset.
    let grab = if app.editor.side_open { rect.expand2(vec2(4.0, 0.0)) } else { Rect::from_min_max(pos2(body_left - INSET, rect.top()), pos2(rect.right().max(body_left), rect.bottom())) };
    let id = ui.scope_id().with("divider");
    let resp = ui.interact(grab, id, Sense::drag()).on_hover_cursor(CursorIcon::ResizeColumn).on_hover_text("Drag to resize");
    if resp.dragged() {
        if let Some(pos) = resp.interact_pointer_pos() {
            let w = pos.x - body_left;
            if !app.editor.side_open && w > 120.0 {
                app.editor.side_open = true;
            }
            if app.editor.side_open {
                app.editor.side_width = w.clamp(340.0, 720.0);
            }
        }
    }
    app.editor.dragging = resp.dragged();
    // The grip (`.divider::after`): opacity 0.2s (CSS `ease`), height 40 → 64 over
    // 0.2s `--ease`; its colour switches at once (55% muted → muted).
    let lit = resp.hovered() || resp.dragged();
    let op = widgets::anim_with(ui, id.with("grip-op"), lit, 0.2, widgets::css_ease);
    let grow = anim(ui, id.with("grip-h"), lit, 0.2);
    if op > 0.0 {
        let h = 40.0 + 24.0 * grow;
        let cx = if app.editor.side_open { rect.center().x } else { body_left - INSET / 2.0 };
        let r = Rect::from_center_size(pos2(cx, rect.center().y), vec2(4.0, h));
        let c = if lit { t.muted } else { mix(t.muted, 0.55, Color32::TRANSPARENT) };
        ui.painter().rect_filled(r, cr(4.0), alpha(c, op));
    }
}

// ---------------------------------------------------------------- stage

struct StageTab {
    id: &'static str,
    label: &'static str,
    icon: &'static str,
}

fn stage_card(app: &mut App, ui: &mut Ui, stage: Rect, corners: bool) {
    let t = theme(ui.ctx());
    let ctx = ui.ctx().clone();
    let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(stage).id_salt("stage-card"));
    let ui = &mut ui;
    let p = ui.painter().clone();
    widgets::shadows(&p, stage, cr(20.0), &t.shadow_sm());
    p.rect(stage, cr(20.0), t.bg, Stroke::NONE, StrokeKind::Inside);

    let kind = app.current().map(|p| p.model).unwrap_or(crate::data::ModelKind::Empty);
    let mut tabs = vec![StageTab { id: "model", label: "Model", icon: icons::BOX }];
    // The project's files and, for a design opened from a file, its source and build.
    let real = app.current().is_some_and(|p| p.file.is_some());
    tabs.push(StageTab { id: "code", label: "Code", icon: icons::FILE_CODE });
    if hardware::has_rows(kind) {
        tabs.push(StageTab { id: "hardware", label: "Hardware", icon: icons::SCREW });
    }
    tabs.push(StageTab { id: "simulation", label: "Simulation", icon: icons::ACTIVITY });
    tabs.push(StageTab { id: "browser", label: "Browser", icon: icons::GLOBE });
    tabs.push(StageTab { id: "history", label: "History", icon: icons::HISTORY });
    tabs.push(StageTab { id: "properties", label: "Properties", icon: icons::SLIDERS_HORIZONTAL });
    if !tabs.iter().any(|x| x.id == app.editor.tab) {
        app.editor.tab = "model";
    }

    let bar = Rect::from_min_size(stage.min, vec2(stage.width(), 56.0));
    let opts: Vec<SegOpt> = tabs.iter().map(|x| SegOpt::both(x.icon, x.label)).collect();
    let mut sel = tabs.iter().position(|x| x.id == app.editor.tab).unwrap_or(0);
    widgets::tabs(ui, pos2(bar.left() + 12.0, bar.center().y), "stage-tabs", &opts, &mut sel, stage.width() < tabs.len() as f32 * 122.0);
    app.editor.tab = tabs[sel].id;
    // Leaving the History tab ends a version preview.
    if app.editor.tab != "history" {
        history::end_preview(app);
    }

    // Panes cross-fade (`.pane`: opacity 0.22s `--ease`, the leaving one visible
    // until it has faded). Hardware mounts shown and unmounts at once; Simulation
    // mounts the first time it is opened, so that first showing doesn't fade.
    let body = Rect::from_min_max(pos2(stage.left() + 1.0, bar.bottom()), pos2(stage.right() - 1.0, stage.bottom() - 1.0));
    let sid = ui.scope_id();
    let cur = app.editor.tab;
    if app.editor.shown_tab != cur {
        let prev = app.editor.shown_tab;
        if prev == "hardware" {
            widgets::tween_set(&ctx, sid.with(("stage-op", prev)), 0.0);
        }
        if cur == "hardware" || (cur == "simulation" && !app.editor.sim_opened) {
            widgets::tween_set(&ctx, sid.with(("stage-op", cur)), 1.0);
        }
        app.editor.shown_tab = cur;
    }
    if cur == "simulation" {
        app.editor.sim_opened = true;
    }
    for x in &tabs {
        let id = x.id;
        let op = widgets::tween(&ctx, sid.with(("stage-op", id)), if id == cur { 1.0 } else { 0.0 }, 0.22, widgets::ease);
        if op <= 0.0 {
            continue;
        }
        let mut bui = ui.new_child(egui::UiBuilder::new().max_rect(body).id_salt(("stage", id)));
        bui.set_clip_rect(body.intersect(ui.clip_rect()));
        bui.multiply_opacity(op);
        match id {
            "hardware" => hardware::show(app, &mut bui, body),
            "simulation" => simulation::show(app, &mut bui, body),
            "browser" => browser::show(app, &mut bui, body),
            "history" => history::show(app, &mut bui, body),
            // Laid out for a narrow column: centred at a readable width.
            "properties" => {
                let w = body.width().min(720.0);
                let col = Rect::from_min_size(pos2(body.center().x - w / 2.0, body.top()), vec2(w, body.height()));
                let mut cui = bui.new_child(egui::UiBuilder::new().max_rect(col).id_salt(("stage-col", id)));
                cui.set_clip_rect(body.intersect(bui.clip_rect()));
                properties::show(app, &mut cui, col);
            }
            "code" if real => code::show(app, &mut bui, body),
            // A design with no file on disk yet: nothing to show.
            "code" => {
                bui.painter().rect_filled(body, 0.0, t.bg);
            }
            _ => model_view::show(app, &mut bui, body),
        }
    }
    // The card's line border and the bar's rule go over the content (rounded clip).
    let p = ui.painter();
    widgets::hline(p, stage.left() + 1.0, stage.right() - 1.0, bar.bottom() - 0.5, t.line);
    if corners {
        round_corners(p, stage, 20.0, t.bg1);
    }
    p.rect_stroke(stage, cr(20.0), Stroke::new(1.0, t.line), StrokeKind::Inside);
}

/// Mask a card's square-clipped content to its rounded corners by painting the
/// page colour outside each corner arc.
pub fn round_corners(p: &egui::Painter, rect: Rect, r: f32, page: Color32) {
    let n = 10;
    for (corner, center, a0) in [
        (rect.left_top(), rect.left_top() + vec2(r, r), std::f32::consts::PI),
        (rect.right_top(), rect.right_top() + vec2(-r, r), 1.5 * std::f32::consts::PI),
        (rect.right_bottom(), rect.right_bottom() + vec2(-r, -r), 0.0),
        (rect.left_bottom(), rect.left_bottom() + vec2(r, -r), 0.5 * std::f32::consts::PI),
    ] {
        let mut pts: Vec<Pos2> = vec![corner];
        for i in 0..=n {
            let a = a0 + i as f32 / n as f32 * std::f32::consts::FRAC_PI_2;
            pts.push(center + vec2(a.cos(), a.sin()) * r);
        }
        let mut mesh = egui::Mesh::default();
        for (i, q) in pts.iter().enumerate() {
            mesh.colored_vertex(*q, page);
            if i >= 2 {
                mesh.add_triangle(0, i as u32 - 1, i as u32);
            }
        }
        p.add(mesh);
    }
}
