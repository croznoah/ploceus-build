//! The editor (`Editor.svelte` + `Panel.svelte`): a row with the chat's toggle, the open
//! design tabs and the menu, the side card (the chat, with the composer in its foot), a
//! resizable divider, and the stage card (Model, Checks, Assembly, Browser,
//! Files, History).

use egui::{Align2, Color32, CursorIcon, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};

use crate::prefs::ChatPosition;
use crate::app::App;
use crate::icons;
use crate::theme::{alpha, mix, sans};
use crate::widgets::{self, IconBtn, MenuItem, SegOpt, anim, cr, galley_elide, lerp_color, put, theme};
use crate::{assemble, browser, chat, chrome, explorer, hardware, history, model_view, simulation};

pub struct EditorState {
    pub side_open: bool,
    /// Stage tab: model, hardware, simulation, browser, files or history.
    pub tab: &'static str,
    /// Show feature edges on the model (View toggles it).
    pub edges: bool,
    /// Horizontal scroll of the design-tab strip.
    pub strip_scroll: f32,
    /// The active tab, and the row's width and the tabs', when it was last brought into view.
    strip_kept: (Option<u32>, f32, f32),
    /// Stage tabs turned off in View (kept between runs).
    pub hidden: std::collections::BTreeSet<String>,
    /// The top row's menu open last frame, and the one that closed last and when
    /// (the press that closed a menu doesn't open it again).
    menubar: Option<&'static str>,
    menubar_closed: Option<(&'static str, f64)>,
    /// The menu is to be opened (`PLOCEUS_ACT=menu`, or `menu:8` with an item's submenu).
    menu_req: Option<Option<usize>>,
    /// Open the menu of the tab at this place (screenshot scenes).
    tab_menu_req: Option<usize>,
    /// The design whose tab's menu is open.
    tab_menu: Option<u32>,
    /// The agent has used the browser this run (its tab came up then).
    browser_used: bool,
    pub chat: chat::ChatState,
    pub history: history::HistoryState,
    pub model: model_view::ModelState,
    pub simulation: simulation::SimulationState,
    pub browser: browser::BrowserState,
    pub hardware: hardware::HardwareState,
    pub assemble: assemble::AssembleState,
    pub exports: crate::exports::ExportsState,
    /// The Files tab (designs opened from `.weave` files).
    pub explorer: explorer::ExplorerState,
    /// An export running (Export menu).
    pub export: Option<crate::export::Job>,
    /// The screenshot scene this editor was opened for, if any.
    pub scene: Option<String>,
    /// When this editor was entered (a design opened or its tab switched to):
    /// the old app remounted the editor then, replaying mount animations.
    pub mounted_at: f64,
    /// When the user last did something on the stage: the agent does not take them elsewhere then.
    pub touched: f64,
    /// The stage card's rect last frame (the `design-hero`).
    pub stage_rect: Option<Rect>,
    /// The floating chat while it is moved or sized (kept once let go of).
    float_moved: Option<[f32; 4]>,
    /// It is the tour's (`App::for_tour`): on the plain ground of a card, with only the tools a stop
    /// is about, and what is online only played.
    pub tour: bool,
    /// The divider is being dragged (no width transitions meanwhile).
    dragging: bool,
    /// The new designs with nothing to see yet: the chat has all the room there.
    alone: std::collections::HashSet<u32>,
    shown_tab: &'static str,
    /// The design whose views the fields above hold; every other open design's
    /// are kept here, so each design tab keeps its own stage tab and views.
    for_design: Option<u32>,
    stash: std::collections::HashMap<u32, Views>,
}

/// One design's own views: the stage tab it was on and its Model (with its checks), Files,
/// History and Assembly panes (camera, layout, section, open panels, picks …).
#[derive(Default)]
struct Views {
    tab: &'static str,
    shown_tab: &'static str,
    model: model_view::ModelState,
    explorer: explorer::ExplorerState,
    history: history::HistoryState,
    simulation: simulation::SimulationState,
    assemble: assemble::AssembleState,
    exports: crate::exports::ExportsState,
}

impl EditorState {
    /// What was exported from `design`.
    pub fn exports_of(&mut self, design: u32) -> Option<&mut crate::exports::ExportsState> {
        if self.for_design.is_none_or(|d| d == design) { Some(&mut self.exports) } else { self.stash.get_mut(&design).map(|v| &mut v.exports) }
    }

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
        std::mem::swap(&mut self.explorer, &mut next.explorer);
        std::mem::swap(&mut self.history, &mut next.history);
        std::mem::swap(&mut self.simulation, &mut next.simulation);
        std::mem::swap(&mut self.assemble, &mut next.assemble);
        std::mem::swap(&mut self.exports, &mut next.exports);
        if let Some(old) = self.for_design.replace(design) {
            self.stash.insert(old, next);
        }
    }

    /// Go to the stage tab `name`: `motion` and `simulation` are the Model tab on those.
    pub fn go(&mut self, name: &str) {
        let (tab, mode) = match name {
            "motion" => ("model", Some(model_view::Mode::Motion)),
            "simulation" | "checks" => ("model", Some(model_view::Mode::Checks)),
            "assembly" => ("assembly", None),
            "browser" => ("browser", None),
            "files" | "code" | "exports" => ("files", None),
            "history" => ("history", None),
            _ => ("model", Some(model_view::Mode::Parts)),
        };
        self.tab = tab;
        if let Some(mode) = mode {
            self.model.deck.mode = mode;
        }
    }

    /// Every design's Model pane state, with the design it belongs to.
    pub fn models_mut(&mut self) -> impl Iterator<Item = (Option<u32>, &mut model_view::ModelState)> {
        std::iter::once((self.for_design, &mut self.model)).chain(self.stash.iter_mut().map(|(id, v)| (Some(*id), &mut v.model)))
    }

    /// Every design's Checks.
    pub fn checks_mut(&mut self) -> impl Iterator<Item = &mut simulation::SimulationState> {
        std::iter::once(&mut self.simulation).chain(self.stash.values_mut().map(|v| &mut v.simulation))
    }
}

impl Default for EditorState {
    fn default() -> Self {
        Self {
            side_open: true,
            tour: false,
            tab: "model",
            edges: true,
            strip_scroll: 0.0,
            strip_kept: (None, 0.0, 0.0),
            hidden: load_hidden(),
            menubar: None,
            menubar_closed: None,
            menu_req: None,
            tab_menu_req: None,
            tab_menu: None,
            browser_used: false,
            chat: Default::default(),
            history: Default::default(),
            model: Default::default(),
            simulation: Default::default(),
            browser: Default::default(),
            hardware: Default::default(),
            assemble: Default::default(),
            exports: Default::default(),
            explorer: Default::default(),
            export: None,
            scene: None,
            mounted_at: f64::NEG_INFINITY,
            stage_rect: None,
            touched: f64::NEG_INFINITY,
            dragging: false,
            alone: Default::default(),
            float_moved: None,
            shown_tab: "model",
            for_design: None,
            stash: Default::default(),
        }
    }
}

/// `--inset`: the editor's padding at the window edges.
const INSET: f32 = 5.0;
/// The gap between the side card and the stage.
const SPLIT: f32 = 5.0;
/// The header of the side card and of the stage, so that their rules line up.
pub const HEAD: f32 = 57.0;

