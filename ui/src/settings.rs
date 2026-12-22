//! Settings: a window over the page with its pages down the side. General (how the app looks and
//! behaves, `prefs.rs`), Agents (which AI does the work, `providers.rs`) and About. Everything
//! takes effect, and is kept, as it is changed.

use egui::{Align2, Color32, Context, CornerRadius, Id, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};

use crate::alerts::Chime;
use crate::app::{App, ThemeMode};
use crate::icons::{self, icon};
use crate::prefs::{self, ChatPosition, KeepAwake, WhileWorking};
use crate::theme::{Theme, alpha, mix, mono, sans};
use crate::widgets::{self, IconBtn, Pill, SegOpt, card, cr, ease, galley, galley_lh, galley_ls, put, theme};

const REPOSITORY: &str = "https://github.com/croznoah/ploceus-build";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tab {
    General,
    Agents,
    About,
}

const TABS: [(Tab, &str, &str); 3] = [(Tab::General, "General", icons::SETTINGS), (Tab::Agents, "Agents", icons::BOT), (Tab::About, "About", icons::INFO)];

pub struct SettingsState {
    tab: Tab,
    pub opened: f64,
    /// When the exit animation started (NaN while open).
    pub closing: f64,
    /// When the page shown came up; its content fades in.
    turned: f64,
    /// When the version was copied, for the tick that says so.
    copied: f64,
}

impl Default for SettingsState {
    fn default() -> Self {
        Self::at(Tab::General)
    }
}

impl SettingsState {
    pub fn at(tab: Tab) -> Self {
        Self { tab, opened: f64::NAN, closing: f64::NAN, turned: f64::NEG_INFINITY, copied: f64::NEG_INFINITY }
    }

    /// By a page's name in lower case (General for any other), for screenshots.
    pub fn named(name: &str) -> Self {
        Self::at(TABS.iter().find(|t| t.1.to_lowercase() == name).map_or(Tab::General, |t| t.0))
    }

    /// Start the exit animation (`.closing { animation: exit 0.16s var(--ease) forwards }`).
    pub fn close(&mut self, ctx: &Context) {
        if self.closing.is_nan() {
            self.closing = ctx.input(|i| i.time);
        }
    }
}

const SIDE: f32 = 200.0;
const HEADER: f32 = 64.0;
const RADIUS: f32 = 24.0;
/// A page's side margins.
const PAD: f32 = 28.0;

pub fn show(app: &mut App, ctx: &Context) {
    let t = theme(ctx);
    let now = ctx.input(|i| i.time);
    let st = app.settings.as_mut().unwrap();
    if st.opened.is_nan() {
        st.opened = now;
        // (A CLI may have been installed or signed in to since.)
        app.editor.chat.providers.refresh(None);
    }
    // `animation: enter 0.26s var(--ease)` from opacity 0, `scale(0.97) translateY(8px)`;
    // closing plays `exit` 0.16s to opacity 0 and `scale(0.98)`, then the dialog
    // (and its backdrop, which never animates) goes.
    let closing = !st.closing.is_nan();
    let (op, scale, dy) = if closing {
        let k = widgets::play(ctx, st.closing, 0.0, 0.16, ease);
        if k >= 1.0 && widgets::freeze().is_none() {
            app.settings = None;
            return;
        }
        (1.0 - k, 1.0 - 0.02 * k, 0.0)
    } else {
        let k = widgets::play(ctx, st.opened, 0.0, 0.26, ease);
        (k, 0.97 + 0.03 * k, 8.0 * (1.0 - k))
    };
    let screen = ctx.content_rect();
    let mut close = false;
    egui::Area::new(Id::NULL.with("settings-modal")).order(egui::Order::Foreground).fixed_pos(screen.min).show(ctx, |ui| {
        // `::backdrop { background: var(--scrim); backdrop-filter: blur(6px) }`.
        let (_, back) = ui.allocate_exact_size(screen.size(), Sense::click());
        crate::backdrop::modal_backdrop(ui.painter(), screen, t.scrim);
        close |= back.clicked();
        let rect = Rect::from_center_size(screen.center(), vec2(860.0f32.min(screen.width() - 48.0), 640.0f32.min(screen.height() - 48.0)));
        let c = rect.center().to_vec2();
        let tf = egui::emath::TSTransform::new(c * (1.0 - scale) + vec2(0.0, dy * scale), scale);
        ui.with_visual_transform(tf, |ui| {
            ui.set_opacity(op.clamp(0.0, 1.0));
            // Swallow clicks on the dialog itself.
            ui.interact(rect, Id::NULL.with("settings-dialog"), Sense::click());
            let p = ui.painter().clone();
            card(&p, rect, RADIUS, t.bg1, None, &t.shadow_lg());
            let side = Rect::from_min_size(rect.min, vec2(SIDE, rect.height()));
            sidebar(app, ui, side, &t, now);
            let page = Rect::from_min_max(pos2(side.right(), rect.top()), rect.max);
            close |= content(app, ui, page, &t, now);
            p.rect_stroke(rect, cr(RADIUS), Stroke::new(1.0, t.line2), StrokeKind::Inside);
        });
    });
    close |= ctx.input(|i| i.key_pressed(egui::Key::Escape));
    if close && let Some(st) = &mut app.settings {
        st.close(ctx);
    }
}

