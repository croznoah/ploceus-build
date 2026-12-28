//! Settings (a window of pages, `pages.rs`): General (how the app looks and
//! behaves, `prefs.rs`), Agents (which AI does the work, `providers.rs`) and About. Everything
//! takes effect, and is kept, as it is changed.

use egui::{Align2, Color32, Context, Rect, Stroke, StrokeKind, Ui, pos2, vec2};

use crate::alerts::Chime;
use crate::app::{App, ThemeMode};
use crate::chat::storage::{self, Amount, Usage};
use crate::icons::{self, icon};
use crate::pages::{self, Control, Page, Row, index};
use crate::prefs::{self, ChatPosition, KeepAwake};
use crate::theme::{Theme, mix, mono, sans};
use crate::widgets::{self, SegOpt, card, cr, galley, galley_ls, put};

const REPOSITORY: &str = "https://github.com/croznoah/ploceus-build";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tab {
    General,
    Agents,
    About,
}

const TABS: [pages::Tab<Tab>; 3] = [(Tab::General, "General", icons::SETTINGS), (Tab::Agents, "Agents", icons::BOT), (Tab::About, "About", icons::INFO)];

pub struct SettingsState {
    window: pages::Window<Tab>,
    /// When the version was copied, for the tick that says so.
    copied: f64,
    /// Reset was pressed, and it is asked whether to.
    reset: bool,
    chats: Chats,
}

/// What the chats take, as far as it is known.
struct Chats {
    /// The folders they are in, and what each takes.
    folders: Vec<std::path::PathBuf>,
    usage: Vec<Usage>,
    coming: Option<std::sync::mpsc::Receiver<Vec<Usage>>>,
    /// Delete all was pressed, and it is asked whether to.
    asked: bool,
}

impl Default for SettingsState {
    fn default() -> Self {
        Self::at(Tab::General)
    }
}

impl SettingsState {
    pub fn at(tab: Tab) -> Self {
        Self { window: pages::Window::at(tab), copied: f64::NEG_INFINITY, reset: false, chats: Chats { folders: vec![], usage: vec![], coming: None, asked: false } }
    }

    /// By a page's name in lower case (General for any other), for screenshots.
    pub fn named(name: &str) -> Self {
        Self { window: pages::Window::named(&TABS, name), ..Default::default() }
    }

    pub fn close(&mut self, ctx: &Context) {
        self.window.close(ctx);
    }
}

pub fn show(app: &mut App, ctx: &Context) {
    let Some(mut st) = app.settings.take() else { return };
    if st.window.is_new() {
        // (A CLI may have been installed or signed in to since.)
        app.editor.chat.providers.refresh(None);
        let folders = storage::folders(&app.known_designs());
        st.chats.folders = folders.clone();
        let (tx, rx) = std::sync::mpsc::channel();
        st.chats.coming = Some(rx);
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(storage::measure(&folders));
            ctx.request_repaint();
        });
    }
    let SettingsState { window, copied, reset, chats } = &mut st;
    let open = pages::show(ctx, window, "Settings", &TABS, |ui, tab, page| match tab {
        Tab::General => general(app, ui, page, reset),
        Tab::Agents => {
            agents(app, ui, page);
            chat_storage(app, ui, page, chats);
        }
        Tab::About => about(app, ui, page, copied),
    });
    if open {
        app.settings = Some(st);
    }
}

// ------------------------------------------------------------------ General