pub fn show(app: &mut App, ui: &mut Ui) {
    let t = theme(ui.ctx());
    let full = ui.max_rect();
    ui.painter().rect_filled(full, cr(widgets::page_radius(ui.ctx())), t.page());

    let alone = app.active.is_some_and(|id| chat_alone(app, id));
    if !alone && ui.input(|i| i.modifiers.command && i.key_pressed(egui::Key::B)) {
        app.editor.side_open = !app.editor.side_open;
    }

    let strip = top_bar(app, ui, Rect::from_min_size(full.min, vec2(full.width(), TOP_H)));
    design_tabs(app, ui, strip);
    let Some(active) = app.active else {
        return;
    };
    app.editor.switch_to(active);

    // ------------------------------------------------ body
    let body = Rect::from_min_max(pos2(full.left() + INSET, full.top() + TOP_H), pos2(full.right() - INSET, full.bottom() - INSET));
    // `.side, .divider { transition: width 0.28s var(--ease) }`, off while dragging.
    let oid = ui.scope_id().with("side-open");
    let target = if app.editor.side_open { 1.0 } else { 0.0 };
    let open = if app.editor.dragging {
        widgets::tween_set(ui.ctx(), oid, target);
        target
    } else {
        widgets::tween(ui.ctx(), oid, target, 0.28, widgets::ease)
    };
    // A new design is its chat alone, over the whole body, until there is a part of it to see: then
    // the chat goes to its place and the stage comes in beside it. (Each design has its own, so
    // going from one to another moves nothing.)
    let alone = chat_alone(app, active);
    let wide = widgets::tween(ui.ctx(), ui.scope_id().with(("chat-alone", active)), if alone { 1.0 } else { 0.0 }, 0.6, settle);
    app.editor.chat.wide = wide;
    // Floating, the chat is over the stage and takes none of its width.
    let position = crate::prefs::get().chat;
    let floating = position == ChatPosition::Floating;
    let right = position == ChatPosition::Right;
    let docked = side_width(crate::prefs::get().chat_width, body);
    let width = egui::lerp(docked..=body.width(), wide);
    let side_w = if floating { 0.0 } else { width * open };
    let split = if floating { 0.0 } else { SPLIT * open * (1.0 - wide) };
    let (side, gap, stage) = if right {
        let side = body.with_min_x(body.right() - side_w);
        let gap = Rect::from_min_max(pos2(side.left() - split, body.top()), side.left_bottom());
        (side, gap, Rect::from_min_max(body.min, pos2(gap.left(), body.bottom())))
    } else {
        let side = body.with_max_x(body.left() + side_w);
        let gap = Rect::from_min_max(side.right_top(), pos2(side.right() + split, body.bottom()));
        (side, gap, Rect::from_min_max(pos2(gap.right(), body.top()), body.max))
    };
    // It comes in as wide as it will be, from past the window's edge.
    let stage = if floating || wide <= 0.0 {
        stage
    } else {
        let w = body.width() - (docked + SPLIT) * open;
        if right { stage.with_min_x(stage.right() - w) } else { stage.with_max_x(stage.left() + w) }
    };

    if side_w > 0.5 {
        // The inner column keeps its width, against the stage, while the panel slides shut.
        let x = if right { side.left() } else { side.right() - width };
        side_panel(app, ui, side, Rect::from_min_size(pos2(x, side.top()), vec2(width, side.height())), false);
    }
    if !floating && wide <= 0.0 {
        divider(app, ui, gap, body, right);
    }
    if wide >= 1.0 && open >= 1.0 {
        app.editor.stage_rect = None;
        if floating {
            floating_chat(app, ui.ctx(), body, open, wide);
        }
        return;
    }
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
    if floating && open > 0.0 {
        floating_chat(app, ui.ctx(), body, open, wide);
    }
}

/// How the chat goes from the whole body to its place: off gently, and gently there.
fn settle(t: f32) -> f32 {
    widgets::bezier(0.5, 0.0, 0.15, 1.0, t)
}

/// Whether design `id` is only its chat: a new one, with nothing in it, or being written with no part
/// of it there yet. (Another tab than Model, or the chat put away, is a wish to see the stage.)
fn chat_alone(app: &mut App, id: u32) -> bool {
    let bare = app.current().is_some_and(|p| crate::data::parts(p.model).is_empty());
    let new = app.docs.get(&id).map_or_else(|| app.current().is_some_and(|p| p.file.is_none()), |d| crate::saving::is_empty(&d.text));
    let e = &mut app.editor;
    if bare && (new || e.alone.contains(&id) && e.chat.working_on(id)) {
        e.alone.insert(id);
    } else {
        e.alone.remove(&id);
    }
    is_alone(app, id)
}

/// The same, as it was last seen to be. (There is nothing beside the chat then, so it is not put away.)
fn is_alone(app: &App, id: u32) -> bool {
    let e = &app.editor;
    e.alone.contains(&id) && e.tab == "model" && e.side_open && !e.tour
}

/// How wide the chat at the side is: as it was left, as far as the stage keeps some room.
fn side_width(kept: f32, body: Rect) -> f32 {
    kept.clamp(340.0, (body.width() - 420.0).clamp(340.0, 720.0))
}

const FLOAT_MIN: egui::Vec2 = vec2(340.0, 320.0);

/// Where the floating chat is: as it was left, kept whole inside `body`; at first on the right,
/// clear of the view cube above it.
fn float_rect(kept: Option<[f32; 4]>, body: Rect) -> Rect {
    let [x, y, w, h] = kept.unwrap_or_else(|| {
        let h = (body.height() - 270.0).clamp(FLOAT_MIN.y, 760.0);
        [body.width() - 480.0 - 16.0, (body.height() - 16.0 - h).max(66.0), 480.0, h]
    });
    let size = vec2(w.clamp(FLOAT_MIN.x, (body.width() - 16.0).max(FLOAT_MIN.x)), h.clamp(FLOAT_MIN.y, (body.height() - 16.0).max(FLOAT_MIN.y)));
    let at = vec2(x.min(body.width() - size.x - 8.0).max(8.0), y.min(body.height() - size.y - 8.0).max(8.0));
    Rect::from_min_size(body.min + at, size)
}

/// The chat as a card over the design: its header moves it, its edges and corners size it. `wide`: how
/// far it is from there to the whole body.
fn floating_chat(app: &mut App, ctx: &egui::Context, body: Rect, open: f32, wide: f32) {
    let t = theme(ctx);
    let rect = float_rect(crate::prefs::get().chat_float, body).lerp_towards(&body, wide);
    let mut to = rect;
    // Above the stage and its cards, under menus and dialogs.
    egui::Area::new(egui::Id::NULL.with("floating-chat")).order(egui::Order::Middle).fixed_pos(rect.min).constrain(false).show(ctx, |ui| {
        ui.set_opacity(open);
        ui.set_clip_rect(ctx.content_rect());
        ui.allocate_rect(rect, Sense::click());
        let p = ui.painter().clone();
        let shadow = t.shadow_lg();
        widgets::card(&p, rect, 22.0, t.chat_ground(wide), Some(t.line2), if wide < 1.0 { &shadow } else { &[] });
        if wide > 0.0 {
            side_panel(app, ui, rect, rect, true);
            return;
        }
        let id = ui.scope_id().with("float");
        // The header (under the chat's own buttons there, which come after and win).
        let bar = Rect::from_min_size(rect.min, vec2(rect.width(), HEAD));
        let held = ui.interact(bar, id.with("move"), Sense::drag());
        if held.dragged() {
            to = to.translate(held.drag_delta());
            ctx.set_cursor_icon(CursorIcon::Grabbing);
        } else if held.hovered() {
            ctx.set_cursor_icon(CursorIcon::Grab);
        }
        side_panel(app, ui, rect, rect, true);
        // Edges and corners, half inside the card and half out.
        for (dx, dy, icon) in [
            (0, -1, CursorIcon::ResizeVertical), (0, 1, CursorIcon::ResizeVertical), (-1, 0, CursorIcon::ResizeHorizontal), (1, 0, CursorIcon::ResizeHorizontal),
            (-1, -1, CursorIcon::ResizeNwSe), (1, 1, CursorIcon::ResizeNwSe), (1, -1, CursorIcon::ResizeNeSw), (-1, 1, CursorIcon::ResizeNeSw),
        ] {
            let span = |d: i32, lo: f32, hi: f32| match d {
                -1 => (lo - 5.0, lo + 5.0),
                1 => (hi - 5.0, hi + 5.0),
                _ => (lo + 14.0, hi - 14.0),
            };
            let grow = if dx != 0 && dy != 0 { 5.0 } else { 0.0 };
            let ((x0, x1), (y0, y1)) = (span(dx, rect.left(), rect.right()), span(dy, rect.top(), rect.bottom()));
            let grip = Rect::from_min_max(pos2(x0, y0), pos2(x1, y1)).expand(grow);
            let resp = ui.interact(grip, id.with((dx, dy)), Sense::drag());
            if resp.hovered() || resp.dragged() {
                ctx.set_cursor_icon(icon);
            }
            if resp.dragged()
                && let Some(at) = resp.interact_pointer_pos()
            {
                // (Not past the smallest size, so the far edge stays where it is.)
                match dx {
                    -1 => to.min.x = at.x.clamp(body.left() + 8.0, rect.right() - FLOAT_MIN.x),
                    1 => to.max.x = at.x.clamp(rect.left() + FLOAT_MIN.x, body.right() - 8.0),
                    _ => {}
                }
                match dy {
                    -1 => to.min.y = at.y.clamp(body.top() + 8.0, rect.bottom() - FLOAT_MIN.y),
                    1 => to.max.y = at.y.clamp(rect.top() + FLOAT_MIN.y, body.bottom() - 8.0),
                    _ => {}
                }
            }
        }
    });
    if to != rect {
        let at = to.min - body.min;
        app.editor.float_moved = Some([at.x, at.y, to.width(), to.height()]);
        crate::prefs::hold(|p| p.chat_float = app.editor.float_moved);
    } else if app.editor.float_moved.is_some() && !ctx.input(|i| i.pointer.any_down()) {
        // Written once it is let go of, not at every step on the way.
        app.editor.float_moved = None;
        crate::prefs::keep();
    }
}