fn sidebar(app: &mut App, ui: &mut Ui, r: Rect, t: &Theme, now: f64) {
    let p = ui.painter().clone();
    let round = RADIUS as u8;
    p.rect_filled(r, CornerRadius { nw: round, sw: round, ne: 0, se: 0 }, t.surface);
    p.vline(r.right() - 0.5, r.y_range(), Stroke::new(1.0, t.line));
    put(&p, pos2(r.left() + 24.0, r.top() + HEADER / 2.0 + 2.0), Align2::LEFT_CENTER, galley_ls(ui, "Settings", sans(17.0, 700), t.text, -0.015));
    let st = app.settings.as_mut().unwrap();
    let top = r.top() + HEADER + 2.0;
    let row = |i: f32| Rect::from_min_size(pos2(r.left() + 12.0, top + 40.0 * i), vec2(r.width() - 24.0, 36.0));
    // The picked page's highlight slides between them.
    let at = TABS.iter().position(|x| x.0 == st.tab).unwrap_or(0);
    let slide = widgets::tween(ui.ctx(), Id::NULL.with("settings-tab"), at as f32, 0.28, ease);
    p.rect_filled(row(slide), cr(12.0), if t.dark { t.bg3 } else { t.bg2 });
    for (i, (tab, label, ic)) in TABS.into_iter().enumerate() {
        let q = row(i as f32);
        let resp = widgets::click_area(ui, q, ("settings-tab", label));
        let on = st.tab == tab;
        let h = widgets::anim(ui, resp.id.with("hover"), resp.hovered() || on, 0.16);
        if !on {
            p.rect_filled(q, cr(12.0), alpha(t.accent_bg, h * 0.7));
        }
        let fg = widgets::lerp_color(t.text2, t.text, h);
        icons::paint(&p, icon(ic), pos2(q.left() + 12.0 + 8.5, q.center().y), 17.0, fg);
        put(&p, pos2(q.left() + 40.0, q.center().y), Align2::LEFT_CENTER, galley(ui, label, sans(14.0, if on { 600 } else { 520 }), fg));
        if resp.clicked() && !on {
            (st.tab, st.turned) = (tab, now);
        }
    }
}