fn general(app: &mut App, ui: &mut Ui, page: &mut Page, reset: &mut bool) {
    const THEMES: [ThemeMode; 3] = [ThemeMode::Light, ThemeMode::Dark, ThemeMode::System];
    const PLACES: [ChatPosition; 3] = [ChatPosition::Floating, ChatPosition::Left, ChatPosition::Right];
    const AWAKE: [KeepAwake; 3] = [KeepAwake::Off, KeepAwake::Working, KeepAwake::Always];
    let mut p = prefs::get();
    let (mut theme, mut place, mut awake) = (index(&THEMES, app.target_mode()), index(&PLACES, p.chat), index(&AWAKE, p.keep_awake));

    page.section(ui, "Appearance");
    let cmd = crate::chrome::CMD;
    let sizes = prefs::SCALES.map(|s| format!("{s}%"));
    let keys = format!("Or press {cmd} with + or −, and with 0 for 100%.");
    let was = prefs::nearest_scale(p.scale);
    let mut size = was;
    page.rows(ui, vec![
        Row {
            icon: None,
            title: "Theme",
            note: "",
            control: Control::Pick(&[SegOpt::both(icons::SUN, "Light"), SegOpt::both(icons::MOON, "Dark"), SegOpt::both(icons::MONITOR, "System")], &mut theme),
        },
        Row { icon: None, title: "Scale", note: &keys, control: Control::Menu(&sizes, &mut size) },
    ]);
    if size != was {
        p.scale = prefs::SCALES[size];
    }

    page.section(ui, "Chat");
    page.rows(ui, vec![
        Row {
            icon: None,
            title: "Chat position",
            note: if p.chat == ChatPosition::Floating { "Drag it by its header, and by its edges to size it." } else { "" },
            control: Control::Pick(&["Floating", "Left", "Right"].map(SegOpt::label), &mut place),
        },
    ]);

    page.section(ui, "Notifications");
    let mut listen = false;
    page.rows(ui, vec![
        Row { icon: None, title: "Notify me when the agent finishes or needs me", note: "When you’re not looking at its chat.", control: Control::Switch(&mut p.notify, None) },
        Row { icon: None, title: "Play sounds", note: "Chime when the agent finishes or needs you.", control: Control::Switch(&mut p.sounds, Some(("Preview", &mut listen))) },
    ]);
    if listen {
        crate::alerts::play(Chime::Done);
    }

    page.section(ui, "Power");
    page.rows(ui, vec![Row {
        icon: None,
        title: "Keep awake",
        note: "Your computer stays on while agents work, or the whole time Ploceus is open. The screen still turns off, and closing the lid still puts it to sleep.",
        control: Control::Pick(&["Off", "While agents work", "Always"].map(SegOpt::label), &mut awake),
    }]);

    page.section(ui, "Files");
    let (mut designs, mut config) = (false, false);
    let designs_dir = crate::agent::new_design_folder().parent().map(|d| d.to_path_buf()).unwrap_or_default();
    let config_dir = crate::app::config_dir().unwrap_or_default();
    page.rows(ui, vec![
        Row { icon: None, title: "New designs", note: &crate::home::short_path(&designs_dir), control: Control::Button("Open folder", &mut designs) },
        Row { icon: None, title: "Ploceus’s settings", note: &crate::home::short_path(&config_dir), control: Control::Button("Open folder", &mut config) },
    ]);
    for (open, dir) in [(designs, designs_dir), (config, config_dir)] {
        if open {
            let _ = std::fs::create_dir_all(&dir);
            crate::history::open_external(&dir.display().to_string());
        }
    }

    page.section(ui, "Reset");
    let mut sure = false;
    page.rows(ui, vec![Row {
        icon: None,
        title: "Reset Ploceus",
        note: "Deletes your settings, the recent designs list, custom endpoints, saved simulation results, and the research browser with its sign-ins. Ploceus then restarts as new. Your design files and their chats stay.",
        control: Control::Sure(["Reset", "Delete and restart"], reset, &mut sure),
    }]);
    if sure {
        match crate::reset::begin() {
            Ok(()) => ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close),
            Err(e) => app.notify(e),
        }
        *reset = false;
    }

    (p.chat, p.keep_awake) = (PLACES[place], AWAKE[awake]);
    prefs::set(|kept| *kept = prefs::Prefs { theme: kept.theme, chat_width: kept.chat_width, chat_float: kept.chat_float, ..p });
    app.set_theme(ui.ctx(), THEMES[theme]);
}

// ------------------------------------------------------------------ Agents

fn agents(app: &mut App, ui: &mut Ui, page: &mut Page) {
    let t = page.t;
    page.section(ui, "Who does the work");
    let r = page.card(ui, crate::providers::height(&app.editor.chat.providers) + 12.0);
    crate::providers::rows(ui, r.shrink2(vec2(18.0, 6.0)), &mut app.editor.chat.providers, &t);
    page.caption(ui, None, t.text2, "Each runs the program installed on this computer, on its own sign-in and your own plan. Pick between them, and their models, under the chat box.");

    page.section(ui, "Tools");
    use crate::browser_setup::{self as browser, Status};
    const FOR: &str = "Agents look things up on the web with it.";
    let mb = |b: u64| (b as f64 / 1e6).round() as u64;
    let size = browser::download_mb().map(|mb| format!(" It is a {mb} MB download.")).unwrap_or_default();
    let (mut put_in, mut take_out) = (false, false);
    let (note, control);
    let progress;
    match browser::status() {
        _ if !browser::included() => (note, control) = (browser::NOT_INCLUDED.to_string(), Control::Text("")),
        Status::Installing { done, total, .. } => {
            progress = if total > 0 { format!("{} of {} MB", mb(done), mb(total)) } else { String::new() };
            (note, control) = ("Installing".to_string(), Control::Text(&progress));
        }
        Status::Ready if browser::removable() => {
            (note, control) = (format!("{FOR} It takes {} MB. Removing it keeps your sign-ins.", browser::installed_mb()), Control::Danger("Remove", &mut take_out));
        }
        Status::Ready => (note, control) = (FOR.to_string(), Control::Text("Installed")),
        Status::Failed(e) => (note, control) = (e, Control::Button("Try again", &mut put_in)),
        Status::Missing => (note, control) = (format!("{FOR}{size}"), Control::Button("Install", &mut put_in)),
    }
    page.rows(ui, vec![Row { icon: Some(icon(icons::COMPASS)), title: "Research browser", note: &note, control }]);
    if put_in {
        browser::install();
    }
    if take_out {
        browser::remove();
    }
}