/// `PLOCEUS_ACT` actions inside the editor (screenshots of motion).
pub fn act(app: &mut App, ctx: &egui::Context, name: &str, arg: &str) {
    let e = &mut app.editor;
    match name {
        // `tab-menu:0`: the first tab's menu.
        "tab-menu" => e.tab_menu_req = arg.parse().ok(),
        "side" => e.tab = "history",
        "collapse" => e.side_open = !e.side_open,
        "tab" => e.go(arg),
        // `assembly:step=6`: the Assembly tab, there.
        "assembly" => assemble::act(app, ctx, arg),
        "exports" => crate::exports::act(app, ctx, arg),
        // `check:strength`: a page of Checks. (`check:fold` folds its card, as on Parts and Motion.)
        "check" if arg == "fold" => e.model.fold_card(),
        // `check:run`: all its simulated checks.
        "check" if arg == "run" => {
            if let Some(d) = app.active.and_then(|id| app.docs.get_mut(&id)) {
                d.test(ctx, vec![]);
            }
        }
        "check" => {
            if let Some(id) = app.active {
                e.simulation.act(id, arg);
            }
        }
        // `files:line=12` puts the cursor there; `files:tree` shows the tree in a narrow window, and
        // `files:fold` folds what is under it. `files:open=notes.md` opens a file of the folder.
        "files" | "code" => {
            e.tab = "files";
            if let Some(id) = app.active {
                e.explorer.act(app.docs.get(&id).map_or("", |d| &d.text), arg);
            }
        }
        // `chat:shows=fit+size`: a chat that shows those checks, a section and its joints.
        "chat" if arg.starts_with("shows") => {
            let checks: Vec<&str> = arg.split_once('=').map_or(vec![], |a| a.1.split('+').collect());
            if let Some(p) = app.current() {
                let (id, joints) = (p.id, crate::assembly::most_of_the_way(p.model));
                app.editor.chat.shows_scene(id, &checks, &joints, ctx.input(|i| i.time));
            }
        }
        // `chat:strength`: a chat about what the design holds.
        "chat" => {
            if let Some(id) = app.active {
                let kind = app.current().map_or(crate::data::ModelKind::Empty, |p| p.model);
                let now = ctx.input(|i| i.time);
                app.editor.chat.strength_scene(id, arg, (crate::simulation::held(kind), crate::simulation::told(kind)), now);
            }
        }
        "list" => e.chat.list = !e.chat.list,
        // `menu` opens the menu; `menu:2` with item 2's submenu (Open recent).
        "menu" => e.menu_req = Some(arg.parse().ok()),
        // `hide:simulation`: turn a stage tab off (or back on).
        "hide" => {
            let id = arg.to_string();
            if !e.hidden.remove(&id) {
                e.hidden.insert(id);
            }
        }
        "close" => {
            if let Some(id) = app.active {
                app.close_design(ctx, id);
            }
        }
        "part-details" | "locate" => hardware::act(app, name, arg, ctx.input(|i| i.time)),
        _ => model_view::act(app, ctx, name, arg),
    }
}

// ---------------------------------------------------------------- header

/// The top row's menus: everything there is to do, and the + beside the tabs.
const MENU: &str = "menu-app";
const ADD: &str = "menu-add";

/// The top row's height, and one of its tabs'.
const TOP_H: f32 = TAB_H + 2.0 * INSET;
const TAB_H: f32 = 38.0;
const TAB_GAP: f32 = 6.0;

/// The top row but for the tabs: the chat's toggle, the menu and the window's controls.
/// Returns the room left for the tabs.
fn top_bar(app: &mut App, ui: &mut Ui, rect: Rect) -> Rect {
    let t = theme(ui.ctx());
    chrome::drag_region(ui, rect, "editor");
    let cy = rect.center().y;
    shortcuts(app, ui.ctx());

    // Left: the chat's toggle, and a rule before the tabs.
    let mut x = rect.left() + INSET;
    if chrome::is_mac() {
        x = x.max(rect.left() + chrome::lights(ui.ctx()));
    }
    let icon = if crate::prefs::get().chat == ChatPosition::Right { icons::PANEL_RIGHT } else { icons::PANEL_LEFT };
    let alone = app.active.is_some_and(|id| is_alone(app, id));
    let mut toggle = IconBtn::new(icon).size(36.0).icon_size(18.0).enabled(!alone).show(ui, pos2(x + 18.0, cy), "side");
    if !alone {
        toggle = toggle.on_hover_text(format!("{} the chat ({})", if app.editor.side_open { "Hide" } else { "Show" }, chrome::keys("B")));
    }
    if toggle.clicked() {
        app.editor.side_open = !app.editor.side_open;
    }
    x += 36.0 + 8.0;
    ui.painter().vline(x, cy - 10.0..=cy + 10.0, Stroke::new(1.0, t.line2));
    x += 13.0;

    // Right: the menu, before the window's controls.
    let now = widgets::now(ui);
    let open = [MENU, ADD].into_iter().find(|m| app.menu_open(m));
    if let Some(k) = app.editor.menubar
        && open.is_none()
    {
        app.editor.menubar_closed = Some((k, now));
    }
    app.editor.menubar = open;
    let right = if chrome::is_mac() { rect.right() - INSET } else { chrome::window_controls(ui, rect.right() - 14.0, cy) - 8.0 };
    // (As large as those.)
    let size = if chrome::is_mac() { 34.0 } else { chrome::CONTROL };
    let button = Rect::from_center_size(pos2(right - size / 2.0, cy), vec2(size, size));
    let asked = app.editor.menu_req.take();
    if round_button(ui, icons::ELLIPSIS, button, MENU, open == Some(MENU)).on_hover_text("Menu").clicked() && !just_closed(app, MENU, now) || asked.is_some() {
        let items = menu_items(app);
        app.open_custom_menu(ui.ctx(), MENU, items, pos2(button.right(), button.bottom() + 8.0), true);
        if let (Some(Some(j)), Some((st, _))) = (asked, &app.menu) {
            let at = st.opened_at;
            ui.ctx().data_mut(|d| d.insert_temp(egui::Id::NULL.with(("menu-sub", MENU)), (at, j, at)));
        }
    }
    menu_picks(app, ui.ctx());
    // (The recent designs' pictures come in while a menu shows them.)
    for (key, items) in [(MENU, menu_items as fn(&mut App) -> Vec<MenuItem>), (ADD, add_items)] {
        if app.menu_open(key) {
            let items = items(app);
            if let Some((m, _)) = &mut app.menu {
                m.items = items;
            }
        }
    }
    Rect::from_min_max(pos2(x - 3.0, rect.top()), pos2(button.left() - 12.0, rect.bottom()))
}