/// The page beside the list. True when its X closes the window.
fn content(app: &mut App, ui: &mut Ui, r: Rect, t: &Theme, now: f64) -> bool {
    let (tab, turned) = app.settings.as_ref().map(|s| (s.tab, s.turned)).unwrap();
    let label = TABS.iter().find(|x| x.0 == tab).map_or("", |x| x.1);
    let hy = r.top() + HEADER / 2.0 + 2.0;
    let k = widgets::play(ui.ctx(), turned, 0.0, 0.24, ease);
    let mut p = ui.painter().clone();
    p.multiply_opacity(k);
    put(&p, pos2(r.left() + PAD, hy), Align2::LEFT_CENTER, galley_ls(ui, label, sans(19.0, 700), t.text, -0.02));

    // The page scrolls under its title when the window is short.
    let view = Rect::from_min_max(pos2(r.left(), r.top() + HEADER), pos2(r.right(), r.bottom() - 1.0));
    let mut cui = widgets::child(ui, view, ("settings-page", label));
    cui.multiply_opacity(k);
    let out = egui::ScrollArea::vertical().id_salt(("settings-scroll", label)).auto_shrink([false, false]).show(&mut cui, |ui| {
        let top = ui.max_rect().top();
        let mut page = Page { x: r.left() + PAD, w: r.width() - 2.0 * PAD, y: top + 4.0 + 6.0 * (1.0 - k), t: *t };
        match tab {
            Tab::General => general(app, ui, &mut page),
            Tab::Agents => agents(app, ui, &mut page),
            Tab::About => about(app, ui, &mut page, now),
        }
        ui.allocate_rect(Rect::from_min_max(pos2(r.left(), top), pos2(r.right() - 1.0, page.y + 24.0)), Sense::hover());
    });
    // More below: the page fades out at the window's foot.
    let more = (out.content_size.y - view.height() - out.state.unclamped_offset().y).clamp(0.0, 32.0) / 32.0;
    if more > 0.0 {
        let foot = Rect::from_min_max(pos2(r.left() + 1.0, view.bottom() - 40.0), pos2(r.right() - RADIUS * 0.5, view.bottom()));
        let mut m = egui::Mesh::default();
        for (at, a) in [(foot.left_top(), 0.0), (foot.right_top(), 0.0), (foot.left_bottom(), 1.0), (foot.right_bottom(), 1.0)] {
            m.colored_vertex(at, alpha(t.bg1, a * more * k));
        }
        m.add_triangle(0, 1, 2);
        m.add_triangle(1, 2, 3);
        ui.painter().add(m);
    }
    IconBtn::new(icons::X).icon_size(17.0).show(ui, pos2(r.right() - 20.0 - 13.0, hy), "settings-close").clicked()
}

// ------------------------------------------------------------------ laying out a page

/// What a row has on its right.
enum Control<'a> {
    Pick(&'a [SegOpt<'a>], &'a mut usize),
    /// A switch, with a button before it when there is something to try.
    Switch(&'a mut bool, Option<(&'a str, &'a mut bool)>),
    Button(&'a str, &'a mut bool),
}

struct Row<'a> {
    title: &'a str,
    note: &'a str,
    control: Control<'a>,
}

struct Page {
    x: f32,
    w: f32,
    y: f32,
    t: Theme,
}

impl Page {
    fn section(&mut self, ui: &Ui, title: &str) {
        put(ui.painter(), pos2(self.x + 2.0, self.y + 9.0), Align2::LEFT_CENTER, galley(ui, title, sans(12.5, 560), self.t.text2));
        self.y += 18.0 + 8.0;
    }

    fn card(&mut self, ui: &Ui, h: f32) -> Rect {
        let r = Rect::from_min_size(pos2(self.x, self.y), vec2(self.w, h));
        card(ui.painter(), r, 16.0, self.t.surface, Some(self.t.line), &self.t.shadow_sm());
        self.y += h + 24.0;
        r
    }

