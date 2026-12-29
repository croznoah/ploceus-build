//! Top-level state and routing: Drive (home) or the editor for the active
//! design tab, plus app-wide overlays (menus, settings, toast).

mod film;

use egui::{Align2, Color32, Context, Id, Rect, Sense, TextureHandle, pos2, vec2};

use crate::data::{self, Project};
use crate::theme::{Theme, sans};
use crate::widgets::{self, MenuItem, MenuOutcome, MenuState, theme};
use crate::prefs::KeepAwake;
use crate::{chrome, editor, home, settings};

#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemeMode {
    Light,
    Dark,
    System,
}

impl ThemeMode {
    fn dark(self, ctx: &Context) -> bool {
        match self {
            ThemeMode::Light => false,
            ThemeMode::Dark => true,
            ThemeMode::System => crate::system_theme::dark(ctx),
        }
    }
}

/// What a menu's items do once picked.
#[derive(Clone, Debug)]
pub enum MenuFor {
    /// A menu a panel opened: the pick lands in `App::picked` under this key.
    Custom(String),
}


pub struct Toast {
    pub text: String,
    pub at: f64,
    /// When it goes away (4.2s after it shows; hovering holds it).
    pub until: f64,
    /// An exported file, and the design it is of: a button goes to it.
    pub file: Option<(u32, String)>,
}

/// A change that the old app ran inside a view transition
/// (`document.startViewTransition`): opening a design from Drive, going back
/// home, and switching theme.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Nav {
    Open(u32),
    Home,
    CloseTab(u32),
    Theme(ThemeMode),
}

/// Where the `design-hero` element sits: the Drive card's thumbnail (or list
/// mini) and the editor's stage card share it, so it flies between them.
#[derive(Clone, Copy, Debug)]
pub struct HeroOld {
    pub rect: Rect,
    /// What shows where the element was once it is lifted out of the old page.
    pub cover: Color32,
    pub radius: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum HeroTarget {
    Stage,
    Card(u32),
}

struct VtPending {
    nav: Nav,
    image: std::sync::Arc<std::sync::Mutex<Option<std::sync::Arc<egui::ColorImage>>>>,
    hero_old: Option<HeroOld>,
    hero: Option<HeroTarget>,
    frames: u32,
}

/// A running view transition: the old page as a picture over the live new one.
pub struct Vt {
    tex: TextureHandle,
    start: f64,
    /// The old picture only fades (a theme switch), and neither page moves or changes size.
    still: bool,
    hero_old: Option<HeroOld>,
    hero: Option<HeroTarget>,
    /// The new hero's rect, as the new page laid it out this frame.
    hero_new: Option<Rect>,
}

/// Root: `vt-out`/`vt-in` 0.34s `--ease`; the hero group 0.46s `--ease`.
const VT_ROOT: f32 = 0.34;
const VT_HERO: f32 = 0.46;
fn vt_layer(name: &str) -> egui::LayerId {
    egui::LayerId::new(egui::Order::Tooltip, Id::NULL.with(("vt", name)))
}

pub struct App {
    pub mode: ThemeMode,
    pub projects: Vec<Project>,
    pub tabs: Vec<u32>,
    pub active: Option<u32>,
    pub home: home::HomeState,
    pub menu: Option<(MenuState, MenuFor)>,
    pub settings: Option<settings::SettingsState>,
    awake: crate::awake::Awake,
    pub tutorial: Option<crate::tutorial::TutorialState>,
    pub rename: Option<crate::rename::RenameState>,
    /// Files from other programs on their way in: open over the page.
    pub import: Option<Box<crate::import::Import>>,
    /// A part looked at closely, or what an export writes: open over the page.
    pub assemble: Option<crate::assemble::dialog::Dialog>,
    /// The page behind an open modal, blurred (`::backdrop { backdrop-filter: blur(6px) }`).
    page_blur: crate::backdrop::PageBlur,
    pub toast: Option<Toast>,
    pub renderer: Option<crate::viewer::Renderer>,
    /// The wgpu state, for panels that draw 3D.
    pub rs: Option<egui_wgpu::RenderState>,
    pub editor: editor::EditorState,
    /// The last pick from a `MenuFor::Custom` menu: (key, item index).
    pub picked: Option<(String, usize)>,
    thumb_targets: Vec<(data::ModelKind, crate::viewer::Target)>,
    /// Designs opened from `.weave` files, by project id.
    pub docs: std::collections::HashMap<u32, crate::real::Doc>,
    /// New designs whose file the agent is still writing: what there is of them.
    pub drafts: std::collections::HashMap<u32, crate::draft::Draft>,
    /// Tabs, or the window, that wait to close: is what is not saved to be?
    pub closing: Option<crate::saving::Closing>,
    pub leaving: crate::saving::Leaving,
    /// Designs that were saved nowhere and go once their tab is closed.
    pub gone: Vec<u32>,
    /// The design that was saved last, and when.
    pub saved_at: Option<(u32, std::time::Instant)>,
    /// What of a design is not saved, as it was last looked at.
    pub changed: crate::changes::Found,
    shot: Option<Shot>,
    /// `PLOCEUS_FILM`: a demo video being filmed.
    film: Option<film::Film>,
    frame: u64,
    vt_pending: Option<VtPending>,
    pub vt: Option<Vt>,
    /// The page shown last frame (None: Drive), to replay mount animations.
    shown: Option<Option<u32>>,
    /// `PLOCEUS_ACT=a,b`: actions run once the screenshot window has settled.
    acts: Vec<String>,
    started: f64,
    /// `PLOCEUS_INPUT`: scripted pointer events, see `raw_input_hook`.
    input: Vec<(f64, egui::Event)>,
    pointer: egui::Pos2,
    /// The scale the window's smallest size was last set for.
    sized_for: f32,
    /// Trackpad scrolls keep gliding after the fingers lift.
    momentum: crate::momentum::Momentum,
}

/// `PLOCEUS_SHOT=out.png PLOCEUS_SCENE=drive` renders a scene, saves a screenshot and quits.
struct Shot {
    path: String,
    /// How many of the pictures were asked for.
    requested: usize,
    /// When a build was last running.
    built: f64,
    done: std::sync::Arc<std::sync::atomic::AtomicUsize>,
}

impl App {
    /// With nothing open.
    pub(crate) fn bare() -> Self {
        Self {
            mode: crate::prefs::get().theme,
            // Designs come from `.weave` files only (Home's Open/New design, the recent list, the command line).
            projects: vec![],
            tabs: vec![],
            active: None,
            home: Default::default(),
            menu: None,
            settings: None,
            awake: Default::default(),
            tutorial: None,
            rename: None,
            import: None,
            assemble: None,
            page_blur: Default::default(),
            toast: None,
            renderer: None,
            rs: None,
            editor: Default::default(),
            picked: None,
            thumb_targets: vec![],
            docs: Default::default(),
            drafts: Default::default(),
            closing: None,
            leaving: Default::default(),
            gone: vec![],
            saved_at: None,
            changed: Default::default(),
            shot: None,
            frame: 0,
            vt_pending: None,
            vt: None,
            shown: None,
            film: None,
            acts: vec![],
            started: 0.0,
            input: vec![],
            pointer: egui::Pos2::ZERO,
            sized_for: 0.0,
            momentum: Default::default(),
        }
    }

    pub fn new(cc: &eframe::CreationContext) -> Self {
        let ctx = &cc.egui_ctx;
        crate::theme::install_fonts(ctx);
        style(ctx);
        ctx.set_zoom_factor(scale());
        // (The keys for it change the setting: see `keep_scale`.)
        ctx.options_mut(|o| o.zoom_with_keyboard = false);
        // The research browser: see whether it is installed. It is fetched, and started,
        // only when an agent or the Browser tab needs it.
        crate::browser_setup::start(ctx);
        crate::browser_engine::engine().set_context(ctx);
        let mut app = Self {
            shot: std::env::var("PLOCEUS_SHOT").ok().map(|path| Shot { path, requested: 0, built: 0.0, done: Default::default() }),
            acts: std::env::var("PLOCEUS_ACT").map(|a| a.split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect()).unwrap_or_default(),
            film: film::Film::asked(),
            started: ctx.input(|i| i.time),
            input: parse_input(),
            ..Self::bare()
        };
        if let Ok(t) = std::env::var("PLOCEUS_THEME") {
            app.mode = match t.as_str() {
                "dark" => ThemeMode::Dark,
                "system" => ThemeMode::System,
                _ => ThemeMode::Light,
            };
        }
        crate::system_theme::watch(ctx, app.mode == ThemeMode::System);
        // `ploceus-build design.weave` opens the file; a folder adds its
        // designs to Drive. `PLOCEUS_OPEN` does the same (comma separated).
        let mut paths: Vec<std::path::PathBuf> = std::env::args_os().skip(1).filter(|a| a != crate::reset::FRESH).map(Into::into).collect();
        if let Some(left) = crate::reset::left() {
            app.notify(left.into());
        }
        if let Ok(v) = std::env::var("PLOCEUS_OPEN") {
            paths.extend(v.split(',').filter(|s| !s.trim().is_empty()).map(|s| std::path::PathBuf::from(s.trim())));
        }
        for path in paths {
            if path.is_dir() {
                for f in home::designs_in(&path).iter().rev() {
                    let _ = app.open_file(f, false);
                }
            } else if path.is_file() && ploceus_eval::import::is_cad(&path.to_string_lossy()) {
                crate::import::open(&mut app, ctx, vec![path]);
            } else if let Err(e) = app.open_file(&path, true) {
                eprintln!("ploceus-build: {e}");
                app.notify(e);
            }
        }
        // Chats that have grown old go, whether their design is opened or not.
        if std::env::var_os("PLOCEUS_SCENE").is_none() && app.shot.is_none() {
            // New designs that were not saved when Ploceus broke off are there again.
            for path in crate::saving::left() {
                if let Err(e) = app.open_file(&path, true) {
                    app.notify(e);
                }
            }
            let (designs, before) = (app.known_designs(), crate::chat::storage::too_old());
            std::thread::spawn(move || crate::chat::storage::folders(&designs).iter().for_each(|f| crate::chat::storage::tidy(f, before)));
        }
        // Scenes run on the designs opened above (the first is design 1).
        if let Ok(scene) = std::env::var("PLOCEUS_SCENE") {
            app.scene(ctx, &scene);
        }
        // The tour shows on first launch (`localStorage.tutorialSeen`), never in
        // screenshot runs; `PLOCEUS_TOUR=1` forces it.
        let forced = std::env::var("PLOCEUS_TOUR").is_ok_and(|v| v == "1");
        if forced || (app.shot.is_none() && app.tutorial.is_none() && !tutorial_seen()) {
            app.tutorial = Some(Default::default());
        }
        app
    }

