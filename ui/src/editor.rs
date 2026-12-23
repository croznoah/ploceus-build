//! The editor (`Editor.svelte` + `Panel.svelte`): a header with the open design
//! tabs and actions, the side card (the chat) with the composer under it, a
//! resizable divider, and the stage card (Model, Hardware, Checks, Browser,
//! Files, History, Properties).

use egui::{Align2, Color32, CursorIcon, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};

use crate::prefs::ChatPosition;
use crate::app::App;
use crate::icons;
use crate::theme::{alpha, mix, sans};
use crate::widgets::{self, MenuItem, SegOpt, anim, cr, galley_elide, lerp_color, put, theme};
use crate::{browser, chat, chrome, code, hardware, history, model_view, properties, simulation};

pub struct EditorState {
    pub side_open: bool,
    /// Stage tab: model, hardware, simulation, browser, files, history or properties.
    pub tab: &'static str,
    /// Show feature edges on the model (Properties toggles it).
    pub edges: bool,
    /// Horizontal scroll of the design-tab strip.
    pub strip_scroll: f32,
    /// The active tab, and the row's width and the tabs', when it was last brought into view.
    strip_kept: (Option<u32>, f32, f32),
    /// Stage tabs turned off in View (kept between runs).
    pub hidden: std::collections::BTreeSet<String>,
    /// The header menu open last frame, and the one that closed last and when
    /// (the press that closed a menu doesn't open it again).
    menubar: Option<&'static str>,
    menubar_closed: Option<(&'static str, f64)>,
    /// The header menu the highlight was last on (it fades out there).
    menubar_hl: usize,
    /// A header menu to open (`PLOCEUS_ACT=menu:1` or `menu:0.8` with a submenu).
    menu_req: Option<(usize, Option<usize>)>,
    /// The agent has used the browser this run (its tab came up then).
    browser_used: bool,
    pub chat: chat::ChatState,
    pub history: history::HistoryState,
    pub properties: properties::PropertiesState,
    pub model: model_view::ModelState,
    pub simulation: simulation::SimulationState,
    pub browser: browser::BrowserState,
    pub hardware: hardware::HardwareState,
    /// The Code tab (designs opened from `.weave` files).
    pub code: code::CodeState,
    /// An export running (Export menu).
    pub export: Option<crate::export::Job>,
    /// The screenshot scene this editor was opened for, if any.
    pub scene: Option<String>,
    /// When this editor was entered (a design opened or its tab switched to):
    /// the old app remounted the editor then, replaying mount animations.
    pub mounted_at: f64,
    /// The stage card's rect last frame (the `design-hero`).
    pub stage_rect: Option<Rect>,
    /// The chat list toggled (the chat column's slide-in restarts).
    chat_list: Option<(bool, f64)>,
    /// The floating chat while it is moved or sized (kept once let go of).
    float_moved: Option<[f32; 4]>,
    /// How far the tools over the 3D view are out of the way of a screenshot (0..1).
    pub away: f32,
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
            tab: "model",
            edges: true,
            strip_scroll: 0.0,
            strip_kept: (None, 0.0, 0.0),
            hidden: load_hidden(),
            menubar: None,
            menubar_closed: None,
            menubar_hl: 0,
            menu_req: None,
            browser_used: false,
            chat: Default::default(),
            history: Default::default(),
            properties: Default::default(),
            model: Default::default(),
            simulation: Default::default(),
            browser: Default::default(),
            hardware: Default::default(),
            code: Default::default(),
            export: None,
            scene: None,
            mounted_at: f64::NEG_INFINITY,
            stage_rect: None,
            chat_list: None,
            away: 0.0,
            dragging: false,
            float_moved: None,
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

    menu_bar(app, ui, Rect::from_min_size(full.min, vec2(full.width(), MENU_H)));

    // ------------------------------------------------ body
    let body = Rect::from_min_max(pos2(full.left() + INSET, full.top() + MENU_H + TABS_H), pos2(full.right() - INSET, full.bottom() - 12.0));
    // `.side, .divider { transition: width 0.28s var(--ease) }`, off while dragging.
    let oid = ui.scope_id().with("side-open");
    let target = if app.editor.side_open { 1.0 } else { 0.0 };
    let open = if app.editor.dragging {
        widgets::tween_set(ui.ctx(), oid, target);
        target
    } else {
        widgets::tween(ui.ctx(), oid, target, 0.28, widgets::ease)
    };
    // Floating, the chat is over the stage and takes none of its width.
    let position = crate::prefs::get().chat;
    let floating = position == ChatPosition::Floating;
    let right = position == ChatPosition::Right;
    let side_width = side_width(crate::prefs::get().chat_width, body);
    let side_w = if floating { 0.0 } else { side_width * open };
    let split = if floating { 0.0 } else { SPLIT * open };
    // At the side, the chat reaches up beside the design tabs, level with their tops: they are
    // over the stage alone.
    let col = body.with_min_y(full.top() + MENU_H + (TABS_H - TAB_H) / 2.0);
    let (side, gap, stage) = if right {
        let side = col.with_min_x(col.right() - side_w);
        let gap = Rect::from_min_max(pos2(side.left() - split, col.top()), side.left_bottom());
        (side, gap, Rect::from_min_max(body.min, pos2(gap.left(), body.bottom())))
    } else {
        let side = col.with_max_x(col.left() + side_w);
        let gap = Rect::from_min_max(side.right_top(), pos2(side.right() + split, col.bottom()));
        (side, gap, Rect::from_min_max(pos2(gap.right(), body.top()), body.max))
    };

    // The tabs row: the open designs, scrolled sideways when they overflow.
    let strip = Rect::from_min_max(pos2(stage.left() - 3.0, body.top() - TABS_H), pos2(stage.right(), body.top()));
    chrome::drag_region(ui, strip, "tabs");
    design_tabs(app, ui, strip);
    let Some(active) = app.active else {
        return;
    };
    app.editor.switch_to(active);

    if side_w > 0.5 {
        // The inner column keeps its width, against the stage, while the panel slides shut.
        let width = side_width;
        let x = if right { side.left() } else { side.right() - width };
        side_panel(app, ui, side, Rect::from_min_size(pos2(x, side.top()), vec2(width, side.height())), false);
    }
    if !floating {
        divider(app, ui, gap, body, right);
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
        floating_chat(app, ui.ctx(), body, open);
    }
}

/// How wide the chat at the side is: as it was left, as far as the stage keeps some room.
fn side_width(kept: f32, body: Rect) -> f32 {
    kept.clamp(340.0, (body.width() - 420.0).clamp(340.0, 720.0))
}

/// The floating chat's room: this much of the card shows round the chat inside it.
const FLOAT_PAD: f32 = 8.0;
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

/// The chat as a card over the design: its header moves it, its edges and corners size it.
fn floating_chat(app: &mut App, ctx: &egui::Context, body: Rect, open: f32) {
    let t = theme(ctx);
    let rect = float_rect(crate::prefs::get().chat_float, body);
    let mut to = rect;
    // Above the stage and its cards, under menus and dialogs.
    egui::Area::new(egui::Id::NULL.with("floating-chat")).order(egui::Order::Middle).fixed_pos(rect.min).constrain(false).show(ctx, |ui| {
        ui.set_opacity(open);
        ui.set_clip_rect(ctx.content_rect());
        ui.allocate_rect(rect, Sense::click());
        let p = ui.painter().clone();
        widgets::card(&p, rect, 24.0, t.bg1, Some(t.line2), &t.shadow_lg());
        let id = ui.scope_id().with("float");
        // The header (under the chat's own buttons there, which come after and win).
        let bar = Rect::from_min_size(rect.min, vec2(rect.width(), FLOAT_PAD + 56.0));
        let held = ui.interact(bar, id.with("move"), Sense::drag());
        if held.dragged() {
            to = to.translate(held.drag_delta());
            ctx.set_cursor_icon(CursorIcon::Grabbing);
        } else if held.hovered() {
            ctx.set_cursor_icon(CursorIcon::Grab);
        }
        let inner = rect.shrink(FLOAT_PAD);
        side_panel(app, ui, inner, inner, true);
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
        // `properties:printer`: a page of Properties.
        "properties" => app.props_window = Some(properties::named(arg)),
        "side" if arg == "2" => properties::open(app),
        "side" => e.tab = "history",
        "collapse" => e.side_open = !e.side_open,
        "tab" => {
            e.tab = match arg {
                "motion" => "motion",
                "hardware" => "hardware",
                "simulation" => "simulation",
                "browser" => "browser",
                "files" => "code",
                "history" => "history",
                "code" => "code",
                _ => "model",
            }
        }
        // `check:strength`: a page of the Checks tab.
        "check" => {
            if let Some(id) = app.active {
                e.simulation.act(id, arg);
            }
        }
        "list" => e.chat.list = !e.chat.list,
        // `menu:1` opens View; `menu:0.2` opens File with Open recent's submenu.
        "menu" => {
            let (m, sub) = arg.split_once('.').map(|(a, b)| (a, b.parse().ok())).unwrap_or((arg, None));
            e.menu_req = Some((m.parse().unwrap_or(0), sub));
        }
        // `hide:simulation`: turn a stage tab off (or back on).
        "hide" => {
            let id = arg.to_string();
            if !e.hidden.remove(&id) {
                e.hidden.insert(id);
            }
        }
        "close" => {
            if let Some(id) = app.active {
                app.navigate(ctx, crate::app::Nav::CloseTab(id));
            }
        }
        "part-details" | "pick" | "locate" => hardware::act(app, ctx, name, arg),
        _ => model_view::act(app, ctx, name, arg),
    }
}

// ---------------------------------------------------------------- header

/// The header's menus: (key, label).
const MENUS: [(&str, &str); 4] = [("menu-file", "File"), ("menu-view", "View"), ("menu-export", "Export"), ("menu-help", "Help")];

/// The menu bar's height, and the row's of the open designs under it, and one of its tabs'.
const MENU_H: f32 = 36.0;
const TABS_H: f32 = 50.0;
const TAB_H: f32 = 38.0;

fn menu_bar(app: &mut App, ui: &mut Ui, rect: Rect) {
    let t = theme(ui.ctx());
    chrome::drag_region(ui, rect, "editor");
    let cy = rect.top() + MENU_H / 2.0 + 2.0;
    let p = ui.painter().clone();
    let now = widgets::now(ui);
    shortcuts(app, ui.ctx());

    chrome::window_controls(ui, rect.right() - 14.0, cy);

    // Left: the menus.
    let mut x = rect.left() + INSET - 4.0;
    if chrome::is_mac() {
        x = x.max(rect.left() + chrome::LIGHTS);
    }

    let open = MENUS.iter().position(|m| app.menu_open(m.0));
    // A menu that just closed (picked, Esc, or a press outside it).
    if let Some(k) = app.editor.menubar
        && open.is_none()
    {
        app.editor.menubar_closed = Some((k, now));
    }
    app.editor.menubar = open.map(|i| MENUS[i].0);
    let font = sans(14.0, 520);
    let id = ui.scope_id().with("menubar");
    let mut rects = vec![];
    let mut hovered = None;
    for (i, (key, label)) in MENUS.iter().enumerate() {
        let w = widgets::text_width(ui, label, font.clone()) + 22.0;
        let r = Rect::from_min_size(pos2(x, cy - 13.0), vec2(w, 26.0));
        let resp = ui.interact(r, id.with(key), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        if resp.hovered() {
            hovered = Some(i);
        }
        // A click opens it (unless that press just closed it); with another menu
        // open, hovering is enough: the open menu follows the pointer along the bar.
        let just_closed = app.editor.menubar_closed.is_some_and(|(k, at)| k == *key && now - at < 0.35);
        if (resp.clicked() && open != Some(i) && !just_closed) || (open.is_some_and(|o| o != i) && resp.hovered()) {
            open_menu(app, ui.ctx(), i, r, open.is_some());
        }
        if let Some((m, sub)) = app.editor.menu_req
            && m == i
        {
            app.editor.menu_req = None;
            open_menu(app, ui.ctx(), i, r, false);
            if let (Some(j), Some((st, _))) = (sub, &app.menu) {
                let at = st.opened_at;
                ui.ctx().data_mut(|d| d.insert_temp(egui::Id::NULL.with(("menu-sub", key)), (at, j, at)));
            }
        }
        rects.push(r);
        x += w + 2.0;
    }
    // One highlight under the open (else hovered) menu, sliding between them.
    let open = MENUS.iter().position(|m| app.menu_open(m.0));
    let target = open.or(hovered);
    let vis = widgets::tween(ui.ctx(), id.with("hl-op"), if target.is_some() { 1.0 } else { 0.0 }, 0.16, widgets::ease);
    if let Some(i) = target {
        if vis < 0.05 {
            widgets::tween_set(ui.ctx(), id.with("hl-x"), rects[i].left());
            widgets::tween_set(ui.ctx(), id.with("hl-w"), rects[i].width());
        }
        app.editor.menubar_hl = i;
    }
    let to = rects[app.editor.menubar_hl];
    let hx = widgets::tween(ui.ctx(), id.with("hl-x"), to.left(), 0.24, widgets::ease);
    let hw = widgets::tween(ui.ctx(), id.with("hl-w"), to.width(), 0.24, widgets::ease);
    if vis > 0.0 {
        let fill = if open.is_some() { t.bg3 } else { t.bg2 };
        p.rect_filled(Rect::from_min_size(pos2(hx, to.top()), vec2(hw, to.height())), cr(to.height() / 2.0), alpha(fill, vis));
    }
    for (i, (_, label)) in MENUS.iter().enumerate() {
        let on = target == Some(i);
        let fg = widgets::tween_color(ui.ctx(), id.with(("fg", i)), if on { t.text } else { lerp_color(t.muted, t.text, 0.45) }, 0.16, widgets::ease);
        widgets::text(ui, &p, rects[i].center(), Align2::CENTER_CENTER, label, font.clone(), fg);
    }
    menu_picks(app, ui.ctx());
    if app.menu_open(MENUS[0].0) {
        let items = file_items(app);
        if let Some((m, _)) = &mut app.menu {
            m.items = items;
        }
    }
}

/// Open header menu `i` under its button. `switching`: another menu was open,
/// so this one comes in quicker (the pointer is running along the bar).
fn open_menu(app: &mut App, ctx: &egui::Context, i: usize, button: Rect, switching: bool) {
    let items = match i {
        0 => file_items(app),
        1 => view_items(app).0,
        2 => {
            // The models, then the drawing on its own.
            let mut items: Vec<MenuItem> = crate::export::FORMATS.iter().map(|(name, icon, note)| MenuItem::new(*icon, *name).note(*note)).collect();
            items.insert(crate::export::MODELS, MenuItem::Sep);
            items
        }
        _ => vec![
            MenuItem::new(icons::CIRCLE_HELP, "Tutorial"),
            MenuItem::new(icons::BOOK_OPEN, "Keyboard shortcuts"),
            MenuItem::Sep,
            MenuItem::new(icons::INFO, "About Ploceus"),
        ],
    };
    app.open_custom_menu(ctx, MENUS[i].0, items, pos2(button.left() - 4.0, button.bottom() + 8.0), false);
    if switching && let Some((m, _)) = &mut app.menu {
        m.opened_at -= 0.08;
    }
}

fn file_items(app: &mut App) -> Vec<MenuItem> {
    let has_design = app.active.is_some();
    let file = app.current().and_then(|p| p.file.clone());
    let mut recent: Vec<MenuItem> = crate::home::recent(app)
        .into_iter()
        .take(10)
        .map(|(path, title)| {
            let open = file.as_deref() == Some(path.as_path());
            let pic = crate::home::recent_thumb(app, &path);
            MenuItem::plain(title).thumb(pic).note(path.parent().map(crate::home::short_path).unwrap_or_default()).checked(open)
        })
        .collect();
    if recent.is_empty() {
        recent.push(MenuItem::plain("No recent designs").disabled(true));
    }
    vec![
        MenuItem::new(icons::PLUS, "New design…").shortcut("Ctrl+N"),
        MenuItem::new(icons::FOLDER_OPEN, "Open…").shortcut("Ctrl+O"),
        MenuItem::new(icons::CLOCK3, "Open recent").sub(recent),
        MenuItem::Sep,
        MenuItem::new(icons::PENCIL, "Rename…").disabled(!has_design),
        MenuItem::new(icons::FOLDER, "Show in folder").disabled(file.is_none()),
        MenuItem::new(icons::SLIDERS_HORIZONTAL, "Properties…").shortcut("Ctrl+I").disabled(!has_design),
        MenuItem::Sep,
        MenuItem::new(icons::LAYOUT_GRID, "All designs"),
        MenuItem::new(icons::X, "Close tab").shortcut("Ctrl+W").disabled(!has_design),
        MenuItem::Sep,
        MenuItem::new(icons::SETTINGS, "Settings…").shortcut("Ctrl+,"),
    ]
}

/// What a View item does.
#[derive(Clone, Copy)]
enum ViewAct {
    Chat,
    Tab(&'static str),
    Bed,
    Edges,
    None,
}

fn view_items(app: &App) -> (Vec<MenuItem>, Vec<ViewAct>) {
    let mut items = vec![MenuItem::new(icons::PANEL_LEFT, "Chat").shortcut("Ctrl+B").checked(app.editor.side_open), MenuItem::Sep];
    let mut acts = vec![ViewAct::Chat, ViewAct::None];
    for tab in stage_tabs(app) {
        // The Model tab is always there: the rest come and go.
        let always = tab.id == "model";
        items.push(MenuItem::new(tab.icon, tab.label).checked(always || !app.editor.hidden.contains(tab.id)).disabled(always));
        acts.push(ViewAct::Tab(tab.id));
    }
    let bed = app.current().is_some_and(|p| p.bed);
    items.extend([MenuItem::Sep, MenuItem::new(icons::GRID3_X3, "Print bed").checked(bed).disabled(app.active.is_none()), MenuItem::new(icons::SHAPES, "Edges").checked(app.editor.edges)]);
    acts.extend([ViewAct::None, ViewAct::Bed, ViewAct::Edges]);
    (items, acts)
}

/// Act on a pick from a header menu.
fn menu_picks(app: &mut App, ctx: &egui::Context) {
    if let Some(i) = app.take_pick(MENUS[0].0) {
        match widgets::sub_pick(i) {
            (0, _) => crate::home::new_design(app),
            (1, _) => crate::home::open_design(app),
            (2, Some(j)) => {
                if let Some((path, _)) = crate::home::recent(app).into_iter().nth(j) {
                    crate::home::open_recent(app, ctx, &path);
                }
            }
            (4, _) => {
                if let Some(p) = app.current() {
                    app.rename = Some(crate::rename::RenameState::new(p.id, &p.title.clone()));
                }
            }
            (5, _) => {
                if let Some(dir) = app.current().and_then(|p| p.file.clone()).and_then(|f| f.parent().map(|d| d.to_path_buf())) {
                    history::open_external(&dir.display().to_string());
                }
            }
            (6, _) => properties::open(app),
            (8, _) => app.navigate(ctx, crate::app::Nav::Home),
            (9, _) => {
                if let Some(id) = app.active {
                    app.navigate(ctx, crate::app::Nav::CloseTab(id));
                }
            }
            (11, _) => app.settings = Some(Default::default()),
            _ => {}
        }
    }
    if let Some(i) = app.take_pick(MENUS[1].0) {
        match view_items(app).1.get(i).copied().unwrap_or(ViewAct::None) {
            ViewAct::Chat => app.editor.side_open = !app.editor.side_open,
            ViewAct::Tab(id) => {
                let hidden = &mut app.editor.hidden;
                if !hidden.remove(id) {
                    hidden.insert(id.to_string());
                }
                save_hidden(hidden);
            }
            ViewAct::Bed => {
                if let Some(id) = app.active
                    && let Some(p) = app.projects.iter_mut().find(|p| p.id == id)
                {
                    p.bed = !p.bed;
                }
            }
            ViewAct::Edges => app.editor.edges = !app.editor.edges,
            ViewAct::None => {}
        }
    }
    if let Some(j) = app.take_pick(MENUS[2].0)
        && let Some(&(format, _, _)) = crate::export::FORMATS.get(if j > crate::export::MODELS { j - 1 } else { j })
    {
        let doc = app.active.and_then(|id| app.docs.get(&id)).map(|d| (d.text.clone(), d.path.clone()));
        match doc {
            _ if app.editor.export.is_some() => app.notify("An export is still running".into()),
            Some((src, path)) => {
                app.editor.export = Some(crate::export::start(ctx, format, src, path));
                app.notify(format!("Exporting {format}…"));
            }
            None => app.notify("Nothing to export yet: this design has no file. Ploceus writes design.weave when it first builds it.".into()),
        }
    }
    if let Some(r) = app.editor.export.as_ref().and_then(|j| j.poll()) {
        app.editor.export = None;
        app.notify(match r {
            Ok(s) | Err(s) => s,
        });
    }
    match app.take_pick(MENUS[3].0) {
        Some(0) => app.tutorial = Some(Default::default()),
        Some(1) => app.notify("Ctrl+N new design · Ctrl+O open · Ctrl+W close tab · Ctrl+B chat · Ctrl+, settings · Shift+drag pan".into()),
        Some(3) => app.settings = Some(crate::settings::SettingsState::at(crate::settings::Tab::About)),
        _ => {}
    }
}

/// The header menus' shortcuts (Ctrl+B is in `show`).
fn shortcuts(app: &mut App, ctx: &egui::Context) {
    if app.menu.is_some() || app.settings.is_some() || app.rename.is_some() || app.props_window.is_some() || app.details.is_some() {
        return;
    }
    let key = |k| ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, k));
    if key(egui::Key::N) {
        crate::home::new_design(app);
    } else if key(egui::Key::O) {
        crate::home::open_design(app);
    } else if key(egui::Key::I) && app.active.is_some() {
        properties::open(app);
    } else if key(egui::Key::Comma) {
        app.settings = Some(Default::default());
    } else if key(egui::Key::W)
        && let Some(id) = app.active
    {
        app.navigate(ctx, crate::app::Nav::CloseTab(id));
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
    hidden_file().and_then(|f| std::fs::read_to_string(f).ok()).and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_else(first)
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
    // The active tab comes into view as it is picked, and stays there as the row narrows
    // or the tabs widen (their titles come as the files load).
    if app.active.is_some() && app.editor.strip_kept != (app.active, room, total) {
        app.editor.strip_kept = (app.active, room, total);
        if let Some(i) = tabs.iter().position(|x| app.active == Some(x.0)) {
            let left = tabs[..i].iter().map(|x| x.3 + 4.0).sum::<f32>();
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
        let pic = crate::home::design_thumb(app, project);
        crate::home::paint_thumb(&p, pic, fav, 20.0);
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
    // More tabs past an end: they fade out towards it.
    for (more, end, inwards) in [(app.editor.strip_scroll, clip.left(), 1.0), (max_scroll - app.editor.strip_scroll, clip.right(), -1.0)] {
        let k = (more / 24.0).clamp(0.0, 1.0);
        if k > 0.0 {
            let mut mesh = egui::Mesh::default();
            for (x, a) in [(end, k), (end + 28.0 * inwards, 0.0)] {
                mesh.colored_vertex(pos2(x, clip.top()), alpha(t.bg1, a));
                mesh.colored_vertex(pos2(x, clip.bottom()), alpha(t.bg1, a));
            }
            mesh.add_triangle(0, 1, 2);
            mesh.add_triangle(1, 2, 3);
            p.add(mesh);
        }
    }
    if let Some(id) = close {
        app.navigate(ui.ctx(), crate::app::Nav::CloseTab(id));
    } else if let Some(id) = activate {
        app.active = Some(id);
    }
}

// ---------------------------------------------------------------- side

/// The chat and its composer in `inner`, as much of them as `side` shows.
fn side_panel(app: &mut App, ui: &mut Ui, side: Rect, inner: Rect, floating: bool) {
    let t = theme(ui.ctx());
    let ctx = ui.ctx().clone();
    let width = inner.width();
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
    p.rect(card, cr(if floating { 17.0 } else { 20.0 }), t.bg, Stroke::new(1.0, t.line), StrokeKind::Inside);

    // The panel holds only the chat; its own header is beside the design tabs.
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
    widgets::shadows(&p, stage, cr(20.0), &t.shadow_sm());
    p.rect(stage, cr(20.0), t.bg, Stroke::NONE, StrokeKind::Inside);

    let real = app.current().is_some_and(|p| p.file.is_some());
    // The Browser tab stays off until the agent first opens a page (or View turns it on).
    if !app.editor.browser_used && crate::browser_engine::engine().agent_used() {
        app.editor.browser_used = true;
        app.editor.hidden.remove("browser");
    }
    let tabs = stage_tabs(app);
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

    let bar = Rect::from_min_size(stage.min, vec2(stage.width(), 56.0));
    let opts: Vec<SegOpt> = tabs.iter().zip(&shown).map(|(x, k)| SegOpt::both(x.icon, x.label).scale(*k)).collect();
    let mut sel = tabs.iter().position(|x| x.id == app.editor.tab).unwrap_or(0);
    let count: f32 = shown.iter().sum();
    widgets::tabs(ui, pos2(bar.left() + 12.0, bar.center().y), "stage-tabs", &opts, &mut sel, stage.width() < count * 122.0);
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
    // Taking a screenshot, the tools over the 3D view leave it, and come back after. Esc, or
    // another tab, ends it.
    let modal = app.menu.is_some() || app.settings.is_some() || app.props_window.is_some() || app.rename.is_some() || app.details.is_some();
    if app.editor.chat.capturing() && (cur != "model" || (!modal && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)))) {
        app.editor.chat.leave_capture(widgets::now(ui));
    }
    let away = widgets::tween(&ctx, sid.with("away"), if app.editor.chat.capturing() { 1.0 } else { 0.0 }, 0.36, widgets::ease);
    app.editor.away = away;
    // (The live view stays under the frozen one's UI until they have.)
    let frozen = app.editor.chat.capture_frozen() && away >= 1.0;
    let mut drawn = false;
    for x in &tabs {
        if frozen { break; }
        let id = x.id;
        // Motion is the Model pane with its joints in hand: the view stays as the tools change.
        if id == "motion" {
            continue;
        }
        let on = id == cur || (id == "model" && cur == "motion");
        let op = widgets::tween(&ctx, sid.with(("stage-op", id)), if on { 1.0 } else { 0.0 }, 0.22, widgets::ease);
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
            "code" if real => code::show(app, &mut bui, body),
            // A design with no file on disk yet: nothing to show.
            "code" => {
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
        let view = if drawn { e.model.at_rest(design) } else { None };
        if let Some(note) = e.chat.capture_stage(ui, body, design, view, !frozen, app.renderer.as_mut(), app.rs.as_ref()) {
            app.notify(note);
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

/// Every stage tab this design can show (View turns some off).
fn stage_tabs(app: &App) -> Vec<StageTab> {
    let kind = app.current().map(|p| p.model).unwrap_or(crate::data::ModelKind::Empty);
    let mut tabs = vec![StageTab { id: "model", label: "Model", icon: icons::BOX }, StageTab { id: "motion", label: "Motion", icon: icons::MOVE3D }];
    if hardware::has_rows(kind) {
        tabs.push(StageTab { id: "hardware", label: "Hardware", icon: icons::SCREW });
    }
    tabs.push(StageTab { id: "simulation", label: "Checks", icon: icons::LIST_CHECKS });
    tabs.push(StageTab { id: "browser", label: "Browser", icon: icons::GLOBE });
    tabs.push(StageTab { id: "history", label: "History", icon: icons::HISTORY });
    tabs.push(StageTab { id: "code", label: "Code", icon: icons::FILE_CODE });
    tabs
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
}