/// The press that closed menu `key` a moment ago is this click's.
fn just_closed(app: &App, key: &str, now: f64) -> bool {
    app.editor.menubar_closed.is_some_and(|(k, at)| k == key && now - at < 0.35)
}

/// A round button of the top row that opens a menu.
fn round_button(ui: &mut Ui, icon: &'static str, r: Rect, salt: &str, open: bool) -> egui::Response {
    let t = theme(ui.ctx());
    let resp = ui.interact(r, ui.scope_id().with(("round", salt)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    let h = anim(ui, resp.id.with("hover"), resp.hovered() || open, 0.16);
    let p = ui.painter();
    p.rect(r, cr(r.height() / 2.0), lerp_color(t.bg, t.bg2, h), Stroke::new(1.0, t.line), StrokeKind::Inside);
    icons::paint(p, icon, r.center(), if r.height() < 30.0 { 14.0 } else { 16.0 }, lerp_color(t.text2, t.text, h));
    widgets::ring(p, &resp, r, r.height() / 2.0, t.accent);
    resp
}

/// The + after the tabs: a round one of them, as high as they are and drawn as the active tab is.
fn add_button(ui: &mut Ui, r: Rect, open: bool) -> egui::Response {
    let t = theme(ui.ctx());
    let resp = ui.interact(r, ui.scope_id().with("add-tab"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    let h = anim(ui, resp.id.with("hover"), resp.hovered() || open, 0.16);
    tab_card(ui.painter(), r, &t, r.height() / 2.0, h);
    icons::paint(ui.painter(), icons::PLUS, r.center(), 16.0, lerp_color(t.text2, t.text, h));
    widgets::ring(ui.painter(), &resp, r, r.height() / 2.0, t.accent);
    resp
}

/// What the active tab is drawn on, `h` of the way to being under the pointer: the cards' own color.
fn tab_card(p: &egui::Painter, r: Rect, t: &crate::theme::Theme, round: f32, h: f32) {
    widgets::shadows(p, r, cr(round), &t.shadow_sm());
    p.rect(r, cr(round), t.bg, Stroke::NONE, StrokeKind::Inside);
    p.rect(r, cr(round), alpha(t.bg2, h), Stroke::new(1.0, t.line), StrokeKind::Inside);
}

/// The + menu: what the start page offers, and the designs opened lately.
fn add_items(app: &mut App) -> Vec<MenuItem> {
    let mut items = vec![MenuItem::new(icons::PLUS, "New").shortcut(chrome::keys("N")), MenuItem::new(icons::FOLDER_OPEN, "Open").shortcut(chrome::keys("O")), MenuItem::new(icons::IMPORT, "Import"), MenuItem::Sep];
    items.extend(recent_items(app, ADD_RECENT));
    items
}

/// How many recent designs the + menu lists.
const ADD_RECENT: usize = 5;

fn recent_items(app: &mut App, n: usize) -> Vec<MenuItem> {
    let file = app.current().and_then(|p| p.file.clone());
    let mut recent: Vec<MenuItem> = crate::home::recent(app)
        .into_iter()
        .take(n)
        .map(|(path, title)| {
            let open = file.as_deref() == Some(path.as_path());
            let pic = crate::home::recent_thumb(app, &path);
            MenuItem::plain(title).thumb(pic).note(path.parent().map(crate::home::short_path).unwrap_or_default()).checked(open)
        })
        .collect();
    if recent.is_empty() {
        recent.push(MenuItem::plain("No recent designs").disabled(true));
    }
    recent
}

/// The menu. `menu_picks` goes by the places in this list.
fn menu_items(app: &mut App) -> Vec<MenuItem> {
    let has_design = app.active.is_some();
    let file = app.current().and_then(|p| p.file.clone());
    // The models, then the drawing on its own.
    let mut export: Vec<MenuItem> = crate::export::FORMATS.iter().map(|(name, icon, note, _)| MenuItem::new(*icon, *name).note(*note)).collect();
    export.insert(crate::export::MODELS, MenuItem::Sep);
    export.extend([MenuItem::Sep, MenuItem::new(icons::DOWNLOAD, "Everything").note("All of these, by what each is for")]);
    let help = vec![
        MenuItem::new(icons::CIRCLE_HELP, "Tour"),
        MenuItem::new(icons::BOOK_OPEN, "Keyboard shortcuts"),
        MenuItem::Sep,
        MenuItem::new(icons::INFO, "About Ploceus"),
    ];
    vec![
        MenuItem::new(icons::FOLDER, "Show in folder").disabled(file.is_none_or(|f| crate::saving::nowhere(&f))),
        MenuItem::new(icons::PENCIL, "Rename…").disabled(!has_design),
        MenuItem::Sep,
        MenuItem::new(icons::EYE, "View").sub(view_items(app).0),
        MenuItem::new(icons::DOWNLOAD, "Export").sub(export),
        MenuItem::new(icons::CIRCLE_HELP, "Help").sub(help),
        MenuItem::Sep,
        MenuItem::new(icons::SETTINGS, "Settings…").shortcut(chrome::keys(",")),
    ]
}

/// A design tab's own menu.
const TAB_MENU: &str = "design-tab";

/// Ask for design `id`'s new name.
fn rename(app: &mut App, id: u32) {
    if let Some(p) = app.projects.iter().find(|p| p.id == id) {
        app.rename = Some(crate::rename::RenameState::new(id, &p.title));
    }
}

fn show_in_folder(app: &App, id: u32) {
    let file = app.projects.iter().find(|p| p.id == id).and_then(|p| p.file.as_ref());
    if let Some(dir) = file.and_then(|f| f.parent()) {
        history::open_external(&dir.display().to_string());
    }
}

/// What a View item does.
#[derive(Clone, Copy)]
enum ViewAct {
    Chat,
    Tab(&'static str),
    Edges,
    None,
}

fn view_items(app: &App) -> (Vec<MenuItem>, Vec<ViewAct>) {
    let mut items = vec![MenuItem::new(icons::PANEL_LEFT, "Chat").shortcut(chrome::keys("B")).checked(app.editor.side_open).disabled(app.active.is_some_and(|id| is_alone(app, id))), MenuItem::Sep];
    let mut acts = vec![ViewAct::Chat, ViewAct::None];
    for tab in stage_tabs() {
        // The Model tab is always there: the rest come and go.
        let always = tab.id == "model";
        items.push(MenuItem::new(tab.icon, tab.label).checked(always || !app.editor.hidden.contains(tab.id)).disabled(always));
        acts.push(ViewAct::Tab(tab.id));
    }
    items.extend([MenuItem::Sep, MenuItem::new(icons::SHAPES, "Edges").checked(app.editor.edges)]);
    acts.extend([ViewAct::None, ViewAct::Edges]);
    (items, acts)
}

/// Open the `n`th recent design.
fn open_recent(app: &mut App, ctx: &egui::Context, n: usize) {
    if let Some((path, _)) = crate::home::recent(app).into_iter().nth(n) {
        crate::home::open_recent(app, ctx, &path);
    }
}

/// Act on a pick from one of the top row's menus.
fn menu_picks(app: &mut App, ctx: &egui::Context) {
    match app.take_pick(ADD) {
        Some(0) => app.new_design(ctx),
        Some(1) => crate::home::open_design(),
        Some(2) => crate::import::open(app, ctx, vec![]),
        Some(i) => open_recent(app, ctx, i.saturating_sub(4)),
        None => {}
    }
    match app.take_pick(MENU).map(widgets::sub_pick) {
        Some((0, _)) => {
            if let Some(id) = app.active {
                show_in_folder(app, id);
            }
        }
        Some((1, _)) => {
            if let Some(id) = app.active {
                rename(app, id);
            }
        }
        Some((3, Some(j))) => pick_view(app, j),
        Some((4, Some(j))) => pick_export(app, ctx, j),
        Some((5, Some(0))) => app.tutorial = Some(Default::default()),
        Some((5, Some(1))) => app.notify([("N", "new design"), ("O", "open"), ("S", "save"), ("W", "close tab"), ("B", "chat"), (",", "settings")].map(|(k, what)| format!("{} {what}", chrome::keys(k))).join(" · ") + " · Shift+drag pan"),
        Some((5, Some(3))) => app.settings = Some(crate::settings::SettingsState::at(crate::settings::Tab::About)),
        Some((7, _)) => app.settings = Some(Default::default()),
        _ => {}
    }
    if let Some((design, r)) = app.editor.export.as_ref().and_then(|j| Some((j.design, j.poll()?))) {
        app.editor.export = None;
        match r {
            Ok(done) => {
                let usb = app.editor.exports_of(design).is_some_and(|e| e.to_usb);
                crate::exports::made(app, design, &done);
                // (Copy to USB comes up with them.)
                if usb && app.active == Some(design) && matches!(app.editor.tab, "assembly" | "files") {
                    return;
                }
                // (Not to what is open there and then.)
                let there = |to: &String| app.editor.tab == "files" && app.active == Some(design) && app.editor.explorer.shown().is_some_and(|p| p.ends_with(std::path::Path::new("exports").join(to)));
                match crate::exports::place(&done.files).filter(|to| !there(to)) {
                    Some(to) => app.notify_file(done.said, design, to),
                    None => app.notify(done.said),
                }
            }
            Err(s) => {
                if let Some(e) = app.editor.exports_of(design) {
                    e.to_usb = false;
                }
                app.notify(s);
            }
        }
    }
}

fn pick_view(app: &mut App, i: usize) {
    match view_items(app).1.get(i).copied().unwrap_or(ViewAct::None) {
        ViewAct::Chat => app.editor.side_open = !app.editor.side_open,
        ViewAct::Tab(id) => {
            let hidden = &mut app.editor.hidden;
            if !hidden.remove(id) {
                hidden.insert(id.to_string());
            }
            save_hidden(hidden);
        }
        ViewAct::Edges => app.editor.edges = !app.editor.edges,
        ViewAct::None => {}
    }
}

fn pick_export(app: &mut App, ctx: &egui::Context, j: usize) {
    use crate::export::{FORMATS, MODELS, Want, begin};
    let Some(id) = app.active else { return };
    let (want, what) = match FORMATS.get(if j > MODELS { j - 1 } else { j }) {
        Some(f) => (Want::Every(f.3), f.0),
        None => (Want::All, "everything"),
    };
    if begin(app, ctx, id, want) {
        app.notify(format!("Exporting {what}…"));
    }
}

/// The menu's shortcuts (Ctrl+B is in `show`).
fn shortcuts(app: &mut App, ctx: &egui::Context) {
    if app.menu.is_some() || app.settings.is_some() || app.rename.is_some() || app.assemble.is_some() || app.closing.is_some() {
        return;
    }
    let key = |k| ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, k));
    if key(egui::Key::N) {
        app.new_design(ctx);
    } else if key(egui::Key::O) {
        crate::home::open_design();
    } else if key(egui::Key::Comma) {
        app.settings = Some(Default::default());
    } else if key(egui::Key::W)
        && let Some(id) = app.active
    {
        app.close_design(ctx, id);
    } else if key(egui::Key::S)
        && let Some(id) = app.active
    {
        app.save_design(id);
    }
    // What was done by hand on the model goes back, and comes again. (Not while something is typed,
    // which has its own; nor under the ruler, whose points these are.)
    if app.editor.tab != "model" || app.editor.tour || ctx.memory(|m| m.focused().is_some()) || app.editor.model.kit.out == Some(crate::model_view::Aid::Ruler) {
        return;
    }
    let redo = ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND | egui::Modifiers::SHIFT, egui::Key::Z) || i.consume_key(egui::Modifiers::COMMAND, egui::Key::Y));
    if redo || ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::Z)) {
        app.editor.model.hand.step_back = Some(redo);
        ctx.request_repaint();
    }
}