    /// What the tour shows its designs in: an app of its own, that keeps nothing.
    pub(crate) fn for_tour() -> Self {
        let mut app = Self::bare();
        app.editor.chat = crate::chat::ChatState::for_replay();
        app.editor.tour = true;
        app.editor.hidden = ["browser".to_string()].into();
        app
    }

    /// The tour's app takes design `id` from a file, or as one that has none yet.
    pub(crate) fn tour_design(&mut self, id: u32, file: Option<std::path::PathBuf>) {
        match file {
            // (A new one's first file.)
            Some(path) if self.projects.iter().any(|p| p.id == id) => {
                let Ok(doc) = crate::real::Doc::open(id, path.clone()) else { return };
                self.docs.insert(id, doc);
                self.projects.iter_mut().filter(|p| p.id == id).for_each(|p| p.file = Some(path.clone()));
            }
            Some(path) => _ = self.add_file(id, path),
            None => self.projects.push(Project { id, title: "New design".into(), theme: crate::theme::design_theme(std::path::Path::new("design.weave")), model: data::ModelKind::Empty, file: None }),
        }
        // (There is no agent and no button to run its checks: they are small, and part of the show.)
        if let Some(d) = self.docs.get_mut(&id) {
            d.solves = true;
        }
    }

    /// The tour's app, before it is drawn with what this one draws with.
    pub(crate) fn tour_begin(&mut self, ctx: &Context, app: &mut App) {
        self.mode = app.mode;
        self.rs = app.rs.clone();
        self.renderer = app.renderer.take();
        self.pictures(ctx);
        self.poll_docs(ctx);
        self.editor.chat.poll(ctx);
    }

    /// And after: its menus and dialogs over it, what it has to say, and the renderer back.
    pub(crate) fn tour_end(&mut self, ctx: &Context, app: &mut App) {
        self.menus(ctx);
        if self.assemble.is_some() {
            crate::assemble::dialog::show(self, ctx);
        }
        self.settings = None;
        if let Some(toast) = self.toast.take() {
            app.toast = Some(toast);
        }
        app.renderer = self.renderer.take();
    }

    /// The tour is over: none of its designs are needed again.
    pub(crate) fn tour_clear(&mut self, app: &mut App) {
        self.renderer = app.renderer.take();
        for p in std::mem::take(&mut self.projects) {
            self.forget_model(p.model);
        }
        app.renderer = self.renderer.take();
    }

    /// Put the UI in a named state (for screenshots and tests).
    fn scene(&mut self, _ctx: &Context, scene: &str) {
        match scene {
            s if s.starts_with("settings") => self.settings = Some(settings::SettingsState::named(s.trim_start_matches("settings").trim_start_matches('-'))),
            s if s.starts_with("tutorial") => self.tutorial = crate::tutorial::TutorialState::for_scene(s),
            s if s.starts_with("rename") => {
                if let Some(p) = self.projects.first() {
                    self.rename = crate::rename::RenameState::for_scene(s, p.id, &p.title.clone());
                }
            }
            s if s.starts_with("editor") || s.starts_with("panel") || s.starts_with("model") || s.starts_with("menu") => {
                // editor[-gearbox][-<side>] / panel-<tab> / model-<mode> / menu-<name>
                // Designs 1, 2 and 3 are the first three opened (PLOCEUS_OPEN); missing ones stay closed.
                let gear = s.contains("gearbox");
                let ids: &[u32] = if s.contains("enclosure") { &[1, 2, 3] } else if gear { &[1, 2] } else { &[1] };
                for &id in ids {
                    if self.projects.iter().any(|p| p.id == id) {
                        self.open_design(id);
                    }
                }
                let e = &mut self.editor;
                if s.ends_with("history") || s.contains("-history-") {
                    e.tab = "history";
                }
                // editor-gearbox-history-preview[-compare]: a version previewed, or compared with the current one.
                if s.contains("history-preview") {
                    e.tab = "history";
                    let i = std::env::var("PLOCEUS_PREVIEW_INDEX").ok().and_then(|v| v.parse().ok()).unwrap_or(if gear { 4 } else { 1 });
                    crate::history::preview(self, i, s.ends_with("compare"));
                }
                // editor-history-origin: the origin's address form, half typed.
                let e = &mut self.editor;
                if s.ends_with("history-origin") {
                    e.tab = "history";
                    crate::history::edit_origin(self, "git@example.com:you/design");
                }
                let e = &mut self.editor;
                if s.ends_with("nochat") {
                    e.side_open = false;
                }
                if let Some(tab) = s.strip_prefix("panel-") {
                    e.go(tab);
                    if tab == "browser" {
                        e.hidden.remove("browser");
                    }
                }
                match s {
                    "model-section" => e.model.kit.press = Some(crate::model_view::Aid::Section),
                    "model-explode" => e.model.kit.press = Some(crate::model_view::Aid::Explode),
                    "editor-threads" => e.chat.list = true,
                    _ => {}
                }
                e.scene = Some(s.to_string());
            }
            _ => {}
        }
    }

    pub fn theme(&self, ctx: &Context) -> Theme {
        if self.mode.dark(ctx) { Theme::dark() } else { Theme::light() }
    }

    fn menu_pick(&mut self, _ctx: &Context, target: MenuFor, i: usize) {
        match target {
            MenuFor::Custom(key) => self.picked = Some((key, i)),
        }
    }

    fn menus(&mut self, ctx: &Context) {
        if let Some((m, target)) = self.menu.clone() {
            match widgets::show_menu(ctx, &m) {
                MenuOutcome::Open => {}
                MenuOutcome::Closed => self.menu = None,
                MenuOutcome::Picked(i) => {
                    self.menu = None;
                    self.menu_pick(ctx, target, i);
                }
            }
        }
    }

    fn save_chats(&mut self, now: f64) {
        for (id, chats) in self.editor.chat.saves(now) {
            if let Some(file) = self.projects.iter().find(|p| p.id == id).and_then(|p| p.file.as_ref()) {
                save_chats(file, &chats);
            }
        }
    }

    /// The designs whose chats there are to know of: those open and those opened recently.
    pub fn known_designs(&self) -> Vec<std::path::PathBuf> {
        self.projects.iter().filter_map(|p| p.file.clone()).chain(home::load()).collect()
    }

    /// Delete the chats of these folders, but for a folder an agent works in, and measure what is left.
    pub fn delete_chats(&mut self, all: Vec<std::path::PathBuf>, ctx: &Context) -> std::sync::mpsc::Receiver<Vec<crate::chat::storage::Usage>> {
        use crate::chat::storage;
        let busy = self.busy_folder();
        let folders: Vec<_> = all.iter().filter(|f| Some(*f) != busy.as_ref()).cloned().collect();
        let open: Vec<_> = self.projects.iter().filter_map(|p| Some((p.id, p.file.clone()?))).collect();
        for (id, file) in &open {
            if file.parent().is_some_and(|f| folders.iter().any(|g| g == f)) {
                self.editor.chat.forget(*id, None);
            }
        }
        self.save_chats(ctx.input(|i| i.time));
        let (tx, rx) = std::sync::mpsc::channel();
        let (open, ctx) = (open.into_iter().map(|o| o.1).collect::<Vec<_>>(), ctx.clone());
        std::thread::spawn(move || {
            folders.iter().for_each(|f| storage::delete(f, &open));
            let _ = tx.send(storage::measure(&all));
            ctx.request_repaint();
        });
        rx
    }

    /// The folder an agent works in now.
    pub fn busy_folder(&self) -> Option<std::path::PathBuf> {
        let p = self.projects.iter().find(|p| self.editor.chat.working_on(p.id))?;
        p.file.as_ref()?.parent().map(std::path::Path::to_path_buf)
    }

    pub fn open_design(&mut self, id: u32) {
        if !self.tabs.contains(&id) {
            self.tabs.push(id);
        }
        self.active = Some(id);
    }

    /// Add a `.weave` file as a design (its first build starts at once) and,
    /// with `show`, open it in the editor. A file already open is reused.
    pub fn open_file(&mut self, path: &std::path::Path, show: bool) -> Result<u32, String> {
        let path = std::fs::canonicalize(path).map_err(|e| format!("Can't open {}: {e}", path.display()))?;
        if show {
            home::remember(self, &path);
        }
        if let Some(p) = self.projects.iter().find(|p| p.file.as_deref() == Some(path.as_path())) {
            let id = p.id;
            if show {
                self.open_design(id);
            }
            return Ok(id);
        }
        let id = self.projects.iter().map(|p| p.id).max().unwrap_or(0) + 1;
        self.add_file(id, path)?;
        if let Some(v) = std::fs::read_to_string(chats_path(self.docs[&id].path.as_path())).ok().and_then(|t| serde_json::from_str(&t).ok()) {
            let folder = self.docs[&id].path.parent().map(std::path::Path::to_path_buf).unwrap_or_default();
            let kept = folder.clone();
            std::thread::spawn(move || crate::chat::storage::tidy(&kept, None));
            self.editor.chat.load(id, &v, || crate::vcs::log(&folder, 1000).unwrap_or_default().into_iter().filter_map(|c| c.chat).collect());
            if let before @ Some(_) = crate::chat::storage::too_old() {
                self.editor.chat.forget(id, before);
            }
        }
        if show {
            self.open_design(id);
        }
        Ok(id)
    }