    /// A card of rows: a title, a note under it, and a control on the right.
    fn rows(&mut self, ui: &mut Ui, rows: Vec<Row>) {
        const SIDE: f32 = 18.0;
        let t = self.t;
        let measured: Vec<_> = rows
            .iter()
            .map(|r| {
                let control = match &r.control {
                    Control::Pick(opts, _) => widgets::segmented_width(ui, opts, true),
                    Control::Switch(_, extra) => widgets::TOGGLE.x + extra.as_ref().map_or(0.0, |(l, _)| preview(l).width(ui) + 10.0),
                    Control::Button(l, _) => Pill::new(l).height(32.0).width(ui),
                };
                let note = (!r.note.is_empty()).then(|| galley_lh(ui, r.note, sans(12.5, 440), t.text2, (self.w - 2.0 * SIDE - control - 28.0).max(120.0), 18.0, 6));
                let h = 14.0 + 20.0 + note.as_ref().map_or(0.0, |g| 3.0 + g.size().y) + 14.0;
                (note, h.max(56.0))
            })
            .collect();
        let r = self.card(ui, measured.iter().map(|m| m.1).sum());
        let p = ui.painter().clone();
        let mut y = r.top();
        for (i, (row, (note, h))) in rows.into_iter().zip(measured).enumerate() {
            if i > 0 {
                widgets::hline(&p, r.left() + 1.0, r.right() - 1.0, y, t.line);
            }
            let cy = y + h / 2.0;
            let words = 20.0 + note.as_ref().map_or(0.0, |g| 3.0 + g.size().y);
            let ty = cy - words / 2.0;
            put(&p, pos2(r.left() + SIDE, ty + 10.0), Align2::LEFT_CENTER, galley(ui, row.title, sans(14.0, 580), t.text));
            if let Some(g) = note {
                put(&p, pos2(r.left() + SIDE, ty + 23.0), Align2::LEFT_TOP, g);
            }
            let right = pos2(r.right() - SIDE, cy);
            match row.control {
                Control::Pick(opts, sel) => {
                    widgets::segmented(ui, right, Align2::RIGHT_CENTER, row.title, opts, sel, true);
                }
                Control::Switch(on, extra) => {
                    widgets::toggle(ui, right, row.title, on);
                    if let Some((label, pressed)) = extra {
                        *pressed = preview(label).show_at(ui, right - vec2(widgets::TOGGLE.x + 10.0, 0.0), Align2::RIGHT_CENTER).clicked();
                    }
                }
                Control::Button(label, pressed) => *pressed = Pill::new(label).height(32.0).show_at(ui, right, Align2::RIGHT_CENTER).clicked(),
            }
            y += h;
        }
    }
}

fn preview(label: &str) -> Pill<'_> {
    Pill::new(label).ghost().height(30.0).pad(11.0).icon(icons::PLAY).icon_size(13.0)
}

/// `of` as an index into `all`, and back after the control had it.
fn index<T: PartialEq + Copy>(all: &[T], of: T) -> usize {
    all.iter().position(|x| *x == of).unwrap_or(0)
}

// ------------------------------------------------------------------ General