fn hidden_file() -> Option<std::path::PathBuf> {
    crate::app::config_dir().map(|d| d.join("hidden_tabs.json"))
}

/// The stage tabs turned off in View, as saved. Until View is first used only
/// Browser is off: it comes up when the agent opens a page.
fn load_hidden() -> std::collections::BTreeSet<String> {
    let first = || ["browser".to_string()].into();
    if std::env::var_os("PLOCEUS_SHOT").is_some() {
        return first();
    }
    let kept: Option<std::collections::BTreeSet<String>> = hidden_file().and_then(|f| std::fs::read_to_string(f).ok()).and_then(|s| serde_json::from_str(&s).ok());
    // (Files was two of them, and may have been turned off as either: it is there again.)
    kept.map(|k| k.into_iter().filter(|id| id != "code" && id != "exports").collect()).unwrap_or_else(first)
}

fn save_hidden(hidden: &std::collections::BTreeSet<String>) {
    if std::env::var_os("PLOCEUS_SHOT").is_some() {
        return;
    }
    if let Some(f) = hidden_file() {
        if let Some(d) = f.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        let _ = std::fs::write(f, serde_json::to_string(hidden).unwrap_or_default());
    }
}

/// The open designs, scrolled sideways when they overflow, and the + after them.
fn design_tabs(app: &mut App, ui: &mut Ui, strip: Rect) {
    let t = theme(ui.ctx());
    let cy = strip.center().y;
    let font = sans(13.5, 560);
    // Measure each tab: 1 border + 14 pad + 22 favicon + 9 gap + title + 5 + 24 close + 8 + 1.
    let chrome_w = 1.0 + 14.0 + 22.0 + 9.0 + 5.0 + 24.0 + 8.0 + 1.0;
    let tabs: Vec<(u32, String, crate::data::Project, f32)> = app
        .tabs
        .iter()
        .filter_map(|id| app.projects.iter().find(|p| p.id == *id))
        .map(|p| {
            let w = (widgets::text_width(ui, &p.title, font.clone()) + chrome_w).min(290.0);
            (p.id, p.title.clone(), p.clone(), w)
        })
        .collect();
    let total: f32 = tabs.iter().map(|x| x.3).sum::<f32>() + TAB_GAP * tabs.len().saturating_sub(1) as f32 + 6.0;
    let room = (strip.width() - 3.0 - TAB_H).max(0.0);
    let max_scroll = (total - room).max(0.0);
    let strip_resp = ui.interact(strip, ui.scope_id().with("strip"), Sense::hover());
    if strip_resp.hovered() {
        let d = ui.input(|i| if i.smooth_scroll_delta.y.abs() > i.smooth_scroll_delta.x.abs() { i.smooth_scroll_delta.y } else { i.smooth_scroll_delta.x });
        app.editor.strip_scroll -= d;
    }
    // The active tab comes into view as it is picked, and stays there as the row narrows
    // or the tabs widen (their titles come as the files load).
    if app.active.is_some() && app.editor.strip_kept != (app.active, room, total) {
        app.editor.strip_kept = (app.active, room, total);
        if let Some(i) = tabs.iter().position(|x| app.active == Some(x.0)) {
            let left = tabs[..i].iter().map(|x| x.3 + TAB_GAP).sum::<f32>();
            app.editor.strip_scroll = app.editor.strip_scroll.max(left + tabs[i].3 + 6.0 - room).min(left);
        }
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
        let r = Rect::from_min_size(pos2(x, cy - TAB_H / 2.0), vec2(*w, TAB_H));
        let resp = cui.interact(r, cui.scope_id().with(("dtab", id)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        hovered.push(resp.hovered());
        rects.push((r, resp));
        x += w + TAB_GAP;
    }
    let mut close = None;
    let mut activate = None;
    let mut menu = None;
    for (i, ((r, resp), (id, title, project, _))) in rects.iter().zip(&tabs).enumerate() {
        let active = app.active == Some(*id);
        // `.design-tab:hover` has no transition.
        let h = if resp.hovered() { 1.0 } else { 0.0 };
        if active {
            tab_card(&p, *r, &t, 12.0, 0.0);
        } else if h > 0.0 {
            // (In the dark no lighter than the active one.)
            p.rect_filled(*r, cr(12.0), alpha(if t.dark { t.bg } else { t.bg2 }, h));
        }
        // Dividers between two inactive, unhovered tabs.
        if i > 0 {
            let prev_active = app.active == Some(tabs[i - 1].0);
            if !active && !prev_active && !hovered[i] && !hovered[i - 1] {
                let dx = r.left() - TAB_GAP / 2.0;
                p.line_segment([pos2(dx, cy - 9.0), pos2(dx, cy + 9.0)], Stroke::new(1.0, t.line2));
            }
        }
        let fg = if active { t.text } else { lerp_color(t.muted, t.text, h) };
        // Favicon: the design's thumbnail.
        let fav = Rect::from_center_size(pos2(r.left() + 1.0 + 14.0 + 11.0, cy), vec2(22.0, 22.0));
        let pic = crate::home::design_thumb(app, project);
        crate::home::paint_thumb(&p, pic, fav, 20.0);
        let title_w = r.width() - chrome_w;
        let g = galley_elide(&cui, title, font.clone(), fg, title_w);
        put(&p, pos2(fav.right() + 9.0, cy), Align2::LEFT_CENTER, g);
        // Close: a dot in its place says that something is not saved, until the pointer is on the tab.
        let cr_ = Rect::from_center_size(pos2(r.right() - 1.0 - 8.0 - 12.0, cy), vec2(24.0, 24.0));
        let cresp = cui.interact(cr_, cui.scope_id().with(("dclose", id)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand).on_hover_text(if app.unsaved(*id) { "Close tab (asks about the changes that are not saved)" } else { "Close tab" });
        let ch = if cresp.hovered() { 1.0 } else { 0.0 };
        if ch > 0.0 {
            p.rect_filled(cr_, cr(7.0), alpha(if active || t.dark { t.bg2 } else { t.bg3 }, ch));
        }
        let dot = widgets::tween(cui.ctx(), cui.scope_id().with(("unsaved", id)), if app.unsaved(*id) { 1.0 } else { 0.0 }, 0.2, widgets::ease);
        let over = resp.hovered() || cresp.hovered() || cresp.has_focus();
        let x_ink = lerp_color(fg, t.text, ch);
        if over || dot < 1.0 {
            icons::paint(&p, icons::X, cr_.center(), 14.0, alpha(x_ink, if over { 1.0 } else { 1.0 - dot }));
        }
        if !over && dot > 0.0 {
            p.circle_filled(cr_.center(), 4.0 * dot, t.warn);
        }
        widgets::ring(&p, &cresp, cr_, 7.0, t.accent);
        let asked = app.editor.tab_menu_req == Some(i);
        if resp.secondary_clicked() || cresp.secondary_clicked() || asked {
            app.editor.tab_menu_req = None;
            menu = Some((*id, resp.interact_pointer_pos().filter(|_| !asked).unwrap_or(r.left_bottom() + vec2(0.0, 8.0)), project.file.as_deref().is_some_and(|f| !crate::saving::nowhere(f))));
        }
        if cresp.clicked() {
            close = Some(*id);
        } else if resp.clicked() {
            activate = Some(*id);
        }
        if resp.hovered() {
            resp.clone().on_hover_text(if app.unsaved(*id) { format!("{title} (not saved)") } else { title.clone() });
        }
    }
    // More tabs past an end: they fade out towards it.
    for (more, end, inwards) in [(app.editor.strip_scroll, clip.left(), 1.0), (max_scroll - app.editor.strip_scroll, clip.right(), -1.0)] {
        let k = (more / 24.0).clamp(0.0, 1.0);
        if k > 0.0 {
            let mut mesh = egui::Mesh::default();
            for (x, a) in [(end, k), (end + 28.0 * inwards, 0.0)] {
                mesh.colored_vertex(pos2(x, clip.top()), alpha(t.page(), a));
                mesh.colored_vertex(pos2(x, clip.bottom()), alpha(t.page(), a));
            }
            mesh.add_triangle(0, 1, 2);
            mesh.add_triangle(1, 2, 3);
            p.add(mesh);
        }
    }
    // (As far after the last tab as the tabs are apart.)
    let add = Rect::from_min_size(pos2(clip.right() - 3.0 + TAB_GAP, cy - TAB_H / 2.0), vec2(TAB_H, TAB_H));
    let up = app.menu_open(ADD);
    if add_button(ui, add, up).on_hover_text("New or open").clicked() && !just_closed(app, ADD, widgets::now(ui)) {
        let items = add_items(app);
        app.open_custom_menu(ui.ctx(), ADD, items, pos2(add.left(), add.bottom() + 8.0), false);
    }
    if let Some((id, at, filed)) = menu {
        app.editor.tab_menu = Some(id);
        let items = vec![
            MenuItem::new(icons::PENCIL, "Rename…"),
            MenuItem::new(icons::FOLDER, "Show in folder").disabled(!filed),
            MenuItem::Sep,
            MenuItem::new(icons::X, "Close tab"),
        ];
        app.open_custom_menu(ui.ctx(), TAB_MENU, items, at, false);
    }
    if let Some(i) = app.take_pick(TAB_MENU)
        && let Some(id) = app.editor.tab_menu.take()
    {
        match i {
            0 => rename(app, id),
            1 => show_in_folder(app, id),
            _ => close = Some(id),
        }
    }
    if let Some(id) = close {
        app.close_design(ui.ctx(), id);
    } else if let Some(id) = activate {
        app.active = Some(id);
    }
}

// ---------------------------------------------------------------- side

/// The chat and its composer in `inner`, as much of them as `side` shows.
pub(crate) fn side_panel(app: &mut App, ui: &mut Ui, side: Rect, inner: Rect, floating: bool) {
    let t = theme(ui.ctx());
    let ctx = ui.ctx().clone();
    let mut sui = ui.new_child(egui::UiBuilder::new().max_rect(inner));
    sui.set_clip_rect(side.intersect(ui.clip_rect()));

    let card = inner;
    let wide = app.editor.chat.wide;
    if !floating {
        sui.painter().rect(card, cr(22.0), t.chat_ground(wide), Stroke::new(1.0, t.line), StrokeKind::Inside);
    }
    // (Alone it has no header, so nothing to leave the list of chats by.)
    if wide >= 1.0 {
        app.editor.chat.list = false;
    }

    // The composer sits in the card's foot, while the chat shows.
    // `.composer-slot`: its row eases 1fr ↔ 0fr over 0.24s `--ease` (the composer
    // slides off the bottom intact); opacity 0.17s ease-out after 0.04s coming
    // in, 0.14s ease-in going out.
    const PAD: f32 = 7.0;
    let composing = !app.editor.chat.list;
    let (rows, op) = chat::composer_slot(&sui, composing);
    let (mut foot, mut closer) = (0.0, 0.0);
    if composing || rows > 0.0 || op > 0.0 {
        // (In a chat wider than its column it stands on its own, further off the edge.)
        let col = chat::column(inner);
        let apart = ((inner.width() - col.width()) / 200.0).clamp(0.0, 1.0);
        let w = col.width() - 2.0 * PAD;
        let h = chat::composer_height(app, &sui, w);
        // (With nothing said yet, it and the question over it are in the middle there, a little up.)
        let fresh = app.active.is_some_and(|id| app.editor.chat.nothing_said(id));
        let mid = apart * widgets::tween(&ctx, egui::Id::NULL.with(("chat-mid", app.active)), if fresh { 1.0 } else { 0.0 }, 0.5, settle);
        let low = PAD + 17.0 * apart;
        let up = ((inner.height() - HEAD * (1.0 - wide) - h - chat::ASKED) * 0.54).max(low);
        let under = egui::lerp(low..=up, mid);
        foot = h + under;
        // (What is said ends over it.)
        closer = if fresh { chat::CLOSER * mid } else { 0.0 };
        let used = foot * rows;
        let r = Rect::from_min_size(pos2(col.left() + PAD, inner.bottom() - used), vec2(w, h));
        if op > 0.0 {
            let mut cui = sui.new_child(egui::UiBuilder::new().max_rect(r));
            cui.set_clip_rect(Rect::from_min_max(pos2(side.left(), inner.bottom() - used - PAD), side.max).intersect(sui.clip_rect()));
            cui.multiply_opacity(op);
            chat::composer(app, &mut cui, r);
        }
    }

    // The chat comes in from the side with the editor; it and the list of chats take each other's
    // place in `chat::show`. (The chat ends over the composer's full height at once, so that its
    // messages stay put while the composer slides.)
    let body = card.shrink(1.0);
    let col = widgets::play(&ctx, app.editor.mounted_at, 0.0, 0.22, widgets::ease);
    let pane = body.translate(vec2(12.0 * (1.0 - col), 0.0));
    let mut pui = sui.new_child(egui::UiBuilder::new().max_rect(pane).id_salt("side-chat"));
    pui.set_clip_rect(body.intersect(sui.clip_rect()));
    pui.multiply_opacity(col);
    chat::show(app, &mut pui, pane, foot - closer);
    let _ = mix;
}

/// The gap between the chat and the stage, dragged to size the chat (`right`: the chat is there).
fn divider(app: &mut App, ui: &mut Ui, rect: Rect, body: Rect, right: bool) {
    let t = theme(ui.ctx());
    // The gap is narrow, so the grab area reaches a few px over each card's edge;
    // with the panel hidden it covers the window's edge inset.
    let grab = if app.editor.side_open {
        rect.expand2(vec2(4.0, 0.0))
    } else if right {
        Rect::from_min_max(pos2(rect.left().min(body.right()), rect.top()), pos2(body.right() + INSET, rect.bottom()))
    } else {
        Rect::from_min_max(pos2(body.left() - INSET, rect.top()), pos2(rect.right().max(body.left()), rect.bottom()))
    };
    let id = ui.scope_id().with("divider");
    let resp = ui.interact(grab, id, Sense::drag()).on_hover_cursor(CursorIcon::ResizeColumn).on_hover_text("Drag to resize");
    if resp.dragged() {
        if let Some(pos) = resp.interact_pointer_pos() {
            let w = if right { body.right() - pos.x } else { pos.x - body.left() };
            if !app.editor.side_open && w > 120.0 {
                app.editor.side_open = true;
            }
            if app.editor.side_open {
                crate::prefs::hold(|p| p.chat_width = side_width(w, body));
            }
        }
    }
    if resp.drag_stopped() {
        crate::prefs::keep();
    }
    app.editor.dragging = resp.dragged();
    // The grip (`.divider::after`): opacity 0.2s (CSS `ease`), height 40 → 64 over
    // 0.2s `--ease`; its colour switches at once (55% muted → muted).
    let lit = resp.hovered() || resp.dragged();
    let op = widgets::anim_with(ui, id.with("grip-op"), lit, 0.2, widgets::css_ease);
    let grow = anim(ui, id.with("grip-h"), lit, 0.2);
    if op > 0.0 {
        let h = 40.0 + 24.0 * grow;
        let cx = if app.editor.side_open { rect.center().x } else if right { body.right() + INSET / 2.0 } else { body.left() - INSET / 2.0 };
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
    p.rect(stage, cr(22.0), t.bg, Stroke::NONE, StrokeKind::Inside);

    // (What floats over it is not it; and what is typed is typed there, or in the chat.)
    let used = ctx.input(|i| {
        let pressed = i.pointer.any_pressed() || i.smooth_scroll_delta != egui::Vec2::ZERO || i.zoom_delta() != 1.0;
        i.pointer.latest_pos().filter(|at| pressed && stage.contains(*at))
    });
    let typed = app.editor.tab != "model" && !app.editor.chat.typing() && ctx.memory(|m| m.focused().is_some()) && ctx.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Text(_) | egui::Event::Key { pressed: true, .. })));
    if typed || used.is_some_and(|at| ctx.layer_id_at(at).is_none_or(|l| l == ui.layer_id())) {
        app.editor.touched = widgets::now(ui);
    }

    let real = app.current().is_some_and(|p| p.file.is_some());
    // The Browser tab stays off until the agent first opens a page (or View turns it on).
    if !app.editor.browser_used && crate::browser_engine::engine().agent_used() {
        app.editor.browser_used = true;
        app.editor.hidden.remove("browser");
    }
    crate::exports::keep_up(app, &ctx);
    let tabs = stage_tabs();
    // Tabs turned off in View shrink away (and grow back in), 0.28s --ease.
    let shown: Vec<f32> = tabs
        .iter()
        .map(|x| {
            let on = x.id == "model" || !app.editor.hidden.contains(x.id);
            widgets::tween(&ctx, ui.scope_id().with(("tab-shown", x.id)), if on { 1.0 } else { 0.0 }, 0.28, widgets::ease)
        })
        .collect();
    if !tabs.iter().zip(&shown).any(|(x, k)| x.id == app.editor.tab && *k > 0.0) || (app.editor.tab != "model" && app.editor.hidden.contains(app.editor.tab)) {
        app.editor.tab = "model";
    }

    let bar = Rect::from_min_size(stage.min, vec2(stage.width(), HEAD));
    let opts: Vec<SegOpt> = tabs.iter().zip(&shown).map(|(x, k)| SegOpt { badge: x.id == "files" && app.editor.exports.fresh && app.editor.tab != "files", ..SegOpt::both(x.icon, x.label).scale(*k) }).collect();
    history::look(app, &ctx);
    // (The tour has only the branch there, while it is about history.)
    let right = pos2(bar.right() - 12.0, bar.center().y);
    // Every tab has its name while they all fit: what is at the right gets shorter first.
    let on = tabs.iter().position(|x| x.id == app.editor.tab).unwrap_or(0);
    let [named, bare] = [false, true].map(|compact| widgets::tabs_width(ui, &opts, on, compact));
    let beside = |tabs: f32| bar.width() - 24.0 - 12.0 - tabs;
    let end = if app.editor.tour && app.editor.tab != "history" { right.x } else { crate::save_bar::show(app, ui, right, [beside(named), beside(bare)]) };
    // (It may have gone to another tab.)
    let mut sel = tabs.iter().position(|x| x.id == app.editor.tab).unwrap_or(0);
    widgets::tabs(ui, pos2(bar.left() + 12.0, bar.center().y), "stage-tabs", &opts, &mut sel, end - bar.left() - 12.0 < named);
    app.editor.tab = tabs[sel].id;
    // Leaving the History tab ends a version preview.
    if app.editor.tab != "history" {
        history::end_preview(app);
    }

    // Panes cross-fade (`.pane`: opacity 0.22s `--ease`, the leaving one visible
    // until it has faded). Assembly mounts shown and unmounts at once.
    let body = Rect::from_min_max(pos2(stage.left() + 1.0, bar.bottom()), pos2(stage.right() - 1.0, stage.bottom() - 1.0));
    let sid = ui.scope_id();
    let cur = app.editor.tab;
    if app.editor.shown_tab != cur {
        let prev = app.editor.shown_tab;
        if prev == "assembly" {
            widgets::tween_set(&ctx, sid.with(("stage-op", prev)), 0.0);
        }
        if cur == "assembly" {
            widgets::tween_set(&ctx, sid.with(("stage-op", cur)), 1.0);
        }
        app.editor.shown_tab = cur;
    }
    // (Asked for from the tools over the view.)
    if std::mem::take(&mut app.editor.model.shoot)
        && let Some(design) = app.active
    {
        app.editor.chat.begin_capture(design, widgets::now(ui));
        ctx.memory_mut(|m| m.stop_text_input());
    }
    // A screenshot is taken over the 3D view and what is on it. Esc, or another tab, ends it.
    let modal = app.menu.is_some() || app.settings.is_some() || app.rename.is_some() || app.assemble.is_some();
    if app.editor.chat.capturing() && (cur != "model" || (!modal && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)))) {
        app.editor.chat.leave_capture(widgets::now(ui));
    }
    // (Marked up, it is all there is to see.)
    let marking = app.editor.chat.capture_marking();
    let mut drawn = false;
    for x in &tabs {
        if marking { break; }
        let id = x.id;
        let on = id == cur;
        let op = widgets::tween(&ctx, sid.with(("stage-op", id)), if on { 1.0 } else { 0.0 }, 0.22, widgets::ease);
        if op <= 0.0 {
            continue;
        }
        let mut bui = ui.new_child(egui::UiBuilder::new().max_rect(body).id_salt(("stage", id)));
        bui.set_clip_rect(body.intersect(ui.clip_rect()));
        bui.multiply_opacity(op);
        match id {
            "assembly" => assemble::show(app, &mut bui, body),
            "browser" => browser::show(app, &mut bui, body),
            "history" => history::show(app, &mut bui, body),
            "files" if real => explorer::show(app, &mut bui, body),
            // A design with no file on disk yet: nothing to show.
            "files" => {
                bui.painter().rect_filled(body, 0.0, t.bg);
            }
            _ => {
                model_view::show(app, &mut bui, body);
                drawn = true;
            }
        }
    }
    if let Some(design) = app.active {
        let e = &mut app.editor;
        // (On Checks, with its colours.)
        let view = match e.model.deck.mode {
            _ if !drawn => None,
            model_view::Mode::Checks if e.model.travels(design) => None,
            model_view::Mode::Checks => e.simulation.view(design).or_else(|| e.model.at_rest(design)),
            _ => e.model.at_rest(design),
        };
        if let Some(note) = e.chat.capture_stage(ui, body, design, view, app.renderer.as_mut(), app.rs.as_ref()) {
            app.notify(note);
        }
        // (What was attached is seen, also by who had put the chat away.)
        if std::mem::take(&mut app.editor.chat.shot) {
            app.editor.side_open = true;
            ctx.request_repaint();
        }
    }
    // The card's line border and the bar's rule go over the content (rounded clip).
    let p = ui.painter();
    widgets::hline(p, stage.left() + 1.0, stage.right() - 1.0, bar.bottom() - 0.5, t.line);
    if corners {
        round_corners(p, stage, 22.0, t.page());
    }
    p.rect_stroke(stage, cr(22.0), Stroke::new(1.0, t.line), StrokeKind::Inside);
}