    /// Take the file at `path` as design `id`.
    fn add_file(&mut self, id: u32, path: std::path::PathBuf) -> Result<(), String> {
        let mut doc = crate::real::Doc::open(id, path.clone()).map_err(|e| format!("Can't read {}: {e}", path.display()))?;
        if crate::saving::nowhere(&path) {
            doc.begin(crate::saving::began(&doc.text));
        }
        let title = home::file_title(&path);
        self.projects.insert(0, Project {
            id,
            title,
            theme: crate::theme::design_theme(&path),
            model: doc.kind(),
            file: Some(path),
        });
        self.docs.insert(id, doc);
        Ok(())
    }

    /// The agent built or wrote `path` for design `id`: refresh it at once, and a
    /// design with no file yet (a new one) takes it as its file.
    fn agent_file(&mut self, id: u32, path: &std::path::Path) {
        let Ok(path) = std::fs::canonicalize(path) else { return };
        if let Some(d) = self.docs.values_mut().find(|d| d.path == path) {
            d.touch();
            return;
        }
        let Some(p) = self.projects.iter_mut().find(|p| p.id == id && p.file.is_none()) else { return };
        let Ok(mut doc) = crate::real::Doc::open(id, path.clone()) else { return };
        if crate::saving::nowhere(&path) {
            doc.begin(String::new());
        }
        // (What was shown of it as it was written stays until its first build is in.)
        if self.drafts.get(&id).is_none_or(|d| d.shown.is_none()) {
            p.model = doc.kind();
        }
        p.file = Some(path.clone());
        self.docs.insert(id, doc);
        home::remember(self, &path);
        // A design the agent just made, in a folder of its own, gets its history: the
        // turn that made it is its first version.
        if let Some(folder) = path.parent()
            && let Err(e) = crate::agent::kept_in_git(folder)
        {
            self.notify(format!("Couldn't start the design's history: {e}"));
        }
        // Its chats are saved beside it from now on.
        self.editor.chat.mark_dirty(id);
    }

    /// An agent finished, or needs the user: a chime, and a notification when its chat is not
    /// what they are looking at.
    fn alert(&mut self, ctx: &Context, a: crate::chat::Alert) {
        use crate::alerts::{self, Chime};
        let p = crate::prefs::get();
        let looking = ctx.input(|i| i.viewport().focused.unwrap_or(true))
            && self.active == Some(a.design)
            && self.editor.side_open
            && self.editor.chat.shows(a.design, a.thread)
            && self.settings.is_none();
        self.editor.chat.set_unread(a.design, a.thread, !looking);
        if p.sounds {
            alerts::play(a.chime);
        }
        if looking || !p.notify {
            return;
        }
        let design = self.projects.iter().find(|p| p.id == a.design).map(|p| p.title.clone()).unwrap_or_default();
        let title = match a.chime {
            Chime::Done => format!("{design} is ready"),
            Chime::Needed => format!("{design} needs you"),
            Chime::Error => format!("{design} ran into a problem"),
        };
        alerts::notify(&title, &alerts::summary(&a.said));
        if !ctx.input(|i| i.viewport().focused.unwrap_or(true)) {
            ctx.send_viewport_cmd(egui::ViewportCommand::RequestUserAttention(egui::UserAttentionType::Informational));
        }
    }

    /// Commit what an agent turn left uncommitted. The agent commits its own changes, in its own
    /// words (`agent_tools`), so this is for a turn that was stopped or broke off: the prompt is
    /// the subject, Ploceus's answer the body, the model in a trailer.
    fn save_turn(&mut self, turn: crate::chat::TurnDone) {
        let Some(folder) = self.projects.iter().find(|p| p.id == turn.design).and_then(|p| p.file.as_ref()).and_then(|f| f.parent()).map(|f| f.to_path_buf()) else { return };
        if crate::vcs::status(&folder) != crate::vcs::Repo::Own {
            return;
        }
        let one_line = turn.prompt.split_whitespace().collect::<Vec<_>>().join(" ");
        let mut subject: String = one_line.chars().take(90).collect();
        if subject.len() < one_line.len() {
            subject = format!("{}…", subject.trim_end());
        }
        if subject.is_empty() {
            subject = "Agent turn".into();
        }
        let mut body = String::new();
        if subject.ends_with('…') {
            body += &turn.prompt;
        }
        if !turn.reply.trim().is_empty() {
            if !body.is_empty() {
                body += "\n\n";
            }
            body += turn.reply.trim();
        }
        if turn.stopped {
            body += if body.is_empty() { "Stopped before it finished." } else { "\n\nStopped before it finished." };
        }
        let chat = turn.thread.to_string();
        let msg = crate::vcs::message(&subject, &body, &[(crate::vcs::AGENT_TRAILER, &turn.model), (crate::vcs::CHAT_TRAILER, &chat)]);
        match crate::vcs::commit_all(&folder, &msg) {
            Ok(Some(_)) => {
                self.editor.chat.committed(turn.design, turn.thread);
                crate::history::bump();
            }
            Ok(None) => {}
            Err(e) => self.notify(format!("Couldn't commit the agent's changes: {e}")),
        }
    }

    /// Collect finished builds, watch files, and swap new models in.
    /// Thumbnails for every design that has a model.
    fn pictures(&mut self, ctx: &Context) {
        let (Some(renderer), Some(rs)) = (&mut self.renderer, &self.rs) else { return };
        let ppp = ctx.pixels_per_point();
        for p in &self.projects {
            // A file's design gets its thumbnail once its first build is in.
            let ready = match p.model {
                data::ModelKind::Empty => false,
                data::ModelKind::File { .. } => crate::real::get(p.model).is_some_and(|b| b.parts.iter().any(|q| !q.reference)),
            };
            // (All of it was undone, or deleted.)
            if !ready && crate::real::get(p.model).is_some_and(|b| b.errors == 0) && crate::drive_thumbs::get(p).is_some() {
                crate::drive_thumbs::remove(p.model);
            }
            // (While something is pulled there is a new one with every step.)
            let ready = ready && (crate::drive_thumbs::get(p).is_none() || !self.docs.get(&p.id).is_some_and(|d| d.holding()));
            if ready && !crate::drive_thumbs::has(p.model, p.theme) {
                let old = crate::drive_thumbs::get(p).map(|t| t.0);
                self.thumb_targets.retain(|(_, t)| {
                    let goes = t.tex.is_some() && t.tex == old;
                    if goes && let Some(tex) = t.tex {
                        rs.renderer.write().free_texture(&tex);
                    }
                    !goes
                });
                let (target, size) = renderer.thumbnail(rs, p.model, p.theme, 166.0, ppp.max(1.0) * 1.5);
                crate::drive_thumbs::set(p.model, p.theme, target.tex.unwrap(), size);
                self.thumb_targets.push((p.model, target));
            }
        }
    }

    fn poll_docs(&mut self, ctx: &Context) {
        if self.docs.is_empty() {
            return;
        }
        let now = ctx.input(|i| i.time);
        let mut events = vec![];
        // What an agent has just started on is as it was handed to it.
        for id in std::mem::take(&mut self.editor.chat.began) {
            if let Some(d) = self.docs.get_mut(&id) {
                d.hand_over();
            }
        }
        for (id, d) in &mut self.docs {
            d.shared = self.editor.tour || self.editor.chat.working_on(*id);
            events.extend(d.poll(ctx, now));
        }
        self.editor.chat.unsaved = self.docs.iter().filter(|(_, d)| d.dirty() && !d.holding()).map(|(id, d)| (*id, (d.path.clone(), d.text.clone()))).collect();
        // Keep watching the files while idle.
        ctx.request_repaint_after(std::time::Duration::from_millis(500));
        self.settle_docs(events);
        crate::simulation::ahead(self, ctx);
    }

    /// Take what came of the builds.
    fn settle_docs(&mut self, events: Vec<crate::real::Event>) {
        for ev in events {
            match ev {
                crate::real::Event::Swapped { id, old, new } => {
                    let old = self.drafts.remove(&id).and_then(|d| d.shown).unwrap_or(old);
                    let named = |d: Option<(String, Option<String>)>| d.map(|(name, desc)| desc.unwrap_or_else(|| name.replace('_', " ")));
                    let title = named(crate::real::get(new).and_then(|b| b.design.clone()));
                    let before = named(crate::real::get(old).and_then(|b| b.design.clone()));
                    if let Some(p) = self.projects.iter_mut().find(|p| p.id == id) {
                        p.model = new;
                        // The design is named after its `design` line: on the first build, and
                        // whenever that line changes while the title still follows it (a title
                        // the user typed themself is kept).
                        if let Some(title) = title {
                            let first = matches!(old, data::ModelKind::File { rev: 0, .. }) || matches!(new, data::ModelKind::File { rev: 1, .. });
                            if first || before.as_deref() == Some(p.title.as_str()) {
                                p.title = title;
                            }
                        }
                    }
                    // (What was open is looked up in the one before: that goes after.)
                    for (design, m) in self.editor.models_mut() {
                        if design.is_none_or(|d| d == id) {
                            m.rebuilt(old, new);
                        }
                    }
                    self.pass_on(old, new);
                }
                crate::real::Event::Failed => {}
                crate::real::Event::Conflict { id } => {
                    let name = self.docs.get(&id).map(|d| d.file_name()).unwrap_or_default();
                    self.notify(format!("{name} changed on disk; your unsaved edits are kept (Files tab: Revert to take the file)."));
                }
            }
        }
    }