fn general(app: &mut App, ui: &mut Ui, page: &mut Page) {
    const THEMES: [ThemeMode; 3] = [ThemeMode::Light, ThemeMode::Dark, ThemeMode::System];
    const PLACES: [ChatPosition; 3] = [ChatPosition::Floating, ChatPosition::Left, ChatPosition::Right];
    const WAYS: [WhileWorking; 2] = [WhileWorking::Queue, WhileWorking::Steer];
    const AWAKE: [KeepAwake; 3] = [KeepAwake::Off, KeepAwake::Working, KeepAwake::Always];
    let mut p = prefs::get();
    let (mut theme, mut place, mut way, mut awake) = (index(&THEMES, app.target_mode()), index(&PLACES, p.chat), index(&WAYS, p.while_working), index(&AWAKE, p.keep_awake));

    page.section(ui, "Appearance");
    page.rows(ui, vec![Row {
        title: "Theme",
        note: "",
        control: Control::Pick(&[SegOpt::both(icons::SUN, "Light"), SegOpt::both(icons::MOON, "Dark"), SegOpt::both(icons::MONITOR, "System")], &mut theme),
    }]);

    page.section(ui, "Chat");
    let other = if cfg!(target_os = "macos") { "⌘Enter" } else { "Ctrl+Enter" };
    let sending = format!("Queue holds your message until the agent finishes. Steer adds it to the reply under way. {other} does the other for one message.");
    page.rows(ui, vec![
        Row {
            title: "Chat position",
            note: if p.chat == ChatPosition::Floating { "Drag it by its header, and by its edges to size it." } else { "" },
            control: Control::Pick(&["Floating", "Left", "Right"].map(SegOpt::label), &mut place),
        },
        Row { title: "Sending while the agent works", note: &sending, control: Control::Pick(&["Queue", "Steer"].map(SegOpt::label), &mut way) },
    ]);

    page.section(ui, "Notifications");
    let mut listen = false;
    page.rows(ui, vec![
        Row { title: "Notify me when the agent finishes or needs me", note: "When you’re not looking at its chat.", control: Control::Switch(&mut p.notify, None) },
        Row { title: "Play sounds", note: "Chime when the agent finishes or needs you.", control: Control::Switch(&mut p.sounds, Some(("Preview", &mut listen))) },
    ]);
    if listen {
        crate::alerts::play(Chime::Done);
    }

    page.section(ui, "Power");
    page.rows(ui, vec![Row {
        title: "Keep awake",
        note: "Your computer stays on while agents work, or the whole time Ploceus is open. The screen still turns off, and closing the lid still puts it to sleep.",
        control: Control::Pick(&["Off", "While agents work", "Always"].map(SegOpt::label), &mut awake),
    }]);

    page.section(ui, "Files");
    let (mut designs, mut config) = (false, false);
    let designs_dir = crate::agent::new_design_folder().parent().map(|d| d.to_path_buf()).unwrap_or_default();
    let config_dir = crate::app::config_dir().unwrap_or_default();
    page.rows(ui, vec![
        Row { title: "New designs", note: &crate::home::short_path(&designs_dir), control: Control::Button("Open folder", &mut designs) },
        Row { title: "Ploceus’s settings", note: &crate::home::short_path(&config_dir), control: Control::Button("Open folder", &mut config) },
    ]);
    for (open, dir) in [(designs, designs_dir), (config, config_dir)] {
        if open {
            let _ = std::fs::create_dir_all(&dir);
            crate::history::open_external(&dir.display().to_string());
        }
    }

    (p.chat, p.while_working, p.keep_awake) = (PLACES[place], WAYS[way], AWAKE[awake]);
    prefs::set(|kept| *kept = prefs::Prefs { theme: kept.theme, chat_float: kept.chat_float, ..p });
    app.set_theme(ui.ctx(), THEMES[theme]);
}

// ------------------------------------------------------------------ Agents

fn agents(app: &mut App, ui: &mut Ui, page: &mut Page) {
    let t = page.t;
    page.section(ui, "Who does the work");
    let r = page.card(ui, crate::providers::height(&app.editor.chat.providers) + 12.0);
    crate::providers::rows(ui, r.shrink2(vec2(18.0, 6.0)), &mut app.editor.chat.providers, &t);
    page.y -= 24.0 - 10.0;
    let g = galley_lh(ui, "Each runs the program installed on this computer, on its own sign-in and your own plan. Pick between them, and their models, under the chat box.", sans(12.5, 440), t.text2, page.w - 4.0, 18.0, 3);
    let h = g.size().y;
    put(ui.painter(), pos2(page.x + 2.0, page.y), Align2::LEFT_TOP, g);
    page.y += h;
}

// ------------------------------------------------------------------ About