/// Every stage tab this design can show (View turns some off).
fn stage_tabs() -> Vec<StageTab> {
    [("model", "Model", icons::BOX), ("assembly", "Assembly", icons::LAYERS), ("files", "Files", icons::FOLDER), ("browser", "Browser", icons::COMPASS), ("history", "History", icons::HISTORY)]
        .map(|(id, label, icon)| StageTab { id, label, icon })
        .into()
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn motion_and_checks_are_the_model_tab_and_stay_as_left() {
        let mut e = EditorState::default();
        for (name, mode) in [("motion", model_view::Mode::Motion), ("simulation", model_view::Mode::Checks), ("checks", model_view::Mode::Checks), ("model", model_view::Mode::Parts)] {
            e.go(name);
            assert!(e.tab == "model" && e.model.deck.mode == mode, "{name}");
        }
        e.go("checks");
        e.go("history");
        assert!(e.tab == "history" && e.model.deck.mode == model_view::Mode::Checks);
        assert_eq!(stage_tabs().iter().map(|t| t.id).collect::<Vec<_>>(), ["model", "assembly", "files", "browser", "history"]);
    }

    #[test]
    fn the_floating_chat_stays_whole_inside() {
        for (w, h) in [(1536.0, 870.0), (876.0, 500.0), (400.0, 340.0)] {
            let body = Rect::from_min_size(pos2(12.0, 86.0), vec2(w, h));
            for kept in [None, Some([-500.0, -500.0, 400.0, 500.0]), Some([9e3, 9e3, 9e3, 9e3]), Some([10.0, 10.0, 1.0, 1.0])] {
                let r = float_rect(kept, body);
                assert!(r.width() >= FLOAT_MIN.x && r.height() >= FLOAT_MIN.y);
                assert!(body.contains_rect(r), "{kept:?} in {body:?}: {r:?}");
            }
        }
        let body = Rect::from_min_size(pos2(12.0, 86.0), vec2(1500.0, 850.0));
        assert_eq!(float_rect(Some([30.0, 40.0, 420.0, 500.0]), body), Rect::from_min_size(pos2(42.0, 126.0), vec2(420.0, 500.0)));
    }

    #[test]
    fn a_new_design_is_its_chat_alone_until_there_is_a_part() {
        let ctx = egui::Context::default();
        let mut app = App::bare();
        app.editor.side_open = false;
        app.new_design(&ctx);
        let id = app.projects[0].id;
        app.active = Some(id);
        assert!(app.editor.side_open && chat_alone(&mut app, id));
        // To see the stage all the same: another tab, or the chat put away.
        for (tab, chat) in [("files", true), ("model", false)] {
            (app.editor.tab, app.editor.side_open) = (tab, chat);
            assert!(!chat_alone(&mut app, id), "{tab}");
        }
        (app.editor.tab, app.editor.side_open) = ("model", true);
        // Its file is being written, with nothing built of it yet; then the turn ends without a part.
        app.editor.chat.writing_scene(id, "part a {", 0.0);
        app.docs.get_mut(&id).unwrap().text = "design a \"A\"\npart a {\n".into();
        assert!(chat_alone(&mut app, id));
        app.editor.chat = Default::default();
        assert!(!chat_alone(&mut app, id), "what is wrong with it is on the stage");
        // One with a part has its stage, also while it is worked on.
        app.docs.get_mut(&id).unwrap().text = "design a \"A\"\n".into();
        assert!(chat_alone(&mut app, id));
        app.editor.chat.writing_scene(id, "part b {", 0.0);
        app.projects[0].model = crate::real::register(crate::real::sketch("part a {\n  b = box(9, 9, h: 9)\n}\n", None));
        assert!(!chat_alone(&mut app, id));
    }

    #[test]
    fn what_is_in_a_wide_chat_is_in_its_middle() {
        let wide = Rect::from_min_size(pos2(5.0, 48.0), vec2(1500.0, 900.0));
        let col = chat::column(wide);
        assert!(col.width() == 800.0 && col.center() == wide.center() && col.y_range() == wide.y_range());
        let side = wide.with_max_x(397.0);
        assert_eq!(chat::column(side), side);
    }
}