    /// Show the parts of new designs as the agent writes them.
    fn step_drafts(&mut self, ctx: &Context) {
        let now = ctx.input(|i| i.time);
        // (One with a file has nothing in it to see yet, or only what is shown here.)
        let new = |p: &&Project| p.file.is_none() || self.drafts.contains_key(&p.id) || data::parts(p.model).is_empty();
        let news: Vec<_> = self.projects.iter().filter(|p| self.editor.chat.working_on(p.id)).filter(new).map(|p| (p.id, p.model, p.file.clone())).collect();
        for (id, model, own) in news {
            let new = if let Some((file, text)) = self.editor.chat.drafting(id) {
                let folder = own.as_deref().and_then(std::path::Path::parent).or(self.editor.chat.folder(id)).map(std::path::Path::to_path_buf);
                self.drafts.entry(id).or_insert_with(|| crate::draft::Draft::new(model, now)).step(ctx, file, text, folder, now)
            } else {
                self.drafts.get_mut(&id).is_some_and(|d| d.take(now))
            };
            if new && let Some(shown) = self.drafts.get(&id).and_then(|d| d.shown) {
                self.show_draft(id, model, shown);
            }
        }
        // Nothing came of it: the turn is over, and there is no file, or no build of it. (What was
        // written last may be read and built a moment later.)
        let mut over = vec![];
        for (&id, d) in &mut self.drafts {
            let since = *d.idle.get_or_insert(now);
            if self.editor.chat.working_on(id) || self.docs.get(&id).is_some_and(|d| d.building().is_some()) {
                d.idle = None;
            } else if now - since > 2.0 || self.projects.iter().find(|p| p.id == id).is_none_or(|p| p.file.is_none()) {
                over.push(id);
            }
        }
        for id in over {
            if let Some(d) = self.drafts.remove(&id)
                && let Some(shown) = d.shown
            {
                self.show_draft(id, shown, d.before);
            }
        }
    }

    fn show_draft(&mut self, id: u32, old: data::ModelKind, new: data::ModelKind) {
        if let Some(p) = self.projects.iter_mut().find(|p| p.id == id) {
            p.model = new;
        }
        for (design, m) in self.editor.models_mut() {
            if design.is_none_or(|d| d == id) {
                m.rebuilt(old, new);
            }
        }
        if old != data::ModelKind::Empty {
            self.pass_on(old, new);
        }
    }

    /// One build takes the place of another: its picture stays until there is a new one.
    fn pass_on(&mut self, old: data::ModelKind, new: data::ModelKind) {
        if new != data::ModelKind::Empty {
            crate::drive_thumbs::pass_on(old, new);
            self.thumb_targets.iter_mut().filter(|t| t.0 == old).for_each(|t| t.0 = new);
        }
        self.forget_model(old);
    }

    /// Free everything kept for a model that is no longer shown.
    pub(crate) fn forget_model(&mut self, kind: data::ModelKind) {
        crate::real::Doc::forget(kind);
        if let Some(r) = &mut self.renderer {
            r.forget(kind);
        }
        let rs = self.rs.clone();
        let mut gone = vec![];
        self.thumb_targets.retain(|(k, t)| {
            if *k == kind {
                gone.extend(t.tex);
                false
            } else {
                true
            }
        });
        crate::drive_thumbs::remove(kind);
        if let Some(rs) = &rs {
            let mut r = rs.renderer.write();
            for id in gone {
                r.free_texture(&id);
            }
        }
        if let Some(rs) = &rs {
            for (_, m) in self.editor.models_mut() {
                m.forget(kind, rs);
            }
            // (A design built again keeps its pictures until the new ones are made.)
            let open: Vec<u32> = self.projects.iter().filter(|p| p.model != kind).map(|p| p.id).collect();
            for c in self.editor.checks_mut() {
                c.forget(kind, &open, rs);
            }
        }
    }

    /// Open a menu of arbitrary items; the pick arrives in `App::picked` under `key`.
    pub fn open_custom_menu(&mut self, ctx: &Context, key: &str, items: Vec<MenuItem>, pos: egui::Pos2, right: bool) {
        let opened_at = ctx.input(|i| i.time);
        self.menu = Some((MenuState { key: key.to_string(), pos, right, up: false, items, opened_at }, MenuFor::Custom(key.to_string())));
    }

    /// The same, standing on `pos`: from what is at the foot of the window.
    pub fn open_menu_over(&mut self, ctx: &Context, key: &str, items: Vec<MenuItem>, pos: egui::Pos2) {
        self.open_custom_menu(ctx, key, items, pos, false);
        if let Some((m, _)) = &mut self.menu {
            m.up = true;
        }
    }

    /// Take the pick of the custom menu `key`, if it was just made.
    pub fn take_pick(&mut self, key: &str) -> Option<usize> {
        if self.picked.as_ref().is_some_and(|(k, _)| k == key) {
            return self.picked.take().map(|(_, i)| i);
        }
        None
    }

    /// Whether the custom menu `key` is the one open now.
    pub fn menu_open(&self, key: &str) -> bool {
        matches!(&self.menu, Some((_, MenuFor::Custom(k))) if k == key)
    }

    /// The design open in the editor.
    pub fn current(&self) -> Option<&Project> {
        let id = self.active?;
        self.projects.iter().find(|p| p.id == id)
    }

    /// Close a design tab; the editor moves to a neighbour or back to Drive.
    pub fn close_tab(&mut self, id: u32) {
        let Some(i) = self.tabs.iter().position(|t| *t == id) else { return };
        self.tabs.remove(i);
        if self.active == Some(id) {
            self.active = self.tabs.get(i).or_else(|| self.tabs.get(i.wrapping_sub(1))).copied();
        }
    }

    pub fn notify(&mut self, text: String) {
        self.toast = Some(Toast { text, at: f64::NAN, until: f64::NAN, file: None });
    }

    /// The same of what was exported: a file, or the folder of several.
    pub fn notify_file(&mut self, text: String, design: u32, file: String) {
        self.toast = Some(Toast { text, at: f64::NAN, until: f64::NAN, file: Some((design, file)) });
    }

    /// The toast: `animation: toast 0.45s var(--spring)` in (from opacity 0,
    /// `translate(-50%, 16px) scale(0.96)`); it leaves without animation after
    /// 4.2s, and the pointer over it holds it until 4.2s after it leaves.
    fn toast_ui(&mut self, ctx: &Context) {
        let Some(toast) = &mut self.toast else { return };
        let now = ctx.input(|i| i.time);
        if toast.at.is_nan() {
            toast.at = now;
            toast.until = now + if toast.file.is_some() { 7.0 } else { 4.2 };
        }
        if now >= toast.until && widgets::freeze().is_none() {
            self.toast = None;
            return;
        }
        let t = theme(ctx);
        let screen = ctx.content_rect();
        let layer = egui::LayerId::new(egui::Order::Tooltip, Id::NULL.with("toast"));
        let painter = ctx.layer_painter(layer);
        let font = sans(13.5, 540);
        let g = painter.layout(toast.text.clone(), font, t.on_accent, 600.0);
        // (With a button there, all of it is that.)
        let show = toast.file.as_ref().map(|_| painter.layout("Open".into(), sans(12.5, 600), t.accent, 200.0));
        let more = show.as_ref().map_or(0.0, |s| s.size().x + 34.0);
        let size = g.size() + vec2(40.0 + more - if more > 0.0 { 6.0 } else { 0.0 }, if more > 0.0 { 28.0 } else { 22.0 });
        let rest = Align2::CENTER_BOTTOM.anchor_size(pos2(screen.center().x, screen.bottom() - 28.0), size);
        let hovered = ctx.pointer_hover_pos().is_some_and(|p| rest.contains(p));
        if hovered {
            toast.until = f64::INFINITY;
        } else if toast.until.is_infinite() {
            toast.until = now + 4.2;
        }
        ctx.request_repaint_after(std::time::Duration::from_secs_f64((toast.until - now).clamp(0.0, 5.0)));
        let k = widgets::play(ctx, toast.at, 0.0, 0.45, widgets::spring);
        let op = k.clamp(0.0, 1.0);
        let s = 0.96 + 0.04 * k;
        let rect = Rect::from_center_size(rest.center() + vec2(0.0, 16.0 * (1.0 - k)), size * s);
        let gpos = if more > 0.0 { pos2(rect.left() + 20.0 * s, rect.center().y - g.size().y * s / 2.0) } else { rect.center() - g.size() * s / 2.0 };
        let mut shapes = vec![];
        for sh in t.shadow_lg() {
            let mut sh = sh;
            sh.color = sh.color.gamma_multiply(op);
            shapes.push(sh.as_shape(rect, widgets::cr(rect.height() / 2.0)).into());
        }
        shapes.push(egui::Shape::rect_filled(rect, widgets::cr(rect.height() / 2.0), t.accent.gamma_multiply(op)));
        let mut text = egui::Shape::galley(gpos, g, t.on_accent.gamma_multiply(op));
        if let egui::Shape::Text(ts) = &mut text {
            ts.transform(egui::emath::TSTransform::new(gpos.to_vec2() * (1.0 - s), s));
            ts.opacity_factor = op;
        }
        shapes.push(text);
        painter.extend(shapes);
        if let Some(w) = show {
            let b = Rect::from_min_max(pos2(rect.right() - w.size().x - 34.0, rect.top() + 6.0), pos2(rect.right() - 6.0, rect.bottom() - 6.0));
            painter.rect_filled(b, widgets::cr(b.height() / 2.0), t.on_accent.gamma_multiply(op));
            widgets::put(&painter, b.center(), Align2::CENTER_CENTER, w);
            let area = egui::Area::new(Id::NULL.with("toast-show")).order(egui::Order::Tooltip).fixed_pos(rect.min);
            let r = area.show(ctx, |ui| ui.allocate_rect(rect, egui::Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand)).inner;
            r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Open"));
            if r.clicked()
                && let Some((design, file)) = self.toast.take().and_then(|t| t.file)
            {
                crate::exports::go(self, ctx, design, file);
            }
        }
    }

    // ------------------------------------------------ view transitions