/// What the chats take, when old ones go, and deleting them all.
fn chat_storage(app: &mut App, ui: &mut Ui, page: &mut Page, st: &mut Chats) {
    let t = page.t;
    if let Some(usage) = st.coming.as_ref().and_then(|rx| rx.try_recv().ok()) {
        (st.usage, st.coming, st.asked) = (usage, None, false);
    }
    let sum = |of: fn(&Usage) -> Amount| st.usage.iter().map(of).fold(Amount::default(), |a, b| a + b);
    let (chats, seen, sent) = (sum(|u| u.chats), sum(|u| u.pictures), sum(|u| u.files));
    let kinds = [("Messages", chats.bytes, 0x5377d1), ("Images", seen.bytes, 0xf0a030), ("Files", sent.bytes, 0x35a58b)];
    let all: u64 = kinds.iter().map(|k| k.1).sum();
    let some = |n: usize| format!("{n} chat{}", if n == 1 { "" } else { "s" });

    page.section(ui, "Chats");
    if all > 0 {
        let r = page.card(ui, 124.0);
        page.y -= 12.0;
        let (p, inner) = (ui.painter().clone(), r.shrink2(vec2(18.0, 16.0)));
        put(&p, inner.left_top() + vec2(0.0, 10.0), Align2::LEFT_CENTER, galley(ui, storage::bytes(all), sans(14.0, 580), t.text));
        put(&p, inner.left_top() + vec2(0.0, 31.0), Align2::LEFT_CENTER, galley(ui, some(chats.count), sans(12.5, 440), t.text2));
        // (Each is at least wide enough to be seen.)
        const GAP: f32 = 2.0;
        const LEAST: f32 = 6.0;
        let shown: Vec<_> = kinds.iter().filter(|k| k.1 > 0).collect();
        let room = inner.width() - GAP * (shown.len() - 1) as f32 - LEAST * shown.len() as f32;
        let (mut x, mut lx) = (inner.left(), inner.left());
        for (n, (name, bytes, color)) in shown.iter().enumerate() {
            let w = LEAST + room * (*bytes as f64 / all as f64) as f32;
            let end = |yes: bool| if yes { 5 } else { 1 };
            let (l, rr) = (end(n == 0), end(n + 1 == shown.len()));
            p.rect_filled(Rect::from_min_size(pos2(x, inner.top() + 50.0), vec2(w, 10.0)), egui::CornerRadius { nw: l, sw: l, ne: rr, se: rr }, crate::theme::hex(*color));
            x += w + GAP;
            let y = inner.bottom() - 8.0;
            p.circle_filled(pos2(lx + 4.0, y), 4.0, crate::theme::hex(*color));
            let (g, size) = (galley(ui, *name, sans(12.5, 520), t.text), galley(ui, storage::bytes(*bytes), sans(12.5, 440), t.text2));
            let (gw, sw) = (g.size().x, size.size().x);
            put(&p, pos2(lx + 14.0, y), Align2::LEFT_CENTER, g);
            put(&p, pos2(lx + 14.0 + gw + 6.0, y), Align2::LEFT_CENTER, size);
            lx += 14.0 + gw + 6.0 + sw + 22.0;
        }
    }

    // (Not those of a design an agent works in.)
    let busy = app.busy_folder();
    let every: usize = st.usage.iter().filter(|u| Some(&u.folder) != busy.as_ref()).map(|u| u.chats.count).sum();
    let days = prefs::CHAT_DAYS.map(|d| if d == 0 { "Never".to_string() } else { format!("{d} days") });
    let was = prefs::CHAT_DAYS.iter().position(|d| *d == prefs::get().chat_days).unwrap_or(3);
    let (mut age, mut sure) = (was, false);
    // (They go as the app opens: there is time to think better of a choice.)
    let old = storage::too_old().map_or(0, |before| st.usage.iter().flat_map(|u| &u.used).filter(|u| storage::goes(Some(**u), Some(before))).count());
    let note = if old > 0 { format!("{} will go the next time Ploceus opens.", some(old)) } else { "Their images and files go with them.".into() };
    let yes = format!("Delete {}", some(every));
    let mut rows = vec![Row { icon: None, title: "Delete chats older than", note: &note, control: Control::Menu(&days, &mut age) }];
    if all > 0 && (every > 0 || busy.is_none()) {
        let note = if busy.is_some() { "Those of the design an agent is working in stay." } else { "Your designs stay." };
        rows.push(Row { icon: None, title: "Delete all chats", note, control: Control::Sure(["Delete all", &yes], &mut st.asked, &mut sure) });
    }
    page.rows(ui, rows);
    page.y -= 24.0;
    if age != was {
        prefs::set(|p| p.chat_days = prefs::CHAT_DAYS[age]);
    }
    if sure {
        st.coming = Some(app.delete_chats(st.folders.clone(), ui.ctx()));
        st.asked = false;
    }
}