fn about(app: &mut App, ui: &mut Ui, page: &mut Page, now: f64) {
    let t = page.t;
    let p = ui.painter().clone();
    // The mark on its drafting sheet, whose own shape sets how tall this is.
    let hero = Rect::from_min_size(pos2(page.x, page.y), vec2(page.w, (page.w * 420.0 / 920.0).round()));
    card(&p, hero, 16.0, t.surface, None, &t.shadow_sm());
    BACKGROUND.with(|b| crate::icons::paint_svg(&p, if t.dark { "about-dark" } else { "about-light" }, if t.dark { &b.1 } else { &b.0 }, hero, Color32::WHITE));
    let c = pos2(hero.center().x, hero.top() + 94.0);
    // It lands with a small spring as the page comes up.
    let st = app.settings.as_mut().unwrap();
    let born = if st.turned.is_finite() { st.turned } else { st.opened };
    let k = widgets::play(ui.ctx(), born, 0.05, 0.5, widgets::spring);
    icons::logo(&p, Rect::from_center_size(c + vec2(0.0, 14.0 * (1.0 - k)), egui::Vec2::splat(104.0)), t.dark);
    put(&p, pos2(c.x, hero.top() + 181.0), Align2::CENTER_CENTER, galley_ls(ui, "Ploceus", sans(28.0, 700), t.text, -0.03));
    put(&p, pos2(c.x, hero.top() + 209.0), Align2::CENTER_CENTER, galley(ui, "CAD made to be written, by people and by AI", sans(13.0, 480), t.text2));
    // The version, copied with a click (for a report).
    let v = version();
    let copied = now - st.copied < 1.6;
    let g = galley(ui, if copied { "Copied" } else { v.as_str() }, mono(11.5, 500), t.text2);
    let chip = Rect::from_center_size(pos2(c.x, hero.top() + 241.0), vec2(g.size().x + 24.0 + 18.0, 26.0));
    let resp = widgets::click_area(ui, chip, "about-version").on_hover_text("Copy the version");
    let h = widgets::hover(ui, &resp);
    p.rect(chip, cr(13.0), widgets::lerp_color(t.surface, t.bg2, h), Stroke::new(1.0, t.line2), StrokeKind::Inside);
    put(&p, pos2(chip.left() + 12.0, chip.center().y), Align2::LEFT_CENTER, g);
    icons::paint(&p, icon(if copied { icons::CHECK } else { icons::COPY }), pos2(chip.right() - 12.0 - 5.0, chip.center().y), 12.0, if copied { t.ok } else { t.muted });
    if resp.clicked() {
        ui.ctx().copy_text(format!("Ploceus {v} ({} {})", std::env::consts::OS, std::env::consts::ARCH));
        st.copied = now;
    }
    if copied {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(200));
    }
    p.rect_stroke(hero, cr(16.0), Stroke::new(1.0, t.line), StrokeKind::Inside);
    page.y = hero.bottom() + 14.0;

    // GitHub first, wide; the rest in pairs.
    let gap = 12.0;
    let half = (page.w - gap) / 2.0;
    let tile = |x: f32, y: f32, w: f32| Rect::from_min_size(pos2(page.x + x, y), vec2(w, 66.0));
    let (y1, y2, y3) = (page.y, page.y + 66.0 + gap, page.y + 2.0 * (66.0 + gap));
    let github = REPOSITORY.trim_start_matches("https://");
    link(ui, tile(0.0, y1, page.w), icons::brand(crate::brands::GITHUB), "Ploceus on GitHub", github, true, &t, REPOSITORY);
    link(ui, tile(0.0, y2, half), icon(icons::BUG), "Report a problem", "Or ask for something new", true, &t, &format!("{REPOSITORY}/issues"));
    link(ui, tile(half + gap, y2, half), icon(icons::DOWNLOAD), "Releases", "What’s new in each version", true, &t, &format!("{REPOSITORY}/releases"));
    link(ui, tile(0.0, y3, half), icon(icons::SCALE), "Open source", "MIT license, and what it builds on", true, &t, &format!("{REPOSITORY}/blob/master/licenses/README.md"));
    if link(ui, tile(half + gap, y3, half), icon(icons::PLAY), "Take the tour", "A few minutes, with things to try", false, &t, "") {
        app.tutorial = Some(Default::default());
        app.settings.as_mut().unwrap().close(ui.ctx());
    }
    page.y = y3 + 66.0;
}

thread_local! {
    /// The About page's drafting sheet, for light and for dark.
    static BACKGROUND: (String, String) = (background(&Theme::light()), background(&Theme::dark()));
}