    /// Make a change the way the old app did, inside a view transition: the old
    /// page is captured, the change made, then the old page fades and shrinks
    /// (`vt-out`) over the new one growing in from 1.012 (`vt-in`), while the
    /// `design-hero` flies between the Drive card and the stage.
    pub fn navigate(&mut self, ctx: &Context, nav: Nav) {
        let home = match nav {
            Nav::Open(_) => self.active.is_none(),
            Nav::Home => self.active.is_some(),
            Nav::CloseTab(id) => self.active == Some(id) && self.tabs.len() == 1,
            // (Not from Light to a System that is light.)
            Nav::Theme(m) => m.dark(ctx) != self.mode.dark(ctx),
        };
        if !home {
            // (Back to the theme there is, before a switch away from it began.)
            if let Nav::Theme(_) = nav {
                self.vt_pending.take_if(|p| matches!(p.nav, Nav::Theme(_)));
            }
            self.apply_nav(nav);
            return;
        }
        if let Some(p) = &mut self.vt_pending {
            p.nav = nav;
            return;
        }
        self.vt = None;
        ctx.set_transform_layer(vt_layer("hero"), egui::emath::TSTransform::IDENTITY);
        let t = theme(ctx);
        let (hero_old, hero) = match nav {
            Nav::Open(id) => (self.home.hero_rects.iter().find(|h| h.0 == id).map(|h| h.1), Some(HeroTarget::Stage)),
            Nav::Home | Nav::CloseTab(_) => (
                self.editor.stage_rect.map(|r| HeroOld { rect: r, cover: t.page(), radius: 20.0 }),
                self.active.map(HeroTarget::Card),
            ),
            // Nothing goes anywhere: the window as it was fades, over everything, Settings included.
            Nav::Theme(_) => (None, None),
        };
        let image: std::sync::Arc<std::sync::Mutex<Option<std::sync::Arc<egui::ColorImage>>>> = Default::default();
        let slot = image.clone();
        let c = ctx.clone();
        ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::ScreenshotCallback::new(move |img| {
            *slot.lock().unwrap() = Some(img);
            c.request_repaint();
        })));
        ctx.request_repaint();
        self.vt_pending = Some(VtPending { nav, image, hero_old, hero, frames: 0 });
    }

    fn apply_nav(&mut self, nav: Nav) {
        match nav {
            Nav::Open(id) => self.open_design(id),
            Nav::Home => self.active = None,
            Nav::CloseTab(id) => self.close_tab(id),
            Nav::Theme(m) => self.mode = m,
        }
    }

    /// Once the old page is captured: make the change and start the transition.
    fn vt_begin(&mut self, ctx: &Context) {
        let Some(p) = &mut self.vt_pending else { return };
        p.frames += 1;
        let img = p.image.lock().unwrap().take();
        if img.is_none() && p.frames < 12 {
            ctx.request_repaint();
            return;
        }
        let p = self.vt_pending.take().unwrap();
        self.apply_nav(p.nav);
        if let Some(img) = img {
            let tex = ctx.load_texture("vt-old", (*img).clone(), egui::TextureOptions::LINEAR);
            self.vt = Some(Vt { tex, start: ctx.input(|i| i.time), still: matches!(p.nav, Nav::Theme(_)), hero_old: p.hero_old, hero: p.hero, hero_new: None });
        }
    }

    fn vt_progress(&self, ctx: &Context) -> Option<(f32, f32)> {
        let vt = self.vt.as_ref()?;
        let el = widgets::elapsed(ctx, vt.start);
        Some((widgets::ease((el / VT_ROOT).clamp(0.0, 1.0)), widgets::ease((el / VT_HERO).clamp(0.0, 1.0))))
    }

    /// The hero group's rect now.
    fn vt_group(&self, ctx: &Context) -> Option<Rect> {
        let vt = self.vt.as_ref()?;
        let (_, e) = self.vt_progress(ctx)?;
        match (vt.hero_old, vt.hero_new) {
            (Some(o), Some(n)) => Some(Rect::from_min_max(o.rect.min.lerp(n.min, e), o.rect.max.lerp(n.max, e))),
            (None, Some(n)) => Some(n),
            (Some(o), None) => Some(o.rect),
            _ => None,
        }
    }

    /// Whether `target` is the hero the running transition flies to.
    pub fn vt_hero(&self, target: HeroTarget) -> bool {
        self.vt.as_ref().is_some_and(|v| v.hero == Some(target))
    }

    /// The new page's hero at `rect`: while a transition runs, returns the layer
    /// to paint it in (moved and scaled into the flying group, `object-fit:
    /// cover`), the clip in that layer's coordinates, and its opacity.
    pub fn vt_hero_layer(&mut self, ctx: &Context, target: HeroTarget, rect: Rect) -> Option<(egui::LayerId, Rect, f32)> {
        if !self.vt_hero(target) {
            return None;
        }
        self.vt.as_mut().unwrap().hero_new = Some(rect);
        let g = self.vt_group(ctx)?;
        let (_, e) = self.vt_progress(ctx)?;
        let c = (g.width() / rect.width().max(1.0)).max(g.height() / rect.height().max(1.0));
        let tf = egui::emath::TSTransform::new(g.center().to_vec2() - rect.center().to_vec2() * c, c);
        let layer = vt_layer("hero");
        ctx.set_transform_layer(layer, tf);
        let clip = Rect::from_min_max(tf.inverse() * g.min, tf.inverse() * g.max);
        // A hero with no old twin only fades in (`-ua-view-transition-fade-in`).
        let op = if self.vt.as_ref().unwrap().hero_old.is_some() { 1.0 } else { e };
        Some((layer, clip, op))
    }

    /// `vt-in` on the live page: scale 1.012 → 1 about the window centre.
    fn vt_root_transform(&self, ctx: &Context) -> Option<egui::emath::TSTransform> {
        let (e, _) = self.vt_progress(ctx)?;
        if self.vt.as_ref()?.still {
            return None;
        }
        let s = 1.012 + (1.0 - 1.012) * e;
        let c = ctx.content_rect().center().to_vec2();
        Some(egui::emath::TSTransform::new(c * (1.0 - s), s))
    }

    /// The old page over the new one, and the old hero fading in the flying group.
    fn vt_overlay(&mut self, ctx: &Context) {
        let Some((er, eh)) = self.vt_progress(ctx) else { return };
        let vt = self.vt.as_ref().unwrap();
        let el = widgets::elapsed(ctx, vt.start);
        let has_hero = vt.hero_old.is_some() || vt.hero_new.is_some();
        if el >= if has_hero { VT_HERO } else { VT_ROOT } {
            self.vt = None;
            ctx.set_transform_layer(vt_layer("hero"), egui::emath::TSTransform::IDENTITY);
            return;
        }
        ctx.request_repaint();
        // The snapshot is of the whole window, margin included.
        let screen = widgets::window_frame(ctx).0;
        let page = ctx.content_rect();
        let uv = |r: Rect| Rect::from_min_max(
            pos2((r.min.x - screen.min.x) / screen.width(), (r.min.y - screen.min.y) / screen.height()),
            pos2((r.max.x - screen.min.x) / screen.width(), (r.max.y - screen.min.y) / screen.height()),
        );
        let (l_old, l_hero, l_hero_old) = (vt_layer("old"), vt_layer("hero"), vt_layer("hero-old"));
        for l in [l_old, l_hero, l_hero_old] {
            ctx.move_to_top(l);
        }
        // Old root: `vt-out`, to opacity 0 and scale(0.985). Drawn opaque-under-alpha
        // over the opaque live page, which is what `plus-lighter` gives.
        if er < 1.0 {
            let s = if vt.still { 1.0 } else { 1.0 - 0.015 * er };
            let c = screen.center();
            let xf = |r: Rect| Rect::from_min_max(c + (r.min - c) * s, c + (r.max - c) * s);
            let p = ctx.layer_painter(l_old);
            let a = 1.0 - er;
            p.image(vt.tex.id(), xf(page), uv(page), Color32::WHITE.gamma_multiply(a));
            if let Some(h) = vt.hero_old {
                p.rect_filled(xf(h.rect), widgets::cr(h.radius * s), h.cover.gamma_multiply(a));
            }
        }
        // Old hero: cover-fit into the group, fading out.
        if let (Some(h), Some(g)) = (vt.hero_old, self.vt_group(ctx)) {
            let c = (g.width() / h.rect.width().max(1.0)).max(g.height() / h.rect.height().max(1.0));
            let r = Rect::from_center_size(g.center(), h.rect.size() * c);
            let p = ctx.layer_painter(l_hero_old).with_clip_rect(g);
            p.image(vt.tex.id(), r, uv(h.rect), Color32::WHITE.gamma_multiply(1.0 - eh));
        }
        let _ = l_hero;
        self.vt.as_mut().unwrap().hero_new = None;
    }

    /// `PLOCEUS_ACT` actions, for screenshots of motion (with `PLOCEUS_FREEZE`).
    fn act(&mut self, ctx: &Context, a: &str) {
        let (name, arg) = a.split_once(':').unwrap_or((a, ""));
        let num = arg.parse::<u32>().unwrap_or(1);
        match name {
            "open" => self.navigate(ctx, Nav::Open(num)),
            "home" => self.navigate(ctx, Nav::Home),
            "theme" => {
                let m = if self.theme(ctx).dark { ThemeMode::Light } else { ThemeMode::Dark };
                self.navigate(ctx, Nav::Theme(m));
            }
            // `tab:assembly`: switch the stage tab once the opened files have built.
            "tab" => self.editor.go(arg),
            // `import:drill.step+photo.jpg` opens the window with those; `import-go` presses its button.
            "import" => crate::import::open(self, ctx, arg.split('+').filter(|f| !f.is_empty()).map(Into::into).collect()),
            // `import-answer:All PETG` answers what is asked next; with nothing, it is skipped.
            "import-answer" => crate::import::reply(self, arg),
            "import-go" => crate::import::press(self),
            // `settings:about`: a page of Settings.
            "settings" => self.settings = Some(settings::SettingsState::named(arg)),
            "tutorial" => self.tutorial = Some(Default::default()),
            // `blank`: a design with no file yet; `wrote:design.weave`: the agent wrote it one.
            "blank" => {
                let id = self.projects.iter().map(|p| p.id).max().unwrap_or(0) + 1;
                self.projects.insert(0, Project { id, title: "New design".into(), theme: Default::default(), model: crate::data::ModelKind::Empty, file: None });
                self.open_design(id);
            }
            "wrote" => {
                if let Some(id) = self.active {
                    self.agent_file(id, std::path::Path::new(arg));
                }
            }
            "writes" => {
                let (file, part) = arg.split_once('@').unwrap_or((arg, "100"));
                if let (Some(id), Ok(text)) = (self.active, std::fs::read_to_string(file)) {
                    let n = text.len() * part.parse::<usize>().unwrap_or(100).min(100) / 100;
                    let n = (0..=n).rev().find(|&n| text.is_char_boundary(n)).unwrap_or(0);
                    self.editor.chat.writing_scene(id, &text[..n], ctx.input(|i| i.time));
                }
            }
            "maximize" => ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(true)),
            // `browse:https://…`: open a page in the research browser.
            "browse" => {
                let _ = crate::browser_engine::engine().open(arg);
            }
            // `new`: a new design; `save`; `quit`: the window asked to close. `prompt`: the one to type in.
            "new" => self.new_design(ctx),
            "save" => _ = self.active.is_some_and(|id| self.save_design(id)),
            "quit" => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
            // `type:param a = 1`: a line more in the design, by hand.
            "type" => {
                let now = ctx.input(|i| i.time);
                if let Some(d) = self.active.and_then(|id| self.docs.get_mut(&id)) {
                    let end = d.text.len();
                    let _ = d.apply_edit(end..end, &format!("{arg}\n"), now);
                }
            }
            "rename" => {
                if let Some(p) = self.projects.first() {
                    self.rename = Some(crate::rename::RenameState::new(p.id, &p.title.clone()));
                }
            }
            "settings-close" => {
                if let Some(s) = &mut self.settings {
                    s.close(ctx);
                }
            }
            "toast" => self.notify("Settings saved.".into()),
            _ => editor::act(self, ctx, name, arg),
        }
    }

    /// The theme mode, counting a switch still waiting for its transition.
    pub fn target_mode(&self) -> ThemeMode {
        match self.vt_pending.as_ref().map(|p| p.nav) {
            Some(Nav::Theme(m)) => m,
            _ => self.mode,
        }
    }

    /// Switch theme (Settings): the window as it was fades over the new one.
    pub fn set_theme(&mut self, ctx: &Context, mode: ThemeMode) {
        if mode != self.target_mode() {
            crate::prefs::set(|p| p.theme = mode);
            self.navigate(ctx, Nav::Theme(mode));
        }
    }
}