// ------------------------------------------------------------------ About

fn about(app: &mut App, ui: &mut Ui, page: &mut Page, copied_at: &mut f64) {
    let t = page.t;
    let now = widgets::now(ui);
    let p = ui.painter().clone();
    // The mark on its drafting sheet, whose own shape sets how tall this is.
    let hero = Rect::from_min_size(pos2(page.x, page.y), vec2(page.w, (page.w * 420.0 / 920.0).round()));
    card(&p, hero, 16.0, t.surface, None, &t.shadow_sm());
    BACKGROUND.with(|b| crate::icons::paint_svg(&p, if t.dark { "about-dark" } else { "about-light" }, if t.dark { &b.1 } else { &b.0 }, hero, Color32::WHITE));
    let c = pos2(hero.center().x, hero.top() + 94.0);
    // It lands with a small spring as the page comes up.
    let k = widgets::play(ui.ctx(), page.born, 0.05, 0.5, widgets::spring);
    icons::logo(&p, Rect::from_center_size(c + vec2(0.0, 14.0 * (1.0 - k)), egui::Vec2::splat(104.0)), t.dark);
    put(&p, pos2(c.x, hero.top() + 181.0), Align2::CENTER_CENTER, galley_ls(ui, "Ploceus", sans(28.0, 700), t.text, -0.03));
    put(&p, pos2(c.x, hero.top() + 209.0), Align2::CENTER_CENTER, galley(ui, "CAD made to be written, by people and by AI", sans(13.0, 480), t.text2));
    // The version, copied with a click (for a report).
    let v = version();
    let copied = now - *copied_at < 1.6;
    let g = galley(ui, if copied { "Copied" } else { v.as_str() }, mono(11.5, 500), t.text2);
    let chip = Rect::from_center_size(pos2(c.x, hero.top() + 241.0), vec2(g.size().x + 24.0 + 18.0, 26.0));
    let resp = widgets::click_area(ui, chip, "about-version").on_hover_text("Copy the version");
    let h = widgets::hover(ui, &resp);
    p.rect(chip, cr(13.0), widgets::lerp_color(t.surface, t.bg2, h), Stroke::new(1.0, t.line2), StrokeKind::Inside);
    put(&p, pos2(chip.left() + 12.0, chip.center().y), Align2::LEFT_CENTER, g);
    icons::paint(&p, icon(if copied { icons::CHECK } else { icons::COPY }), pos2(chip.right() - 12.0 - 5.0, chip.center().y), 12.0, if copied { t.ok } else { t.muted });
    widgets::ring(&p, &resp, chip, 13.0, t.accent);
    if resp.clicked() {
        ui.ctx().copy_text(format!("Ploceus {v} ({} {})", std::env::consts::OS, std::env::consts::ARCH));
        *copied_at = now;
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
        page.close = true;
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
        let [light, dark] = [Theme::light(), Theme::dark()].map(|t| {
            let d = super::background(&t);
            assert!(!d.contains("var(") && !d.contains("@media"));
            resvg::usvg::Tree::from_str(&d, &Default::default(), &Default::default()).unwrap();
            // On the tiles' own surface.
            let c = t.surface;
            assert!(d.contains(&format!("fill=\"#{:02x}{:02x}{:02x}\"", c.r(), c.g(), c.b())));
            d
        });
        assert_ne!(light, dark);
    }
}