/// `assets/about-background.svg` in the app's own greys, on the same surface as the tiles under
/// it. The file's colours are CSS variables (its own are for looking at it by itself, in a
/// browser); resvg does not read those, so they are written in here.
fn background(t: &Theme) -> String {
    const FILE: &str = include_str!("../assets/about-background.svg");
    let colours = [
        ("paper", t.surface),
        ("grid", t.line2),
        ("edge", t.muted),
        // Lit from above: the tops lightest, the hollows darkest.
        ("top", if t.dark { t.bg3 } else { t.bg1 }),
        ("wall", t.bg2),
        ("cut", if t.dark { t.bg } else { t.bg3 }),
    ];
    let (head, rest) = FILE.split_once("<style>").unwrap_or((FILE, ""));
    // The rules left are those that use the variables.
    let rules = rest.find(".model{").map_or(rest, |i| &rest[i..]);
    let mut doc = format!("{head}<style>{rules}").replace("var(--alpha)", "1");
    for (name, c) in colours {
        doc = doc.replace(&format!("var(--{name})"), &format!("#{:02x}{:02x}{:02x}", c.r(), c.g(), c.b()));
    }
    // The tiles' corners (16 points, on a sheet 920 units wide shown about 604 points wide).
    doc.replace("rx=\"29\"", "rx=\"24\"")
}

/// A tile that opens a page in the browser, or does something here. True when clicked.
#[allow(clippy::too_many_arguments)]
fn link(ui: &mut Ui, r: Rect, ic: icons::Icon, title: &str, note: &str, out: bool, t: &Theme, url: &str) -> bool {
    let resp = widgets::click_area(ui, r, ("about-link", title));
    let h = widgets::hover(ui, &resp);
    let p = ui.painter();
    card(p, r, 16.0, widgets::lerp_color(t.surface, mix(t.bg2, 0.6, t.surface), h), Some(widgets::lerp_color(t.line, t.line2, h)), &t.shadow_sm());
    let disc = pos2(r.left() + 16.0 + 18.0, r.center().y);
    p.circle_filled(disc, 18.0, if t.dark { t.bg3 } else { t.bg2 });
    icons::paint(p, ic, disc, 18.0, t.text);
    let (x, right) = (r.left() + 16.0 + 36.0 + 12.0, r.right() - 16.0 - if out { 24.0 } else { 0.0 });
    put(p, pos2(x, r.center().y - 9.5), Align2::LEFT_CENTER, galley(ui, title, sans(14.0, 600), t.text));
    put(p, pos2(x, r.center().y + 10.0), Align2::LEFT_CENTER, widgets::galley_elide(ui, note, sans(12.5, 440), t.text2, right - x));
    if out {
        icons::paint(p, icon(icons::EXTERNAL_LINK), pos2(r.right() - 16.0 - 7.0 + h, r.center().y - h), 14.0, widgets::lerp_color(t.muted, t.text, h));
        if resp.clicked() {
            ui.ctx().open_url(egui::OpenUrl::new_tab(url));
        }
    }
    resp.clicked()
}

/// "v0.1.0 · 1a2b3c4d5e (2026-12-21) · debug".
fn version() -> String {
    let mut v = format!("v{}", env!("CARGO_PKG_VERSION"));
    let (commit, date) = (env!("PLOCEUS_COMMIT"), env!("PLOCEUS_COMMIT_DATE"));
    if !commit.is_empty() {
        v += &format!(" · {commit}");
        if !date.is_empty() {
            v += &format!(" ({date})");
        }
    }
    if cfg!(debug_assertions) {
        v += " · debug build";
    }
    v
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_background_has_each_themes_colours() {
        use crate::theme::Theme;
        let (light, dark) = (super::background(&Theme::light()), super::background(&Theme::dark()));
        for d in [&light, &dark] {
            assert!(!d.contains("var(") && !d.contains("@media"));
            resvg::usvg::Tree::from_str(d, &Default::default(), &Default::default()).unwrap();
        }
        // On the tiles' own surface.
        assert!(light.contains(r##"fill="#ffffff""##) && dark.contains(r##"fill="#262626""##));
        assert_ne!(light, dark);
    }
}