/// Where the first-run flag lives: `<config dir>/ploceus-build/tutorial-seen`.
/// The window's soft shadow, in the margin around the page (see `raw_input_hook`).
fn window_shadow(ctx: &Context) {
    let (window, page) = widgets::window_frame(ctx);
    if window == page {
        return;
    }
    let focused = ctx.input(|i| i.viewport().focused.unwrap_or(true));
    // `with_clip_rect` would intersect with the page (the painter's default clip): set it.
    let mut p = ctx.layer_painter(egui::LayerId::background());
    p.set_clip_rect(window);
    let r = widgets::WINDOW_RADIUS;
    // Like the desktop's own window shadows: a faint contact shadow, then wide,
    // light layers that fall downward. Unfocused windows get a smaller, lighter one.
    let layers: &[(f32, f32, f32, f32)] = if focused {
        &[(0.0, 3.0, 1.0, 0.14), (0.0, 10.0, 3.0, 0.11), (2.0, 22.0, 8.0, 0.11), (4.0, 34.0, 14.0, 0.07)]
    } else {
        &[(0.0, 3.0, 1.0, 0.09), (0.0, 10.0, 3.0, 0.07), (1.0, 18.0, 5.0, 0.07)]
    };
    for &(spread, blur, dy, a) in layers {
        let s = egui::epaint::Shadow { offset: [0, dy as i8], blur: blur as u8, spread: spread as u8, color: Color32::from_black_alpha((255.0 * a) as u8) };
        p.add(s.as_shape(page, widgets::cr(r)));
    }
    // A hairline so the edge reads on light backgrounds.
    let k = if focused { 1.0 } else { 0.7 };
    p.rect_stroke(page, widgets::cr(r), egui::Stroke::new(1.0, Color32::from_black_alpha((30.0 * k) as u8)), egui::StrokeKind::Outside);
}

/// Ploceus's settings folder (`~/.config/ploceus-build` and the like).
pub fn config_dir() -> Option<std::path::PathBuf> {
    tutorial_flag().and_then(|p| p.parent().map(std::path::Path::to_path_buf))
}

fn tutorial_flag() -> Option<std::path::PathBuf> {
    let env = |k: &str| std::env::var_os(k).filter(|v| !v.is_empty()).map(std::path::PathBuf::from);
    let dir = if cfg!(windows) {
        env("APPDATA")
    } else if cfg!(target_os = "macos") {
        env("HOME").map(|h| h.join("Library/Application Support"))
    } else {
        env("XDG_CONFIG_HOME").or_else(|| env("HOME").map(|h| h.join(".config")))
    }?;
    Some(dir.join("ploceus-build").join("tutorial-seen"))
}

fn tutorial_seen() -> bool {
    tutorial_flag().is_some_and(|p| p.exists())
}

fn set_tutorial_seen() {
    if let Some(p) = tutorial_flag() {
        if let Some(dir) = p.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(p, "1\n");
    }
}

/// How much larger than its own points the app is drawn, on top of the screen's scale. macOS and
/// Windows already scale a screen so that a point is the size they mean it to be, and the app's
/// text is as large as theirs; on Linux most screens are not scaled, and points come out small.
pub const SCALE: f32 = if cfg!(any(target_os = "macos", windows)) { 1.0 } else { 1.15 };

/// That, as Settings › General › Scale has it.
fn scale() -> f32 {
    SCALE * crate::prefs::SCALES[crate::prefs::nearest_scale(crate::prefs::get().scale)] as f32 / 100.0
}

/// Cmd or Ctrl with +, − and 0 change the setting.
fn scale_keys(ctx: &Context) {
    use crate::prefs::{SCALES, nearest_scale, set};
    use egui::gui_zoom::kb_shortcuts::{ZOOM_IN, ZOOM_IN_SECONDARY, ZOOM_OUT, ZOOM_RESET};
    let pressed = |k| ctx.input_mut(|i| i.consume_shortcut(k));
    let (reset, larger, smaller) = (pressed(&ZOOM_RESET), pressed(&ZOOM_IN) | pressed(&ZOOM_IN_SECONDARY), pressed(&ZOOM_OUT));
    if reset || larger || smaller {
        let at = nearest_scale(crate::prefs::get().scale);
        let to = match (reset, larger) {
            (true, _) => nearest_scale(100),
            (_, true) => (at + 1).min(SCALES.len() - 1),
            _ => at.saturating_sub(1),
        };
        set(|p| p.scale = SCALES[to]);
    }
}

/// The least room everything fits in, in the app's own points.
const ROOM: egui::Vec2 = vec2(900.0, 574.0);

impl App {
    /// Draws the app as large as it is asked to be, which the keys for it change too, in a window
    /// that is large enough for that.
    fn keep_scale(&mut self, ctx: &Context) {
        scale_keys(ctx);
        // (A screenshot has a scale of its own.)
        if self.shot.is_some() {
            return;
        }
        let want = scale();
        if ctx.zoom_factor() != want {
            ctx.set_zoom_factor(want);
            ctx.request_repaint();
        } else if self.sized_for != want
            && let Some(screen) = ctx.input(|i| i.viewport().monitor_size)
        {
            self.sized_for = want;
            // (A little less than the screen, where that is not large enough.)
            let least = (egui::Vec2::from(crate::MIN_WINDOW) / want).max(ROOM).min(screen * 0.85);
            ctx.send_viewport_cmd(egui::ViewportCommand::MinInnerSize(least));
        }
    }
}

/// Global egui style: no default frames, our selection and scrollbar look.
fn style(ctx: &Context) {
    ctx.all_styles_mut(|s| {
        s.spacing.item_spacing = vec2(0.0, 0.0);
        s.spacing.button_padding = vec2(0.0, 0.0);
        s.interaction.selectable_labels = false;
        // Tooltips: a small pill, and a card as round when the words take more lines.
        s.text_styles.insert(egui::TextStyle::Body, sans(11.5, 520));
        s.spacing.menu_margin = egui::Margin::symmetric(9, 4);
        s.spacing.scroll = egui::style::ScrollStyle {
            floating: false,
            bar_width: 4.0,
            handle_min_length: 24.0,
            bar_inner_margin: 3.0,
            bar_outer_margin: 0.0,
            ..egui::style::ScrollStyle::solid()
        };
        s.animation_time = 0.18;
    });
}

fn apply_visuals(ctx: &Context, t: &Theme) {
    let mut v = if t.dark { egui::Visuals::dark() } else { egui::Visuals::light() };
    v.panel_fill = t.bg;
    v.window_fill = t.surface;
    v.extreme_bg_color = t.surface;
    v.override_text_color = None;
    v.menu_corner_radius = egui::CornerRadius::same(12);
    v.window_stroke = egui::Stroke::new(1.0, t.line2);
    v.popup_shadow = egui::Shadow { offset: [0, 2], blur: 8, spread: 0, color: crate::theme::alpha(Color32::BLACK, if t.dark { 0.3 } else { 0.08 }) };
    v.selection.bg_fill = crate::theme::mix(t.accent, 0.2, Color32::TRANSPARENT);
    v.selection.stroke = egui::Stroke::new(1.0, t.text);
    v.text_cursor.stroke = egui::Stroke::new(1.5, t.text);
    v.widgets.inactive.bg_fill = t.line2;
    v.widgets.hovered.bg_fill = t.muted;
    v.widgets.active.bg_fill = t.muted;
    v.widgets.inactive.fg_stroke.color = t.text2;
    v.widgets.noninteractive.fg_stroke.color = t.text;
    ctx.set_visuals(v);
}

/// `PLOCEUS_INPUT="ms:move:x:y,ms:down[:right],ms:up[:right],ms:wheel:dy,ms:text:abc,ms:key:Enter"`: input at
/// milliseconds after launch, in points. For testing hover, drag and their motion
/// without a real mouse; `PLOCEUS_FRAMELOG=1` prints each frame's time and
/// `PLOCEUS_EXIT_MS` closes the window.
fn parse_input() -> Vec<(f64, egui::Event)> {
    let Ok(s) = std::env::var("PLOCEUS_INPUT") else { return vec![] };
    let mut pos = egui::Pos2::ZERO;
    s.split(',')
        .filter_map(|e| {
            let f: Vec<&str> = e.trim().split(':').collect();
            let t = f.first()?.parse::<f64>().ok()? / 1000.0;
            let num = |i: usize| f.get(i).and_then(|v| v.parse::<f32>().ok()).unwrap_or(0.0);
            let button = |pressed| egui::Event::PointerButton { pos, button: if f.get(2) == Some(&"right") { egui::PointerButton::Secondary } else { egui::PointerButton::Primary }, pressed, modifiers: Default::default() };
            let ev = match *f.get(1)? {
                "move" => {
                    pos = egui::pos2(num(2), num(3));
                    egui::Event::PointerMoved(pos)
                }
                "paste-image" => {
                    let image = image::open(f.get(2..)?.join(":")).ok()?.into_rgba8();
                    egui::Event::PasteImage(std::sync::Arc::new(egui::ColorImage::from_rgba_unmultiplied([image.width() as _, image.height() as _], &image)))
                }
                "down" => button(true),
                "up" => button(false),
                // `ms:text:words` (no commas; colons are kept) and `ms:key:Enter`.
                "text" => egui::Event::Text(f.get(2..)?.join(":")),
                "key" | "keyup" => {
                    let name = *f.get(2)?;
                    let (name, modifiers) = name.strip_prefix("cmd+").map_or((name, Default::default()), |n| (n, egui::Modifiers { mac_cmd: cfg!(target_os = "macos"), ctrl: !cfg!(target_os = "macos"), ..egui::Modifiers::COMMAND }));
                    egui::Event::Key { key: egui::Key::from_name(name)?, physical_key: None, pressed: f[1] == "key", repeat: false, modifiers }
                }
                "wheel" => egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta: egui::vec2(0.0, num(2)), modifiers: Default::default(), phase: egui::TouchPhase::Move, source: egui::MouseWheelSource::Wheel },
                // Trackpad fingers: `ms:swipe:dy` moves, `ms:lift` lifts them (a glide may follow).
                "swipe" => egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta: egui::vec2(0.0, num(2)), modifiers: Default::default(), phase: egui::TouchPhase::Move, source: egui::MouseWheelSource::Unknown },
                "lift" => egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta: egui::Vec2::ZERO, modifiers: Default::default(), phase: egui::TouchPhase::End, source: egui::MouseWheelSource::Unknown },
                _ => return None,
            };
            Some((t, ev))
        })
        .collect()
}

impl eframe::App for App {
    fn raw_input_hook(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        if std::env::var_os("PLOCEUS_FRAMELOG").is_some() {
            println!("frame {:.3} {:?}", raw.time.unwrap_or(0.0), raw.screen_rect.map(|r| r.size()));
        }
        if let Some(ms) = std::env::var("PLOCEUS_EXIT_MS").ok().and_then(|v| v.parse::<f64>().ok())
            && raw.time.unwrap_or(0.0) * 1000.0 > ms
        {
            self.leaving.0 = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        let busy = self.film_busy();
        if let Some(film) = &mut self.film {
            film.input(raw, busy);
        }
        let now = raw.time.unwrap_or(0.0);
        while self.input.first().is_some_and(|(t, _)| *t <= now) {
            let (_, ev) = self.input.remove(0);
            if let egui::Event::PointerMoved(p) = ev {
                self.pointer = p;
            }
            raw.events.push(ev);
        }
        self.momentum.process(ctx, raw);
        // Linux, undecorated: the page sits inset in a transparent window, so we
        // can draw its rounded corners and shadow ourselves (not in screenshot runs,
        // unless `PLOCEUS_SHOT_FRAME=1`).
        if let Some(window) = raw.screen_rect {
            let vp = raw.viewports.get(&raw.viewport_id);
            let full = vp.is_some_and(|v| v.maximized.unwrap_or(false) || v.fullscreen.unwrap_or(false));
            let page = if cfg!(target_os = "linux") && (self.shot.is_none() || std::env::var_os("PLOCEUS_SHOT_FRAME").is_some()) && !full { widgets::window_page(window) } else { window };
            raw.screen_rect = Some(page);
            widgets::set_window_frame(ctx, window, page);
        }
    }

    /// No system background: the window is transparent outside the page.
    /// Quit with the tour open: its files go too.
    fn on_exit(&mut self) {
        self.leave_nothing();
        if let Some(mut st) = self.tutorial.take() {
            st.leave();
        }
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0; 4]
    }

    fn ui(&mut self, root: &mut egui::Ui, frame: &mut eframe::Frame) {
        let ctx = &root.ctx().clone();
        let root_layer = root.layer_id();
        self.frame += 1;
        // `PLOCEUS_BENCH=1`: report on stdout once the first frame has been presented.
        if self.frame == 2 && std::env::var_os("PLOCEUS_BENCH").is_some() {
            use std::io::Write;
            let mut out = std::io::stdout();
            let _ = writeln!(out, "first-frame");
            let _ = out.flush();
        }
        self.rs = frame.wgpu_render_state().cloned();
        if let Some(rs) = frame.wgpu_render_state() {
            self.renderer.get_or_insert_with(|| crate::viewer::Renderer::new(&rs.device));
        }
        self.pictures(ctx);
        crate::home::pump_thumbs(self, ctx);
        self.poll_docs(ctx);
        self.editor.chat.poll(ctx);
        if std::mem::take(&mut self.editor.chat.open_settings) {
            self.settings = Some(settings::SettingsState::at(settings::Tab::Agents));
        }
        self.step_drafts(ctx);
        for (id, path) in std::mem::take(&mut self.editor.chat.files) {
            self.agent_file(id, &path);
        }
        let now = ctx.input(|i| i.time);
        for id in std::mem::take(&mut self.editor.chat.tested) {
            if let Some(d) = self.docs.get_mut(&id) {
                d.answered(now);
            }
        }
        for a in std::mem::take(&mut self.editor.chat.alerts) {
            self.alert(ctx, a);
        }
        let awake = match crate::prefs::get().keep_awake {
            KeepAwake::Off => false,
            KeepAwake::Working => self.editor.chat.working(),
            KeepAwake::Always => true,
        };
        if let Err(e) = self.awake.set(awake) {
            self.notify(e);
        }
        // Every agent turn ends in a version of the design's folder.
        for turn in std::mem::take(&mut self.editor.chat.turns_done) {
            let (design, thread, end, from) = (turn.design, turn.thread, turn.turn, turn.from.clone());
            self.save_turn(turn);
            // What it changed can be looked at and taken back.
            let folder = self.projects.iter().find(|p| p.id == design).and_then(|p| p.file.as_ref()).and_then(|f| f.parent());
            if let (Some(from), Some(to)) = (from, folder.and_then(crate::vcs::head))
                && from != to
            {
                self.editor.chat.changed(design, thread, end, from, to);
            }
        }
        if let Some(act) = self.editor.chat.versions.take() {
            crate::history::from_chat(self, act);
        }
        let now = ctx.input(|i| i.time);
        // A turn that built its design says what that holds, once the build is in.
        if self.editor.chat.waits_for_strength() {
            let (docs, projects) = (&self.docs, &self.projects);
            self.editor.chat.strengths(now, |design| {
                let busy = docs.get(&design).is_some_and(|d| d.building().is_some());
                let p = projects.iter().find(|p| p.id == design).filter(|_| !busy)?;
                // (A last build with errors has no answers: the ones shown are of the one before.)
                if docs.get(&design).and_then(|d| d.latest.as_ref()).is_some_and(|b| b.errors > 0) {
                    return Some(Default::default());
                }
                Some((crate::simulation::held(p.model), crate::simulation::told(p.model)))
            });
            ctx.request_repaint_after(std::time::Duration::from_millis(250));
        }
        if let (Some(case), Some(design)) = (self.editor.chat.open_case.take(), self.active) {
            self.editor.go("simulation");
            self.editor.model.deck.unfold();
            self.editor.simulation.open_case(design, case.as_deref(), now);
        }
        if let (Some(group), Some(design)) = (self.editor.chat.open_check.take(), self.active) {
            self.editor.go("simulation");
            self.editor.model.deck.unfold();
            self.editor.simulation.open_check(design, group, now);
        }
        self.save_chats(now);
        // The tour is over Home: it shows designs of its own as the editor does, with the editor's
        // own state of what is open and where.
        if let Some(st) = &mut self.tutorial {
            st.behind = self.active.take().or(st.behind);
        }
        // A captured old page starts its transition this frame.
        self.vt_begin(ctx);
        let t = self.theme(ctx);
        widgets::set_theme(ctx, t);
        apply_visuals(ctx, &t);
        // Entering a page replays its mount animations (Drive's rise, the
        // editor's canvas fade-in, ...), as the old app remounted it.
        if self.shown != Some(self.active) {
            let now = ctx.input(|i| i.time);
            if self.active.is_none() {
                self.home.start = None;
            } else {
                self.editor.mounted_at = now;
            }
            self.shown = Some(self.active);
        }

        {
            let ui = root;
            window_shadow(ctx);
            ui.painter().rect_filled(ui.max_rect(), widgets::cr(widgets::page_radius(ctx)), t.bg);
            let page = |app: &mut App, ui: &mut egui::Ui| {
                if app.active.is_some() {
                    editor::show(app, ui);
                } else {
                    home::show(app, ui);
                }
            };
            match self.vt_root_transform(ctx) {
                Some(tf) => {
                    ui.with_visual_transform(tf, |ui| page(self, ui));
                }
                None => page(self, ui),
            }
        }

        // A modal's backdrop: the page just painted, blurred (only when it changed).
        // (The tour has a plain shadow, no blur.)
        if self.settings.is_some() || self.rename.is_some() || self.assemble.is_some() || self.import.is_some() || self.closing.is_some() || self.editor.chat.viewing() {
            if let (Some(rs), Some(r)) = (&self.rs, &self.renderer) {
                self.page_blur.update(ctx, rs, &r.blur, root_layer);
            }
        } else {
            self.page_blur.idle();
        }

        self.menus(ctx);
        if self.settings.is_some() {
            settings::show(self, ctx);
        }
        if self.assemble.is_some() {
            crate::assemble::dialog::show(self, ctx);
        }
        if self.import.is_some() {
            crate::import::show(self, ctx);
        }
        if let Some(st) = &mut self.rename {
            match crate::rename::show(ctx, st, &t) {
                Some(crate::rename::RenameResult::Save(title)) if st.chat.is_some() => {
                    self.editor.chat.rename(st.project, st.chat.unwrap_or_default(), title);
                }
                Some(crate::rename::RenameResult::Save(title)) => {
                    let id = st.project;
                    if let Some(doc) = self.docs.get_mut(&id) {
                        let _ = doc.set_description(&title, ctx.input(|i| i.time));
                    }
                    if let Some(p) = self.projects.iter_mut().find(|p| p.id == id) {
                        p.title = title;
                    }
                }
                Some(crate::rename::RenameResult::Close) => self.rename = None,
                None => {}
            }
        }
        if let Some(mut st) = self.tutorial.take() {
            match crate::tutorial::show(ctx, &mut st, self) {
                crate::tutorial::TutorialOutcome::None => self.tutorial = Some(st),
                crate::tutorial::TutorialOutcome::Closed => {
                    set_tutorial_seen();
                    self.active = st.behind.filter(|id| self.tabs.contains(id));
                }
            }
        }
        crate::chat::pictures::show(self, ctx);
        home::poll_pick(self, ctx);
        self.saving_ui(ctx);
        self.toast_ui(ctx);
        self.vt_overlay(ctx);
        chrome::resize_edges(ctx);
        if ctx.input(|i| i.modifiers.command && i.key_pressed(egui::Key::Comma)) {
            self.settings = Some(Default::default());
        }

        // (Once opened files have built, so acts can reach their parts and joints.)
        if self.frame >= 32 && !self.acts.is_empty() && self.docs.values().all(|d| d.latest.is_some() && d.building().is_none()) {
            // `wait:ms`: the acts after it come that much later.
            let (now, held) = (ctx.input(|i| i.time), egui::Id::NULL.with("acts-held"));
            while !self.acts.is_empty() && ctx.data(|d| d.get_temp::<f64>(held)).is_none_or(|t| now >= t) {
                let a = self.acts.remove(0);
                match a.strip_prefix("wait:").and_then(|ms| ms.parse::<f64>().ok()) {
                    Some(ms) => {
                        ctx.data_mut(|d| d.insert_temp(held, now + ms / 1000.0));
                    }
                    None => self.act(ctx, &a),
                }
            }
        }
        self.keep_scale(ctx);
        // Screenshot harness. Screens smaller than the 1560×980 window clamp it, so
        // zoom until the window is that large at the app's scale, matching the reference shots.
        if let Some(shot) = &mut self.shot {
            // A screen too short for 980pt at that zoom would clip the window's
            // height, so zoom out to fit both and size the window to 1560×980.
            let px = ctx.content_rect().size() * ctx.pixels_per_point();
            // (`PLOCEUS_WINDOW=1036x660` for another size.)
            let size = std::env::var("PLOCEUS_WINDOW").ok().and_then(|v| v.split_once('x').and_then(|(w, h)| Some(vec2(w.parse().ok()?, h.parse().ok()?)))).unwrap_or(vec2(1560.0, 980.0));
            let want = (px.x / size.x).min(px.y / size.y) * scale();
            if (ctx.pixels_per_point() - want).abs() > 0.002 && (self.frame < 30 || self.sized_for != scale()) {
                ctx.set_pixels_per_point(want);
            }
            self.sized_for = scale();
            let filming = self.film.is_some();
            if self.frame == 12 || self.frame == 24 {
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(size / scale()));
            }
            // Mount animations (up to ~0.9s for Drive's staggered rise) finish first.
            // `PLOCEUS_SHOT_DELAY=s` waits longer (a page loading in the Browser tab),
            // `PLOCEUS_SHOT_MS` holds the shot (for scripted input; with several times,
            // `out-0.png`, `out-1.png`, … are taken at each in one run), and it waits for
            // any `.weave` build still running (not with `PLOCEUS_SHOT_BUSY`: how that looks),
            // and `PLOCEUS_SHOT_AFTER=s` after it for what is worked out from what it built.
            let wait = std::env::var("PLOCEUS_SHOT_DELAY").ok().and_then(|v| v.parse().ok()).unwrap_or(1.4);
            let holds: Vec<f64> = std::env::var("PLOCEUS_SHOT_MS").ok().map(|v| v.split(',').filter_map(|x| x.trim().parse::<f64>().ok()).map(|ms| ms / 1000.0).collect()).unwrap_or_default();
            let hold = holds.get(shot.requested).copied().unwrap_or(0.0);
            let elapsed = ctx.input(|i| i.time) - self.started;
            let settled = (elapsed > wait || (widgets::freeze().is_some() && wait <= 1.4)) && elapsed >= hold;
            let building = std::env::var_os("PLOCEUS_SHOT_BUSY").is_none() && self.docs.values().any(|d| d.building().is_some() || d.latest.is_none());
            let after = std::env::var("PLOCEUS_SHOT_AFTER").ok().and_then(|v| v.parse().ok()).unwrap_or(0.0);
            if building {
                shot.built = elapsed;
            }
            if !filming && self.frame > 40 && settled && !building && elapsed >= shot.built + after && self.vt_pending.is_none() && shot.requested < holds.len().max(1) {
                let path = if holds.len() > 1 { shot.path.replace(".png", &format!("-{}.png", shot.requested)) } else { shot.path.clone() };
                shot.requested += 1;
                let done = shot.done.clone();
                let c = ctx.clone();
                ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::ScreenshotCallback::new(move |img| {
                    let [w, h] = img.resolution();
                    let bytes: Vec<u8> = img.pixels().iter().flat_map(|c| c.to_array()).collect();
                    image::save_buffer(&path, &bytes, w as u32, h as u32, image::ColorType::Rgba8).expect("save screenshot");
                    done.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                    c.request_repaint();
                })));
            }
            if !filming && shot.done.load(std::sync::atomic::Ordering::SeqCst) >= holds.len().max(1) {
                self.leaving.0 = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            ctx.request_repaint();
        }
        self.film(ctx);
        // Scripted input and the timed exit wake the app even when nothing animates.
        let now = ctx.input(|i| i.time);
        let exit = std::env::var("PLOCEUS_EXIT_MS").ok().and_then(|v| v.parse::<f64>().ok()).map(|ms| ms / 1000.0);
        if let Some(next) = self.input.first().map(|(t, _)| *t).into_iter().chain(exit).reduce(f64::min) {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64((next - now).max(0.0)));
        }
        let _ = (Rect::NOTHING, Sense::hover());
    }
}

/// Where a design's chats are kept: beside its file, `.ploceus/<file>.chats.json`
/// (they travel with the folder).
pub fn chats_path(file: &std::path::Path) -> std::path::PathBuf {
    let name = file.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    file.parent().unwrap_or(std::path::Path::new(".")).join(".ploceus").join(format!("{name}.chats.json"))
}

fn save_chats(file: &std::path::Path, chats: &serde_json::Value) {
    let path = chats_path(file);
    let empty = chats["threads"].as_array().is_none_or(|t| t.is_empty());
    if empty && !path.exists() {
        return;
    }
    let _writing = crate::chat::storage::writing();
    let tmp = path.with_extension("json.tmp");
    let r = std::fs::create_dir_all(path.parent().unwrap())
        .and_then(|_| std::fs::write(&tmp, serde_json::to_string_pretty(chats).unwrap_or_default()))
        .and_then(|_| std::fs::rename(&tmp, &path));
    if let Err(e) = r {
        eprintln!("ploceus-build: can't save the chats to {}: {e}", path.display());
    }
}

#[cfg(test)]
mod scale_tests {
    use super::*;

    #[test]
    fn the_keys_step_the_scale_and_stop_at_the_ends() {
        let ctx = Context::default();
        let press = |key: egui::Key| {
            let modifiers = egui::Modifiers { command: true, ctrl: !cfg!(target_os = "macos"), mac_cmd: cfg!(target_os = "macos"), ..Default::default() };
            ctx.begin_pass(egui::RawInput { events: vec![egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers }], ..Default::default() });
            scale_keys(&ctx);
            ctx.end_pass().textures_delta.clear();
            crate::prefs::get().scale
        };
        use egui::Key::{Equals, Minus, Num0, Plus};
        assert_eq!([Plus, Equals, Num0, Minus].map(press), [110, 125, 100, 90]);
        assert_eq!((0..9).map(|_| press(Minus)).last(), Some(80));
        assert_eq!((0..9).map(|_| press(Plus)).last(), Some(175));
        assert_eq!(press(Num0), 100);
        assert!((scale() - SCALE).abs() < 1e-6);
    }
}
