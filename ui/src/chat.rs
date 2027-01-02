//! Chat side pane and composer, laid out like Claude Code's desktop app: your
//! messages as tinted blocks, replies as plain prose, and the work in between
//! as quiet lines that open on click. A run of research calls folds into one
//! summary ("Read a file, rendered a view ›"); each file change gets its own
//! line with its +/− counts and opens to a highlighted diff; commands and other
//! calls open to an IN / OUT card; thinking shows as "Thought for 9s ›". While
//! Ploceus works, a status line (a turning spark, a shimmering verb, the time)
//! closes the transcript and Esc stops it. The chat list (`ThreadBar.svelte`),
//! model picker keeps the old app's design.
//!
//! Each design keeps its chats here. Sending a message runs Ploceus's real agent
//! (the user's own Claude Code, Codex or Antigravity, `agent.rs`) in the design's folder and
//! streams its thinking, tool calls and reply into the chat; its builds refresh
//! the model. Screenshot scenes (`PLOCEUS_SCENE`) play a short scripted run instead
//! of the agent.

use std::collections::{HashMap, HashSet};
use std::f32::consts::{FRAC_PI_2, TAU};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use egui::text::{LayoutJob, TextFormat, TextWrapping};
use egui::{Align2, Color32, CornerRadius, CursorIcon, FontId, Galley, Id, Painter, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};

mod after;
mod around;
pub(crate) mod attachments;
mod pane;
pub(crate) use papers::cover;
pub(crate) use pane::Preview;
mod papers;
mod sheet;
pub(crate) mod storage;
mod build;
mod capture;
pub(crate) mod found;
mod install;
mod list;
pub(crate) mod part;
pub(crate) mod pictures;
pub(crate) mod replies;
mod plan;
mod play;
mod shows;
mod sims;
mod steps;
mod replay;
mod strength;
pub use after::Versions;
use around::Around;
use attachments::{Draft, Sent, Source, Upload};
use build::Built;
use crate::agent;
use crate::alerts::Chime;
use crate::providers::Providers;
use crate::app::App;
use crate::icons::{self, icon};
use crate::theme::{Theme, alpha, hex, mix, mono, sans};
use crate::widgets::{self, Pill, cr, galley, galley_elide, galley_ls, lerp_color, put, theme};

// ================================================================ data

#[derive(Clone, Copy, PartialEq)]
enum Status {
    Running,
    Done,
}

#[derive(Clone)]
struct Check {
    name: &'static str,
    value: &'static str,
    target: &'static str,
}

#[derive(Clone)]
enum Item {
    /// `steer`: a message sent while Ploceus worked ("pending" / "delivered"). ("queued": one that
    /// an earlier version of the app held back, and never sent.)
    User { id: u64, text: String, attachments: Arc<[Sent]>, steer: Option<&'static str> },
    Assistant { id: u64, text: String },
    Thinking { id: u64, text: String, seconds: u32, streaming: bool, started: f64 },
    /// `writing`: the agent is still writing its input (`args` is what there is so far). While it
    /// runs, `output` is the end of what it has printed. `error`: the call failed (its group's
    /// summary line shows a mark).
    /// `built`: for a shell call that builds the design, how that went.
    /// `pictures`: what it showed the agent, by their files' names (`pictures.rs`).
    Tool { id: u64, name: &'static str, label: String, detail: String, status: Status, writing: bool, args: Option<String>, output: Option<String>, error: bool, built: Option<Built>, pictures: Vec<String> },
    Checks { id: u64, items: Vec<Check> },
    /// What the design a turn built was found to hold.
    /// `cases`: its load cases; `sims`: how its simulations came out (none in chats from before).
    Strength { id: u64, cases: Vec<crate::simulation::Held>, sims: Vec<crate::simulation::Told> },
    /// `cost`: what the turn cost (API-equivalent), for real runs; `others`: other
    /// models it used, for the hover text.
    /// The end of a turn: its work folds into one line (`Seg::Worked`). `stopped`: Esc or the
    /// stop button ended it.
    Turn { id: u64, seconds: u32, time: String, model: &'static str, cost: Option<f64>, others: String, stopped: bool },
    /// What Import found in the files, on a card.
    Found { id: u64, card: found::Card },
    /// A view the agent showed.
    Shown { id: u64, show: crate::shows::Show },
    /// Something the user should know: the agent being set up, or an error in plain words.
    Notice { id: u64, text: String, error: bool },
}

#[derive(Clone, Default)]
struct Thread {
    id: u64,
    title: String,
    items: Vec<Item>,
    /// The CLI's session for this chat, "<provider>:<session>" (to resume it).
    session: Option<String>,
    /// When it was last used (unix seconds); none for the sample chats, which are not saved.
    used: Option<i64>,
    /// A turn ended in it while the user was not looking.
    unread: bool,
    /// Commits the app made of what its turns left; the agent's own are among `items`.
    kept: u32,
    /// What the agent is told before anything said in it: where an imported design is from.
    about: Option<String>,
    /// What its last turn did to the design.
    changed: Option<after::Changed>,
    /// What the agent means to do, while it does it.
    plan: Vec<plan::Step>,
}

#[derive(Default)]
struct Design {
    threads: Vec<Thread>,
    /// The chat shown; `None` is the fresh, empty "New chat".
    current: Option<u64>,
}

/// The import window's chat, by the number of a design that is not there.
const IMPORT: u32 = u32::MAX;

/// Something said in the import window: what Ploceus said, with the card under it, or the user.
pub enum Said {
    Ploceus(String, Option<found::Card>),
    User(String),
}

/// What the import window hands over ([`ChatState::imported`]).
pub struct Imported {
    pub title: String,
    pub cad: Vec<PathBuf>,
    /// Pictures, data sheets and notes: they go with the message.
    pub files: Vec<PathBuf>,
    /// What Ploceus said and asked, and what the user answered.
    pub said: Vec<Said>,
    /// The user's last message.
    pub text: String,
    /// For the agent alone.
    pub about: String,
}

/// The composer's place in the import window: its text, and what sending it does.
pub struct ImportBox<'a> {
    pub text: &'a mut String,
    pub placeholder: &'a str,
    pub ready: bool,
    /// The button's word, and whether it is the one to press; none: it is Send.
    pub word: Option<(&'a str, bool)>,
    /// Enter goes on with nothing written.
    pub empty: bool,
    /// Sending it (Enter does) imports: which model finishes the design is asked before that.
    pub last: bool,
}

/// What was pressed in it.
#[derive(Default)]
pub struct Pressed {
    pub send: bool,
    pub add: bool,
}

/// Whether an error is the user's to settle, not the agent's: a sign-in, or a plan's limit.
fn needs_user(text: &str) -> bool {
    let t = text.to_lowercase();
    ["signed in", "sign in", "usage limit", "didn't accept the key", "rate limit", "credit"].iter().any(|w| t.contains(w))
}

/// A run ended by itself, for the app to say so if the user is not looking.
pub struct Alert {
    pub design: u32,
    pub thread: u64,
    pub chime: Chime,
    /// The reply, or what went wrong.
    pub said: String,
}

/// An agent turn that ended: what was asked, what Ploceus answered, and on which model.
pub struct TurnDone {
    pub design: u32,
    pub thread: u64,
    pub prompt: String,
    pub reply: String,
    pub model: String,
    pub stopped: bool,
    /// Its end in the chat, and the version the design was at before it.
    pub turn: u64,
    pub from: Option<String>,
}

/// Ploceus working in one chat: the agent (`live`), or a fake run in screenshot scenes.
struct Run {
    design: u32,
    thread: u64,
    started: f64,
    stage: u8,
    live: bool,
}

/// One chat's agent: its sidecar and what its stream is filling in.
#[derive(Default)]
struct Live {
    /// Keep staged originals until the sidecar has taken delivery.
    uploads: Vec<Upload>,
    session: Option<agent::Session>,
    /// Messages waiting for the sidecar (set up and started on first use).
    queue: Vec<serde_json::Value>,
    /// The CLI's session, to resume it in a new sidecar.
    session_id: Option<String>,
    /// The reply and the thinking being streamed in (their items).
    text: Option<u64>,
    thinking: Option<u64>,
    /// Tool call id → its item; message uuid → its item.
    tools: HashMap<String, u64>,
    users: HashMap<String, u64>,
    /// The model the turn runs on, for its footer.
    model: &'static str,
    /// Stopped: what is left of the turn is dropped until its result.
    stopping: bool,
    /// The setup note was shown in this chat.
    noted: bool,
    /// The run's cost so far and the models it used (most costly first).
    run_cost: Option<f64>,
    run_models: Vec<String>,
    /// The version the design was at when the turn began.
    from: Option<String>,
}

/// The model picker while it is open.
struct Picker {
    opened: f64,
    /// 0 is the models used lately; the providers follow, in their order.
    tab: usize,
    query: String,
    /// The row the arrow keys are on.
    at: Option<usize>,
    /// The tallest its list has been: it grows and does not shrink, so that the tabs over it
    /// stay under the pointer.
    tall: f32,
    /// The models that later ones replaced are listed too.
    more: bool,
    more_at: f64,
    /// It asks who finishes an import: picking marks one, and its button goes on with that.
    import: bool,
}

impl Picker {
    fn new(opened: f64) -> Self {
        Self { opened, tab: 0, query: String::new(), at: None, tall: 0.0, more: false, more_at: 0.0, import: false }
    }
}

pub struct ChatState {
    /// Showing the list of chats (ThreadBar overview) instead of one chat.
    pub list: bool,
    /// How far the chat is from its place at the side to being alone in the window, where it has no header.
    pub wide: f32,
    designs: HashMap<u32, Design>,
    text: String,
    /// What a button elsewhere put there last.
    suggested: String,
    /// The design whose message goes by itself, once the files with it are in.
    handed: Option<(u32, String)>,
    /// "<provider>:<model>" (`providers::Model::id`).
    model: String,
    /// By the CLIs' name for it. The model picked may not have it: `effort_now`.
    effort: String,
    /// Models messages were sent with, the latest first.
    recent: Vec<String>,
    capture: Option<capture::Capture>,
    drafts: HashMap<(u32, Option<u64>), Draft>,
    /// The chat box had focus last frame. egui drops focus at the start of the frame that
    /// sees Esc, so "Esc stops Ploceus" asks about the frame before.
    had_focus: bool,
    picker: Option<Picker>,
    /// A screenshot or a part was attached just now: the chat is to be seen, if it was put away.
    pub(crate) shot: bool,
    /// What the agent looked at in the chat shown.
    shelf: pictures::Shelf,
    run: Option<Run>,
    /// Expanded disclosures (work, tool groups, actions, thinking, checks).
    open: HashSet<String>,
    next_id: u64,
    /// The chat column's mount: (design, list shown) and when it mounted, for
    /// the slide between chat and overview (`show-list` / `show-chat`).
    mount: Option<(u32, bool)>,
    mounted_at: f64,
    /// When each element of the chat column appeared (CSS animations play on
    /// insertion). Cleared when the column remounts.
    seen: HashMap<String, f64>,
    /// The same for the composer, which stays mounted.
    seen_c: HashMap<String, f64>,
    menus_done: bool,
    list_at: Option<f64>,
    thread_done: bool,
    /// The build a screenshot scene plays.
    scene_build: Option<build::Scene>,
    /// Start the chat scrolled to the top (a screenshot scene).
    scene_top: bool,
    /// A message was just sent, or the arrow pressed: glide the chat to the bottom.
    glide_req: bool,
    /// The glide under way: when it started and the offset it started from.
    glide: Option<(f64, f32)>,
    /// Last frame's scroll offset and its largest value.
    scroll: (f32, f32),
    /// Each chat's agent, by (design, chat); chat 0 is a new chat not sent yet.
    live: HashMap<(u32, u64), Live>,
    /// Folders made for designs that had no file when the agent first ran.
    folders: HashMap<u32, PathBuf>,
    /// Files the agent built or wrote, by design: the app opens or refreshes them.
    pub files: Vec<(u32, PathBuf)>,
    /// Designs whose checks the agent ran: what they say is known now.
    pub tested: Vec<u32>,
    /// The designs' text where it is not in their files, which an agent that starts on one is to have;
    /// and those one has started on since.
    pub unsaved: HashMap<u32, (PathBuf, String)>,
    pub began: Vec<u32>,
    /// Agent turns that ended, for the app to save as versions.
    pub turns_done: Vec<TurnDone>,
    /// Turns whose design is still to say what it holds.
    due: Vec<strength::Due>,
    /// What is being simulated of the design shown.
    sims: sims::Sims,
    /// A simulation clicked in a chat: shown in Checks.
    pub open_check: Option<crate::simulation::Group>,
    /// A view the agent showed, to open again.
    pub open_show: Option<crate::shows::Show>,
    /// What it showed that is still to be opened; when the user last asked for something, and when
    /// the agent last wrote a file.
    shows: Vec<shows::Due>,
    asked: f64,
    wrote: f64,
    /// The model's joints and its section, while the chat is drawn.
    lent: Option<crate::assembly::Lent>,
    /// What the checks it showed found, by their place in the chat, and of which build.
    briefs: HashMap<u64, (Arc<crate::real::Build>, crate::simulation::Brief)>,
    /// The numbers it has sliders for, the same, and the text they are of.
    sizes: HashMap<u64, (String, Vec<crate::model_view::hand::sizes::Size>)>,
    pub alerts: Vec<Alert>,
    /// The agent is to go on: after an error, or where it was stopped.
    go_on: bool,
    /// What is to be done with the design's versions, for the app.
    pub versions: Option<Versions>,
    /// The chat last drawn with Ploceus at work in it, and on which pass: a turn that ends
    /// in view folds its work away, one from before is folded already.
    watched: Option<(u64, u64)>,
    /// Each design's file as last shown, for messages that go while it is not.
    paths: HashMap<u32, Option<PathBuf>>,
    /// Screenshot scenes play the fake run instead of the agent.
    fake: bool,
    /// The CLIs the agent can run on, and what they offer.
    pub providers: Providers,
    /// An agent is to be connected: the app opens Settings.
    pub open_settings: bool,
    /// Designs whose chats changed since saved, and when each was last saved.
    dirty: HashSet<u32>,
    /// Chats whose cards have been given their pictures, or have none to give.
    pictured: HashSet<(u32, u64)>,
    /// The chat a right click in the list opened its menu for.
    menu_for: Option<(u32, u64)>,
    /// What is searched for in the list, while its search is open, and whether that field had
    /// focus last frame.
    find: Option<String>,
    find_focus: bool,
    saved_at: HashMap<u32, f64>,
}

impl Default for ChatState {
    fn default() -> Self {
        Self::new(std::env::var_os("PLOCEUS_SCENE").is_some())
    }
}

impl ChatState {
    fn new(fake: bool) -> Self {
        let providers = Providers::new(fake);
        // (A choice from before there were providers names a model of Claude's alone.)
        let saved = crate::access::choice().filter(|_| !fake);
        let model = saved.as_ref().map(|c| &c.model).and_then(|m| if m.contains(':') { Some(m.clone()) } else { Some(format!("claude:{m}")) }).filter(|m| providers.list.iter().any(|p| m.starts_with(&format!("{}:", p.id))));
        Self {
            menu_for: None,
            find: None,
            find_focus: false,
            list: false,
            wide: 0.0,
            designs: HashMap::new(),
            text: String::new(),
            suggested: String::new(),
            handed: None,
            model: model.unwrap_or_else(|| "claude:sonnet".into()),
            providers,
            open_settings: false,
            effort: saved.as_ref().map(|c| c.effort.clone()).unwrap_or_else(|| "medium".into()),
            recent: saved.map(|c| c.recent).unwrap_or_default(),
            capture: None,
            drafts: HashMap::new(),
            had_focus: false,
            picker: None,
            shot: false,
            shelf: Default::default(),
            run: None,
            open: HashSet::new(),
            next_id: 1000,
            mount: None,
            mounted_at: 0.0,
            seen: HashMap::new(),
            seen_c: HashMap::new(),
            menus_done: false,
            list_at: None,
            thread_done: false,
            scene_build: None,
            scene_top: false,
            glide_req: false,
            glide: None,
            scroll: (0.0, 0.0),
            live: HashMap::new(),
            folders: HashMap::new(),
            unsaved: HashMap::new(),
            began: vec![],
            files: vec![],
            tested: vec![],
            turns_done: vec![],
            due: vec![],
            sims: Default::default(),
            open_check: None,
            open_show: None,
            shows: vec![],
            asked: f64::NEG_INFINITY,
            wrote: f64::NEG_INFINITY,
            lent: None,
            briefs: HashMap::new(),
            sizes: HashMap::new(),
            alerts: vec![],
            go_on: false,
            versions: None,
            watched: None,
            paths: HashMap::new(),
            fake,
            dirty: HashSet::new(),
            pictured: HashSet::new(),
            saved_at: HashMap::new(),
        }
    }
}

/// The efforts in order, by the CLIs' names for them and ours. A model lists its own
/// (`providers::Model::efforts`), and one not known here goes last, under its own name.
const EFFORTS: [(&str, &str); 9] = [
    ("none", "None"), ("minimal", "Minimal"), ("low", "Low"), ("medium", "Medium"), ("high", "High"), ("xhigh", "Extra high"), ("max", "Max"), ("ultra", "Ultra"), ("persistent", "Persistent"),
];
/// What to offer for a model whose CLI does not say (a custom endpoint's).
const USUAL_EFFORTS: [&str; 4] = ["low", "medium", "high", "xhigh"];

fn effort_name(id: &str) -> String {
    EFFORTS.iter().find(|e| e.0 == id).map_or_else(
        || {
            let mut c = id.chars();
            c.next().map(|h| h.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
        },
        |e| e.1.to_string(),
    )
}

/// How many models the picker's first tab remembers.
const RECENT: usize = 5;
/// How much of a chat a new session is told, when it cannot pick up the one before (characters).
const HISTORY: usize = 24_000;

/// What was said in a chat so far, for a session that starts new in it: another provider's, or in
/// place of one that is gone. The latest part, when it is long.
fn history(items: &[Item]) -> String {
    let said: Vec<String> = items
        .iter()
        .filter_map(|i| match i {
            Item::User { steer: Some("queued"), .. } => None,
            Item::User { text, .. } if !text.trim().is_empty() => Some(format!("User: {}", text.trim())),
            Item::Assistant { text, .. } if !text.trim().is_empty() => Some(format!("Assistant: {}", text.trim())),
            _ => None,
        })
        .collect();
    let all = said.join("\n\n");
    match all.chars().count().checked_sub(HISTORY) {
        Some(over) if over > 0 => format!("[…]\n{}", all.chars().skip(over).collect::<String>()),
        _ => all,
    }
}

impl ChatState {
    pub fn suggest(&mut self, prompt: &str) {
        self.list = false;
        // (Asked for once more, or for something else, before it was sent: not both.)
        if !self.suggested.is_empty() && self.text.ends_with(&self.suggested) {
            self.text.truncate(self.text.len() - self.suggested.len());
            self.text.truncate(self.text.trim_end().len());
        }
        if !self.text.is_empty() {
            self.text.push('\n');
        }
        self.text.push_str(prompt);
        self.suggested = prompt.into();
    }

    /// The chat of the import window becomes the first one of `design`, the design it made: the
    /// files, what Ploceus said of them, and then what the user wrote, which goes to the agent once
    /// the files with it are in.
    pub fn imported(&mut self, ctx: &egui::Context, design: u32, chat: Imported) {
        let [thread, user] = std::array::from_fn(|_| self.id());
        let mut items = vec![Item::User { id: user, text: String::new(), attachments: chat.cad.iter().map(|f| Sent::file(f)).collect(), steer: None }];
        for s in chat.said {
            match s {
                Said::Ploceus(text, card) => {
                    items.push(Item::Assistant { id: self.id(), text });
                    items.extend(card.map(|card| Item::Found { id: self.id(), card }));
                }
                Said::User(text) => items.push(Item::User { id: self.id(), text, attachments: vec![].into(), steer: None }),
            }
        }
        let used = (!self.fake).then(agent::unix_now);
        let d = self.design(design);
        d.threads.push(Thread { id: thread, title: title_of(&chat.title), items, used, about: Some(chat.about), ..Default::default() });
        d.current = Some(thread);
        let mut draft = self.drafts.remove(&(IMPORT, None)).unwrap_or_default();
        if !chat.files.is_empty() {
            draft.load(ctx, Some(chat.files.into_iter().map(Source::File).collect()));
        }
        self.drafts.insert((design, Some(thread)), draft);
        self.dirty.insert(design);
        self.list = false;
        self.handed = Some((design, chat.text));
        ctx.request_repaint();
    }

    /// The import window was closed: what was put in its box goes.
    pub fn import_closed(&mut self) {
        self.drafts.remove(&(IMPORT, None));
        self.picker = None;
    }

    #[cfg(test)]
    pub fn fixed_agents(&mut self) {
        self.providers = crate::providers::Providers::new(true);
        self.model = "claude:sonnet".into();
    }

    /// A picture is open, large, over the app.
    pub fn viewing(&self) -> bool {
        self.shelf.viewing()
    }

    /// The model picker is open.
    pub fn picking(&self) -> bool {
        self.picker.is_some()
    }

    /// Another model or effort for new messages, kept for the next time.
    fn pick(&mut self, model: String, effort: String) {
        (self.model, self.effort) = (model, effort);
        self.keep_choice();
    }

    fn keep_choice(&self) {
        if self.fake || cfg!(test) {
            return;
        }
        let c = crate::access::Choice { model: self.model.clone(), effort: self.effort.clone(), recent: self.recent.clone() };
        if let Err(e) = crate::access::save_choice(&c) {
            eprintln!("[agent] {e}");
        }
    }

    /// A message goes to the model picked: it leads the ones used lately.
    fn used_model(&mut self) {
        if self.recent.first() != Some(&self.model) {
            self.recent.retain(|m| *m != self.model);
            self.recent.insert(0, self.model.clone());
            self.recent.truncate(RECENT);
            self.keep_choice();
        }
    }

    /// The efforts the picked model can run with, lowest first: none for one that has no choice.
    fn efforts(&self) -> Vec<String> {
        let mut e: Vec<String> = match self.providers.model(&self.model).and_then(|m| m.efforts.clone()) {
            Some(e) => e,
            None => USUAL_EFFORTS.map(String::from).to_vec(),
        };
        e.sort_by_key(|id| EFFORTS.iter().position(|x| x.0 == id).unwrap_or(EFFORTS.len()));
        e
    }

    /// The effort the next message runs with: the one picked, or the model's usual one when it
    /// does not have that (the pick is kept for models that do). None where there is no choice.
    fn effort_now(&self) -> Option<String> {
        let can = self.efforts();
        let usual = self.providers.model(&self.model).and_then(|m| m.usual_effort.clone());
        [Some(self.effort.clone()), usual, Some("medium".into()), can.first().cloned()].into_iter().flatten().find(|e| can.contains(e))
    }

    /// The models a tab of the picker lists.
    fn listed(&self, tab: usize) -> Vec<String> {
        if tab > 0 {
            return self.providers.list.get(tab - 1).filter(|p| p.connected()).map(|p| p.models.iter().map(|m| m.id.clone()).collect()).unwrap_or_default();
        }
        // (The one picked is there from the start, before anything was sent to it.)
        let mut l: Vec<String> = self.recent.iter().filter(|m| self.providers.has(m)).cloned().collect();
        if !l.contains(&self.model) && self.providers.has(&self.model) {
            l.insert(0, self.model.clone());
        }
        l
    }

    /// Keep to a model that can be used: never one whose agent is not connected, or that its CLI
    /// stopped offering, while there is another.
    fn settle_model(&mut self) {
        use crate::providers::State;
        let p = self.providers.of(&self.model);
        let other = if p.connected() && self.providers.label(&self.model).is_none() {
            p.models.iter().find(|m| m.default).or(p.models.first()).map(|m| m.id.clone())
        } else if !p.connected() && p.state != State::Checking {
            self.recent.iter().find(|m| self.providers.has(m)).cloned().or_else(|| self.providers.first_choice().map(String::from))
        } else {
            None
        };
        if let Some(m) = other {
            self.model = m;
        }
    }

    /// A sign-in changed: sidecars that are not working end, so the next message starts one
    /// with the new sign-in.
    fn restart_idle(&mut self) {
        let busy = self.run.as_ref().map(|r| (r.design, r.thread));
        for (key, live) in self.live.iter_mut() {
            if Some(*key) != busy && live.queue.is_empty() {
                live.session = None;
            }
        }
    }

    /// An agent is working now, in any design.
    pub fn working(&self) -> bool {
        self.run.is_some()
    }

    /// Chat `thread` of `design` is the one on show in it.
    pub fn shows(&self, design: u32, thread: u64) -> bool {
        !self.list && self.designs.get(&design).is_some_and(|d| d.current == Some(thread))
    }

    /// Show chat `thread` of `design` (History's "Open in chat"); false when it is gone.
    pub fn open_thread(&mut self, design: u32, thread: u64) -> bool {
        let d = self.design(design);
        if !d.threads.iter().any(|t| t.id == thread) {
            return false;
        }
        d.current = Some(thread);
        self.list = false;
        true
    }

    fn design(&mut self, id: u32) -> &mut Design {
        self.designs.entry(id).or_default()
    }

    fn id(&mut self) -> u64 {
        self.next_id += 1;
        self.next_id
    }

    fn running_in(&self, design: u32, thread: Option<u64>) -> bool {
        self.run.as_ref().is_some_and(|r| r.design == design && Some(r.thread) == thread)
    }

    /// Show file `n` of `files` large, grown out of its card at `from`.
    pub(crate) fn look_at(&mut self, ctx: &egui::Context, files: Vec<PathBuf>, n: usize, from: Rect) {
        let all: Vec<_> = files.into_iter().map(|path| pictures::Media { name: path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(), path }).collect();
        self.shelf.open(ctx, all[n].clone(), Some(all), from, 14.0);
    }

    /// Whether the file whose picture is at `from` is shown large, and not there.
    pub(crate) fn away(&self, path: &Path, from: Rect) -> bool {
        self.shelf.away(path, from)
    }

    /// Whether something is shown large, and has the keys.
    pub(crate) fn viewing_large(&self) -> bool {
        self.shelf.viewing()
    }

    /// Send `text` in the shown chat; a new chat becomes a thread of its own.
    /// While Ploceus works in it, the message steers it instead. `file` is the
    /// design's `.weave` file (the agent works in its folder); without one the
    /// agent gets a new folder and its `design.weave` becomes the design's file.
    fn send(&mut self, design: u32, text: String, now: f64, file: Option<&Path>) {
        let current = self.design(design).current;
        let folder = match file {
            Some(f) => f.parent().map(Path::to_path_buf),
            None if self.fake => None,
            None => Some(self.folders.entry(design).or_insert_with(crate::saving::new_folder).clone()),
        };
        let sent = self.take_attachments((design, current), folder.as_deref());
        self.list = false;
        self.glide_req = true;
        self.send_in(design, current, text, sent, now, file);
    }

    /// Send `text` in chat `current` of `design`, whichever is shown.
    fn send_in(&mut self, design: u32, current: Option<u64>, text: String, sent: (Arc<[Sent]>, Vec<Upload>, Vec<serde_json::Value>), now: f64, file: Option<&Path>) {
        let id = self.id();
        let tid = self.id();
        let steering = self.running_in(design, current);
        self.asked = now;
        let (attachments, uploads, files) = sent;
        let fake = self.fake;
        let d = self.design(design);
        let thread = match current {
            Some(t) => t,
            None => {
                let subject = if text.is_empty() { attachments.first().map_or("New chat", |a| a.name.as_str()) } else { &text };
                d.threads.push(Thread { id: tid, title: title_of(subject), items: vec![], session: None, used: None, ..Default::default() });
                d.current = Some(tid);
                tid
            }
        };
        let Some(th) = d.threads.iter_mut().find(|t| t.id == thread) else { return };
        let before = if steering { String::new() } else { [th.about.clone().unwrap_or_default(), history(&th.items)].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join("\n\n") };
        let undone = after::told_of_undo(th);
        th.items.push(Item::User { id, text: text.clone(), attachments, steer: steering.then_some("pending") });
        let saved_session = th.session.clone();
        if !fake {
            th.used = Some(agent::unix_now());
            self.dirty.insert(design);
        }
        if self.fake {
            if !steering {
                self.run = Some(Run { design, thread, started: now, stage: 0, live: false });
            }
            return;
        }
        // A new chat's sidecar (started when it opened) is now this thread's.
        if current.is_none()
            && let Some(l) = self.live.remove(&(design, 0))
        {
            self.live.insert((design, thread), l);
        }
        let (cwd, name) = match file {
            Some(f) => (f.parent().map(Path::to_path_buf).unwrap_or_default(), f.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "design.weave".into())),
            None => (self.folders.entry(design).or_insert_with(crate::saving::new_folder).clone(), "design.weave".into()),
        };
        // The agent starts from the design as it is on screen, saved or not.
        if !steering && file.is_some() {
            if let Some((path, text)) = self.unsaved.remove(&design) {
                match std::fs::write(&path, text) {
                    Ok(()) => crate::vcs::edited(&path),
                    Err(e) => self.note((design, thread), &format!("Couldn't write {name}: {e}. Ploceus works from the file as it was."), true),
                }
            }
            self.began.push(design);
        }
        // What the user changed since the last commit is theirs: it is committed before the agent
        // changes anything.
        if !steering && crate::vcs::status(&cwd) == crate::vcs::Repo::Own {
            let mine = crate::vcs::changes(&cwd);
            if !mine.is_empty() && crate::vcs::commit_all(&cwd, &crate::vcs::message(&crate::vcs::by_files(&mine), "", &[])).is_ok() {
                crate::history::bump();
            }
        }
        let from = if steering { None } else { crate::vcs::head(&cwd) };
        let label = crate::real::intern(&self.model_label());
        let effort = self.effort_now().unwrap_or_else(|| "default".into());
        self.used_model();
        let live = self.live.entry((design, thread)).or_default();
        if live.session_id.is_none() {
            live.session_id = saved_session;
        }
        let uuid = agent::uuid();
        live.users.insert(uuid.clone(), id);
        live.uploads.extend(uploads);
        live.model = label;
        if !steering {
            live.from = from;
        }
        let chat = format!("{design}/{thread}");
        crate::agent_tools::works_with(&chat, label);
        crate::browser_setup::new_message(&chat);
        live.stopping = false;
        live.queue.push(serde_json::json!({
            "type": "user",
            "text": format!("{}{text}", undone.unwrap_or_default()),
            "attachments": files,
            "uuid": uuid,
            "cwd": cwd,
            "file": name,
            "model": self.model,
            "effort": effort,
            "resume": live.session_id,
            "history": before,
            "chat": chat,
        }));
        if !steering {
            self.run = Some(Run { design, thread, started: now, stage: 0, live: true });
        }
    }

    /// The picked model's name.
    fn model_label(&self) -> String {
        self.providers.label(&self.model).map_or_else(|| model_name(self.model.split_once(':').map_or(self.model.as_str(), |(_, m)| m)), String::from)
    }

    /// A chat is shown: its sidecar starts (and the agent's setup, the first time).
    fn open_chat(&mut self, design: u32, thread: Option<u64>) {
        if !self.fake {
            self.providers.want();
            self.live.entry((design, thread.unwrap_or(0))).or_default();
        }
    }

    /// Start sidecars, send what is to go, and play the agents' events into the chats.
    pub fn poll(&mut self, ctx: &egui::Context) {
        self.providers.poll(ctx);
        self.settle_model();
        if std::mem::take(&mut self.providers.changed) {
            self.restart_idle();
        }
        let now = ctx.input(|i| i.time);
        self.browser_answered(now);
        if self.fake || self.live.is_empty() {
            return;
        }
        let keys: Vec<(u32, u64)> = self.live.keys().copied().collect();
        for key in keys {
            let mut failed = None;
            let mut note = false;
            let live = self.live.get_mut(&key).unwrap();
            if live.session.is_none() {
                match agent::setup() {
                    agent::Setup::Ready => match agent::Session::start(ctx) {
                        Ok(s) => live.session = Some(s),
                        Err(e) => failed = Some(e),
                    },
                    agent::Setup::Missing => agent::ensure_setup(ctx),
                    agent::Setup::Installing(_) => {
                        note = !live.queue.is_empty() && !live.noted;
                        live.noted |= note;
                        ctx.request_repaint_after(std::time::Duration::from_millis(400));
                    }
                    // A failed setup is tried again when a message is sent.
                    agent::Setup::Failed(e) => {
                        if !live.queue.is_empty() {
                            failed = Some(e);
                            agent::ensure_setup(ctx);
                        }
                    }
                }
            }
            if failed.is_some() && live.queue.is_empty() {
                // Nothing waiting: say it when a message is sent.
                failed = None;
            }
            let events = match &mut live.session {
                Some(s) => {
                    for m in live.queue.drain(..) {
                        s.send(&m);
                    }
                    s.poll()
                }
                None => vec![],
            };
            if note {
                self.note(key, "Setting up Ploceus's agent for the first time. Your message goes as soon as it is ready.", false);
            }
            if let Some(e) = failed {
                let live = self.live.get_mut(&key).unwrap();
                live.queue.clear();
                live.uploads.clear();
                self.note(key, &e, true);
                self.end_run(key, now, Some(Chime::Error));
            }
            for ev in events {
                if std::env::var_os("PLOCEUS_AGENT_TRACE").is_some() {
                    let mut short = ev.to_string();
                    if short.len() > 200 {
                        short = short.chars().take(200).collect::<String>() + "…";
                    }
                    eprintln!("[agent {}/{}] {short}", key.0, key.1);
                }
                self.dirty.insert(key.0);
                self.apply(key, ev, now);
            }
        }
    }

    /// An agent that ended its turn to ask for the browser goes on, once the user has said and it
    /// is installed.
    fn browser_answered(&mut self, now: f64) {
        if self.run.is_some() {
            return;
        }
        let Some((chat, has)) = crate::browser_setup::due() else { return };
        let key = chat.split_once('/').and_then(|(d, t)| Some((d.parse().ok()?, t.parse().ok()?)));
        if let Some(key) = key.filter(|&k| self.thread_mut(k).is_some()) {
            let file = self.paths.get(&key.0).cloned().flatten();
            let text = if has { "The browser is installed. Go on." } else { "Go on without the browser." };
            self.send_in(key.0, Some(key.1), text.into(), Default::default(), now, file.as_deref());
        }
        crate::browser_setup::told(&chat, has);
    }

    fn thread_mut(&mut self, key: (u32, u64)) -> Option<&mut Thread> {
        self.designs.get_mut(&key.0).and_then(|d| d.threads.iter_mut().find(|t| t.id == key.1))
    }

    /// An agent is working on `design`.
    /// The design file the agent is writing for `design`, or has just written with a command that
    /// still runs: its name and its text so far.
    pub fn drafting(&self, design: u32) -> Option<(&str, &str)> {
        let run = self.run.as_ref().filter(|r| r.design == design && r.live)?;
        let th = self.designs.get(&design)?.threads.iter().find(|t| t.id == run.thread)?;
        th.items.iter().rev().take(12).find_map(|i| match i {
            Item::Tool { name: "bash" | "build" | "render" | "test", status: Status::Running, args: Some(a), .. } => crate::draft::in_command(a.strip_prefix("$ ")?),
            Item::Tool { name: "write_file", status: Status::Running, args: Some(a), detail, .. } if detail.ends_with(".weave") => Some((detail.as_str(), a.as_str())),
            _ => None,
        })
    }

    /// `PLOCEUS_ACT=writes:x.weave@60`: the agent is writing that file, 60 % of it so far (after
    /// `blank`, for screenshots).
    pub fn writing_scene(&mut self, design: u32, text: &str, now: f64) {
        let thread = self.design(design).current.unwrap_or_else(|| self.id());
        let key = (design, thread);
        if !self.live.contains_key(&key) {
            let ask = Item::User { id: self.id(), text: "Design it for me.".into(), attachments: vec![].into(), steer: None };
            let d = self.design(design);
            d.threads.push(Thread { id: thread, title: "New design".into(), items: vec![ask], ..Default::default() });
            d.current = Some(thread);
            self.live.insert(key, Default::default());
            self.run = Some(Run { design, thread, started: now, stage: 0, live: true });
        }
        let command = format!("cat > design.weave <<'E'\n{text}");
        self.apply(key, serde_json::json!({"type": "tool_use", "id": "t", "name": "mcp__ploceus__shell", "input": {"command": command}, "partial": true}), now);
    }

    /// Where the agent works for a design that has no file yet.
    pub fn folder(&self, design: u32) -> Option<&Path> {
        self.folders.get(&design).map(PathBuf::as_path)
    }

    /// The chat `design` is on has nothing in it.
    pub fn nothing_said(&self, design: u32) -> bool {
        let Some(d) = self.designs.get(&design) else { return true };
        !self.running_in(design, d.current) && d.current.and_then(|id| d.threads.iter().find(|t| t.id == id)).is_none_or(|t| t.items.is_empty())
    }

    pub fn working_on(&self, design: u32) -> bool {
        self.run.as_ref().is_some_and(|r| r.design == design)
    }

    /// Whether anything was said in a design's chats.
    pub fn has_chats(&self, design: u32) -> bool {
        self.designs.get(&design).is_some_and(|d| d.threads.iter().any(|t| !t.items.is_empty()))
    }

    /// The design is closed, or goes elsewhere: its agents stop, and start anew where it is then.
    pub fn leave(&mut self, design: u32, now: f64) {
        if self.working_on(design) {
            self.stop(now);
        }
        self.live.retain(|k, _| k.0 != design);
        self.folders.remove(&design);
    }

    /// A design's chats changed: saved soon (the app writes them beside its file).
    pub fn mark_dirty(&mut self, design: u32) {
        self.dirty.insert(design);
    }

    /// Chats to save now, by design: once a second at most while Ploceus works there.
    pub fn saves(&mut self, now: f64) -> Vec<(u32, serde_json::Value)> {
        let due: Vec<u32> = self
            .dirty
            .iter()
            .copied()
            .filter(|d| !self.run.as_ref().is_some_and(|r| r.design == *d) || self.saved_at.get(d).is_none_or(|t| now - t >= 1.0))
            .collect();
        due.into_iter()
            .map(|d| {
                self.dirty.remove(&d);
                self.saved_at.insert(d, now);
                (d, self.designs.get(&d).map_or_else(|| save_json(&[]), |x| save_json(&x.threads)))
            })
            .collect()
    }

    /// A design's saved chats, read back when its file opens: its latest chat is shown. `made`:
    /// the chat of each commit in its git log, for chats saved before the app counted them.
    pub fn load(&mut self, design: u32, v: &serde_json::Value, made: impl FnOnce() -> Vec<u64>) {
        let mut threads = load_json(v);
        if threads.is_empty() {
            return;
        }
        let old: HashSet<u64> = v["threads"].as_array().into_iter().flatten().filter(|t| t["kept"].is_null()).filter_map(|t| t["id"].as_u64()).collect();
        if !old.is_empty() {
            let made = made();
            for t in threads.iter_mut().filter(|t| old.contains(&t.id)) {
                let all = made.iter().filter(|id| **id == t.id).count() as u32;
                t.kept = all.saturating_sub(list::agents_commits(&t.items));
            }
        }
        let top = threads.iter().flat_map(|t| std::iter::once(t.id).chain(t.items.iter().map(item_id))).max().unwrap_or(0);
        self.next_id = self.next_id.max(top + 1);
        let current = threads.iter().max_by_key(|t| t.used).map(|t| t.id);
        self.designs.insert(design, Design { threads, current });
    }

    /// The app committed what a turn of this chat left.
    pub fn committed(&mut self, design: u32, thread: u64) {
        if let Some(th) = self.thread_mut((design, thread)) {
            th.kept += 1;
            self.dirty.insert(design);
        }
    }

    /// Whether the user is still to look at what came of a chat.
    pub fn set_unread(&mut self, design: u32, thread: u64, unread: bool) {
        if let Some(th) = self.thread_mut((design, thread)).filter(|t| t.unread != unread) {
            th.unread = unread;
            self.dirty.insert(design);
        }
    }

    pub fn rename(&mut self, design: u32, thread: u64, title: String) {
        if let Some(th) = self.thread_mut((design, thread)) {
            th.title = title;
            self.dirty.insert(design);
        }
    }

    /// Delete a chat for good, unless Ploceus works in it.
    fn delete(&mut self, key: (u32, u64)) {
        let (design, thread) = key;
        if self.running_in(design, Some(thread)) {
            return;
        }
        let d = self.design(design);
        d.threads.retain(|t| t.id != thread);
        if d.current == Some(thread) {
            d.current = None;
        }
        self.live.remove(&key);
        self.drafts.remove(&(design, Some(thread)));
        self.dirty.insert(design);
    }

    /// The chats of a design last used `before` then (None: all) go, and so do files they had.
    pub fn forget(&mut self, design: u32, before: Option<i64>) {
        self.shelf.forget();
        let old: Vec<u64> = self.design(design).threads.iter().filter(|t| storage::goes(t.used, before)).map(|t| t.id).collect();
        old.into_iter().for_each(|t| self.delete((design, t)));
    }

    fn note(&mut self, key: (u32, u64), text: &str, error: bool) {
        let id = self.id();
        if let Some(th) = self.thread_mut(key) {
            th.items.push(Item::Notice { id, text: text.to_string(), error });
        }
    }

    /// The run in this chat ends: running calls and live thinking settle, and its work
    /// folds into a line that says how long it took.
    fn end_run(&mut self, key: (u32, u64), now: f64, trouble: Option<Chime>) {
        let Some(run) = self.run.take_if(|r| (r.design, r.thread) == key) else { return };
        let id = self.id();
        let (mut model, mut cost, mut others, mut was) = ("Sonnet", None, String::new(), None);
        if let Some(l) = self.live.get_mut(&key) {
            // The model the turn ran on, as its CLI reported it; the rest in the hover.
            let name = |m: &String| self.providers.label(m).map_or_else(|| model_name(m), String::from);
            model = l.run_models.first().map_or(l.model, |m| crate::real::intern(&name(m)));
            others = l.run_models.iter().skip(1).map(name).collect::<Vec<_>>().join(", ");
            cost = l.run_cost.take();
            was = l.from.take();
            l.run_models.clear();
        }
        let time = clock_now();
        if let Some(th) = self.thread_mut(key) {
            th.used = th.used.map(|_| agent::unix_now());
            settle(&mut th.items, now);
            if trouble.is_none() {
                th.plan.clear();
            }
            // What this turn was asked (its first message after the last turn) and its last words.
            let from = th.items.iter().rposition(|i| matches!(i, Item::Turn { .. })).map_or(0, |i| i + 1);
            let turn = &th.items[from..];
            let prompt = turn.iter().find_map(|i| if let Item::User { text, .. } = i { Some(text.clone()) } else { None }).unwrap_or_default();
            let built = turn.iter().any(build::is_build);
            let reply = turn.iter().rev().find_map(|i| if let Item::Assistant { text, .. } = i { Some(text.clone()) } else { None }).unwrap_or_default();
            th.items.push(Item::Turn { id, seconds: (now - run.started).round().max(1.0) as u32, time, model, cost, others, stopped: false });
            if run.live {
                let said = match trouble {
                    Some(_) => th.items.iter().rev().find_map(|i| if let Item::Notice { text, error: true, .. } = i { Some(text.clone()) } else { None }).unwrap_or_default(),
                    None => reply.clone(),
                };
                self.alerts.push(Alert { design: key.0, thread: key.1, chime: trouble.unwrap_or(Chime::Done), said });
                self.turns_done.push(TurnDone { design: key.0, thread: key.1, prompt, reply, model: model.to_string(), stopped: false, turn: id, from: was });
            }
            if built {
                self.strength_due(key, id, now);
            }
        }
    }

    /// One event from a chat's sidecar.
    fn apply(&mut self, key: (u32, u64), ev: serde_json::Value, now: f64) {
        let kind = ev["type"].as_str().unwrap_or("");
        let text = ev["text"].as_str().unwrap_or("").to_string();
        let new_id = self.id();
        let running = self.run.as_ref().is_some_and(|r| (r.design, r.thread) == key);
        let (mut start, mut end, mut file, mut tested) = (false, false, None, false);
        let mut trouble = None;
        {
            let Some(live) = self.live.get_mut(&key) else { return };
            if matches!(kind, "taken" | "result" | "exit") {
                live.uploads.clear();
            }
            // A stopped turn's last words are dropped until its result.
            if live.stopping && !matches!(kind, "result" | "exit" | "session" | "error" | "status" | "hello") {
                return;
            }
            let Some(th) = self.designs.get_mut(&key.0).and_then(|d| d.threads.iter_mut().find(|t| t.id == key.1)) else { return };
            let items = &mut th.items;
            let idx = |items: &Vec<Item>, id: u64| items.iter().position(|i| item_id(i) == id);
            match kind {
                "session" => {
                    live.session_id = ev["session_id"].as_str().map(String::from).or(live.session_id.take());
                    th.session = live.session_id.clone();
                }
                "resume_lost" => {
                    live.session_id = None;
                    th.session = None;
                    items.push(Item::Notice {
                        id: new_id,
                        text: "The earlier session of this chat is gone, so Ploceus starts a new one. It can read the design and what was said above, but not its own earlier work.".into(),
                        error: false,
                    });
                }
                "taken" => {
                    for u in ev["uuids"].as_array().into_iter().flatten().filter_map(|u| u.as_str()) {
                        if let Some(i) = live.users.get(u).and_then(|&id| idx(items, id))
                            && let Item::User { steer: Some(s), .. } = &mut items[i]
                        {
                            *s = "delivered";
                        }
                    }
                }
                "text_delta" | "text" => {
                    close_thinking(items, &mut live.thinking, now);
                    match live.text.and_then(|id| idx(items, id)) {
                        Some(i) => {
                            if let Item::Assistant { text: t, .. } = &mut items[i] {
                                if kind == "text" { *t = text } else { t.push_str(&text) }
                            }
                        }
                        None => {
                            items.push(Item::Assistant { id: new_id, text });
                            live.text = Some(new_id);
                        }
                    }
                    if kind == "text" {
                        live.text = None;
                    }
                    start = true;
                }
                "thinking_delta" | "thinking" => {
                    live.text = None;
                    match live.thinking.and_then(|id| idx(items, id)) {
                        Some(i) => {
                            if let Item::Thinking { text: t, .. } = &mut items[i] {
                                if kind == "thinking" { *t = text } else { t.push_str(&text) }
                            }
                        }
                        None => {
                            items.push(Item::Thinking { id: new_id, text, seconds: 0, streaming: true, started: now });
                            live.thinking = Some(new_id);
                        }
                    }
                    if kind == "thinking" {
                        close_thinking(items, &mut live.thinking, now);
                    }
                    start = true;
                }
                // (The plan is on the composer, and no line in the chat.)
                "tool_use" if ev["name"] == "mcp__app__plan" => {
                    live.text = None;
                    close_thinking(items, &mut live.thinking, now);
                    if ev["partial"].as_bool() != Some(true) {
                        th.plan = plan::read(&ev["input"]);
                    }
                    start = true;
                }
                // (A view it shows opens by itself, and has its place in the reply.)
                "tool_use" if ev["name"] == "mcp__app__show" => {
                    live.text = None;
                    close_thinking(items, &mut live.thinking, now);
                    let call = ev["id"].as_str().unwrap_or("");
                    if ev["partial"].as_bool() != Some(true)
                        && !live.tools.contains_key(call)
                        && let Ok(show) = crate::shows::Show::read(&ev["input"])
                    {
                        live.tools.insert(call.to_string(), new_id);
                        items.push(Item::Shown { id: new_id, show: show.clone() });
                        self.shows.push(shows::due(key, show, now));
                    }
                    start = true;
                }
                "tool_use" => {
                    live.text = None;
                    close_thinking(items, &mut live.thinking, now);
                    let (mut name, mut label, mut detail, args) = tool_view(ev["name"].as_str().unwrap_or(""), &ev["input"]);
                    let writing = ev["partial"].as_bool() == Some(true);
                    // (While it is written, a command shows as one: it may yet do more than build.)
                    if name == "bash"
                        && !writing
                        && let Some((kind, file)) = args.as_deref().and_then(|a| build::in_command(a.trim_start_matches("$ ")))
                    {
                        let titled = args.as_deref() != Some(&format!("$ {detail}"));
                        label = if titled { detail } else { match kind { "render" => "Rendering", "test" => "Checking", _ => "Building" }.into() };
                        (name, detail) = (kind, file);
                    }
                    let call = ev["id"].as_str().unwrap_or("");
                    // (The same call again: more of its input, or the whole of it.)
                    let there = live.tools.get(call).and_then(|&id| idx(items, id));
                    let id = there.map_or(new_id, |i| item_id(&items[i]));
                    let item = Item::Tool { id, name, label, detail, status: Status::Running, writing, args, output: None, error: false, built: None, pictures: vec![] };
                    match there {
                        Some(i) => items[i] = item,
                        None => items.push(item),
                    }
                    live.tools.insert(call.to_string(), id);
                    start = true;
                }
                "tool_dropped" => {
                    if let Some(id) = ev["id"].as_str().and_then(|t| live.tools.remove(t)) {
                        items.retain(|i| item_id(i) != id);
                    }
                }
                "tool_output" => {
                    if let Some(i) = ev["id"].as_str().and_then(|t| live.tools.get(t)).and_then(|&id| idx(items, id))
                        && let Item::Tool { status: Status::Running, output, .. } = &mut items[i]
                    {
                        *output = Some(text);
                    }
                }
                "tool_result" => {
                    if let Some(i) = ev["id"].as_str().and_then(|t| live.tools.get(t)).and_then(|&id| idx(items, id))
                    {
                        let builds = build::is_build(&items[i]);
                        let Item::Tool { status, output, name, error, built, pictures, .. } = &mut items[i] else { return };
                        *status = Status::Done;
                        *error = ev["is_error"].as_bool() == Some(true);
                        *built = builds.then(|| Built::read(&text, *error));
                        tested |= *name == "test";
                        *pictures = ev["pictures"].as_array().into_iter().flatten().filter_map(|n| n.as_str().map(String::from)).collect();
                        if !is_edit(name) || ev["is_error"].as_bool() == Some(true) {
                            *output = Some(clip_text(&text, 4000));
                        }
                    }
                }
                "built" | "wrote" => file = ev["file"].as_str().map(PathBuf::from),
                "result" => {
                    live.text = None;
                    close_thinking(items, &mut live.thinking, now);
                    let aborted = live.stopping || matches!(ev["terminal_reason"].as_str(), Some("aborted_streaming" | "aborted_tools"));
                    if ev["is_error"].as_bool() == Some(true) && !aborted && !text.is_empty() {
                        trouble = Some(if needs_user(&text) { Chime::Needed } else { Chime::Error });
                        items.push(Item::Notice { id: new_id, text, error: true });
                    }
                    if let Some(c) = ev["cost_usd"].as_f64() {
                        *live.run_cost.get_or_insert(0.0) += c;
                        eprintln!("[agent] turn ended: {} (${c:.4})", ev["subtype"].as_str().unwrap_or(""));
                    }
                    for m in ev["models"].as_array().into_iter().flatten().filter_map(|m| m.as_str()) {
                        if !live.run_models.iter().any(|x| x == m) {
                            live.run_models.push(m.to_string());
                        }
                    }
                    live.stopping = false;
                    end = ev["idle"].as_bool() != Some(false) && !aborted;
                }
                "error" => {
                    items.push(Item::Notice { id: new_id, text: ev["message"].as_str().unwrap_or("Something went wrong.").to_string(), error: true });
                    if matches!(ev["kind"].as_str(), Some("not_signed_in" | "not_installed" | "connect" | "send" | "protocol")) {
                        if matches!(ev["kind"].as_str(), Some("not_signed_in" | "not_installed")) {
                            self.providers.refresh(None);
                        }
                        live.queue.clear();
                        live.uploads.clear();
                        end = true;
                        trouble = Some(if matches!(ev["kind"].as_str(), Some("not_signed_in" | "not_installed")) { Chime::Needed } else { Chime::Error });
                    }
                }
                "exit" => {
                    items.retain(|i| !matches!(i, Item::Tool { writing: true, .. }));
                    live.session = None;
                    live.text = None;
                    live.thinking = None;
                    if running {
                        items.push(Item::Notice { id: new_id, text: "Ploceus's agent stopped unexpectedly. Send your message again to restart it.".into(), error: true });
                        end = true;
                        trouble = Some(Chime::Error);
                    }
                }
                _ => {}
            }
        }
        if let Some(f) = file {
            self.wrote = now;
            self.files.push((key.0, f));
        }
        if tested {
            self.tested.push(key.0);
        }
        // Work that arrives with no run on (a message too late for the turn before) shows as one.
        if start && !running && self.run.is_none() {
            self.run = Some(Run { design: key.0, thread: key.1, started: now, stage: 0, live: true });
        }
        if end {
            self.end_run(key, now, trouble);
        }
    }

    /// Step the fake run along: thinking, a file read, a render, then the reply.
    fn advance(&mut self, now: f64) {
        let Some(run) = self.run.as_ref().filter(|r| !r.live) else { return };
        let (design, thread, age, stage) = (run.design, run.thread, (now - run.started) as f32, run.stage);
        let ids: Vec<u64> = (0..5).map(|_| self.id()).collect();
        let Some(th) = self.designs.get_mut(&design).and_then(|d| d.threads.iter_mut().find(|t| t.id == thread)) else {
            self.run = None;
            return;
        };
        let finish = |items: &mut Vec<Item>| {
            for it in items.iter_mut() {
                match it {
                    Item::Tool { status, .. } => *status = Status::Done,
                    Item::Thinking { streaming, seconds, started, .. } if *streaming => {
                        *streaming = false;
                        *seconds = ((now - *started) as u32).max(1);
                    }
                    Item::User { steer: Some(s), .. } if *s == "pending" => *s = "delivered",
                    _ => {}
                }
            }
        };
        let mut next = stage;
        if stage == 0 && age > 1.1 {
            th.items.push(Item::Thinking {
                id: ids[0],
                text: "**Reading the request**\nThe change touches the body only, so the door and its rails can stay as they are.\nI'll check the current source first, then rebuild and look at the result from the side that changed.".into(),
                seconds: 0,
                streaming: true,
                started: now,
            });
            next = 1;
        } else if stage == 1 && age > 3.0 {
            finish(&mut th.items);
            th.items.push(Item::Tool {
                id: ids[1],
                name: "read_file",
                label: "Reading".into(),
                detail: "sensor_box.weave".into(),
                status: Status::Running,
                writing: false,
                args: None,
                output: Some("part body material PLA {\n  box(79, 31.8, 29) |> shell(2.0, open: top)\n  …\n}".into()),
                error: false,
                built: None,
                pictures: vec![],
            });
            next = 2;
        } else if stage == 2 && age > 4.2 {
            finish(&mut th.items);
            th.items.push(Item::Tool { id: ids[2], name: "render", label: "Rendering".into(), detail: "Assembled, iso view".into(), status: Status::Running, writing: false, args: None, output: None, error: false, built: None, pictures: vec![] });
            next = 3;
        } else if stage == 3 && age > 5.8 {
            finish(&mut th.items);
            th.items.push(Item::Assistant {
                id: ids[3],
                text: "This is a scripted reply for screenshots (`PLOCEUS_SCENE`): no agent ran and the design did not change. The agent's own replies say what changed, which parts rebuilt and how the checks came out.".into(),
            });
            th.items.push(Item::Turn { id: ids[4], seconds: age.round() as u32, time: clock(now), model: "Mistral 5 Flash", cost: None, others: String::new(), stopped: false });
            self.run = None;
            return;
        }
        if let Some(r) = &mut self.run {
            r.stage = next;
        }
    }

    fn stop(&mut self, now: f64) {
        let Some(run) = self.run.take() else { return };
        self.dirty.insert(run.design);
        let id = self.id();
        let (mut model, mut was) = ("Mistral 5 Flash", None);
        if run.live
            && let Some(l) = self.live.get_mut(&(run.design, run.thread))
        {
            if let Some(s) = &mut l.session {
                s.send(&serde_json::json!({"type": "interrupt"}));
            }
            if !l.queue.is_empty() {
                l.uploads.clear();
            }
            l.queue.clear();
            l.stopping = true;
            l.text = None;
            l.thinking = None;
            model = l.model;
            was = l.from.take();
        }
        if let Some(th) = self.designs.get_mut(&run.design).and_then(|d| d.threads.iter_mut().find(|t| t.id == run.thread)) {
            // A build that was cut off stays, and says so.
            for it in th.items.iter_mut().filter(|i| build::is_build(i)) {
                if let Item::Tool { status: status @ Status::Running, built, .. } = it {
                    *status = Status::Done;
                    *built = Some(Built::Stopped);
                }
            }
            th.items.retain(|i| !matches!(i, Item::Tool { status: Status::Running, .. }));
            for it in th.items.iter_mut() {
                if let Item::Thinking { streaming, seconds, started, .. } = it {
                    if *streaming {
                        *streaming = false;
                        *seconds = ((now - *started) as u32).max(1);
                    }
                }
            }
            let time = if run.live { clock_now() } else { clock(now) };
            // A stopped turn may still have changed files: it is saved as a version too.
            let from = th.items.iter().rposition(|i| matches!(i, Item::Turn { .. })).map_or(0, |i| i + 1);
            let prompt = th.items[from..].iter().find_map(|i| if let Item::User { text, .. } = i { Some(text.clone()) } else { None }).unwrap_or_default();
            th.items.push(Item::Turn { id, seconds: (now - run.started).round() as u32, time, model, cost: None, others: String::new(), stopped: true });
            if run.live {
                self.turns_done.push(TurnDone { design: run.design, thread: run.thread, prompt, reply: String::new(), model: model.to_string(), stopped: true, turn: id, from: was });
            }
        }
    }
}

// ---------------------------------------------------------------- saved chats

/// A chat's name, from what was first asked in it. (Where it shows, it ends where the room does.)
fn title_of(asked: &str) -> String {
    let words = asked.split_whitespace().collect::<Vec<_>>().join(" ");
    let title: String = words.chars().take(80).collect();
    if title.len() < words.len() { title.trim_end().to_string() + "…" } else { title }
}

/// The chats of a design as saved: those used for real (not the samples), with
/// their items and session.
fn save_json(threads: &[Thread]) -> serde_json::Value {
    use serde_json::json;
    let items = |items: &[Item]| -> Vec<serde_json::Value> {
        items
            .iter()
            .map(|it| match it {
                Item::User { id, text, attachments, steer } => json!({"k": "user", "id": id, "text": text, "attachments": attachments.as_ref(), "steer": steer}),
                Item::Assistant { id, text } => json!({"k": "assistant", "id": id, "text": text}),
                Item::Thinking { id, text, seconds, .. } => json!({"k": "thinking", "id": id, "text": text, "seconds": seconds}),
                Item::Tool { id, name, label, detail, args, output, error, built, pictures, .. } => {
                    json!({"k": "tool", "id": id, "name": name, "label": label, "detail": detail, "args": args, "output": output, "error": error, "built": built.map(Built::save), "pictures": pictures})
                }
                Item::Checks { id, items } => json!({"k": "checks", "id": id, "items": items.iter().map(|c| json!([c.name, c.value, c.target])).collect::<Vec<_>>()}),
                Item::Strength { id, cases, sims } => json!({"k": "strength", "id": id, "cases": strength::save(cases), "sims": strength::save_sims(sims)}),
                Item::Turn { id, seconds, time, model, cost, others, stopped } => {
                    json!({"k": "turn", "id": id, "seconds": seconds, "time": time, "model": model, "cost": cost, "others": others, "stopped": stopped})
                }
                Item::Found { id, card } => json!({"k": "found", "id": id, "card": card}),
                Item::Shown { id, show } => json!({"k": "shown", "id": id, "show": show}),
                Item::Notice { id, text, error } => json!({"k": "notice", "id": id, "text": text, "error": error}),
            })
            .collect()
    };
    let threads: Vec<serde_json::Value> = threads
        .iter()
        .filter(|t| t.used.is_some() && !t.items.is_empty())
        .map(|t| json!({"id": t.id, "title": t.title, "used": t.used, "session": t.session, "unread": t.unread, "kept": t.kept, "about": t.about, "changed": t.changed, "plan": t.plan, "items": items(&t.items)}))
        .collect();
    json!({"version": 1, "threads": threads})
}

fn load_json(v: &serde_json::Value) -> Vec<Thread> {
    let st = |v: &serde_json::Value| crate::real::intern(v.as_str().unwrap_or(""));
    let text = |v: &serde_json::Value| v.as_str().unwrap_or("").to_string();
    let opt = |v: &serde_json::Value| v.as_str().map(String::from);
    let now = agent::unix_now();
    let mut out = vec![];
    for t in v["threads"].as_array().into_iter().flatten() {
        let mut items = vec![];
        for i in t["items"].as_array().into_iter().flatten() {
            let id = i["id"].as_u64().unwrap_or(0);
            let n = |k: &str| i[k].as_u64().unwrap_or(0) as u32;
            items.push(match i["k"].as_str().unwrap_or("") {
                "user" => Item::User {
                    id,
                    text: text(&i["text"]),
                    attachments: serde_json::from_value::<Vec<Sent>>(i["attachments"].clone()).unwrap_or_default().into(),
                    steer: i["steer"].as_str().map(crate::real::intern),
                },
                "assistant" => Item::Assistant { id, text: text(&i["text"]) },
                "thinking" => Item::Thinking { id, text: text(&i["text"]), seconds: n("seconds"), streaming: false, started: 0.0 },
                "tool" => Item::Tool {
                    id,
                    name: st(&i["name"]),
                    label: text(&i["label"]),
                    detail: text(&i["detail"]),
                    status: Status::Done,
                    writing: false,
                    args: opt(&i["args"]),
                    output: opt(&i["output"]),
                    error: i["error"].as_bool().unwrap_or(false),
                    built: Built::load(&i["built"]),
                    pictures: i["pictures"].as_array().into_iter().flatten().filter_map(|n| n.as_str().map(String::from)).collect(),
                },
                "checks" => Item::Checks {
                    id,
                    items: i["items"].as_array().into_iter().flatten().map(|c| Check { name: st(&c[0]), value: st(&c[1]), target: st(&c[2]) }).collect(),
                },
                "strength" => Item::Strength { id, cases: strength::load(&i["cases"]), sims: strength::load_sims(&i["sims"]) },
                "turn" => Item::Turn { id, seconds: n("seconds"), time: text(&i["time"]), model: st(&i["model"]), cost: i["cost"].as_f64(), others: text(&i["others"]), stopped: i["stopped"].as_bool().unwrap_or(false) },
                "found" => match serde_json::from_value(i["card"].clone()) {
                    Ok(card) => Item::Found { id, card },
                    Err(_) => continue,
                },
                "shown" => match serde_json::from_value(i["show"].clone()) {
                    Ok(show) => Item::Shown { id, show },
                    Err(_) => continue,
                },
                "notice" => Item::Notice { id, text: text(&i["text"]), error: i["error"].as_bool().unwrap_or(false) },
                _ => continue,
            });
        }
        settle(&mut items, 0.0);
        let mut title = text(&t["title"]);
        // Names were cut at 44 characters once: the rest is in what was asked.
        if let (Some(cut), Some(Item::User { text, .. })) = (title.strip_suffix('…'), items.first())
            && text.starts_with(cut)
        {
            title = title_of(text);
        }
        let used = t["used"].as_i64().unwrap_or(now);
        out.push(Thread {
            id: t["id"].as_u64().unwrap_or(0),
            title,
            items,
            session: opt(&t["session"]),
            used: Some(used),
            unread: t["unread"].as_bool().unwrap_or(false),
            about: opt(&t["about"]),
            kept: t["kept"].as_u64().unwrap_or(0) as u32,
            changed: serde_json::from_value(t["changed"].clone()).unwrap_or_default(),
            plan: serde_json::from_value(t["plan"].clone()).unwrap_or_default(),
        });
    }
    out
}

/// How long ago a chat was last used, as short as can be: "now", "5m", "3h", "1d", "5w", "2y".
fn age(secs: i64) -> String {
    const HOUR: i64 = 3600;
    const DAY: i64 = 24 * HOUR;
    match secs {
        ..60 => "now".into(),
        ..HOUR => format!("{}m", secs / 60),
        ..DAY => format!("{}h", secs / HOUR),
        _ if secs < 7 * DAY => format!("{}d", secs / DAY),
        _ if secs < 365 * DAY => format!("{}w", secs / (7 * DAY)),
        _ => format!("{}y", secs / (365 * DAY)),
    }
}

fn item_id(i: &Item) -> u64 {
    match i {
        Item::User { id, .. }
        | Item::Assistant { id, .. }
        | Item::Thinking { id, .. }
        | Item::Tool { id, .. }
        | Item::Checks { id, .. }
        | Item::Strength { id, .. }
        | Item::Turn { id, .. }
        | Item::Found { id, .. }
        | Item::Shown { id, .. }
        | Item::Notice { id, .. } => *id,
    }
}

/// Live thinking ends: it shows as "Thought for 9s".
fn close_thinking(items: &mut [Item], open: &mut Option<u64>, now: f64) {
    let Some(id) = open.take() else { return };
    if let Some(Item::Thinking { streaming, seconds, started, .. }) = items.iter_mut().find(|i| item_id(i) == id) {
        *streaming = false;
        *seconds = ((now - *started) as u32).max(1);
    }
}

/// A run ended: calls still running are done, live thinking is over, steering was read.
fn settle(items: &mut [Item], now: f64) {
    for it in items.iter_mut() {
        match it {
            Item::Tool { status, .. } => *status = Status::Done,
            Item::Thinking { streaming, seconds, started, .. } if *streaming => {
                *streaming = false;
                *seconds = ((now - *started) as u32).max(1);
            }
            Item::User { steer: Some(s), .. } if *s == "pending" => *s = "delivered",
            _ => {}
        }
    }
}

fn clip_text(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_string();
    }
    s.chars().take(max).collect::<String>() + "\n…"
}

fn base_name(path: &str) -> String {
    Path::new(path).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| path.to_string())
}

/// An agent tool call as the chat shows it: the row's kind, its running label,
/// what it works on, and its input (a file's new text, an edit as -/+ lines).
fn tool_view(name: &str, input: &serde_json::Value) -> (&'static str, String, String, Option<String>) {
    let s = |k: &str| input[k].as_str().unwrap_or("").to_string();
    match name {
        "Read" => ("read_file", "Reading".into(), base_name(&s("file_path")), None),
        "Write" => ("write_file", "Writing".into(), base_name(&s("file_path")), Some(s("content"))),
        "Edit" => {
            let mut diff: Vec<String> = s("old_string").lines().map(|l| format!("- {l}")).collect();
            diff.extend(s("new_string").lines().map(|l| format!("+ {l}")));
            ("edit_file", "Editing".into(), base_name(&s("file_path")), Some(diff.join("\n")))
        }
        "Glob" => ("glob", "Listing".into(), s("pattern"), None),
        "Bash" | "mcp__ploceus__shell" => {
            let (command, title) = (s("command"), s("title"));
            // (What it is for, once the agent has put that in words and goes on to the command.)
            let titled = !title.trim().is_empty() && !command.is_empty();
            ("bash", "Running".into(), if titled { title.trim().into() } else { command.clone() }, Some(format!("$ {command}")))
        }
        "Skill" => ("skill", "Reading skill".into(), input["skill"].as_str().or(input["name"].as_str()).unwrap_or("").to_string(), None),
        "mcp__ploceus__build" => {
            if let Some(query) = input["inspire"].as_str() {
                return ("build", "Studying examples".into(), query.to_string(), None);
            }
            if let Some(scripts) = input["concepts"].as_array() {
                return ("build", "Comparing shapes".into(), format!("{} concepts", scripts.len()), None);
            }
            let file = input["file"].as_str().filter(|f| !f.is_empty()).unwrap_or("design.weave");
            let mut extra = vec![];
            for k in ["style", "view", "section", "highlight", "part", "pose"] {
                if let Some(v) = input[k].as_str().filter(|v| !v.is_empty()) {
                    extra.push(format!("{k} {v}"));
                }
            }
            if input["apart"].as_bool() == Some(true) {
                extra.push("apart".into());
            }
            let detail = if extra.is_empty() { file.to_string() } else { format!("{file} · {}", extra.join(", ")) };
            ("build", "Building".into(), detail, None)
        }
        // The app's own tools (agent_tools.rs).
        n if n.starts_with("mcp__app__") => {
            let short = |v: String| clip_text(&v, 80).replace('\n', " ");
            match &n["mcp__app__".len()..] {
                "web_search" => ("web_search", "Searching".into(), short(s("query")), None),
                "browser_open" => ("browser_open", "Opening".into(), short(s("url").trim_start_matches("https://").trim_start_matches("http://").to_string()), None),
                "browser_read" => ("browser_read", "Reading page".into(), String::new(), None),
                "browser_action" => {
                    let mut what = s("action");
                    if let Some(id) = input["id"].as_u64() {
                        what += &format!(" #{id}");
                    }
                    if !s("text").is_empty() {
                        what += &format!(" \"{}\"", short(s("text")));
                    }
                    ("browser_action", "Using the browser".into(), what, None)
                }
                "download" => {
                    let n = input["items"].as_array().map_or(0, Vec::len);
                    ("download", "Downloading".into(), if n == 1 { "1 file".into() } else { format!("{n} files") }, None)
                }
                "view_image" => ("view_image", "Inspecting".into(), base_name(&s("path")), None),
                "compare" => ("compare", "Comparing".into(), format!("{} · {}", base_name(&s("image")), s("view")), None),
                "rectify" => ("rectify", "Measuring".into(), base_name(&s("image")), None),
                "commit" => ("commit", "Committing".into(), short(s("message").lines().next().unwrap_or_default().to_string()), None),
                other => ("tool", "Using".into(), other.to_string(), Some(serde_json::to_string_pretty(input).unwrap_or_default())),
            }
        }
        _ => ("tool", "Using".into(), name.trim_start_matches("mcp__").replace("__", " ").to_string(), Some(serde_json::to_string_pretty(input).unwrap_or_default())),
    }
}

/// A Claude model id as people say it: "claude-sonnet-5-5" → "Sonnet 5.5",
/// "claude-opus-4-1-20250805" → "Opus 4.1", "claude-3-5-haiku-20241022" → "Haiku 3.5".
/// Another company's stays as it is (`Providers::label` knows its name).
pub fn model_name(id: &str) -> String {
    let id = id.split('[').next().unwrap_or(id);
    let Some(rest) = id.strip_prefix("claude-") else { return id.to_string() };
    let parts: Vec<&str> = rest.split('-').collect();
    let family = parts.iter().find(|p| p.chars().any(|c| c.is_alphabetic()));
    let version: Vec<&str> = parts.iter().copied().filter(|p| p.chars().all(|c| c.is_ascii_digit()) && p.len() < 8).collect();
    match family {
        Some(f) => {
            let mut c = f.chars();
            let name = c.next().map(|h| h.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default();
            if version.is_empty() { name } else { format!("{name} {}", version.join(".")) }
        }
        None => id.to_string(),
    }
}

/// A turn's cost: "$0.04", or "<$0.01".
fn money(c: f64) -> String {
    if c < 0.005 { "<$0.01".into() } else { format!("${c:.2}") }
}

/// The wall clock, for a real turn's footer.
fn clock_now() -> String {
    agent::Local::at(agent::unix_now()).clock()
}

/// A clock for dummy timestamps: the session starts at 4:12 PM.
fn clock(now: f64) -> String {
    let min = 16 * 60 + 12 + (now / 60.0) as u32;
    let (h, m) = ((min / 60) % 24, min % 60);
    let (h12, ampm) = if h >= 12 { (if h == 12 { 12 } else { h - 12 }, "PM") } else { (if h == 0 { 12 } else { h }, "AM") };
    format!("{h12}:{m:02} {ampm}")
}

/// `duration.js`: "42s", "4m 05s", "1h 04m".
fn duration(s: u32) -> String {
    if s < 60 {
        format!("{s}s")
    } else if s < 3600 {
        format!("{}m {:02}s", s / 60, s % 60)
    } else {
        format!("{}h {:02}m", s / 3600, (s % 3600) / 60)
    }
}

fn toggle(set: &mut HashSet<String>, key: &str) {
    if !set.remove(key) {
        set.insert(key.to_string());
    }
}

// ================================================================ text helpers

fn lh(ui: &Ui, text: &str, font: FontId, color: Color32, width: f32, line_h: f32) -> Arc<Galley> {
    widgets::galley_lh(ui, text, font, color, width, line_h, usize::MAX)
}

enum MdBlock {
    Para(String),
    Heading(u8, String),
    /// A list, nested items and all (each item knows its depth).
    List(Vec<ListItem>),
    /// A GitHub-style pipe table: column alignments, header cells, body rows.
    Table { align: Vec<Align2>, head: Vec<String>, rows: Vec<Vec<String>> },
    /// A fenced code block and its language tag.
    Code { lang: String, text: String },
    /// A `>` block quote's Markdown, drawn with `md` inside a bar.
    Quote(String),
    /// `---`
    Rule,
}

struct ListItem {
    depth: usize,
    /// The number written before an ordered item.
    number: Option<String>,
    /// A task item's box: `- [ ]` / `- [x]`.
    task: Option<bool>,
    text: String,
}

/// The cells of a `| a | b |` table row (pipes inside code spans or escaped
/// as `\|` stay in the cell).
fn table_cells(line: &str) -> Vec<String> {
    let l = line.trim();
    let l = l.strip_prefix('|').unwrap_or(l);
    let l = if l.ends_with('|') && !l.ends_with("\\|") { &l[..l.len() - 1] } else { l };
    let mut cells = vec![];
    let mut cur = String::new();
    let (mut code, mut esc) = (false, false);
    for c in l.chars() {
        match c {
            '|' if esc => {
                cur.pop();
                cur.push('|');
            }
            '|' if !code => cells.push(std::mem::take(&mut cur).trim().to_string()),
            '`' => {
                code = !code;
                cur.push(c);
            }
            _ => cur.push(c),
        }
        esc = c == '\\';
    }
    cells.push(cur.trim().to_string());
    cells
}

/// The alignments of a table's `|---|:--:|--:|` delimiter row, or `None` when
/// `line` is not one.
fn table_delims(line: &str) -> Option<Vec<Align2>> {
    if !line.contains('-') || !line.contains('|') && !line.contains(':') {
        return None;
    }
    table_cells(line)
        .iter()
        .map(|c| {
            let d = c.trim_start_matches(':').trim_end_matches(':');
            if d.is_empty() || !d.chars().all(|c| c == '-') {
                return None;
            }
            Some(match (c.starts_with(':'), c.ends_with(':')) {
                (true, true) => Align2::CENTER_TOP,
                (false, true) => Align2::RIGHT_TOP,
                _ => Align2::LEFT_TOP,
            })
        })
        .collect()
}

/// Columns of leading whitespace (a tab is four).
fn indent_of(line: &str) -> usize {
    line.chars().take_while(|c| c.is_whitespace()).map(|c| if c == '\t' { 4 } else { 1 }).sum()
}

/// `---`, `***`, `___` (spaces allowed between).
fn is_rule(l: &str) -> bool {
    let s: String = l.chars().filter(|c| !c.is_whitespace()).collect();
    s.len() >= 3 && ["-", "*", "_"].iter().any(|m| s.chars().all(|c| c.to_string() == *m))
}

/// A list item's marker: the ordered number if any, and the text after it.
fn list_marker(l: &str) -> Option<(Option<String>, &str)> {
    for b in ["- ", "* ", "+ "] {
        if let Some(r) = l.strip_prefix(b) {
            return Some((None, r));
        }
    }
    if matches!(l, "-" | "*" | "+") {
        return Some((None, ""));
    }
    let digits = l.chars().take_while(|c| c.is_ascii_digit()).count();
    if (1..=9).contains(&digits) {
        let rest = &l[digits..];
        for d in [". ", ") "] {
            if let Some(r) = rest.strip_prefix(d) {
                return Some((Some(l[..digits].to_string()), r));
            }
        }
    }
    None
}

fn md_parse(text: &str) -> Vec<MdBlock> {
    let mut out = vec![];
    let mut para: Vec<&str> = vec![];
    let flush = |para: &mut Vec<&str>, out: &mut Vec<MdBlock>| {
        if !para.is_empty() {
            out.push(MdBlock::Para(para.join(" ")));
            para.clear();
        }
    };
    // Indents of the open list's levels.
    let mut levels: Vec<usize> = vec![];
    let lines: Vec<&str> = text.lines().collect();
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i];
        i += 1;
        let l = line.trim_start();
        let ind = indent_of(line);
        let in_list = para.is_empty() && matches!(out.last(), Some(MdBlock::List(_)));
        if l.is_empty() {
            flush(&mut para, &mut out);
            continue;
        }
        // A fenced code block runs to its closing fence (or the end).
        let fence = ["```", "~~~"].into_iter().find(|f| l.starts_with(f));
        if let Some(f) = fence {
            flush(&mut para, &mut out);
            let ticks = l.chars().take_while(|c| Some(*c) == f.chars().next()).count();
            let lang = l[ticks..].trim().to_string();
            let mut body = vec![];
            while i < lines.len() {
                let c = lines[i];
                i += 1;
                let ct = c.trim_start();
                if ct.starts_with(&f[..1].repeat(ticks)) && ct.trim_start_matches(f.chars().next().unwrap()).trim().is_empty() {
                    break;
                }
                // Drop the fence's own indent from each line.
                let cut = c.char_indices().take_while(|(k, ch)| *k < ind && ch.is_whitespace()).count();
                body.push(&c[c.char_indices().nth(cut).map_or(c.len(), |(k, _)| k)..]);
            }
            out.push(MdBlock::Code { lang, text: body.join("\n") });
            continue;
        }
        // A table: a row with pipes, then a delimiter row of as many cells.
        if l.contains('|')
            && let Some(align) = lines.get(i).and_then(|d| table_delims(d))
            && align.len() == table_cells(l).len()
        {
            flush(&mut para, &mut out);
            let n = align.len();
            let fit = |mut r: Vec<String>| {
                r.resize(n, String::new());
                r
            };
            let head = fit(table_cells(l));
            i += 1;
            let mut rows = vec![];
            while let Some(r) = lines.get(i).filter(|r| r.contains('|') && !r.trim().is_empty()) {
                rows.push(fit(table_cells(r)));
                i += 1;
            }
            out.push(MdBlock::Table { align, head, rows });
            continue;
        }
        if l.starts_with('>') {
            flush(&mut para, &mut out);
            let mut body = vec![];
            i -= 1;
            while let Some(q) = lines.get(i).map(|q| q.trim_start()).filter(|q| q.starts_with('>')) {
                let q = &q[1..];
                body.push(q.strip_prefix(' ').unwrap_or(q));
                i += 1;
            }
            out.push(MdBlock::Quote(body.join("\n")));
            continue;
        }
        if is_rule(l) {
            flush(&mut para, &mut out);
            out.push(MdBlock::Rule);
            continue;
        }
        let hashes = l.chars().take_while(|c| *c == '#').count();
        if (1..=6).contains(&hashes) && l[hashes..].chars().next().is_none_or(|c| c == ' ') {
            flush(&mut para, &mut out);
            out.push(MdBlock::Heading(hashes as u8, l[hashes..].trim().trim_end_matches('#').trim().to_string()));
            continue;
        }
        if let Some((number, rest)) = list_marker(l) {
            flush(&mut para, &mut out);
            // A top-level item of the other kind starts a new list.
            let continues = match out.last() {
                Some(MdBlock::List(items)) => ind > 0 || items.first().is_some_and(|f| f.number.is_some() == number.is_some()),
                _ => false,
            };
            if !continues {
                levels.clear();
                out.push(MdBlock::List(vec![]));
            }
            while levels.last().is_some_and(|&top| top > ind + 1) {
                levels.pop();
            }
            if levels.last().is_none_or(|&top| ind > top + 1) {
                levels.push(ind);
            }
            let (task, rest) = match rest.get(..4) {
                Some("[ ] ") => (Some(false), &rest[4..]),
                Some("[x] " | "[X] ") => (Some(true), &rest[4..]),
                _ => (None, rest),
            };
            if let Some(MdBlock::List(items)) = out.last_mut() {
                items.push(ListItem { depth: levels.len() - 1, number, task, text: rest.trim().to_string() });
            }
            continue;
        }
        // An indented line under a list item carries on that item.
        if in_list && (ind >= 2 || lines.get(i.wrapping_sub(2)).is_some_and(|p| !p.trim().is_empty())) {
            if let Some(MdBlock::List(items)) = out.last_mut()
                && let Some(last) = items.last_mut()
            {
                if !last.text.is_empty() {
                    last.text.push(' ');
                }
                last.text.push_str(l.trim_end());
                continue;
            }
        }
        para.push(l);
    }
    flush(&mut para, &mut out);
    out
}

/// A parsed run of inline Markdown: the layout job, then the char ranges of
/// its code spans (drawn as chips) and of its links (with their targets).
struct Inline {
    job: LayoutJob,
    codes: Vec<(usize, usize)>,
    links: Vec<(usize, usize, String)>,
}

/// The link at `i` (`[text](url)` or `![alt](url)`): the text's char range,
/// the url, and where the link ends.
fn link_at(chars: &[char], i: usize) -> Option<(usize, usize, String, usize)> {
    let open = if chars[i] == '!' { i + 1 } else { i };
    if chars.get(open) != Some(&'[') {
        return None;
    }
    let mut depth = 0;
    let close = (open..chars.len()).find(|&k| {
        match chars[k] {
            '[' => depth += 1,
            ']' => depth -= 1,
            _ => {}
        }
        depth == 0
    })?;
    if chars.get(close + 1) != Some(&'(') {
        return None;
    }
    let end = (close + 2..chars.len()).find(|&k| chars[k] == ')')?;
    let url: String = chars[close + 2..end].iter().collect();
    let url = url.split_whitespace().next().unwrap_or("").trim_matches(['<', '>']).to_string();
    Some((open + 1, close, url, end + 1))
}

/// A bare `http(s)://` link at `i` (at a word start): its end, without
/// trailing punctuation.
fn bare_url(chars: &[char], i: usize) -> Option<usize> {
    if i > 0 && !chars[i - 1].is_whitespace() && !"(<\"'".contains(chars[i - 1]) {
        return None;
    }
    let rest: String = chars[i..chars.len().min(i + 8)].iter().collect();
    if !(rest.starts_with("http://") || rest.starts_with("https://")) {
        return None;
    }
    let mut e = i;
    while e < chars.len() && !chars[e].is_whitespace() && !"<>\"`".contains(chars[e]) {
        e += 1;
    }
    while e > i && ".,;:!?)'*_".contains(chars[e - 1]) {
        // Keep a closing paren that has its opening one in the url.
        if chars[e - 1] == ')' && chars[i..e].iter().filter(|c| **c == '(').count() >= chars[i..e].iter().filter(|c| **c == ')').count() {
            break;
        }
        e -= 1;
    }
    (e > i + 8).then_some(e)
}

/// Inline Markdown (`**bold**`, `*italic*`, `~~struck~~`, `` `code` ``,
/// links) as a wrapped layout job.
#[allow(clippy::too_many_arguments)]
fn md_job(text: &str, size: f32, line_h: f32, color: Color32, accent: Color32, weight: u16, bold: u16, width: f32) -> Inline {
    #[derive(Clone, Copy, Default)]
    struct Style {
        strong: bool,
        em: bool,
        strike: bool,
        code: bool,
        link: bool,
    }
    let mut out = Inline { job: LayoutJob::default(), codes: vec![], links: vec![] };
    let mut st = Style::default();
    let mut after_code = false;
    let mut buf = String::new();
    let mut at = 0usize;
    // The link being drawn: where its text ends, where the link ends, its
    // target, and its first char in the job.
    let mut link: Option<(usize, usize, String, usize)> = None;
    let push = |out: &mut Inline, s: &str, st: Style, after_code: bool, at: &mut usize| {
        if s.is_empty() {
            return;
        }
        let n = s.chars().count();
        // Room for the chip's padding either side of a code span.
        let lead = if st.code || after_code { size * 0.3 } else { 0.0 };
        let c = if st.link { accent } else { color };
        let mut fmt = if st.code {
            out.codes.push((*at, *at + n));
            TextFormat { font_id: mono(size * 0.84, PROSE_WEIGHT), color: c, line_height: Some(line_h), ..Default::default() }
        } else {
            TextFormat { font_id: sans(size, if st.strong { bold } else { weight }), color: c, line_height: Some(line_h), ..Default::default() }
        };
        fmt.italics = st.em;
        if st.strike {
            fmt.strikethrough = Stroke::new(1.0, c);
        }
        if st.link {
            fmt.underline = Stroke::new(1.0, alpha(c, 0.45));
        }
        // A symbol asked for as emoji (`⚠️`, `❤️`: followed by U+FE0F) goes
        // to the emoji font, past the text fonts that also have it.
        let mut lead = lead;
        let mut rest = s;
        while let Some(k) = rest.find('\u{fe0f}') {
            let sym = rest[..k].char_indices().next_back().map_or(k, |(j, _)| j);
            out.job.append(&rest[..sym], lead, fmt.clone());
            let end = k + '\u{fe0f}'.len_utf8();
            let emoji = TextFormat { font_id: FontId::new(fmt.font_id.size, egui::FontFamily::Name(crate::theme::EMOJI.into())), ..fmt.clone() };
            out.job.append(&rest[sym..end], if sym == 0 { lead } else { 0.0 }, emoji);
            lead = 0.0;
            rest = &rest[end..];
        }
        out.job.append(rest, lead, fmt);
        *at += n;
    };
    let chars: Vec<char> = text.chars().collect();
    let space = |k: Option<&char>| k.is_none_or(|c| c.is_whitespace());
    // Whether `delim` turns up again after `from` (so an opening one is real).
    let closes = |delim: &str, from: usize| {
        let rest: String = chars[from..].iter().collect();
        rest.match_indices(delim).any(|(k, _)| {
            let k = rest[..k].chars().count() + from;
            k > from && !chars[k - 1].is_whitespace()
        })
    };
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        macro_rules! flush {
            () => {
                push(&mut out, &buf, st, after_code, &mut at);
                #[allow(unused_assignments)]
                {
                    after_code &= buf.is_empty();
                }
                buf.clear();
            };
        }
        if link.as_ref().is_some_and(|l| i == l.0) {
            flush!();
            let (_, end, url, start) = link.take().unwrap();
            out.links.push((start, at, url));
            st.link = false;
            // Skip the `](url)`.
            i = end;
            continue;
        }
        if st.code {
            if c == '`' {
                flush!();
                after_code = true;
                st.code = false;
            } else {
                buf.push(c);
            }
            i += 1;
            continue;
        }
        if c == '\\' && chars.get(i + 1).is_some_and(|n| n.is_ascii_punctuation()) {
            buf.push(chars[i + 1]);
            i += 2;
            continue;
        }
        if c == '`' && chars[i + 1..].contains(&'`') {
            flush!();
            st.code = true;
            i += 1;
            continue;
        }
        if link.is_none()
            && (c == '[' || c == '!')
            && let Some((a, b, url, end)) = link_at(&chars, i)
        {
            flush!();
            // Draw the text (its own emphasis and all), then skip the `](url)`.
            st.link = true;
            link = Some((b, end, url, at));
            i = a;
            continue;
        }
        if link.is_none()
            && c == '<'
            && let Some(e) = chars[i + 1..].iter().position(|c| *c == '>')
        {
            let inner: String = chars[i + 1..i + 1 + e].iter().collect();
            if inner.starts_with("http://") || inner.starts_with("https://") {
                flush!();
                st.link = true;
                buf.push_str(&inner);
                let start = at;
                flush!();
                out.links.push((start, at, inner));
                st.link = false;
                i += e + 2;
                continue;
            }
        }
        if link.is_none()
            && (c == 'h')
            && let Some(e) = bare_url(&chars, i)
        {
            flush!();
            let url: String = chars[i..e].iter().collect();
            st.link = true;
            buf.push_str(&url);
            let start = at;
            flush!();
            out.links.push((start, at, url));
            st.link = false;
            i = e;
            continue;
        }
        let two = chars.get(i + 1) == Some(&c);
        if (c == '*' || c == '_' || c == '~') && two {
            let prev = if i > 0 { chars.get(i - 1) } else { None };
            let next = chars.get(i + 2);
            let word = |k: Option<&char>| k.is_some_and(|c| c.is_alphanumeric());
            let on = if c == '~' { st.strike } else { st.strong };
            let ok = if on { !space(prev) && !(c == '_' && word(next)) } else { !space(next) && !(c == '_' && word(prev)) && closes(&format!("{c}{c}"), i + 2) };
            if ok {
                flush!();
                if c == '~' {
                    st.strike = !st.strike;
                } else {
                    st.strong = !st.strong;
                }
                i += 2;
                continue;
            }
        } else if c == '*' || c == '_' {
            let prev = if i > 0 { chars.get(i - 1) } else { None };
            let next = chars.get(i + 1);
            let word = |k: Option<&char>| k.is_some_and(|c| c.is_alphanumeric());
            let ok = if st.em { !space(prev) && !(c == '_' && word(next)) } else { !space(next) && !(c == '_' && word(prev)) && closes(&c.to_string(), i + 1) };
            if ok {
                flush!();
                st.em = !st.em;
                i += 1;
                continue;
            }
        }
        buf.push(c);
        i += 1;
    }
    push(&mut out, &buf, st, after_code, &mut at);
    out.job.wrap = TextWrapping { max_width: width, ..Default::default() };
    out
}

/// The rects (relative to the galley) a char range covers, one per row.
fn span_rects(g: &Galley, a: usize, b: usize, size: f32) -> Vec<Rect> {
    let mut out = vec![];
    let mut start: Option<Rect> = None;
    let mut last = Rect::NOTHING;
    for ci in a..b {
        let l = g.pos_from_cursor(egui::text::CCursor::new(ci));
        let r = g.pos_from_cursor(egui::text::CCursor::new(ci + 1));
        let glyph = if (r.top() - l.top()).abs() < 0.5 { Rect::from_min_max(l.min, pos2(r.left(), l.bottom())) } else { Rect::from_min_max(l.min, pos2(l.left() + size * 0.5, l.bottom())) };
        match start {
            Some(s) if (s.top() - glyph.top()).abs() < 0.5 => last = glyph,
            Some(s) => {
                out.push(s.union(last));
                start = Some(glyph);
                last = glyph;
            }
            None => {
                start = Some(glyph);
                last = glyph;
            }
        }
    }
    if let Some(s) = start {
        out.push(s.union(last));
    }
    out
}

/// Lays out `text` and paints it at `pos` with its code spans on rounded
/// chips and its links clickable. Returns the height.
#[allow(clippy::too_many_arguments)]
fn md_text(ui: &Ui, p: &Painter, t: &Theme, pos: Pos2, text: &str, size: f32, line_h: f32, color: Color32, weight: u16, bold: u16, width: f32) -> f32 {
    md_text_at(ui, p, t, pos, text, size, line_h, color, weight, bold, width, 0)
}

/// `md_text` with `salt` telling apart the same text at the same x (table cells).
#[allow(clippy::too_many_arguments)]
fn md_text_at(ui: &Ui, p: &Painter, t: &Theme, pos: Pos2, text: &str, size: f32, line_h: f32, color: Color32, weight: u16, bold: u16, width: f32, salt: u64) -> f32 {
    let measure = color == Color32::TRANSPARENT;
    let accent = if measure { color } else { t.accent };
    let Inline { job, codes, links } = md_job(text, size, line_h, color, accent, weight, bold, width);
    let g = ui.fonts_mut(|f| f.layout_job(job));
    let h = g.size().y;
    if measure {
        p.galley(pos, g, color);
        return h;
    }
    let pad = size * 0.28;
    for (a, b) in codes {
        for r in span_rects(&g, a, b, size) {
            let r = Rect::from_min_max(pos2(r.left() - pad, r.center().y - size * 0.68), pos2(r.right() + pad, r.center().y + size * 0.62)).translate(pos.to_vec2());
            p.rect_filled(r, cr(5.0), t.bg2);
        }
    }
    let rects: Vec<(Vec<Rect>, &String)> = links.iter().map(|(a, b, url)| (span_rects(&g, *a, *b, size), url)).collect();
    widgets::selectable_galley(ui, p, pos, g, color, (text, pos.x.to_bits(), salt));
    // After the text, so a link wins the click over selecting.
    for (k, (rs, url)) in rects.into_iter().enumerate() {
        for (j, r) in rs.into_iter().enumerate() {
            let r = r.translate(pos.to_vec2()).intersect(p.clip_rect());
            let id = ui.scope_id().with(("md-link", text, pos.x.to_bits(), salt, k, j));
            let resp = ui.interact(r, id, Sense::click()).on_hover_cursor(CursorIcon::PointingHand).on_hover_text(url.as_str());
            if resp.hovered() {
                p.hline(r.x_range(), r.bottom() - 1.0, Stroke::new(1.0, t.accent));
            }
            if resp.clicked() && !url.is_empty() {
                ui.ctx().open_url(egui::OpenUrl::new_tab(url.clone()));
            }
        }
    }
    h
}

/// `.md`: paragraphs, headings, lists, tables, code blocks, quotes and rules.
/// Returns the height used.
#[allow(clippy::too_many_arguments)]
pub(crate) fn md(ui: &Ui, p: &Painter, pos: Pos2, w: f32, text: &str, size: f32, lh_em: f32, color: Color32) -> f32 {
    let t = theme(ui.ctx());
    let line_h = (size * lh_em).round();
    let paint = color != Color32::TRANSPARENT;
    let marker = if paint { t.text2 } else { color };
    let mut y = pos.y;
    let gap = size * 0.85;
    for (k, b) in md_parse(text).iter().enumerate() {
        if k > 0 {
            y += if matches!(b, MdBlock::Heading(..)) { size * 1.25 } else { gap };
        }
        match b {
            MdBlock::Para(s) => {
                y += md_text(ui, p, &t, pos2(pos.x, y), s, size, line_h, color, PROSE_WEIGHT, PROSE_BOLD, w);
            }
            MdBlock::Heading(level, s) => {
                let hs = size * [1.36, 1.22, 1.1, 1.0, 0.95, 0.9][(*level as usize - 1).min(5)];
                let fg = if paint && *level >= 5 { t.text2 } else { color };
                let h = md_text(ui, p, &t, pos2(pos.x, y), s, hs, (hs * 1.3).round(), fg, PROSE_BOLD, PROSE_BOLD, w);
                y += h + size * 0.45 - gap;
            }
            MdBlock::List(items) => {
                // ul/ol padding-left 1.35em, li padding-left .18em, li + li margin-top .35em.
                let step = size * 1.35;
                let indent = step + size * 0.18;
                for (n, it) in items.iter().enumerate() {
                    if n > 0 {
                        y += size * 0.35;
                    }
                    let x = pos.x + it.depth as f32 * step;
                    let first = line_h / 2.0;
                    let (tx, tw) = (x + indent, w - indent - it.depth as f32 * step);
                    let h = md_text_at(ui, p, &t, pos2(tx, y), &it.text, size, line_h, color, PROSE_WEIGHT, PROSE_BOLD, tw, n as u64 + 1);
                    if paint {
                        let mc = pos2(x + size * 0.72, y + first + 0.5);
                        match (&it.number, it.task) {
                            (_, Some(done)) => {
                                let s = size * 0.82;
                                let r = Rect::from_center_size(mc, vec2(s, s));
                                if done {
                                    p.rect_filled(r, cr(3.0), t.accent);
                                    let pts = [pos2(r.left() + s * 0.24, r.center().y), pos2(r.left() + s * 0.43, r.bottom() - s * 0.27), pos2(r.right() - s * 0.22, r.top() + s * 0.28)];
                                    p.line(pts.to_vec(), Stroke::new(1.6, t.on_accent));
                                } else {
                                    p.rect_stroke(r, cr(3.0), Stroke::new(1.2, t.text2), StrokeKind::Inside);
                                }
                            }
                            (Some(num), None) => {
                                let m = galley(ui, format!("{num}."), sans(size, 620), marker);
                                put(p, pos2(x + step - size * 0.25, y + first), Align2::RIGHT_CENTER, m);
                            }
                            (None, None) => {
                                match it.depth {
                                    0 => p.circle_filled(mc, size * 0.16, marker),
                                    1 => p.circle_stroke(mc, size * 0.15, Stroke::new(1.1, marker)),
                                    _ => p.rect_filled(Rect::from_center_size(mc, vec2(size * 0.27, size * 0.27)), cr(0.5), marker),
                                };
                            }
                        }
                    }
                    y += h;
                }
            }
            MdBlock::Table { align, head, rows } => {
                y += md_table(ui, p, &t, pos2(pos.x, y), w, align, head, rows, size, color);
            }
            MdBlock::Code { lang, text } => {
                y += md_code(ui, p, &t, pos2(pos.x, y), w, lang, text, size, color);
            }
            MdBlock::Quote(body) => {
                let inset = size * 0.95;
                let fg = if paint { t.text2 } else { color };
                let h = md(ui, p, pos2(pos.x + inset, y), w - inset, body, size, lh_em, fg);
                if paint {
                    p.rect_filled(Rect::from_min_size(pos2(pos.x, y), vec2(3.0, h)), cr(1.5), t.line2);
                }
                y += h;
            }
            MdBlock::Rule => {
                if paint {
                    p.hline(pos.x..=pos.x + w, y + size * 0.4, Stroke::new(1.0, t.line));
                }
                y += size * 0.8;
            }
        }
    }
    y - pos.y
}

/// What a fenced block is called on its card, and whether it is coloured as code is. One with no
/// language that reads as a design is one.
fn code_kind(lang: &str, text: &str) -> (String, bool) {
    const COLOURED: [(&str, &str); 21] = [
        ("weave", "Design"), ("ploceus", "Design"), ("rust", "Rust"), ("rs", "Rust"), ("js", "JavaScript"), ("javascript", "JavaScript"), ("ts", "TypeScript"),
        ("typescript", "TypeScript"), ("c", "C"), ("cpp", "C++"), ("c++", "C++"), ("java", "Java"), ("go", "Go"), ("json", "JSON"), ("swift", "Swift"),
        ("kotlin", "Kotlin"), ("py", "Python"), ("python", "Python"), ("toml", "TOML"), ("yaml", "YAML"), ("css", "CSS"),
    ];
    const OURS: [&str; 8] = ["param ", "part ", "check ", "load ", "loadcase ", "fixed ", "design ", "printer "];
    let l = lang.to_ascii_lowercase();
    if let Some((_, name)) = COLOURED.iter().find(|c| c.0 == l) {
        return (name.to_string(), true);
    }
    if l.is_empty() && text.lines().any(|t| OURS.iter().any(|w| t.trim_start().starts_with(w))) {
        return ("Design".into(), true);
    }
    match l.as_str() {
        "sh" | "bash" | "zsh" | "shell" | "console" => ("Terminal".into(), false),
        "" | "text" | "txt" | "plain" => ("Text".into(), false),
        _ => (lang.to_string(), false),
    }
}

/// A fenced code block: a card as the chat's others are, with what it is and a button that copies
/// it over the code. One line has no need of a name: the button is beside it.
#[allow(clippy::too_many_arguments)]
fn md_code(ui: &Ui, p: &Painter, t: &Theme, pos: Pos2, w: f32, lang: &str, text: &str, size: f32, color: Color32) -> f32 {
    const HEAD: f32 = 36.0;
    const SIDE: f32 = 14.0;
    const COPY: f32 = 40.0;
    let paint = color != Color32::TRANSPARENT;
    let fs = size * 0.84;
    let lh = (fs * 1.65).round();
    let font = mono(fs, 450);
    let (name, coloured) = code_kind(lang, text);
    let one = !text.trim_end().contains('\n');
    let mut job = LayoutJob::default();
    let pal = palette(t);
    for (k, line) in text.split('\n').enumerate() {
        if k > 0 {
            job.append("\n", 0.0, TextFormat { font_id: font.clone(), color, line_height: Some(lh), ..Default::default() });
        }
        if coloured && paint {
            let lj = code_job(t, &pal, line, font.clone());
            for sec in lj.sections {
                let mut f = sec.format;
                f.line_height = Some(lh);
                job.append(&lj.text[sec.byte_range.start.0..sec.byte_range.end.0], 0.0, f);
            }
        } else {
            let fg = if paint { t.text } else { color };
            job.append(line, 0.0, TextFormat { font_id: font.clone(), color: fg, line_height: Some(lh), ..Default::default() });
        }
    }
    // (Lines stay whole: what is longer than the card scrolls sideways.)
    job.wrap = TextWrapping { max_width: f32::INFINITY, ..Default::default() };
    let g = ui.fonts_mut(|f| f.layout_job(job));
    let (head, pad) = if one { (0.0, 11.0) } else { (HEAD, 12.0) };
    let h = head + g.size().y + 2.0 * pad;
    if paint {
        let card = Rect::from_min_size(pos, vec2(w, h));
        p.rect(card, cr(14.0), t.bg, Stroke::new(1.0, t.line2), StrokeKind::Inside);
        let mid = if one { pad + lh / 2.0 } else { HEAD / 2.0 };
        if !one {
            put(p, pos2(card.left() + SIDE, card.top() + mid), Align2::LEFT_CENTER, galley(ui, name, sans(13.0, 560), t.text2));
            widgets::hline(p, card.left() + 1.0, card.right() - 1.0, card.top() + HEAD - 0.5, t.line);
        }
        let inside = Rect::from_min_max(card.min + vec2(1.0, head), card.max - vec2(if one { COPY } else { 1.0 }, 1.0));
        let over = (g.size().x + 2.0 * SIDE - 1.0 - inside.width()).max(0.0);
        let id = ui.scope_id().with(("code-at", text, pos.x.to_bits()));
        let mut at = ui.data(|d| d.get_temp::<f32>(id)).unwrap_or(0.0);
        if over > 0.0 && ui.rect_contains_pointer(inside) {
            let d = ui.input(|i| i.smooth_scroll_delta());
            at -= if d.x.abs() > d.y.abs() { d.x } else { 0.0 };
        }
        at = at.clamp(0.0, over);
        ui.data_mut(|d| d.insert_temp(id, at));
        let cp = p.with_clip_rect(inside.intersect(p.clip_rect()));
        widgets::selectable_galley(ui, &cp, pos2(pos.x + SIDE - at, pos.y + head + pad), g, t.text, ("md-code", text, pos.x.to_bits()));
        fade_side(&cp, Rect::from_min_max(pos2(inside.right() - 28.0, inside.top() + 1.0), inside.max - vec2(0.0, 4.0)), t.bg, ((over - at) / 12.0).min(1.0), false);
        fade_side(&cp, Rect::from_min_max(inside.min + vec2(0.0, 1.0), pos2(inside.left() + 28.0, inside.bottom() - 4.0)), t.bg, (at / 12.0).min(1.0), true);
        copy_code(ui, p, t, card, mid, text);
    }
    h
}

/// The button of a code block that copies it.
fn copy_code(ui: &Ui, p: &Painter, t: &Theme, card: Rect, mid: f32, text: &str) {
    let r = Rect::from_center_size(pos2(card.right() - 20.0, card.top() + mid), vec2(26.0, 26.0));
    let id = ui.scope_id().with(("copy-code", text, card.min.x.to_bits()));
    let resp = ui.interact(r, id, Sense::click()).on_hover_cursor(CursorIcon::PointingHand).on_hover_text("Copy");
    let now = ui.input(|i| i.time);
    if resp.clicked() {
        ui.ctx().copy_text(text.to_string());
        ui.data_mut(|d| d.insert_temp(id, now));
    }
    let done = ui.data(|d| d.get_temp::<f64>(id)).is_some_and(|at| now - at < 1.5);
    let h = widgets::hover_css(ui, &resp);
    p.rect_filled(r, cr(8.0), alpha(t.bg2, h));
    paint(p, if done { icons::CHECK } else { icons::COPY }, r.center(), 14.0, if done { t.ok } else { lerp_color(t.muted, t.text, h) });
    widgets::ring(p, &resp, r, 8.0, t.accent);
}

/// A pipe table: a bordered card with a tinted header row and a rule between
/// rows. Columns take their natural width when they fit in `w`; otherwise
/// each keeps a minimum and the rest of the room goes to the widest, whose
/// cells wrap. Returns the height.
#[allow(clippy::too_many_arguments)]
fn md_table(ui: &Ui, p: &Painter, t: &Theme, pos: Pos2, w: f32, align: &[Align2], head: &[String], rows: &[Vec<String>], size: f32, color: Color32) -> f32 {
    let ts = (size * 0.93).round();
    let lh = (ts * 1.4).round();
    let py = (ts * 0.42).round();
    let n = align.len();
    let weight = |r: usize| if r == 0 { PROSE_BOLD } else { PROSE_WEIGHT };
    let all: Vec<&[String]> = std::iter::once(head).chain(rows.iter().map(|r| r.as_slice())).collect();
    let layout = |s: &str, r: usize, wrap: f32| ui.fonts_mut(|f| f.layout_job(md_job(s, ts, lh, Color32::WHITE, Color32::WHITE, weight(r), PROSE_BOLD, wrap).job));
    // Natural (one-line) width and longest-word width of every column.
    // `body`: the natural width of the body cells only (and the header's
    // longest word), so when room is short the header wraps first.
    let mut nat = vec![0.0f32; n];
    let mut min = vec![0.0f32; n];
    let mut body = vec![0.0f32; n];
    for (r, row) in all.iter().enumerate() {
        for (c, s) in row.iter().enumerate() {
            let one = layout(s, r, f32::INFINITY).size().x.ceil();
            nat[c] = nat[c].max(one);
            let word = s.split_whitespace().max_by_key(|x| x.chars().count()).unwrap_or("");
            let word = layout(word, r, f32::INFINITY).size().x.ceil();
            min[c] = min[c].max(word);
            body[c] = body[c].max(if r == 0 { word } else { one });
        }
    }
    let total: f32 = nat.iter().sum();
    let body_total: f32 = body.iter().sum();
    // Roomy cell padding, tighter when the table would not fit with it.
    let pad_room = |px: f32| (w - 2.0 * px * n as f32 - 1.0).max(n as f32 * ts);
    let px = (ts * 0.75).round();
    let px = if body_total <= pad_room(px) { px } else { (ts * 0.45).round() };
    let room = pad_room(px);
    let cols: Vec<f32> = if total <= room {
        nat.clone()
    } else if body_total <= room {
        let spare = room - body_total;
        let want = total - body_total;
        body.iter().zip(&nat).map(|(b, x)| b + spare * (x - b) / want).collect()
    } else {
        // Every column gets up to its longest word (capped so one long token
        // cannot starve the rest), then the spare goes by how much each wants.
        let cap = room / n as f32;
        let base: Vec<f32> = min.iter().zip(&nat).map(|(m, x)| m.min(*x).min(cap.max(ts * 3.0))).collect();
        let spare = (room - base.iter().sum::<f32>()).max(0.0);
        let want: f32 = nat.iter().zip(&base).map(|(x, b)| x - b).sum();
        base.iter().zip(&nat).map(|(b, x)| b + if want > 0.0 { spare * (x - b) / want } else { 0.0 }).collect()
    };
    let width: f32 = cols.iter().map(|c| c + 2.0 * px).sum::<f32>().min(w);
    let heights: Vec<f32> = all
        .iter()
        .enumerate()
        .map(|(r, row)| row.iter().enumerate().map(|(c, s)| layout(s, r, cols[c]).size().y).fold(lh, f32::max) + 2.0 * py)
        .collect();
    let height: f32 = heights.iter().sum();
    let paint = color != Color32::TRANSPARENT;
    let card = Rect::from_min_size(pos, vec2(width, height));
    if paint {
        let r = 8.0;
        p.rect_filled(card, cr(r), t.bg);
        p.rect_filled(Rect::from_min_size(pos, vec2(width, heights[0])), corners(true, false, r as u8), t.bg2);
    }
    let mut y = pos.y;
    for (r, row) in all.iter().enumerate() {
        if paint && r > 0 {
            p.hline(card.x_range(), y, Stroke::new(1.0, t.line));
        }
        let mut x = pos.x;
        for (c, s) in row.iter().enumerate() {
            let cw = cols[c];
            let dx = match align[c].x() {
                egui::Align::Min => 0.0,
                a => {
                    let gw = layout(s, r, cw).size().x;
                    if a == egui::Align::Max { cw - gw } else { (cw - gw) / 2.0 }
                }
            };
            let fg = if r == 0 && paint { t.text } else { color };
            md_text_at(ui, p, t, pos2(x + px + dx.max(0.0), y + py), s, ts, lh, fg, weight(r), PROSE_BOLD, cw + 0.5, (r * n + c) as u64 + 1);
            x += cw + 2.0 * px;
        }
        y += heights[r];
    }
    if paint {
        p.rect_stroke(card, cr(8.0), Stroke::new(1.0, t.line), StrokeKind::Inside);
    }
    height
}

/// Height `md` would use, without painting.
pub(crate) fn md_measure(ui: &Ui, w: f32, text: &str, size: f32, lh_em: f32) -> f32 {
    let p = ui.painter().clone().with_clip_rect(Rect::NOTHING);
    md(ui, &p, pos2(0.0, 0.0), w, text, size, lh_em, Color32::TRANSPARENT)
}

// ================================================================ motion
//
// The old app's timing, exactly: CSS `cubic-bezier()` curves solved for y at x,
// svelte's `cubicOut`, CSS transitions that restart from the current value (and
// shorten when they reverse), and CSS animations that play when an element
// appears. Everything runs on `now()`, which `PLOCEUS_CHAT_T_MS=<ms>` freezes that
// many milliseconds after the chat is first drawn (for mid-animation shots).

#[derive(Clone, Copy, PartialEq)]
enum Curve {
    Bez(f32, f32, f32, f32),
    /// svelte/easing `cubicOut`.
    CubicOut,
}

/// `--ease`
const EASE: Curve = Curve::Bez(0.22, 1.0, 0.36, 1.0);
/// `--spring`
const SPRING: Curve = Curve::Bez(0.34, 1.4, 0.64, 1.0);
/// CSS `ease`, the default timing function.
const CSS_EASE: Curve = Curve::Bez(0.25, 0.1, 0.25, 1.0);
const EASE_IN: Curve = Curve::Bez(0.42, 0.0, 1.0, 1.0);
const EASE_OUT: Curve = Curve::Bez(0.0, 0.0, 0.58, 1.0);
const EASE_IN_OUT: Curve = Curve::Bez(0.42, 0.0, 0.58, 1.0);
const CUBIC_OUT: Curve = Curve::CubicOut;

impl Curve {
    /// Output progress at input progress `x` (clamped to 0..1); may overshoot.
    fn at(self, x: f32) -> f32 {
        let x = x.clamp(0.0, 1.0);
        match self {
            Curve::CubicOut => {
                let f = x - 1.0;
                f * f * f + 1.0
            }
            Curve::Bez(x1, y1, x2, y2) => {
                if x <= 0.0 || x >= 1.0 {
                    return x;
                }
                let (x1, y1, x2, y2, x) = (x1 as f64, y1 as f64, x2 as f64, y2 as f64, x as f64);
                let (cx, cy) = (3.0 * x1, 3.0 * y1);
                let (bx, by) = (3.0 * (x2 - x1) - cx, 3.0 * (y2 - y1) - cy);
                let (ax, ay) = (1.0 - cx - bx, 1.0 - cy - by);
                let fx = |t: f64| ((ax * t + bx) * t + cx) * t;
                // Newton first, bisection if it stalls.
                let mut t = x;
                let mut solved = false;
                for _ in 0..8 {
                    let err = fx(t) - x;
                    if err.abs() < 1e-7 {
                        solved = true;
                        break;
                    }
                    let d = (3.0 * ax * t + 2.0 * bx) * t + cx;
                    if d.abs() < 1e-6 {
                        break;
                    }
                    t -= err / d;
                }
                if !solved || !(0.0..=1.0).contains(&t) {
                    let (mut lo, mut hi) = (0.0, 1.0);
                    t = x;
                    for _ in 0..40 {
                        if fx(t) < x {
                            lo = t;
                        } else {
                            hi = t;
                        }
                        t = (lo + hi) / 2.0;
                    }
                }
                (((ay * t + by) * t + cy) * t) as f32
            }
        }
    }
}

/// The chat's clock in seconds. With `PLOCEUS_CHAT_T_MS` set it stops that long
/// after its first reading, so every animation a scene starts on its first
/// frame is held at that point. (On the way there no frame takes over 1/30 s of it, so a slow
/// start skips nothing.)
fn now(ctx: &egui::Context) -> f64 {
    static FREEZE: std::sync::OnceLock<Option<f64>> = std::sync::OnceLock::new();
    let real = ctx.input(|i| i.time);
    match FREEZE.get_or_init(|| std::env::var("PLOCEUS_CHAT_T_MS").ok().and_then(|v| v.trim().parse::<f64>().ok()).map(|ms| ms / 1000.0)) {
        None => real,
        Some(t) => {
            // The first reading, the last one, and the time let through since the first.
            let (start, _, run) = ctx.data_mut(|d| {
                let c = d.get_temp_mut_or_insert_with(gid("chat-clock"), || (real, real, 0.0f64));
                *c = (c.0, real, (c.2 + (real - c.1).min(1.0 / 30.0)).min(*t));
                *c
            });
            start + run
        }
    }
}

trait Tween: Copy + PartialEq + Send + Sync + 'static {
    fn tween(self, to: Self, q: f32) -> Self;
}

impl Tween for f32 {
    fn tween(self, to: Self, q: f32) -> Self {
        self + (to - self) * q
    }
}

impl Tween for Color32 {
    /// Premultiplied sRGB, as browsers interpolate colours in transitions.
    fn tween(self, to: Self, q: f32) -> Self {
        let c = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * q).round().clamp(0.0, 255.0) as u8;
        Color32::from_rgba_premultiplied(c(self.r(), to.r()), c(self.g(), to.g()), c(self.b(), to.b()), c(self.a(), to.a()))
    }
}

#[derive(Clone, Copy)]
struct Tw<T> {
    from: T,
    to: T,
    start: f64,
    delay: f32,
    dur: f32,
    curve: Curve,
    pass: u64,
}

impl<T: Tween> Tw<T> {
    fn progress(&self, now: f64) -> (f32, bool) {
        if self.dur <= 0.0 {
            return (1.0, false);
        }
        let x = ((now - self.start) as f32 - self.delay) / self.dur;
        (self.curve.at(x), x < 1.0)
    }
}

/// A CSS transition (or a svelte `transition:`) of one value toward `target`:
/// it starts where the value is now, takes `dur` seconds after `delay`, and
/// when it reverses it is shortened to the part already travelled. An element
/// that was not drawn last pass is new: it starts at its target, as in CSS.
fn tween<T: Tween>(ctx: &egui::Context, id: Id, target: T, dur: f32, delay: f32, curve: Curve) -> T {
    let t = now(ctx);
    let pass = ctx.cumulative_pass_nr();
    let fresh = Tw { from: target, to: target, start: t, delay: 0.0, dur: 0.0, curve, pass };
    let mut s = ctx.data(|d| d.get_temp::<Tw<T>>(id)).filter(|s| s.pass + 1 >= pass).unwrap_or(fresh);
    if target != s.to {
        let (q, _) = s.progress(t);
        let current = s.from.tween(s.to, q);
        let factor = if target == s.from { q.clamp(0.0, 1.0) } else { 1.0 };
        s = Tw { from: current, to: target, start: t, delay: delay * factor, dur: dur * factor, curve, pass };
    }
    s.pass = pass;
    let (q, running) = s.progress(t);
    if running {
        ctx.request_repaint();
    }
    ctx.data_mut(|d| d.insert_temp(id, s));
    s.from.tween(s.to, q)
}

/// A 0→1 transition while `on`, 1→0 when it turns off.
fn tb(ui: &Ui, id: Id, on: bool, dur: f32, curve: Curve) -> f32 {
    tween(ui.ctx(), id, if on { 1.0 } else { 0.0 }, dur, 0.0, curve)
}

/// A colour transition.
fn tc(ui: &Ui, id: Id, target: Color32, dur: f32, curve: Curve) -> Color32 {
    tween(ui.ctx(), id, target, dur, 0.0, curve)
}

/// Progress of a CSS animation that started at `born` (eased, may overshoot).
fn played(ctx: &egui::Context, born: f64, dur: f32, curve: Curve) -> f32 {
    let x = ((now(ctx) - born) as f32 / dur).max(0.0);
    if x < 1.0 {
        ctx.request_repaint();
    }
    curve.at(x)
}

/// When the element `key` appeared (for CSS animations that play on insertion);
/// `None` while it is absent.
fn appear(map: &mut HashMap<String, f64>, key: String, present: bool, now: f64) -> Option<f64> {
    if present {
        Some(*map.entry(key).or_insert(now))
    } else {
        map.remove(&key);
        None
    }
}

/// `@keyframes pop` (opacity 0, scale .96, 4px down) at eased progress `q`:
/// (opacity, scale, dy).
fn pop(q: f32) -> (f32, f32, f32) {
    (q.clamp(0.0, 1.0), 0.96 + 0.04 * q, 4.0 * (1.0 - q))
}

/// svelte `slide`: the opacity it gives at `t`.
fn slide_opacity(t: f32) -> f32 {
    (t * 20.0).min(1.0)
}

/// Index of the next shape `ui` paints, to transform what follows.
fn mark(ui: &Ui) -> usize {
    ui.ctx().graphics_mut(|g| g.entry(ui.layer_id()).next_idx().0)
}

/// Scale everything painted since `from` about `origin`, then move it by `d`
/// (a CSS transform with that transform-origin). Clip rects stay put.
fn transform_since(ui: &Ui, from: usize, origin: Pos2, scale: f32, d: egui::Vec2) {
    if scale == 1.0 && d == egui::Vec2::ZERO {
        return;
    }
    let tf = egui::emath::TSTransform { scaling: scale, translation: origin.to_vec2() * (1.0 - scale) + d };
    ui.ctx().graphics_mut(|g| {
        let list = g.entry(ui.layer_id());
        for i in from..list.next_idx().0 {
            list.mutate_shape(egui::layers::ShapeIdx(i), |cs| cs.shape.transform(tf));
        }
    });
}

/// Where the composer slot is, for `editor.rs`: (row fraction, opacity).
/// `.composer-slot`: grid-template-rows .24s --ease both ways; opacity .17s
/// ease-out after .04s on the way in, .14s ease-in on the way out.
pub fn composer_slot(ui: &Ui, shown: bool) -> (f32, f32) {
    let id = gid("composer-slot");
    let rows = tween(ui.ctx(), id.with("rows"), if shown { 1.0 } else { 0.0 }, 0.24, 0.0, EASE);
    let op = if shown { tween(ui.ctx(), id.with("op"), 1.0, 0.17, 0.04, EASE_OUT) } else { tween(ui.ctx(), id.with("op"), 0.0, 0.14, 0.0, EASE_IN) };
    (rows.clamp(0.0, 1.0), op.clamp(0.0, 1.0))
}

// ================================================================ painting helpers

/// Every icon in the chat draws its lines this thick (in points), whatever
/// size it is drawn at, so a 12pt chevron and a 16pt button match.
const ICON_WEIGHT: f32 = 1.4;

fn ic(i: impl Into<icons::Icon>, size: f32) -> icons::Icon {
    let i = i.into();
    // Lucide strokes are in a 24-unit box; scale so the drawn width is fixed.
    // Rounded to a step so the icon cache stays small.
    i.stroke(((ICON_WEIGHT * 24.0 / size) * 20.0).round() / 20.0)
}

fn paint(p: &Painter, i: impl Into<icons::Icon>, c: Pos2, size: f32, color: Color32) {
    icons::paint(p, ic(i, size), c, size, color);
}

fn paint_rot(p: &Painter, i: impl Into<icons::Icon>, c: Pos2, size: f32, color: Color32, angle: f32) {
    icons::paint_rotated(p, ic(i, size), c, size, color, angle);
}

/// `WorkingDots.svelte`: four rounded squares lighting up clockwise, from
/// `born` (when the dots appeared). `working 1.2s ease-in-out infinite`, the
/// dots delayed 0 / .3 / .6 / .9s: until its delay a dot shows its own style
/// (opacity .2, no transform).
pub(crate) fn working_dots(ui: &Ui, p: &Painter, center: Pos2, size: f32, color: Color32, born: f64) {
    let cell = ((size * 0.8) / 2.0).round().max(2.0);
    let gap = (size - cell * 2.0).max(1.0);
    let age = (now(ui.ctx()) - born) as f32;
    let start = center - vec2(cell + gap / 2.0, cell + gap / 2.0);
    // Grid "a b" / "d c", lit in turn a, b, c, d.
    for (cx, cy, delay) in [(0.0, 0.0, 0.0), (1.0, 0.0, 0.3), (1.0, 1.0, 0.6), (0.0, 1.0, 0.9)] {
        let local = age - delay;
        let (op, sc) = if local < 0.0 {
            (0.2, 1.0)
        } else {
            // 0% / 50% / 100%: .2, scale .8; 25%: 1, scale 1.1; each step eased.
            let ph = (local / 1.2).fract();
            let k = if ph < 0.25 {
                EASE_IN_OUT.at(ph / 0.25)
            } else if ph < 0.5 {
                1.0 - EASE_IN_OUT.at((ph - 0.25) / 0.25)
            } else {
                0.0
            };
            (0.2 + 0.8 * k, 0.8 + 0.3 * k)
        };
        let c = start + vec2(cx * (cell + gap) + cell / 2.0, cy * (cell + gap) + cell / 2.0);
        p.rect_filled(Rect::from_center_size(c, vec2(cell, cell) * sc), cr(cell * 0.32 * sc), alpha(color, op));
    }
    ui.ctx().request_repaint();
}

fn corners(top: bool, bottom: bool, r: u8) -> CornerRadius {
    CornerRadius { nw: if top { r } else { 0 }, ne: if top { r } else { 0 }, sw: if bottom { r } else { 0 }, se: if bottom { r } else { 0 } }
}

// ================================================================ pane

/// How wide what is in the chat gets: its text is at most 760 wide.
const COLUMN: f32 = 800.0;

/// How tall the question of a new design is with the room under it, where the composer is in the middle.
pub const ASKED: f32 = 215.0;
/// How much closer they are to each other there.
pub const CLOSER: f32 = 36.0;

/// The middle of `r`, as wide as what is in the chat gets.
pub fn column(r: Rect) -> Rect {
    Rect::from_center_size(r.center(), vec2(r.width().min(COLUMN), r.height()))
}

/// The side pane's chat column: the chat, which ends `foot` over the pane's own end (the composer
/// is there), or the list of chats.
pub fn show(app: &mut App, ui: &mut Ui, rect: Rect, foot: f32) {
    shows::lend(app, ui.ctx());
    panel(app, ui, rect, foot);
    shows::give_back(app, ui.ctx(), now(ui.ctx()));
}

fn panel(app: &mut App, ui: &mut Ui, rect: Rect, foot: f32) {
    let Some(design) = app.active else { return };
    let now = now(ui.ctx());
    let scene = app.editor.scene.clone();
    // Nothing built in it yet (while it builds, take it that there will be).
    let bare = app.docs.get(&design).is_none_or(|d| d.building().is_none() && d.latest.is_some()) && app.current().is_none_or(|p| crate::data::parts(p.model).is_empty());
    let failed = bare && app.docs.get(&design).and_then(|d| d.latest.as_ref()).is_some_and(|b| b.errors > 0);
    // (The tour's is played back, with nobody to ask.)
    let asks: &[_] = if failed { &FIXES } else if !bare { &ASKS } else if app.editor.tour { &[] } else { &STARTS };
    let folder = app.docs.get(&design).and_then(|d| d.path.parent()).map(Path::to_path_buf);
    let st = &mut app.editor.chat;
    if let Some(folder) = folder.or_else(|| st.folder(design).map(Path::to_path_buf)) {
        st.shelf.of(&folder);
    }
    st.advance(now);
    let agents = st.working_on(design);
    st.sims.look(ui.ctx(), design, agents);
    if let Some(r) = st.run.as_ref().filter(|r| !r.live) {
        // The fake run steps on even when nothing on screen animates.
        let next = [1.1, 3.0, 4.2, 5.8].get(r.stage as usize).copied().unwrap_or(0.0);
        let wait = (r.started + next - now).max(0.0) + 0.01;
        ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64(wait));
    }
    // Screenshot scenes of a chat with messages (not in the old app's set).
    if !st.thread_done {
        st.thread_done = true;
        if let Some(s @ ("editor-chat-thread" | "editor-chat-open")) = scene.as_deref() {
            st.design(design).current = Some(1);
            if s == "editor-chat-open" {
                st.scene_top = true;
                for k in ["edit-13", "checks-19"] {
                    st.open.insert(k.into());
                }
            }
        }
        match scene.as_deref() {
            Some("editor-chat-play") => play::scene(st, design, now),
            Some("editor-chat-browser") => install::scene(st, design, now),
            Some(s) if s.starts_with("editor-chat-build-") => build::scene(st, design, &s["editor-chat-build-".len()..], now),
            Some("editor-chat-run") => {
                st.design(design).current = Some(1);
                st.send(design, "Make the door 1 mm thicker.".into(), now, None);
                if let Some(r) = &mut st.run {
                    r.started = now - 3.5;
                }
                st.text = "Also round the corners".into();
            }
            // The run ends 0.1s in: the pill tucks away, the work folds into "Worked for".
            Some("editor-chat-end") => {
                st.design(design).current = Some(1);
                st.send(design, "Make the door 1 mm thicker.".into(), now, None);
                if let Some(r) = &mut st.run {
                    r.started = now - 5.7;
                }
                for _ in 0..3 {
                    st.advance(now);
                }
            }
            // Ploceus works in the first chat while the second is open.
            Some("editor-chat-elsewhere") => {
                st.design(design).current = Some(1);
                st.send(design, "Make the door 1 mm thicker.".into(), now, None);
                st.design(design).current = Some(2);
            }
            Some("editor-chat-type") => {
                st.text = "Can you add a cable gland on the left side?\nIt should fit a 4 mm cable.\nAnd keep the door as it is.".into();
            }
            // Back to the list 30ms in (so the bar's transition shows too).
            Some("editor-chat-list") => st.list_at = Some(now + 0.03),
            _ => {}
        }
    }
    build::scene_step(st, now);
    if let Some(at) = st.list_at {
        if now >= at {
            st.list_at = None;
            st.list = true;
        } else {
            ui.ctx().request_repaint();
        }
    }
    // Another design's chat slides in, .22s --ease from 12px to the side, its messages rising. One
    // opened from the list is there at once: the change of views is movement enough.
    let mut born = now;
    if st.mount != Some((design, st.list)) {
        if st.mount.is_none_or(|m| m.0 != design) {
            st.mounted_at = now;
            st.seen.clear();
            (st.find, st.find_focus) = (None, false);
        } else if st.list {
            (st.find, st.find_focus) = (None, false);
        } else {
            st.seen.retain(|k, _| k.starts_with("dots-"));
            born = now - 10.0;
        }
        st.mount = Some((design, st.list));
    }
    let q = played(ui.ctx(), st.mounted_at, 0.22, EASE);
    let col = rect.translate(vec2((1.0 - q) * 12.0, 0.0));
    let mut cui = ui.new_child(egui::UiBuilder::new().max_rect(col).id_salt("chat-col"));
    cui.set_clip_rect(rect.intersect(ui.clip_rect()));
    cui.multiply_opacity(q.clamp(0.0, 1.0));

    // The chat and the list take each other's place: one leaves to its side as it fades, then the
    // other comes in from its own, the list on the right. The header stays where it is, and what
    // differs in it changes over. `k`: 0 the chat, 1 the list.
    const APART: f32 = 24.0;
    let k = tween(ui.ctx(), gid(("chat-view", design)), if st.list { 1.0 } else { 0.0 }, 0.28, 0.0, EASE).clamp(0.0, 1.0);
    let (chat_op, list_op) = views(k);
    let layer = |cui: &mut Ui, salt: &str, op: f32| {
        let mut c = cui.new_child(egui::UiBuilder::new().max_rect(col).id_salt(salt));
        c.multiply_opacity(op);
        c
    };
    // As tall as the stage's tab bar, so the two rules line up (this one is inside the card's border).
    // It comes down into view as the chat goes to its place at the side.
    let wide = st.wide;
    let head = (1.0 - wide * 2.0).clamp(0.0, 1.0);
    let bar = Rect::from_min_size(col.min - vec2(0.0, crate::editor::HEAD * wide), vec2(col.width(), crate::editor::HEAD - 1.0));
    let below = Rect::from_min_max(pos2(col.left(), bar.bottom().max(col.top())), col.max);
    // (What is in it is in line with the chat; its rule goes all the way.)
    let rule = bar;
    let bar = column(bar);
    let current = st.design(design).current;
    if !st.list {
        st.open_chat(design, current);
        if let Some(c) = current.filter(|_| ui.input(|i| i.viewport().focused.unwrap_or(true))) {
            st.set_unread(design, c, false);
        }
    }
    let mut asked = None;
    // The one that leaves is drawn first, and what covers it takes its clicks.
    for list in [!st.list, st.list] {
        let leaving = list != st.list;
        let op = if list { list_op } else { chat_op };
        if leaving && op <= 0.0 {
            continue;
        }
        let mut v = layer(&mut cui, if list { "chats" } else { "chat" }, op);
        if list {
            let menu = list::show(st, &mut v, below.translate(vec2(APART * (1.0 - k), 0.0)), design, now);
            asked = menu.filter(|_| !leaving);
            v.multiply_opacity(head);
            if head > 0.0 {
                list::bar(st, &mut v, bar, design);
            }
        } else {
            let body = below.with_max_y(below.bottom() - foot).translate(vec2(-APART * k, 0.0));
            chat_body(st, &mut v, body, design, asks, born);
            v.multiply_opacity(head);
            if head > 0.0 {
                thread_bar(st, &mut v, bar, design, born);
            }
        }
        if leaving {
            ui.interact(col, gid("chat-leaving"), Sense::click_and_drag());
        }
    }
    let t = theme(ui.ctx());
    widgets::hline(cui.painter(), rule.left(), rule.right(), rule.bottom() - 0.5, alpha(t.line, head));
    let finding = widgets::anim(ui, gid(("chat-finding", design)), st.find.is_some(), 0.2) * list_op;
    if finding < 1.0 && head > 0.0 {
        let mut v = layer(&mut cui, "chat-new", (1.0 - finding) * head);
        let at = pos2(bar.right() - 14.0 - 16.0, bar.center().y);
        if widgets::IconBtn::new(ic(icons::SQUARE_PEN, 17.0)).ghost().size(32.0).icon_size(17.0).show(&mut v, at, "chat-new").on_hover_text("New chat").clicked() {
            st.design(design).current = None;
            st.list = false;
        }
    }

    if st.list {
        let menu_up = st.menu_for;
        if let Some((thread, at, right)) = asked {
            let busy = st.running_in(design, Some(thread));
            st.menu_for = Some((design, thread));
            let delete = widgets::MenuItem::new(icons::TRASH2, "Delete").danger().disabled(busy);
            let items = vec![widgets::MenuItem::new(icons::PENCIL, "Rename…"), widgets::MenuItem::Sep, if busy { delete.note("Working") } else { delete }];
            app.open_custom_menu(ui.ctx(), list::MENU, items, at, right);
        } else if menu_up.is_some() {
            let picked = app.take_pick(list::MENU);
            let open = app.menu_open(list::MENU);
            let st = &mut app.editor.chat;
            match picked.and_then(|i| st.menu_for.take().map(|key| (i, key))) {
                Some((0, key)) => {
                    let title = st.thread_mut(key).map(|t| t.title.clone()).unwrap_or_default();
                    app.rename = Some(crate::rename::RenameState::chat(key.0, key.1, &title));
                }
                Some((_, key)) => st.delete(key),
                None if !open => st.menu_for = None,
                None => {}
            }
        }
    }
}

/// How much of the chat and of the list of chats shows, `k` of the way from the one to the other:
/// the first is nearly gone when the second begins, so their words never run together.
fn views(k: f32) -> (f32, f32) {
    ((1.0 - k / 0.55).clamp(0.0, 1.0), ((k - 0.45) / 0.55).clamp(0.0, 1.0))
}

/// The chat's header: the Ploceus mark, the chat's title, and on the right the list of chats (a
/// new chat is after it, over the list as well), with Ploceus's working dots before them while it works in
/// another chat of this design.
fn thread_bar(st: &mut ChatState, ui: &mut Ui, bar: Rect, design: u32, now: f64) {
    let t = theme(ui.ctx());
    let p = ui.painter().clone();
    let cy = bar.center().y;
    let d = st.design(design);
    let current = d.current;
    let title = current.and_then(|id| d.threads.iter().find(|t| t.id == id)).map_or_else(|| "Chat".into(), |t| t.title.clone());
    icons::logo(&p, Rect::from_center_size(pos2(bar.left() + 20.0 + 11.0, cy), vec2(22.0, 22.0)), t.dark);

    let button = |ui: &mut Ui, x: f32, icon: &'static str, salt: &str, tip: &str| {
        widgets::IconBtn::new(ic(icon, 17.0)).ghost().size(32.0).icon_size(17.0).show(ui, pos2(x, cy), salt).on_hover_text(tip)
    };
    let x = bar.right() - 14.0 - 16.0;
    if button(ui, x - 36.0, icons::MESSAGES_SQUARE, "chat-list", "All chats in this design").clicked() {
        st.list = true;
    }

    // Right: the working dots when Ploceus works in another chat.
    let mut right = x - 36.0 - 16.0 - 8.0;
    let live = st.running_in(design, current);
    let others = !live && st.run.as_ref().is_some_and(|r| r.design == design);
    if let Some(born) = appear(&mut st.seen, "busy".into(), others, now) {
        let (op, sc, _) = pop(played(ui.ctx(), born, 0.3, SPRING));
        let r = Rect::from_center_size(pos2(right - 5.5, cy), vec2(11.0, 11.0));
        let mut dp = p.clone();
        dp.multiply_opacity(op);
        let m = mark(ui);
        working_dots(ui, &dp, r.center(), 11.0, t.text, born);
        transform_since(ui, m, r.center(), sc, egui::Vec2::ZERO);
        let _ = ui.interact(r.expand(4.0), ui.scope_id().with("busy"), Sense::hover()).on_hover_text("Working in another chat");
        right -= 11.0 + 12.0;
    }

    // The title cross-fades in when it changes (a new chat gets its name).
    let x = bar.left() + 20.0 + 22.0 + 10.0;
    let born = appear(&mut st.seen, format!("title-{title}"), true, now).unwrap_or(now);
    let q = played(ui.ctx(), born, 0.3, EASE);
    let mut tp = p.clone();
    tp.multiply_opacity(q.clamp(0.0, 1.0));
    let g = galley_elide(ui, &title, sans(14.5, 620), t.text, (right - x).max(20.0));
    let r = put(&tp, pos2(x + 4.0 * (1.0 - q), cy), Align2::LEFT_CENTER, g);
    let _ = ui.interact(r, gid(("chat-title", design, current)), Sense::hover()).on_hover_text(&title);
}

struct Ctx {
    t: Theme,
    /// What the chat is on.
    ground: Color32,
    pal: Palette,
    now: f64,
    /// The error the chat ended on.
    trouble: Option<u64>,
}

/// Colours the Claude Code look adds to the theme: diff lines and code
/// highlighting.
#[derive(Clone, Copy)]
struct Palette {
    add_bg: Color32,
    del_bg: Color32,
    kw: Color32,
    func: Color32,
    num: Color32,
    string: Color32,
    comment: Color32,
}

fn palette(t: &Theme) -> Palette {
    if t.dark {
        Palette {
            add_bg: t.ok_bg,
            del_bg: t.bad_bg,
            kw: hex(0xff7b72),
            func: hex(0xd2a8ff),
            num: hex(0x79c0ff),
            string: hex(0xa5d6ff),
            comment: hex(0x8b949e),
        }
    } else {
        Palette {
            add_bg: t.ok_bg,
            del_bg: t.bad_bg,
            kw: hex(0xcf222e),
            func: hex(0x8250df),
            num: hex(0x0550ae),
            string: hex(0x0a3069),
            comment: hex(0x6e7781),
        }
    }
}

/// One entry of the transcript: an item, a run of tool calls (with no prose
/// between them) shown as one line, or a lone file change shown with its diff. The newest build
/// of a run has a card (`run`: the first call of its run), and what came before and after it a
/// line each. `Worked` is what a finished turn did on the way to its reply (`turn`: its
/// `Item::Turn`), as one line that opens to all of it.
enum Seg {
    Item(usize),
    Explore { id: u64, tools: Vec<usize> },
    Edit(usize),
    Build { run: u64, item: usize },
    Worked { turn: usize, inner: Vec<Seg> },
    /// What can be done with the last turn.
    Foot(usize),
}

fn is_edit(name: &str) -> bool {
    matches!(name, "write_file" | "edit_file")
}

/// A run of calls and thinking as one line. One file change keeps its diff. What was thought is in
/// the steps it led to; thoughts no step came of are not shown: what is said next is what came of them.
fn fold(items: &[Item], run: Vec<usize>, out: &mut Vec<Seg>) {
    let tools: Vec<usize> = run.iter().copied().filter(|&i| matches!(items[i], Item::Tool { .. })).collect();
    match tools[..] {
        [] => {}
        [one] if matches!(&items[one], Item::Tool { name, .. } if is_edit(name)) => out.push(Seg::Edit(one)),
        _ => out.push(Seg::Explore { id: item_id(&items[tools[0]]), tools: run }),
    }
}

/// The transcript: each finished turn with its work folded, then the turn under way as it is.
fn segments(items: &[Item]) -> Vec<Seg> {
    let mut out = vec![];
    let mut from = 0;
    for (at, it) in items.iter().enumerate() {
        if let Item::Turn { stopped, .. } = it {
            // What was said before the message that began it is none of its work: the questions of
            // an import, and their answers. (A chat with work in it before that broke off there.)
            let asked = (from..at).rev().find(|&i| matches!(items[i], Item::User { steer: None, .. }));
            if let Some(asked) = asked.filter(|&a| items[from..a].iter().all(|i| matches!(i, Item::User { .. } | Item::Assistant { .. } | Item::Found { .. }))) {
                out.extend(rows(items, from..asked));
                from = asked;
            }
            turn_segments(items, from, at, *stopped, &mut out);
            from = at + 1;
        }
    }
    out.extend(rows(items, from..items.len()));
    out
}

/// A finished turn, `items[from..turn]`: what was asked, its work as one line, and its reply.
/// The reply is the last thing said, wherever the turn ended, and what led up to something shown;
/// your messages and notices stay in view too.
fn turn_segments(items: &[Item], from: usize, turn: usize, stopped: bool, out: &mut Vec<Seg>) {
    let said = |i: usize| matches!(&items[i], Item::Assistant { text, .. } if !text.trim().is_empty());
    let last = (from..turn).rev().find(|&i| said(i));
    let first = last.map(|l| (from..l).rev().take_while(|&i| matches!(items[i], Item::Assistant { .. } | Item::Shown { .. })).last().unwrap_or(l));
    // (What is shown belongs to the words before it, whatever was thought or saved in between.)
    let leads = |i: usize| items[i + 1..turn].iter().find(|o| !matches!(o, Item::Thinking { .. }) && !matches!(o, Item::Tool { name, .. } if name.ends_with("commit"))).is_some_and(|o| matches!(o, Item::Shown { .. }));
    let reply = |i: usize| first.zip(last).is_some_and(|(a, b)| (a..=b).contains(&i)) || leads(i);
    let user = |i: usize| matches!(items[i], Item::User { .. });
    let (work, shown): (Vec<usize>, Vec<usize>) = (from..turn).partition(|&i| match &items[i] {
        Item::Assistant { .. } => said(i) && !reply(i),
        Item::User { .. } | Item::Notice { .. } | Item::Found { .. } | Item::Shown { .. } => false,
        _ => true,
    });
    if work.is_empty() && !stopped {
        out.extend(rows(items, shown));
        return;
    }
    // The line goes where the work began, after any message sent while it went on.
    let began = work.first().copied().unwrap_or_else(|| (from..turn).find(|&i| !user(i)).unwrap_or(turn));
    let ended = work.last().copied().unwrap_or(began);
    // (What is shown stays with the reply, and so do its words, also where the work went on after it.)
    let answers = |i: usize| matches!(items[i], Item::Shown { .. }) || (said(i) && leads(i));
    let (before, after): (Vec<usize>, Vec<usize>) = shown.into_iter().partition(|&i| (i < began && !answers(i)) || (user(i) && i < ended));
    out.extend(rows(items, before));
    out.push(Seg::Worked { turn, inner: rows(items, work) });
    out.extend(rows(items, after));
}

/// The items at `at`, runs of tool calls folded.
fn rows(items: &[Item], at: impl IntoIterator<Item = usize>) -> Vec<Seg> {
    let mut out: Vec<Seg> = vec![];
    let at: Vec<usize> = at.into_iter().collect();
    // Only the newest build has a card; those before it are calls like any other.
    let newest = at.iter().rposition(|&i| build::is_build(&items[i])).map(|n| at[n]);
    // A run of tool calls and the thinking between them (no prose) folds into one line.
    let mut run: Vec<usize> = vec![];
    let flush = |run: &mut Vec<usize>, out: &mut Vec<Seg>| {
        let first = run.iter().find(|&&i| matches!(items[i], Item::Tool { .. })).map(|&i| item_id(&items[i]));
        let after = match (run.iter().position(|&i| Some(i) == newest), first) {
            (Some(n), Some(first)) => {
                let after = run.split_off(n + 1);
                let item = run.pop().unwrap();
                fold(items, std::mem::take(run), out);
                out.push(Seg::Build { run: first, item });
                after
            }
            _ => std::mem::take(run),
        };
        fold(items, after, out);
    };
    for i in at {
        match &items[i] {
            Item::Tool { .. } | Item::Thinking { .. } => run.push(i),
            Item::Assistant { text, .. } if text.trim().is_empty() => {}
            _ => {
                flush(&mut run, &mut out);
                out.push(Seg::Item(i));
            }
        }
    }
    flush(&mut run, &mut out);
    out
}

/// Tool-like rows sit close together; prose gets air around it.
fn tooly(items: &[Item], s: &Seg) -> bool {
    match s {
        Seg::Item(i) => matches!(items[*i], Item::Checks { .. }),
        Seg::Foot(_) => false,
        _ => true,
    }
}

fn seg_gap(items: &[Item], prev: &Seg, cur: &Seg) -> f32 {
    match (prev, cur) {
        (Seg::Item(i), _) if matches!(items[*i], Item::User { .. }) => 16.0,
        (_, Seg::Item(i)) if matches!(items[*i], Item::User { .. }) => 24.0,
        (_, Seg::Foot(_)) => 6.0,
        (a, b) if tooly(items, a) && tooly(items, b) => if matches!(a, Seg::Build { .. }) || matches!(b, Seg::Build { .. }) { 6.0 } else { 2.0 },
        _ => 12.0,
    }
}

fn chat_body(st: &mut ChatState, ui: &mut Ui, body: Rect, design: u32, asks: &[(&'static str, &'static str, &'static str)], now: f64) {
    let t = theme(ui.ctx());
    let ground = t.chat_ground(st.wide);
    let d = st.design(design);
    let current = d.current;
    let items: Vec<Item> = current.and_then(|id| d.threads.iter().find(|t| t.id == id)).map(|t| t.items.clone()).unwrap_or_default();
    st.shelf.chat(&items);
    let running = st.running_in(design, current);

    let empty = items.is_empty() && !running;
    if let Some(born) = appear(&mut st.seen, "empty".into(), empty, now) {
        appear(&mut st.seen, "status".into(), false, now);
        appear(&mut st.seen, "jump".into(), false, now);
        empty_state(st, ui, body, asks, born);
        return;
    }

    let body = Rect::from_min_max(body.min, pos2(body.right(), body.bottom() - strength::offers(st, ui, body, &items, running)));

    // What is done now is on the line at the end alone, or on the pill of a build. (What the design
    // was found to hold is for what to ask next: Checks has it.)
    let mut items = items;
    let doing = items.iter().rfind(|i| under_way(i)).cloned();
    let pill = doing.as_ref().is_some_and(build::is_build);
    items.retain(|i| (!under_way(i) || build::is_build(i)) && !matches!(i, Item::Strength { .. }));
    let items = steps::join_thoughts(items);
    let mut segs = segments(&items);
    if !running && let Some(Item::Turn { .. }) = items.last() {
        segs.push(Seg::Foot(items.len() - 1));
    }
    // A turn that just ended here: its work, in view until now, folds away.
    let pass = ui.ctx().cumulative_pass_nr();
    if let (Some((chat, at)), Some(Seg::Worked { turn, .. })) = (st.watched, segs.iter().rfind(|s| matches!(s, Seg::Worked { .. })))
        && Some(chat) == current
        && at + 1 >= pass
        && !st.seen.contains_key(&format!("turn-{}", item_id(&items[*turn])))
    {
        st.seen.insert(format!("fold-{}", item_id(&items[*turn])), now);
    }
    if running {
        st.watched = current.map(|c| (c, pass));
    }
    let status_born = appear(&mut st.seen, "status".into(), running && !pill, now);
    let started = st.run.as_ref().map(|r| r.started).unwrap_or(now);

    let mut sui = ui.new_child(egui::UiBuilder::new().max_rect(body).id_salt(("chat-scroll-ui", design, current)));
    sui.set_clip_rect(body.intersect(ui.clip_rect()));
    let mut area = egui::ScrollArea::vertical().id_salt(("chat-scroll", design, current)).auto_shrink([false, false]).stick_to_bottom(!st.scene_top);
    if st.scene_top {
        area = area.vertical_scroll_offset(0.0);
        st.scene_top = false;
    }
    // After sending, or the arrow: ease from where the chat was to the bottom (which may still be
    // growing as the reply comes in), 450ms.
    if std::mem::take(&mut st.glide_req) {
        st.glide = Some((now, st.scroll.0));
    }
    if let Some((at, from)) = st.glide {
        let k = ((now - at) / 0.45).clamp(0.0, 1.0) as f32;
        // (Never past the end: what is there is nothing, and is drawn. At the end it stays there.)
        area = area.vertical_scroll_offset(if k < 1.0 { from + (st.scroll.1 - from).max(0.0) * EASE.at(k) } else { st.scroll.1 });
        if k >= 1.0 {
            st.glide = None;
        }
        ui.ctx().request_repaint();
    }
    let ctx = Ctx { t, ground, pal: palette(&t), now, trouble: after::trouble(&items).filter(|_| !running) };
    let out = area.show(&mut sui, |ui| {
        let top = ui.max_rect().top();
        // A centred column, 20px in from the card, at most 760 wide.
        let cw = column(body).width() - 40.0;
        let x0 = body.center().x - cw / 2.0;
        let mut y = top + 18.0;
        // The card round those in a row.
        let mut round: Option<Around> = None;
        for (n, s) in segs.iter().enumerate() {
            let card = around::card(&items, s);
            if card.is_none() && let Some(a) = round.take() {
                y = a.close(ui, 1.0);
            }
            if n > 0 && round.is_none() {
                y += seg_gap(&items, &segs[n - 1], s);
            }
            let Some(key) = card else {
                y += seg_row(st, ui, &ctx, &items, s, pos2(x0, y), cw);
                continue;
            };
            let a = round.get_or_insert_with(|| Around::new(ui, pos2(x0, y), cw, 1.0));
            let (pos, w) = a.next(1.0);
            let h = seg_row(st, ui, &ctx, &items, s, pos, w);
            a.took(ui, h, 1.0, st.seen.get(&key).copied().unwrap_or(0.0));
        }
        if let Some(chat) = current {
            let chat = format!("{design}/{chat}");
            const GAP: f32 = 16.0;
            let own = round.is_none();
            let mut a = round.take().unwrap_or_else(|| Around::new(ui, pos2(x0, y + GAP), cw, 1.0));
            let (pos, w) = a.next(1.0);
            let card = install::row(st, ui, &ctx, &chat, pos, w);
            if let Some((h, here)) = card {
                a.took(ui, h * here, here, st.seen.get(&format!("install-{chat}")).copied().unwrap_or(0.0));
            }
            match card {
                Some((_, here)) if own => y = a.close(ui, here) - GAP * (1.0 - here),
                None if own => {}
                _ => round = Some(a),
            }
        }
        // (What a command simulates that is no build has no pill to open.)
        let k = tb(ui, gid(("sims", design, current)), running && !pill && st.sims.on(now), 0.3, EASE).clamp(0.0, 1.0);
        if k > 0.0 {
            let (mut a, here) = match round.take() {
                Some(a) => (a, 1.0),
                None => (Around::new(ui, pos2(x0, y + 12.0 * k), cw, 1.0), k),
            };
            let h = sims::show(st, ui, now, a.next(k), 0.0, k);
            a.took(ui, h, k, 0.0);
            y = a.close(ui, here);
        }
        if let Some(a) = round {
            y = a.close(ui, 1.0);
        }
        if let Some(born) = status_born {
            y += if segs.is_empty() { 0.0 } else { 14.0 };
            y += status_row(ui, &ctx, born, started, doing.as_ref(), pos2(x0, y), cw);
        }
        y += 16.0;
        ui.allocate_rect(Rect::from_min_max(pos2(body.left(), top), pos2(body.right(), y)), Sense::hover());
    });
    // The chat fades out towards the composer under it.
    fade(ui.painter(), Rect::from_min_max(pos2(body.left(), body.bottom() - 16.0), body.max), ground, false);
    // Jump to the bottom when scrolled up: pops in, gone at once at the bottom.
    st.scroll = (out.state.clamped_offset().y, (out.content_size.y - out.inner_rect.height()).max(0.0));
    let pinned = out.content_size.y - out.state.clamped_offset().y - out.inner_rect.height() < 80.0;
    if let Some(born) = appear(&mut st.seen, "jump".into(), !pinned, now) {
        let (op, sc, dy) = pop(played(ui.ctx(), born, 0.3, SPRING));
        let c = pos2(body.center().x, body.bottom() - 14.0 - 16.0);
        let r = Rect::from_center_size(c, vec2(32.0, 32.0));
        let resp = widgets::click_area(ui, r, "chat-jump").on_hover_text("Jump to latest");
        let h = tb(ui, resp.id.with("hover"), resp.hovered(), 0.15, EASE);
        let mut p = ui.painter().clone();
        p.multiply_opacity(op);
        let m = mark(ui);
        widgets::shadows(&p, r, cr(16.0), &t.shadow());
        p.rect(r, cr(16.0), lerp_color(t.surface, t.bg2, h), Stroke::new(1.0, t.line2), StrokeKind::Inside);
        paint(&p, icons::ARROW_DOWN, c, 15.0, t.text);
        widgets::ring(&p, &resp, r, 16.0, t.accent);
        transform_since(ui, m, c, sc, vec2(0.0, dy));
        if resp.clicked() {
            st.glide_req = true;
            ui.ctx().request_repaint();
        }
    }
}

/// What a new chat about a design offers to ask: icon, label, and what goes in the composer.
const ASKS: [(&str, &str, &str); 3] = [
    (icons::BOX, "Explain how this works", "Explain how this design works: what each part does and how they fit together."),
    (icons::MOVE_HORIZONTAL, "Show key dimensions", "List this design's key dimensions and what each one has to fit."),
    (icons::LIST_CHECKS, "Check for design issues", "Check this design for issues: fit, strength, collisions and printing."),
];

/// What a design with nothing in it offers to begin with: one to print and use, one that moves and one
/// that has to hold something.
const STARTS: [(&str, &str, &str); 3] = [
    (icons::SMARTPHONE, "A phone stand with a cable slot", "Design a phone stand that holds my phone at 65°, upright or on its side, with a slot in the front so it can charge."),
    (icons::PACKAGE_OPEN, "A box with a hinged lid", "Design a 100 × 60 × 40 mm box with rounded corners and a hinged lid that prints in one piece and snaps shut."),
    (icons::WEIGHT, "A wall hook that holds 5 kg", "Design a wall hook for a heavy backpack. It has to hold 5 kg, and goes on the wall with two 4 mm screws."),
];

/// What it offers for a design that does not build, with nothing of it to see.
pub const FIXES: [(&str, &str, &str); 2] = [
    (icons::WRENCH, "Fix what stopped the build", "Find what keeps this design from building and fix it. Keep everything else as it is."),
    (icons::CIRCLE_HELP, "Explain what went wrong", "Explain in plain words what keeps this design from building."),
];

/// A chat with nothing in it, a little above the composer: a question, and some things to ask or to
/// begin with. Rise .5s --ease.
fn empty_state(st: &mut ChatState, ui: &mut Ui, body: Rect, asks: &[(&'static str, &'static str, &'static str)], born: f64) {
    let none = asks.is_empty();
    let bare = none || asks == STARTS;
    let body = column(body);
    const ROW: f32 = 40.0;
    const HEAD: f32 = 34.0;
    let t = theme(ui.ctx());
    let q = played(ui.ctx(), born, 0.5, EASE);
    let rise = (1.0 - q) * 8.0;
    let mut p = ui.painter().with_clip_rect(body.intersect(ui.clip_rect()));
    p.multiply_opacity(q.clamp(0.0, 1.0));
    let left = body.left() + 25.0;
    let para = lh(ui, "Describe a part, or share a link to one.", sans(14.5, 400), t.text2, body.right() - 25.0 - left, 21.75);
    let below = if none { 6.0 + para.size().y + 8.0 } else { 16.0 + ROW * asks.len() as f32 };
    // A little above the composer, except where there is too little room.
    const ABOVE: f32 = 69.0;
    let low = body.bottom() - 12.0 - below - HEAD;
    let mut y = (low - ABOVE).max(low.min(body.top() + 24.0));
    let head = if bare { "What are we building?" } else { "How can I help?" };
    put(&p, pos2(left, y + HEAD / 2.0 + rise), Align2::LEFT_CENTER, galley_ls(ui, head, sans(26.0, 500), t.text, -0.4 / 22.0));
    y += HEAD;
    if none {
        put(&p, pos2(left, y + 6.0 + rise), Align2::LEFT_TOP, para);
        return;
    }
    y += 16.0;
    for &(icon, label, prompt) in asks {
        let r = Rect::from_min_max(pos2(body.left() + 12.0, y), pos2(body.right() - 12.0, y + ROW));
        let resp = widgets::click_area(ui, r, ("ask", label));
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
        let h = tb(ui, resp.id.with("hover"), resp.hovered(), 0.15, CSS_EASE);
        let r = r.translate(vec2(0.0, rise));
        p.rect_filled(r.shrink2(vec2(0.0, 1.0)), cr(12.0), alpha(t.bg2, h));
        let cy = r.center().y;
        paint(&p, icon, pos2(left + 8.5, cy), 17.0, lerp_color(t.muted, t.text, h));
        put(&p, pos2(left + 29.0, cy), Align2::LEFT_CENTER, galley(ui, label, sans(14.5, 500), lerp_color(t.text2, t.text, 0.6 + 0.4 * h)));
        paint(&p, icons::ARROW_UP_RIGHT, pos2(body.right() - 33.0, cy), 15.0, lerp_color(t.muted, t.text, h));
        if resp.clicked() {
            // (Another of these, picked before, makes way.)
            if ASKS.iter().chain(&FIXES).chain(&STARTS).any(|a| a.2 == st.text) {
                st.text.clear();
            }
            st.suggest(prompt);
            ui.ctx().memory_mut(|m| m.request_focus(gid("composer-text")));
        }
        y += ROW;
    }
}

/// A child ui for one transcript row, playing a rise as it appears: opacity
/// from 0 and `rise` px up, over `secs` with --ease, from `born`.
fn row_ui(ui: &mut Ui, pos: Pos2, w: f32, born: f64, secs: f32, rise: f32, salt: impl std::hash::Hash + std::fmt::Debug) -> (Ui, Pos2, f32) {
    let q = played(ui.ctx(), born, secs, EASE);
    let pos = pos + vec2(0.0, (1.0 - q) * rise);
    let mut c = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_size(pos, vec2(w, 4000.0))).id_salt(salt));
    c.set_clip_rect(ui.clip_rect());
    c.set_opacity(ui.opacity() * q.clamp(0.0, 1.0));
    (c, pos, q)
}

const PROSE: f32 = 14.5;
/// Line height and weights of messages, yours and the agent's.
const PROSE_LH: f32 = 1.45;
const PROSE_WEIGHT: u16 = 500;
const PROSE_BOLD: u16 = 700;
/// Height of a quiet one-line row (tool calls, thinking, checks).
const LINE: f32 = 26.0;
/// From such a row's left to its words: its icon and the room after it.
const TEXT_AT: f32 = 20.0;
/// A row of an opened list, and how far its words stand in from the card.
const ROW: f32 = 34.0;
const ROW_PAD: f32 = 12.0;
/// Commands and counts in such a row: the fixed-width face runs large, so this reads as `PROSE`.
const LINE_MONO: f32 = PROSE - 1.0;

fn seg_row(st: &mut ChatState, ui: &mut Ui, ctx: &Ctx, items: &[Item], s: &Seg, pos: Pos2, w: f32) -> f32 {
    match s {
        Seg::Item(i) => item_row(st, ui, ctx, items, *i, pos, w),
        Seg::Explore { id, tools } => explore_row(st, ui, ctx, items, *id, tools, pos, w),
        Seg::Edit(i) => edit_row(st, ui, ctx, &items[*i], pos, w),
        Seg::Build { run, item } => build::row(st, ui, ctx, &items[*item], *run, pos, w),
        Seg::Foot(turn) => after::foot(st, ui, ctx, items, &items[*turn], pos, w),
        Seg::Worked { turn, inner } => worked_row(st, ui, ctx, items, &items[*turn], inner, pos, w),
    }
}

#[allow(clippy::too_many_arguments)]
fn item_row(st: &mut ChatState, ui: &mut Ui, ctx: &Ctx, items: &[Item], i: usize, pos: Pos2, w: f32) -> f32 {
    let t = &ctx.t;
    match &items[i] {
        Item::User { id, text, attachments, steer } => user_row(st, ui, ctx, *id, text, attachments, *steer, pos, w),
        Item::Assistant { id, text } => {
            let born = appear(&mut st.seen, format!("a-{id}"), true, ctx.now).unwrap_or(ctx.now);
            let (rui, pos, _) = row_ui(ui, pos, w, born, 0.4, 6.0, ("assistant", id));
            let p = rui.painter().clone();
            md(&rui, &p, pos, w, text, PROSE, PROSE_LH, t.text)
        }
        Item::Checks { id, items: checks } => checks_row(st, ui, ctx, *id, checks, pos, w),
        Item::Thinking { .. } | Item::Tool { .. } | Item::Turn { .. } | Item::Strength { .. } => 0.0,
        Item::Shown { .. } => shows::row(st, ui, ctx, items, i, pos, w),
        Item::Found { id, card } => {
            let born = appear(&mut st.seen, format!("f-{id}"), true, ctx.now).unwrap_or(ctx.now);
            let (mut rui, pos, _) = row_ui(ui, pos, w, born, 0.4, 6.0, ("found", id));
            let key = format!("found-{id}");
            let laid = found::card(&mut rui, pos, w, card, gid(("found", id)), st.open.contains(&key), false, false);
            if laid.toggled {
                toggle(&mut st.open, &key);
            }
            laid.height
        }
        Item::Notice { id, text, error } => {
            // An icon in the margin and the words beside it; an error has a card.
            let born = appear(&mut st.seen, format!("n-{id}"), true, ctx.now).unwrap_or(ctx.now);
            let (mut rui, pos, _) = row_ui(ui, pos, w, born, 0.4, 6.0, ("notice", id));
            if *error {
                return after::error_card(st, &mut rui, ctx, *id, text, ctx.trouble == Some(*id), pos, w);
            }
            let p = rui.painter().clone();
            paint(&p, icons::INFO, pos2(pos.x + 8.0, pos.y + 11.0), 15.0, t.text2);
            md(&rui, &p, pos2(pos.x + 24.0, pos.y), w - 24.0, text, 13.5, PROSE_LH, t.text2)
        }
    }
}

/// Your message, on the right on the fill and shadow of the open design's tab: a pill on one line,
/// and the same corners on more. A long one is cut after a few lines, with a word to open it. One
/// that Ploceus was stopped before it read is dashed, and says so.
#[allow(clippy::too_many_arguments)]
fn user_row(st: &mut ChatState, ui: &mut Ui, ctx: &Ctx, id: u64, text: &str, attachments: &[Sent], steer: Option<&'static str>, pos: Pos2, w: f32) -> f32 {
    /// One with more lines than this shows the first few.
    const LONG: usize = 9;
    const FEW: usize = 6;
    let t = &ctx.t;
    let born = appear(&mut st.seen, format!("u-{id}"), true, ctx.now).unwrap_or(ctx.now);
    let (rui, pos, q) = row_ui(ui, pos, w, born, 0.45, 0.0, ("user", id));
    let m = mark(&rui);
    let p = rui.painter().clone();
    let mut y = pos.y;
    let note = match steer {
        Some("queued") => Some("Not sent"),
        Some("pending") if !st.mount.is_some_and(|(d, _)| st.running_in(d, st.designs.get(&d).and_then(|d| d.current))) => Some("Not read yet"),
        _ => None,
    };
    if let Some(note) = note {
        let ng = put(&p, pos2(pos.x + w, y + 8.0), Align2::RIGHT_CENTER, galley(&rui, note, sans(11.5, 560), t.text2));
        paint(&p, icons::CORNER_DOWN_RIGHT, pos2(ng.left() - 12.0, y + 8.0), 12.0, t.text2);
        y += 22.0;
    }
    if !attachments.is_empty() {
        y = attachments::sent_rows(st, &rui, attachments, id, pos.x + w, y, w);
        if text.is_empty() {
            transform_since(&rui, m, pos2(pos.x + w, pos.y), 0.96 + 0.04 * q, vec2(0., 8. * (1. - q)));
            return y - pos.y;
        }
        y += 8.;
    }
    let at = pos2(pos.x + w, y);
    let g = words_of(&rui, text, w);
    let r = if g.rows.len() > LONG {
        let key = format!("said-{id}");
        let open = st.open.contains(&key);
        let k = tb(&rui, gid(("said-k", id)), open, 0.26, CUBIC_OUT);
        let few = g.size().y * FEW as f32 / g.rows.len() as f32;
        let shown = few + (g.size().y - few) * k;
        let r = said(&rui, g, at, shown, 24.0, note.is_some(), ("user", id));
        if k < 1.0 {
            let mut fp = p.clone();
            fp.multiply_opacity(1.0 - k);
            fade(&fp, Rect::from_min_max(pos2(r.left() + 2.0, r.bottom() - 35.0 - 40.0), pos2(r.right() - 2.0, r.bottom() - 35.0)), t.bg, false);
        }
        let word = if open { "Show less" } else { "Show more" };
        let font = sans(13.0, 560);
        let c = pos2(r.left() + 16.0, r.bottom() - 20.0);
        let hit = Rect::from_min_size(c - vec2(6.0, 13.0), vec2(widgets::text_width(&rui, word, font.clone()) + 32.0, 26.0));
        let resp = rui.interact(hit, gid(("said-more", id)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        let h = tb(&rui, resp.id.with("hover"), resp.hovered(), 0.15, EASE);
        let col = lerp_color(t.text2, t.text, h);
        let wr = put(&p, c, Align2::LEFT_CENTER, galley(&rui, word, font, col));
        paint_rot(&p, icons::CHEVRON_DOWN, pos2(wr.right() + 10.0, c.y), 14.0, col, k * std::f32::consts::PI);
        if resp.clicked() {
            toggle(&mut st.open, &key);
        }
        r
    } else {
        let h = g.size().y;
        said(&rui, g, at, h, 0.0, note.is_some(), ("user", id))
    };
    // Grows in from its top right corner as it lands.
    transform_since(&rui, m, r.right_top(), 0.96 + 0.04 * q, vec2(0.0, 8.0 * (1.0 - q)));
    r.bottom() - pos.y
}

fn words_of(ui: &Ui, text: &str, w: f32) -> Arc<Galley> {
    lh(ui, text, sans(PROSE, PROSE_WEIGHT), theme(ui.ctx()).text, (w * 0.82).max(120.0) - 32.0, (PROSE * PROSE_LH).round())
}

/// A message of yours, its top right corner at `at`: `shown` of its words' height, and `below`
/// them room for more. `dash`: its outline is dashed.
fn said(ui: &Ui, g: Arc<Galley>, at: Pos2, shown: f32, below: f32, dash: bool, salt: impl std::hash::Hash + std::fmt::Debug) -> Rect {
    let t = theme(ui.ctx());
    let size = vec2(g.size().x + 32.0, shown + 22.0 + below);
    let r = Rect::from_min_size(pos2(at.x - size.x, at.y), size);
    let round = ((PROSE * PROSE_LH).round() + 22.0) / 2.0;
    let p = ui.painter();
    widgets::shadows(p, r, cr(round), &t.shadow_sm());
    p.rect_filled(r, cr(round), t.bg);
    if dash {
        dashed(p, r, round, Stroke::new(1.5, t.line2));
    } else {
        p.rect_stroke(r, cr(round), Stroke::new(1.0, t.line), StrokeKind::Inside);
    }
    let words = Rect::from_min_size(r.min + vec2(16.0, 11.0), vec2(g.size().x + 1.0, shown));
    widgets::selectable_galley(ui, &p.with_clip_rect(words.expand2(vec2(2.0, 0.0)).intersect(p.clip_rect())), words.min, g, t.text, salt);
    r
}

/// The words of a message of yours, their top right corner at `at`.
pub(crate) fn bubble(ui: &Ui, text: &str, at: Pos2, w: f32, salt: impl std::hash::Hash + std::fmt::Debug) -> Rect {
    let g = words_of(ui, text, w);
    let h = g.size().y;
    said(ui, g, at, h, 0.0, false, salt)
}

/// A dashed rounded border.
pub(crate) fn dashed(p: &Painter, rect: Rect, radius: f32, stroke: Stroke) {
    let r = rect.shrink(0.75);
    let rad = radius.min(r.width() / 2.0).min(r.height() / 2.0);
    let mut pts = vec![];
    let mut arc = |c: Pos2, a0: f32| {
        for i in 0..=10 {
            let a = a0 + i as f32 / 10.0 * FRAC_PI_2;
            pts.push(c + vec2(a.cos(), a.sin()) * rad);
        }
    };
    arc(pos2(r.right() - rad, r.top() + rad), -FRAC_PI_2);
    arc(pos2(r.right() - rad, r.bottom() - rad), 0.0);
    arc(pos2(r.left() + rad, r.bottom() - rad), FRAC_PI_2);
    arc(pos2(r.left() + rad, r.top() + rad), std::f32::consts::PI);
    pts.push(pts[0]);
    p.extend(egui::Shape::dashed_line(&pts, stroke, 4.5, 3.0));
}

// ---------------------------------------------------------------- quiet rows

/// One clickable line of the transcript: its response, hover (0..1, eased)
/// and the chevron's turn (0 closed .. 1 open).
struct LineState {
    resp: egui::Response,
    hover: f32,
    turn: f32,
}

fn line_state(ui: &mut Ui, rect: Rect, salt: impl std::hash::Hash + std::fmt::Debug, open: bool, clickable: bool) -> LineState {
    let resp = ui.interact(rect, ui.scope_id().with(salt), if clickable { Sense::click() } else { Sense::hover() });
    let resp = if clickable { resp.on_hover_cursor(CursorIcon::PointingHand) } else { resp };
    let hover = tb(ui, resp.id.with("hover"), clickable && resp.hovered(), 0.16, EASE);
    let turn = tb(ui, resp.id.with("turn"), open, 0.24, EASE);
    LineState { resp, hover, turn }
}

/// Paints `spans` left to right on one line at `cy`, eliding the last one to
/// fit before `right`. Returns where the text ends.
fn spans(ui: &Ui, p: &Painter, x: f32, cy: f32, right: f32, parts: &[(String, FontId, Color32)]) -> f32 {
    let mut x = x;
    for (n, (s, f, c)) in parts.iter().enumerate() {
        if s.is_empty() {
            continue;
        }
        let room = right - x;
        if room < 12.0 {
            break;
        }
        let g = if n + 1 == parts.len() { galley_elide(ui, s, f.clone(), *c, room) } else { galley(ui, s, f.clone(), *c) };
        let r = put(p, pos2(x, cy), Align2::LEFT_CENTER, g);
        x = r.right() + 5.0;
    }
    x - 5.0
}

/// A chevron after a row's text that turns from › to ⌄ as the row opens.
fn chevron(p: &Painter, x: f32, cy: f32, turn: f32, color: Color32) {
    paint_rot(p, icons::CHEVRON_RIGHT, pos2(x + 7.0, cy), 14.0, color, turn * FRAC_PI_2);
}

/// Text that a gray band sweeps across every 1.8s, as running steps shimmer.
fn shimmer(ui: &Ui, text: &str, font: FontId, age: f32, max_w: f32) -> Arc<Galley> {
    let t = theme(ui.ctx());
    let lw = widgets::text_width(ui, text, font.clone()).max(1.0);
    let band = lw * (-0.3 + 1.9 * (age / 1.8).fract());
    let mut job = LayoutJob::default();
    let mut acc = 0.0;
    for ch in text.chars() {
        let s = ch.to_string();
        let cw = widgets::text_width(ui, &s, font.clone());
        let d = ((acc + cw / 2.0 - band) / (0.28 * lw).max(30.0)).abs();
        acc += cw;
        job.append(&s, 0.0, TextFormat { font_id: font.clone(), color: lerp_color(t.text, t.muted, (1.0 - d).clamp(0.0, 1.0)), ..Default::default() });
    }
    job.wrap = TextWrapping { max_width: max_w.max(10.0), max_rows: 1, break_anywhere: true, overflow_character: Some('…') };
    ui.ctx().request_repaint();
    ui.fonts_mut(|f| f.layout_job(job))
}

/// A disclosure's body height animation: the body's full height `full`, how
/// far open it is (`k`), and the rect it shows through.
fn body_clip(ui: &Ui, top: f32, full: f32, k: f32) -> (f32, Rect) {
    let shown = full * k;
    let vis = ui.clip_rect();
    (shown, Rect::from_min_max(pos2(vis.left(), top.max(vis.top())), pos2(vis.right(), (top + shown).min(vis.bottom()))))
}

// ---------------------------------------------------------------- thinking

/// The last `n` lines of a text that is still growing, under a row. Returns their height.
fn newest_lines(ui: &Ui, ctx: &Ctx, text: &str, font: FontId, line: f32, n: usize, pos: Pos2, w: f32) -> f32 {
    let cw = w;
    // (A few more than fit, for the fade; not all of a long text, which is laid out anew as it grows.)
    let from = text.trim_end().rmatch_indices('\n').nth(n + 2).map_or(0, |(i, _)| i + 1);
    let g = lh(ui, text[from..].trim_end(), font, ctx.t.text2, cw, line);
    let full = g.size().y;
    let win = full.min(line * n as f32);
    let top = pos.y + 2.0;
    let p = ui.painter();
    let area = Rect::from_min_size(pos2(pos.x, top), vec2(cw, win));
    let cp = p.with_clip_rect(area.intersect(ui.clip_rect()));
    cp.galley(pos2(pos.x, top + win - full), g, ctx.t.text2);
    // Older lines fade into the panel as new ones push them up.
    if full > win {
        fade(&cp, Rect::from_min_size(area.min, vec2(cw, win * 0.7)), ctx.ground, true);
    }
    2.0 + win
}

/// The body without its heading lines, for the live window.
fn plain_of(text: &str) -> String {
    text.lines()
        .filter(|l| {
            let s = l.trim();
            !(s.starts_with("**") && s.ends_with("**") && s.len() > 4)
        })
        .map(|l| l.replace("**", ""))
        .filter(|l| !l.trim().is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

/// A vertical fade from `color` (top, or bottom when `!top`) to clear.
fn fade(p: &Painter, r: Rect, color: Color32, top: bool) {
    let (a, b) = if top { (color, Color32::TRANSPARENT) } else { (Color32::TRANSPARENT, color) };
    let mut mesh = egui::Mesh::default();
    for (q, c) in [(r.left_top(), a), (r.right_top(), a), (r.right_bottom(), b), (r.left_bottom(), b)] {
        mesh.colored_vertex(q, c);
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    p.add(mesh);
}

/// The same at a side of what scrolls sideways, `k` of it.
fn fade_side(p: &Painter, r: Rect, color: Color32, k: f32, left: bool) {
    let (a, b) = if left { (alpha(color, k), Color32::TRANSPARENT) } else { (Color32::TRANSPARENT, alpha(color, k)) };
    let mut mesh = egui::Mesh::default();
    for (q, c) in [(r.left_top(), a), (r.right_top(), b), (r.right_bottom(), b), (r.left_bottom(), a)] {
        mesh.colored_vertex(q, c);
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    p.add(mesh);
}

// ---------------------------------------------------------------- the status line

/// Words for the working line, one at a time.
const VERBS: [&str; 10] = ["Sketching", "Measuring", "Modeling", "Drafting", "Filleting", "Extruding", "Tinkering", "Calibrating", "Chamfering", "Pondering"];

/// A step that is still going on. (A build is one too, but says so itself.)
fn under_way(i: &Item) -> bool {
    matches!(i, Item::Tool { status: Status::Running, .. } | Item::Thinking { streaming: true, .. })
}

/// A step under way, in words, and what there is to read of it so far: a trace of thinking, a
/// command as it is written and then what it prints (`true`: in the fixed-width face).
fn at_work(doing: &Item) -> (String, Option<(String, bool)>) {
    match doing {
        Item::Thinking { text, .. } => ("Thinking".into(), Some((plain_of(text), false)).filter(|t| !t.0.is_empty())),
        Item::Tool { name, label, detail, writing, args, output, .. } => {
            let command = *name == "bash";
            // (A short one is all on the line.)
            let written = args.as_deref().map(|a| a.trim_start_matches("$ "));
            let short = written.is_some_and(|w| w.trim().lines().count() == 1);
            let line = match (command && *writing, label.as_str()) {
                _ if let Some(t) = steps::title(doing) => t.to_string(),
                (true, _) => "Writing a command".to_string(),
                (_, "") => format!("Working on {detail}"),
                _ if command && !short => "Running a command".to_string(),
                _ => format!("{label} {}", detail.lines().next().unwrap_or("")).trim_end().to_string(),
            };
            // (The command stays until it prints something; one with a name needs no other.)
            let body = output.as_deref().or(written.filter(|_| (*writing || !short) && steps::title(doing).is_none())).filter(|b| command && !b.trim().is_empty());
            (line, body.map(|b| (b.to_string(), true)))
        }
        _ => (String::new(), None),
    }
}

/// A box that is drawn line by line, stands a moment and goes, over and over.
fn drawn_box(p: &Painter, c: Pos2, size: f32, color: Color32, age: f32) {
    const LAP: f32 = 2.4;
    let lap = (age / LAP).fract();
    let k = EASE_IN_OUT.at((lap / 0.55).min(1.0));
    let ink = alpha(color, 1.0 - ((lap - 0.8) / 0.2).clamp(0.0, 1.0));
    let at = |x: f32, y: f32| c + (vec2(x, y) - vec2(12.0, 12.0)) * size / 24.0;
    let lines: [&[Pos2]; 3] = [
        &[at(12.0, 2.0), at(21.0, 7.0), at(21.0, 17.0), at(12.0, 22.0), at(3.0, 17.0), at(3.0, 7.0), at(12.0, 2.0)],
        &[at(3.0, 7.0), at(12.0, 12.0), at(21.0, 7.0)],
        &[at(12.0, 12.0), at(12.0, 22.0)],
    ];
    for line in lines {
        // (Each from its start, and all of them there at once.)
        let mut left = k * line.windows(2).map(|w| w[0].distance(w[1])).sum::<f32>();
        let mut drawn = vec![line[0]];
        for w in line.windows(2) {
            let d = w[0].distance(w[1]);
            if left <= 0.0 {
                break;
            }
            drawn.push(w[0] + (w[1] - w[0]) * (left / d).min(1.0));
            left -= d;
        }
        if drawn.len() > 1 {
            p.add(egui::Shape::line(drawn, Stroke::new(1.4, ink)));
        }
    }
}

/// While Ploceus works, the last line: a box being drawn, what it is doing, shimmering (a word that
/// changes every few seconds when it does not say), and the time so far. Under it what there is to
/// read of that step. Once a step is over it has a line of its own, above.
fn status_row(ui: &mut Ui, ctx: &Ctx, born: f64, started: f64, doing: Option<&Item>, pos: Pos2, w: f32) -> f32 {
    let t = &ctx.t;
    let (rui, pos, _) = row_ui(ui, pos, w, born, 0.35, 6.0, "status-row");
    let p = rui.painter().clone();
    let age = (ctx.now - started).max(0.0) as f32;
    let cy = pos.y + LINE / 2.0;
    drawn_box(&p, pos2(pos.x + 7.0, cy), 15.0, t.text, age);
    let (line, body) = doing.map(at_work).unwrap_or_else(|| {
        let seed = ((started * 7.0) as usize) % VERBS.len();
        (VERBS[(seed + (age / 4.0) as usize) % VERBS.len()].into(), None)
    });
    // The words before lift away as the new ones rise in.
    let id = gid("status-words");
    let (now_says, before, since) = rui.data_mut(|d| {
        let s = d.get_temp_mut_or_insert_with(id, || (line.clone(), String::new(), f64::MIN));
        if s.0 != line {
            *s = (line.clone(), std::mem::take(&mut s.0), ctx.now);
        }
        s.clone()
    });
    let swap = EASE.at(((ctx.now - since) / 0.35).min(1.0) as f32);
    let x = pos.x + 22.0;
    let font = sans(PROSE, 500);
    let room = w - 22.0 - 70.0;
    let vp = p.with_clip_rect(Rect::from_min_max(pos2(x - 2.0, pos.y), pos2(pos.x + w, pos.y + LINE)).intersect(rui.clip_rect()));
    if swap < 1.0 {
        let mut op = vp.clone();
        op.multiply_opacity(1.0 - swap);
        put(&op, pos2(x, cy - 10.0 * swap), Align2::LEFT_CENTER, galley_elide(&rui, &before, font.clone(), t.text, room));
    }
    let mut np = vp.clone();
    np.multiply_opacity(swap);
    put(&np, pos2(x, cy + 10.0 * (1.0 - swap)), Align2::LEFT_CENTER, shimmer(&rui, &now_says, font, age, room));
    put(&p, pos2(pos.x + w, cy), Align2::RIGHT_CENTER, galley(&rui, duration(age as u32), sans(PROSE, 450), t.muted));
    rui.ctx().request_repaint();
    let below = pos2(pos.x + 5.0, pos.y + LINE);
    LINE + match body {
        Some((text, true)) => newest_lines(&rui, ctx, &text, mono(12.0, 400), 19.0, 5, below, w - 5.0),
        Some((text, false)) => newest_lines(&rui, ctx, &text, sans(PROSE, PROSE_WEIGHT), (PROSE * PROSE_LH).round(), 3, below, w - 5.0),
        None => 0.0,
    }
}

// ---------------------------------------------------------------- tool calls

fn action_icon(name: &str) -> &'static str {
    match name {
        "web_search" => icons::SEARCH,
        "browser_open" | "browser_read" => icons::GLOBE,
        "browser_action" => icons::MOUSE_POINTER_CLICK,
        "download" => icons::DOWNLOAD,
        "view_image" => icons::EYE,
        "bash" => icons::SQUARE_TERMINAL,
        "write_file" | "edit_file" => icons::FILE_PEN,
        "read_file" => icons::FILE_TEXT,
        "render" => icons::BOX,
        "compare" => icons::SCAN_SEARCH,
        "rectify" => icons::RULER,
        "commit" => icons::GIT_COMMIT,
        "skill" => icons::BOOK_OPEN,
        "build" | "test" => icons::BOX,
        "glob" => icons::SEARCH,
        _ => icons::WRENCH,
    }
}

/// The past-tense verb a finished call is shown with.
fn verb(name: &str) -> &'static str {
    match name {
        "web_search" => "Searched",
        "browser_open" => "Opened",
        "browser_read" => "Read page",
        "browser_action" => "Used the browser on",
        "download" => "Downloaded",
        "view_image" => "Inspected",
        "bash" => "Ran",
        "write_file" => "Wrote",
        "edit_file" => "Edited",
        "read_file" => "Read",
        "render" => "Rendered",
        "compare" => "Compared",
        "rectify" => "Measured",
        "commit" => "Committed",
        "skill" => "Read skill",
        "build" => "Built",
        "test" => "Checked",
        "glob" => "Listed",
        _ => "Used",
    }
}

/// A run of calls with no prose between them. One call shows as itself
/// ("Rendered Front view"); several fold into a line that names the newest step ("Fit the motor
/// screws and 6 more") and opens to the list, each call still openable. How many failed is at its right.
/// The newest thing the agent looked at in it is at its right.
#[allow(clippy::too_many_arguments)]
fn explore_row(st: &mut ChatState, ui: &mut Ui, ctx: &Ctx, items: &[Item], id: u64, tools: &[usize], pos: Pos2, w: f32) -> f32 {
    let t = &ctx.t;
    let born = appear(&mut st.seen, format!("x-{id}"), true, ctx.now).unwrap_or(ctx.now);
    let (mut rui, pos, _) = row_ui(ui, pos, w, born, 0.3, 4.0, ("explore", id));
    let ui = &mut rui;
    let p = ui.painter().clone();
    let calls = steps::steps(items, tools);
    if let [one] = &calls[..] {
        return action_line(st, ui, ctx, items, one, LINE, pos, w);
    }
    let key = format!("x-open-{id}");
    let open = st.open.contains(&key);
    let k = tb(ui, gid(("x-k", id)), open, 0.26, CUBIC_OUT);
    // (Open, each picture is with its own call.)
    let shown = calls.iter().flat_map(|c| steps::pictures(&items[c.call])).cloned().collect::<Vec<_>>();
    let shown = st.shelf.there(ui.ctx(), &shown);
    let seen = if shown.is_empty() { 0.0 } else { 1.0 - k.clamp(0.0, 1.0) };
    let line = LINE;
    let cy = pos.y + line / 2.0;
    let font = sans(PROSE, 500);
    let failed = tools.iter().filter(|&&i| matches!(items[i], Item::Tool { error: true, .. })).count();
    let x0 = pos.x;
    // The line names the newest step the agent has put in words, or else the last. Open, that step is
    // in the list, and the line only counts.
    let newest = calls.iter().rfind(|c| steps::title(&items[c.call]).is_some()).or(calls.last()).map(|c| steps::said(&items[c.call]));
    let (text, rest) = newest.map_or_else(Default::default, |l| (format!("{} {}", l.verb, l.what.lines().next().unwrap_or("")).trim().to_string(), format!("and {} more", calls.len() - 1)));
    let rw = if rest.is_empty() { 0.0 } else { widgets::text_width(ui, &rest, font.clone()) + 5.0 };
    let mut edge = pos.x + w;
    if failed > 0 {
        edge = put(&p, pos2(edge, cy), Align2::RIGHT_CENTER, galley(ui, format!("{failed} failed"), font.clone(), t.bad)).left() - 8.0;
    }
    let mut right = edge - 20.0;
    if seen > 0.0 {
        let mut pui = ui.new_child(egui::UiBuilder::new().max_rect(ui.max_rect()).id_salt(("x-seen", id)));
        pui.set_opacity(pui.opacity() * seen);
        let room = right - x0 - rw - widgets::text_width(ui, &text, font.clone()) - 8.0;
        right -= seen * (pictures::previews(st, &mut pui, t, &shown, pos2(edge, cy), room, id) + 8.0);
    }
    // (As wide to click when open, so that a second click where the first was closes it.)
    let tw = (widgets::text_width(ui, &text, font.clone()) + rw).min(right - x0);
    let ls = line_state(ui, Rect::from_min_size(pos2(pos.x - 6.0, pos.y), vec2(x0 - pos.x + tw + 6.0 + 20.0, line)), ("explore-line", id), open, true);
    let fg = lerp_color(t.text2, t.text, ls.hover.max(ls.turn * 0.6));
    let end = if open {
        put(&p, pos2(x0, cy), Align2::LEFT_CENTER, galley(ui, &format!("{} steps", calls.len()), font, fg)).right()
    } else {
        let end = spans(ui, &p, x0, cy, right - rw, &[(text, font.clone(), fg)]);
        if rest.is_empty() { end } else { put(&p, pos2(end + 5.0, cy), Align2::LEFT_CENTER, galley(ui, &rest, font, t.muted)).right() }
    };
    chevron(&p, end + 3.0, cy, ls.turn, alpha(fg, 0.8));
    if ls.resp.clicked() {
        toggle(&mut st.open, &key);
    }
    if k <= 0.0 {
        return line;
    }
    // The list: a card, each call a row of it, rising in turn.
    let top = pos.y + line;
    let hid = gid(("x-full", id));
    let prev = ui.ctx().data(|d| d.get_temp::<f32>(hid)).unwrap_or(ROW * calls.len() as f32 + 12.0);
    let (shown, clip) = body_clip(ui, top, prev, k);
    let mut card = Rect::from_min_size(pos2(pos.x, top + 4.0), vec2(w, 0.0));
    let mut bui = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_size(pos2(pos.x, top), vec2(w, 4000.0))).id_salt(("x-body", id)));
    bui.set_clip_rect(clip);
    bui.set_opacity(bui.opacity() * slide_opacity(k));
    let opened = appear(&mut st.seen, format!("x-opened-{id}"), open, ctx.now);
    let back = bui.painter().add(egui::Shape::Noop);
    let mut y = card.top();
    // (One left over is not worth a line of its own.)
    let all = format!("x-all-{id}");
    let shown_calls = if calls.len() <= steps::FIRST + 1 || st.open.contains(&all) { calls.len() } else { steps::FIRST };
    let mut row = |n: usize, y: &mut f32, draw: &mut dyn FnMut(&mut Ui, Pos2, f32) -> f32| {
        let q = opened.map(|o| played(bui.ctx(), o + 0.03 * n.min(12) as f64, 0.25, EASE)).unwrap_or(1.0);
        if n > 0 {
            widgets::hline(bui.painter(), card.left() + 1.0, card.right() - 1.0, *y, t.line);
        }
        let lp = pos2(pos.x + ROW_PAD + 6.0 * (1.0 - q), *y);
        let mut lui = bui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_size(lp, vec2(w - 2.0 * ROW_PAD, 4000.0))).id_salt(("x-line", id, n)));
        lui.set_opacity(lui.opacity() * q.clamp(0.0, 1.0));
        *y += draw(&mut lui, lp, w - 2.0 * ROW_PAD);
    };
    for (n, step) in calls.iter().take(shown_calls).enumerate() {
        row(n, &mut y, &mut |ui, lp, w| match &items[step.call] {
            Item::Tool { name, .. } if is_edit(name) => edit_row(st, ui, ctx, &items[step.call], lp + vec2(0.0, 4.0), w) + 8.0,
            _ => action_line(st, ui, ctx, items, step, ROW, lp, w),
        });
    }
    if shown_calls < calls.len() {
        row(shown_calls, &mut y, &mut |ui, lp, _| more_line(st, ui, ctx, &all, calls.len() - shown_calls, lp));
    }
    let full = y + 4.0 - top;
    // (While it opens its lower edge comes down with it.)
    card.max.y = y.min(top + shown - 1.0).max(card.top());
    bui.painter().set(back, egui::epaint::RectShape::stroke(card, cr(12.0), Stroke::new(1.0, t.line2), StrokeKind::Inside));
    ui.ctx().data_mut(|d| d.insert_temp(hid, full));
    line + shown
}

/// "And 7 more": the rest of an open run.
fn more_line(st: &mut ChatState, ui: &mut Ui, ctx: &Ctx, key: &str, n: usize, pos: Pos2) -> f32 {
    let t = &ctx.t;
    let (text, font) = (format!("And {n} more"), sans(PROSE, 500));
    let tw = widgets::text_width(ui, &text, font.clone());
    let ls = line_state(ui, Rect::from_min_size(pos2(pos.x - 6.0, pos.y), vec2(tw + 12.0, ROW)), ("x-more", key), false, true);
    put(ui.painter(), pos2(pos.x, pos.y + ROW / 2.0), Align2::LEFT_CENTER, galley(ui, &text, font, lerp_color(t.muted, t.text, ls.hover)));
    if ls.resp.clicked() {
        st.open.insert(key.into());
    }
    ROW
}

/// What a finished turn did before its reply, as one line ("Worked for 48s") that opens to
/// all of it, as a run of calls does. When the turn ends in view, its work folds up into the line.
#[allow(clippy::too_many_arguments)]
fn worked_row(st: &mut ChatState, ui: &mut Ui, ctx: &Ctx, items: &[Item], turn: &Item, inner: &[Seg], pos: Pos2, w: f32) -> f32 {
    let Item::Turn { id, seconds, time, model, cost, others, stopped } = turn else { return 0.0 };
    let t = &ctx.t;
    let born = appear(&mut st.seen, format!("turn-{id}"), true, ctx.now).unwrap_or(ctx.now);
    // How far the work has folded up since the turn ended here (1: all of it).
    let folded = st.seen.get(&format!("fold-{id}")).map_or(1.0, |&at| played(ui.ctx(), at, 0.36, EASE).clamp(0.0, 1.0));
    let (mut rui, pos, _) = row_ui(ui, pos, w, born, 0.3, 0.0, ("turn", id));
    // The line makes its own room as it comes in.
    let line = LINE * folded;
    let key = format!("work-{id}");
    let open = st.open.contains(&key);
    let text = format!("{} {}", if *stopped { "Stopped after" } else { "Worked for" }, duration(*seconds));
    let font = sans(PROSE, 500);
    let tw = widgets::text_width(&rui, &text, font.clone());
    let hit = Rect::from_min_size(pos2(pos.x - 6.0, pos.y), vec2(tw + 6.0 + 22.0 + 6.0, line));
    let mut ls = line_state(&mut rui, hit, ("work-line", id), open, !inner.is_empty());
    let mut about = format!("{model} · {time}");
    if !others.is_empty() {
        about = format!("{model}, with {others} · {time}");
    }
    if let Some(c) = cost {
        about += &format!("\n{} at API prices. On a subscription, this is not charged.", money(*c));
    }
    ls.resp = ls.resp.on_hover_text(about);
    let fg = lerp_color(t.text2, t.text, ls.hover.max(ls.turn * 0.6));
    let p = rui.painter().with_clip_rect(rui.clip_rect().intersect(Rect::from_x_y_ranges(rui.clip_rect().x_range(), pos.y..=pos.y + line)));
    let cy = pos.y + line - LINE / 2.0;
    let lr = put(&p, pos2(pos.x, cy), Align2::LEFT_CENTER, galley(&rui, &text, font, fg));
    if inner.is_empty() {
        return line;
    }
    chevron(&p, lr.right() + 3.0, cy, ls.turn, alpha(fg, 0.8));
    if ls.resp.clicked() {
        toggle(&mut st.open, &key);
    }
    let k = tb(ui, gid(("work-k", id)), open, 0.26, CUBIC_OUT).max(1.0 - folded);
    if k <= 0.0 {
        return line;
    }
    // (Whole while fully open: its height is only known once drawn.)
    let hid = gid(("work-full", id));
    let top = pos.y + line;
    let prev = ui.ctx().data(|d| d.get_temp::<f32>(hid)).unwrap_or(LINE * inner.len() as f32 + 4.0);
    let (shown, clip) = body_clip(ui, top, if k >= 1.0 { f32::INFINITY } else { prev }, k);
    let mut bui = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_size(pos2(pos.x, top), vec2(w, 4000.0))).id_salt(("work-body", id)));
    bui.set_clip_rect(clip);
    bui.set_opacity(bui.opacity() * slide_opacity(k));
    let opened = appear(&mut st.seen, format!("work-opened-{id}"), open, ctx.now);
    let mut y = top + 8.0 * folded;
    for (n, s) in inner.iter().enumerate() {
        if n > 0 {
            y += seg_gap(items, &inner[n - 1], s);
        }
        let q = opened.map_or(1.0, |o| played(bui.ctx(), o + 0.03 * n.min(12) as f64, 0.25, EASE));
        let lp = pos2(pos.x + 6.0 * (1.0 - q), y);
        let mut lui = bui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_size(lp, vec2(w, 4000.0))).id_salt(("work-seg", id, n)));
        lui.set_opacity(lui.opacity() * q.clamp(0.0, 1.0));
        y += seg_row(st, &mut lui, ctx, items, s, lp, w);
    }
    let full = y + 4.0 * folded - top;
    ui.ctx().data_mut(|d| d.insert_temp(hid, full));
    line + if k >= 1.0 { full } else { shown }
}

/// One call on its own line, in words: what it was for, or its verb and what it worked on. What it
/// showed the agent is at its right. It opens to what was thought on the way to it, its command
/// and what that printed. `line`: how tall it is, on its own or as a row of a card.
#[allow(clippy::too_many_arguments)]
fn action_line(st: &mut ChatState, ui: &mut Ui, ctx: &Ctx, items: &[Item], step: &steps::Step, line: f32, pos: Pos2, w: f32) -> f32 {
    let t = &ctx.t;
    let item = &items[step.call];
    let Item::Tool { id, detail, args, output, error, built, .. } = item else { return 0.0 };
    let bad = *error || built.is_some_and(Built::bad);
    let said = steps::said(item);
    let p = ui.painter().clone();
    let shown = st.shelf.there(ui.ctx(), steps::pictures(item));
    let cy = pos.y + line / 2.0;
    let key = format!("act-{id}");
    let open = st.open.contains(&key);
    let vf = sans(PROSE, 500);
    let df = if said.raw { mono(LINE_MONO, 450) } else { sans(PROSE, 500) };
    // (What went wrong is always said.)
    let more = if bad && said.more.is_empty() { "failed".into() } else { said.more };
    // (And at the right, where it is the same place on every line.)
    let (more, wrong) = if bad { (String::new(), more) } else { (more, String::new()) };
    let parts = [(said.verb, vf.clone()), (said.what, df), (more, vf.clone())];
    let long = parts.iter().filter(|s| !s.0.is_empty()).map(|(s, f)| widgets::text_width(ui, s, f.clone()) + 5.0).sum::<f32>() - 5.0;
    let mut edge = pos.x + w;
    if bad {
        edge = put(&p, pos2(edge, cy), Align2::RIGHT_CENTER, galley(ui, &wrong, vf, t.bad)).left() - 8.0;
    }
    let mut right = edge - 20.0;
    if !shown.is_empty() {
        right -= pictures::previews(st, ui, t, &shown, pos2(edge, cy), right - pos.x - long - 8.0, id) + 8.0;
    }
    // (A command that is all on the line is not said again under it.)
    let whole = said.raw && !detail.contains('\n') && pos.x + long < right;
    let args = args.as_deref().filter(|_| !whole);
    let output = output.as_deref().and_then(steps::printed);
    let thought = step.led.iter().filter_map(|&i| if let Item::Thinking { text, .. } = &items[i] { Some(text.trim()) } else { None }).filter(|t| !t.is_empty()).collect::<Vec<_>>().join("\n\n");
    let has_card = args.is_some() || output.is_some();
    let has_body = has_card || !thought.is_empty();
    let hit = Rect::from_min_size(pos2(pos.x - 6.0, pos.y), vec2((long + 20.0).min(right + 20.0 - pos.x) + 6.0, line));
    let ls = line_state(ui, hit, ("act", id), open, has_body);
    let fg = lerp_color(t.text2, t.text, ls.hover.max(ls.turn * 0.6));
    let [(verb, vf), (what, df), (more, mf)] = parts;
    // (After a verb, what it was done to stands out.)
    let what_c = if verb.is_empty() { fg } else { t.text };
    let parts: Vec<(String, FontId, Color32)> = [(verb, vf, fg), (what, df, what_c), (more, mf, t.muted)].into_iter().filter(|s| !s.0.is_empty()).collect();
    // (How a build went keeps its room beside a long name. The title of a page does not.)
    let kept = built.is_some();
    let end = match &parts[..] {
        [head @ .., last] if kept && parts.len() > 1 && last.2 != fg => {
            let room = widgets::text_width(ui, &last.0, last.1.clone()) + 5.0;
            let end = spans(ui, &p, pos.x, cy, right - room, head);
            spans(ui, &p, end + 5.0, cy, right, std::slice::from_ref(last))
        }
        all => spans(ui, &p, pos.x, cy, right, all),
    };
    if has_body {
        chevron(&p, end + 3.0, cy, ls.turn, alpha(fg, 0.8));
        if ls.resp.clicked() {
            toggle(&mut st.open, &key);
        }
    }
    let k = tb(ui, gid(("act-k", id)), open, 0.24, CUBIC_OUT);
    if k <= 0.0 || !has_body {
        return line;
    }
    let th = if thought.is_empty() { 0.0 } else { md_measure(ui, w, &thought, PROSE, PROSE_LH) + if has_card { 10.0 } else { 0.0 } };
    let full = 4.0 + th + if has_card { io_card(ui, ctx, args, output.as_deref(), pos, w, true) } else { 0.0 } + 12.0;
    let (shown, clip) = body_clip(ui, pos.y + line, full, k);
    let mut cui = ui.new_child(egui::UiBuilder::new().max_rect(clip).id_salt(("io", id)));
    cui.set_clip_rect(clip);
    cui.set_opacity(cui.opacity() * slide_opacity(k));
    let top = pos.y + line + 4.0 - 4.0 * (1.0 - k);
    if !thought.is_empty() {
        let tp = cui.painter().clone();
        md(&cui, &tp, pos2(pos.x, top), w, &thought, PROSE, PROSE_LH, t.text2);
    }
    if has_card {
        io_card(&cui, ctx, args, output.as_deref(), pos2(pos.x, top + th), w, false);
    }
    line + shown
}

/// The most a card of a call's arguments and output takes, and what of that is the arguments' if
/// both are long.
const IO_MOST: f32 = 320.0;
const IO_IN: f32 = 140.0;

/// How tall the arguments and the output show, of what they would take: a long script leaves room
/// for what it printed.
fn io_heights(input: f32, output: f32) -> (f32, f32) {
    let input = input.min((IO_MOST - output).max(IO_IN));
    (input, output.min(IO_MOST - input))
}

/// A call's arguments and output in a card, labelled IN and OUT in a gutter. Each fades out where
/// it is cut. Returns the card's height; with `measure` nothing is painted.
fn io_card(ui: &Ui, ctx: &Ctx, args: Option<&str>, output: Option<&str>, pos: Pos2, w: f32, measure: bool) -> f32 {
    let t = &ctx.t;
    // (One of them alone needs no name.)
    let gutter = if args.is_some() && output.is_some() { 46.0 } else { 12.0 };
    let cw = w - 2.0 - gutter - 12.0;
    let lay = |s: Option<&str>, c: Color32| s.map(|s| lh(ui, s, mono(12.0, 400), c, cw, 18.5));
    let (input, output) = (lay(args, t.text), lay(output, t.text2));
    let tall = |g: &Option<Arc<Galley>>| g.as_ref().map_or(0.0, |g| g.size().y + 16.0);
    let (ih, oh) = io_heights(tall(&input), tall(&output));
    let parts: Vec<(&str, Arc<Galley>, f32)> = input.map(|g| ("IN", g, ih)).into_iter().chain(output.map(|g| ("OUT", g, oh))).collect();
    let h = ih + oh + parts.len().saturating_sub(1) as f32 + 2.0;
    if measure {
        return h;
    }
    let p = ui.painter().clone();
    let card = Rect::from_min_size(pos, vec2(w, h));
    p.rect(card, cr(14.0), t.bg, Stroke::new(1.0, t.line2), StrokeKind::Inside);
    let inside = card.shrink(1.0);
    let mut y = inside.top();
    for (n, (label, g, h)) in parts.into_iter().enumerate() {
        if n > 0 {
            widgets::hline(&p, inside.left(), inside.right(), y + 0.5, t.line);
            y += 1.0;
        }
        let room = Rect::from_min_max(pos2(inside.left(), y), pos2(inside.right(), y + h));
        let cp = p.with_clip_rect(room.intersect(p.clip_rect()));
        if gutter > 12.0 {
            put(&cp, pos2(inside.left() + 12.0, y + 8.0 + 9.25), Align2::LEFT_CENTER, galley(ui, label, mono(10.5, 600), t.muted));
        }
        let cut = g.size().y + 16.0 > h + 0.5;
        cp.galley(pos2(inside.left() + gutter, y + 8.0), g, t.text);
        if cut {
            fade(&cp, Rect::from_min_max(pos2(room.left() + 9.0, room.bottom() - 36.0), room.max - vec2(9.0, 0.0)), t.bg, false);
        }
        y += h;
    }
    h
}

// ---------------------------------------------------------------- file changes

struct DiffLine {
    sign: char,
    text: String,
}

fn diff_lines(name: &str, args: Option<&str>) -> Vec<DiffLine> {
    let src = args.unwrap_or("");
    src.lines()
        .map(|l| {
            if name == "write_file" {
                DiffLine { sign: '+', text: l.to_string() }
            } else if let Some(r) = l.strip_prefix("+ ").or_else(|| l.strip_prefix('+')) {
                DiffLine { sign: '+', text: r.to_string() }
            } else if let Some(r) = l.strip_prefix("- ").or_else(|| l.strip_prefix('-')) {
                DiffLine { sign: '-', text: r.to_string() }
            } else {
                DiffLine { sign: ' ', text: l.to_string() }
            }
        })
        .collect()
}

/// "Edited sensor_box.weave +2 −2": the file and the lines it gained and lost,
/// opening to the change itself.
fn edit_row(st: &mut ChatState, ui: &mut Ui, ctx: &Ctx, item: &Item, pos: Pos2, w: f32) -> f32 {
    let t = &ctx.t;
    let Item::Tool { id, name, detail, args, .. } = item else { return 0.0 };
    let born = appear(&mut st.seen, format!("e-{id}"), true, ctx.now).unwrap_or(ctx.now);
    let (mut rui, pos, _) = row_ui(ui, pos, w, born, 0.3, 4.0, ("edit", id));
    let ui = &mut rui;
    let p = ui.painter().clone();
    let cy = pos.y + LINE / 2.0;
    let lines = diff_lines(name, args.as_deref());
    let adds = lines.iter().filter(|l| l.sign == '+').count();
    let dels = lines.iter().filter(|l| l.sign == '-').count();
    let key = format!("edit-{id}");
    let open = st.open.contains(&key);
    let has_body = !lines.is_empty();
    let vf = sans(PROSE, 500);
    let nf = sans(PROSE, 620);
    let cf = mono(LINE_MONO, 500);
    let width = TEXT_AT + widgets::text_width(ui, verb(name), vf.clone()) + 5.0 + widgets::text_width(ui, detail, nf.clone()) + 26.0;
    let ls = line_state(ui, Rect::from_min_size(pos2(pos.x - 6.0, pos.y), vec2(width.min(w + 6.0), LINE)), ("edit-line", id), open, has_body);
    let fg = lerp_color(t.text2, t.text, ls.hover.max(ls.turn * 0.6));
    paint(&p, action_icon(name), pos2(pos.x + 7.0, cy), 14.0, alpha(fg, 0.85));
    let mut right = pos.x + w;
    for (n, sign, c) in [(dels, '−', t.bad), (adds, '+', t.ok)] {
        if n > 0 {
            right = put(&p, pos2(right, cy), Align2::RIGHT_CENTER, galley(ui, format!("{sign}{n}"), cf.clone(), c)).left() - 6.0;
        }
    }
    let end = spans(ui, &p, pos.x + TEXT_AT, cy, right - 20.0, &[(verb(name).to_string(), vf, fg), (detail.clone(), nf, t.text)]);
    if has_body {
        chevron(&p, end + 3.0, cy, ls.turn, alpha(fg, 0.8));
        if ls.resp.clicked() {
            toggle(&mut st.open, &key);
        }
    }
    let k = tb(ui, gid(("edit-k", id)), open, 0.28, CUBIC_OUT);
    if k <= 0.0 || !has_body {
        return LINE;
    }
    let opened = appear(&mut st.seen, format!("edit-opened-{id}"), open, ctx.now);
    let full = diff_card(ui, ctx, detail, &lines, opened, pos2(pos.x, pos.y + LINE + 4.0), w, true) + 8.0;
    let (shown, clip) = body_clip(ui, pos.y + LINE, full, k);
    let mut cui = ui.new_child(egui::UiBuilder::new().max_rect(clip).id_salt(("diff", id)));
    cui.set_clip_rect(clip);
    cui.set_opacity(cui.opacity() * slide_opacity(k));
    diff_card(&cui, ctx, detail, &lines, opened, pos2(pos.x, pos.y + LINE + 4.0 - 4.0 * (1.0 - k)), w, false);
    LINE + shown
}

const DIFF_LH: f32 = 21.0;
const DIFF_MAX: usize = 16;

/// The change as a card: the file's name on top, then its lines, added
/// ones green and removed ones red, highlighted as Ploceus code. The lines
/// slide in one after another as it opens.
#[allow(clippy::too_many_arguments)]
fn diff_card(ui: &Ui, ctx: &Ctx, file: &str, lines: &[DiffLine], opened: Option<f64>, pos: Pos2, w: f32, measure: bool) -> f32 {
    let (t, pal) = (&ctx.t, &ctx.pal);
    let head = 35.0;
    let shown_lines = lines.len().min(DIFF_MAX);
    let h = 1.0 + head + 1.0 + 6.0 + shown_lines as f32 * DIFF_LH + 6.0 + 1.0;
    if measure {
        return h;
    }
    let p = ui.painter().clone();
    let card = Rect::from_min_size(pos, vec2(w, h));
    p.rect_filled(card, cr(14.0), t.bg);
    let hr = Rect::from_min_size(card.min + vec2(1.0, 1.0), vec2(w - 2.0, head));
    put(&p, pos2(hr.left() + 13.0, hr.center().y), Align2::LEFT_CENTER, galley_elide(ui, file, sans(13.0, 560), t.text2, w - 28.0));
    widgets::hline(&p, card.left() + 1.0, card.right() - 1.0, hr.bottom() + 0.5, t.line);
    let cp = p.with_clip_rect(Rect::from_min_max(pos2(card.left() + 1.0, hr.bottom() + 1.0), card.max - vec2(1.0, 1.0)).intersect(p.clip_rect()));
    let code = mono(12.5, 450);
    let gutter = 13.0;
    let mut y = hr.bottom() + 1.0 + 6.0;
    for (n, l) in lines.iter().take(DIFF_MAX).enumerate() {
        let q = opened.map(|o| played(ui.ctx(), o + 0.025 * n as f64, 0.28, EASE)).unwrap_or(1.0);
        let mut lp = cp.clone();
        lp.multiply_opacity(q.clamp(0.0, 1.0));
        let dx = 8.0 * (1.0 - q);
        let row = Rect::from_min_size(pos2(card.left() + 1.0, y), vec2(w - 2.0, DIFF_LH));
        match l.sign {
            '+' => {
                lp.rect_filled(row, 0.0, pal.add_bg);
            }
            '-' => {
                lp.rect_filled(row, 0.0, pal.del_bg);
            }
            _ => {}
        }
        let cy = row.center().y;
        let sc = match l.sign {
            '+' => t.ok,
            '-' => t.bad,
            _ => t.muted,
        };
        put(&lp, pos2(row.left() + gutter + dx, cy), Align2::LEFT_CENTER, galley(ui, l.sign.to_string(), code.clone(), sc));
        let g = ui.fonts_mut(|f| f.layout_job(code_job(t, pal, &l.text, code.clone())));
        put(&lp, pos2(row.left() + gutter + 16.0 + dx, cy), Align2::LEFT_CENTER, g);
        y += DIFF_LH;
    }
    if lines.len() > DIFF_MAX {
        fade(&cp, Rect::from_min_max(pos2(card.left(), card.bottom() - 40.0), card.max), t.bg, false);
    }
    p.rect_stroke(card, cr(14.0), Stroke::new(1.0, t.line2), StrokeKind::Inside);
    h
}

/// One line of Ploceus code, highlighted: keywords, calls, numbers, strings,
/// comments, named arguments and the pipe.
fn code_job(t: &Theme, pal: &Palette, line: &str, font: FontId) -> LayoutJob {
    // (Besides the language's own: what opens a block in it, and the commonest of other languages.)
    const KEYWORDS: [&str; 14] = ["load", "loadcase", "fixed", "gravity", "printer", "variant", "import", "return", "assembly", "motion", "component", "const", "struct", "class"];
    let mut job = LayoutJob::default();
    let chars: Vec<char> = line.chars().collect();
    let mut push = |s: String, c: Color32| job.append(&s, 0.0, TextFormat { font_id: font.clone(), color: c, ..Default::default() });
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let rest: String = chars[i..].iter().collect();
        if rest.starts_with("//") {
            push(rest, pal.comment);
            break;
        }
        if c == '"' {
            let end = chars[i + 1..].iter().position(|&d| d == '"').map(|e| i + 2 + e).unwrap_or(chars.len());
            push(chars[i..end].iter().collect(), pal.string);
            i = end;
        } else if c.is_ascii_digit() || (c == '-' && chars.get(i + 1).is_some_and(|d| d.is_ascii_digit()) && (i == 0 || !chars[i - 1].is_alphanumeric())) {
            let mut e = i + 1;
            while e < chars.len() && (chars[e].is_ascii_digit() || chars[e] == '.') {
                e += 1;
            }
            push(chars[i..e].iter().collect(), pal.num);
            i = e;
        } else if c.is_alphabetic() || c == '_' {
            let mut e = i + 1;
            while e < chars.len() && (chars[e].is_alphanumeric() || chars[e] == '_') {
                e += 1;
            }
            let word: String = chars[i..e].iter().collect();
            let next = chars[e..].iter().find(|c| !c.is_whitespace()).copied();
            let color = if KEYWORDS.contains(&word.as_str()) || crate::files::PLOCEUS_KEYWORDS.contains(&word.as_str()) {
                pal.kw
            } else if next == Some('(') {
                pal.func
            } else if next == Some(':') {
                t.text2
            } else {
                t.text
            };
            push(word, color);
            i = e;
        } else if rest.starts_with("|>") {
            push("|>".into(), pal.kw);
            i += 2;
        } else {
            let mut e = i + 1;
            while e < chars.len() && !(chars[e].is_alphanumeric() || chars[e] == '_' || chars[e] == '"' || chars[e] == '|' || chars[e] == '/') {
                e += 1;
            }
            push(chars[i..e].iter().collect(), t.text2);
            i = e;
        }
    }
    job
}

// ---------------------------------------------------------------- checks

/// "6 checks passed ›": opens to a table of what was measured against what
/// the design asks for.
fn checks_row(st: &mut ChatState, ui: &mut Ui, ctx: &Ctx, id: u64, checks: &[Check], pos: Pos2, w: f32) -> f32 {
    let t = &ctx.t;
    let born = appear(&mut st.seen, format!("c-{id}"), true, ctx.now).unwrap_or(ctx.now);
    let (mut rui, pos, _) = row_ui(ui, pos, w, born, 0.35, 4.0, ("checks", id));
    let ui = &mut rui;
    let p = ui.painter().clone();
    let key = format!("checks-{id}");
    let open = st.open.contains(&key);
    let cy = pos.y + LINE / 2.0;
    let title = format!("{} check{} passed", checks.len(), if checks.len() == 1 { "" } else { "s" });
    let font = sans(PROSE, 500);
    let tw = widgets::text_width(ui, &title, font.clone());
    let ls = line_state(ui, Rect::from_min_size(pos2(pos.x - 6.0, pos.y), vec2(TEXT_AT + tw + 30.0, LINE)), ("checks-line", id), open, true);
    let fg = lerp_color(t.text2, t.text, ls.hover.max(ls.turn * 0.6));
    paint(&p, icons::CIRCLE_CHECK, pos2(pos.x + 7.0, cy), 14.0, t.ok);
    let end = spans(ui, &p, pos.x + TEXT_AT, cy, pos.x + w - 20.0, &[(title, font, fg)]);
    chevron(&p, end + 3.0, cy, ls.turn, alpha(fg, 0.8));
    if ls.resp.clicked() {
        toggle(&mut st.open, &key);
    }
    let k = tb(ui, gid(("checks-k", id)), open, 0.26, CUBIC_OUT);
    if k <= 0.0 {
        return LINE;
    }
    let row_h = 28.0;
    let card_h = 1.0 + 30.0 + checks.len() as f32 * row_h + 4.0 + 1.0;
    let full = 4.0 + card_h + 6.0;
    let (shown, clip) = body_clip(ui, pos.y + LINE, full, k);
    let mut bp = p.with_clip_rect(clip);
    bp.multiply_opacity(slide_opacity(k));
    let card = Rect::from_min_size(pos2(pos.x, pos.y + LINE + 4.0 - 4.0 * (1.0 - k)), vec2(w, card_h));
    bp.rect(card, cr(10.0), t.bg1, Stroke::new(1.0, t.line), StrokeKind::Inside);
    let name_f = sans(13.0, 450);
    let val_f = mono(12.0, 450);
    let tgt_f = sans(12.0, 400);
    let lab_f = sans(11.0, 600);
    let inner = w - 2.0 - 24.0;
    let tw = checks.iter().map(|c| widgets::text_width(ui, c.target, tgt_f.clone())).fold(widgets::text_width(ui, "Target", lab_f.clone()), f32::max).min(inner * 0.3);
    let vw = checks.iter().map(|c| widgets::text_width(ui, c.value, val_f.clone())).fold(widgets::text_width(ui, "Actual", lab_f.clone()), f32::max).min(inner * 0.27);
    let l = card.left() + 1.0 + 12.0;
    let rgt = card.right() - 1.0 - 12.0;
    let vx = rgt - tw - 14.0;
    let ly = card.top() + 1.0 + 15.0;
    put(&bp, pos2(l + 22.0, ly), Align2::LEFT_CENTER, galley(ui, "Check", lab_f.clone(), t.muted));
    put(&bp, pos2(vx, ly), Align2::RIGHT_CENTER, galley(ui, "Actual", lab_f.clone(), t.muted));
    put(&bp, pos2(rgt, ly), Align2::RIGHT_CENTER, galley(ui, "Target", lab_f, t.muted));
    let opened = appear(&mut st.seen, format!("checks-opened-{id}"), open, ctx.now);
    let mut y = card.top() + 1.0 + 30.0;
    for (n, c) in checks.iter().enumerate() {
        widgets::hline(&bp, card.left() + 1.0, card.right() - 1.0, y + 0.5, t.line);
        // Each row ticks in after the one above it.
        let q = opened.map(|o| played(ui.ctx(), o + 0.04 * n as f64, 0.3, SPRING)).unwrap_or(1.0);
        let mut rp = bp.clone();
        rp.multiply_opacity(q.clamp(0.0, 1.0));
        let ry = y + row_h / 2.0;
        let m = mark(ui);
        paint(&rp, icons::CHECK, pos2(l + 7.0, ry), 13.0, t.ok);
        transform_since(ui, m, pos2(l + 7.0, ry), 0.4 + 0.6 * q, egui::Vec2::ZERO);
        put(&rp, pos2(l + 22.0, ry), Align2::LEFT_CENTER, galley_elide(ui, c.name, name_f.clone(), t.text, vx - vw - 10.0 - l - 22.0));
        put(&rp, pos2(vx, ry), Align2::RIGHT_CENTER, galley(ui, c.value, val_f.clone(), t.text));
        target(ui, &rp, pos2(rgt, ry), c.target, tgt_f.clone(), t.muted);
        y += row_h;
    }
    LINE + shown
}

// ================================================================ Composer.svelte

/// What you type is as it will be once said.
const TA_LINE: f32 = (PROSE * PROSE_LH).round();
/// The row of controls under the input box.
const CONTROLS: f32 = 34.0;
/// From the box's edge to its controls, inside its border.
const BOX_PAD: f32 = 11.0;
const SEND: f32 = 32.0;
/// Between the text and the controls, over the room each has of its own.
const TOOLS_GAP: f32 = 8.0;
/// The plus button and the model picker.
const PICK: f32 = SEND;
/// The plus and the arrow in these.
const GLYPH: f32 = 20.0;
/// The box's corners: the panel's own (22), less the 7 the box stands in from its edge.
const BOX_R: f32 = 15.0;
/// From the box's left edge to its text: the plus button and the room around it.
const TEXT_X: f32 = 16.0;

fn text_layout(ui: &Ui, text: &str, color: Color32, wrap: f32) -> Arc<Galley> {
    let mut job = LayoutJob::default();
    job.append(text, 0.0, TextFormat { font_id: sans(PROSE, PROSE_WEIGHT), color, line_height: Some(TA_LINE), ..Default::default() });
    job.wrap = TextWrapping { max_width: wrap, ..Default::default() };
    ui.fonts_mut(|f| f.layout_job(job))
}

/// The text's width inside a box `width` wide.
fn ta_width(width: f32) -> f32 {
    width - 2.0 * TEXT_X
}

/// The rows there is always room for, and the most before the text scrolls.
const TA_ROWS: (usize, usize) = (2, 6);

/// The textarea's height: its rows plus 6px padding above and below.
fn textarea_height(ui: &Ui, text: &str, width: f32) -> f32 {
    let g = text_layout(ui, text, Color32::WHITE, ta_width(width));
    g.rows.len().clamp(TA_ROWS.0, TA_ROWS.1) as f32 * TA_LINE + 12.0
}

/// The title of the chat Ploceus works in, when that is not the shown one.
fn busy_elsewhere(st: &ChatState, design: u32) -> Option<String> {
    let run = st.run.as_ref().filter(|r| r.design == design)?;
    let d = st.designs.get(&design)?;
    (d.current != Some(run.thread)).then(|| d.threads.iter().find(|t| t.id == run.thread).map(|t| t.title.clone()).unwrap_or_else(|| "another chat".into()))
}

const BANNER: f32 = 36.0;

/// Height the composer needs at `width`: it grows with its text.
pub fn composer_height(app: &App, ui: &Ui, width: f32) -> f32 {
    let st = &app.editor.chat;
    let banner = if app.active.is_some_and(|d| busy_elsewhere(st, d).is_some()) { BANNER } else { 0.0 };
    app.active.map_or(0., |d| st.tray_height(ui, d) + plan::height(st, ui, d)) + 1.0 + banner + 6.0 + textarea_height(ui, &st.text, width) + TOOLS_GAP + CONTROLS + BOX_PAD + 1.0
}

/// The same for the one in the import window.
pub fn import_height(app: &App, ui: &Ui, text: &str, width: f32) -> f32 {
    app.editor.chat.tray_height(ui, IMPORT) + 1.0 + 6.0 + textarea_height(ui, text, width) + TOOLS_GAP + CONTROLS + BOX_PAD + 1.0
}

/// The composer in the import window: it answers what is asked there, and plus adds files to import.
pub fn import_composer(app: &mut App, ui: &mut Ui, rect: Rect, import: ImportBox) -> Pressed {
    std::mem::swap(&mut app.editor.chat.text, import.text);
    let out = compose(app, ui, rect, Some(&import));
    std::mem::swap(&mut app.editor.chat.text, import.text);
    out
}

/// The composer in the foot of the side card, filling `rect`: a rounded box with the text, and
/// under it plus at the left, and the model and send at the right. Plus opens the system's file picker.
pub fn composer(app: &mut App, ui: &mut Ui, rect: Rect) {
    compose(app, ui, rect, None);
}

fn compose(app: &mut App, ui: &mut Ui, rect: Rect, import: Option<&ImportBox>) -> Pressed {
    let t = theme(ui.ctx());
    let mut pressed = Pressed::default();
    let own = import.is_none();
    let Some(design) = import.map(|_| IMPORT).or(app.active) else { return pressed };
    let now = now(ui.ctx());
    if own {
        part::bring(app, ui.ctx());
        found::restore(app);
    }
    let kind = app.current().map(|p| p.model).unwrap_or(crate::data::ModelKind::Empty);
    let has_model_shown = !crate::data::parts(kind).is_empty();
    let scene = app.editor.scene.clone();
    let file = app.current().and_then(|p| p.file.clone());
    // (Files dropped on the import window are its own.)
    let covered = !own || app.import.is_some();
    let settings = app.settings.is_some();
    let st = &mut app.editor.chat;
    let elsewhere = busy_elsewhere(st, design);
    let d = st.design(design);
    let current = d.current;
    let has_timeline = current.is_some_and(|id| d.threads.iter().any(|t| t.id == id && !t.items.is_empty()));
    let steering = st.running_in(design, current);
    let stopped = own && !steering && current.and_then(|id| st.thread_mut((design, id))).is_some_and(|t| after::stopped(&t.items));
    if own {
        st.paths.insert(design, file.clone());
    }
    if own && std::mem::take(&mut st.go_on) && !steering && elsewhere.is_none() {
        if st.fake || st.providers.has(&st.model) {
            st.send_in(design, current, after::GO_ON.into(), Default::default(), now, file.as_deref());
        } else {
            st.open_settings = true;
        }
    }
    let placeholder = if let Some(i) = import {
        i.placeholder
    } else if steering {
        "Add guidance for the next step"
    } else if elsewhere.is_some() {
        "Ploceus is working in another chat"
    } else if !has_timeline {
        // (One that is still building or does not build has something in it too.)
        let begun = has_model_shown || app.docs.get(&design).is_some_and(|d| d.latest.as_ref().is_none_or(|b| b.errors > 0));
        if begun { "Ask a question or request a change" } else { "Describe what to design" }
    } else {
        "Ask a question or request a change"
    };

    let p = ui.painter().clone();
    let id = gid(if own { "composer-text" } else { "import-text" });
    let focused = ui.ctx().memory(|m| m.has_focus(id));
    let boxr = rect;
    // The box: its border darkens with focus and takes the user colour while steering.
    let border = tc(ui, id.with("border"), if steering { mix(t.text, 0.16, t.line2) } else if focused { mix(t.text, 0.1, t.line2) } else { t.line }, 0.2, EASE);
    let lift = tb(ui, id.with("lift"), focused, 0.25, EASE);
    let mut sh = t.shadow_sm();
    for s in sh.iter_mut() {
        s.color = alpha(s.color, 0.6 + 0.4 * lift);
    }
    let box_r = cr(BOX_R);
    widgets::shadows(&p, boxr, box_r, &sh);
    p.rect(boxr, box_r, if t.dark { t.bg1 } else { t.surface }, Stroke::new(1.0, border), StrokeKind::Inside);
    // A click on the box's empty space focuses the text.
    let card_resp = ui.interact(boxr, id.with("card"), Sense::click());
    if card_resp.clicked() {
        ui.ctx().memory_mut(|m| m.request_focus(id));
    }

    // Enter sends; Shift+Enter starts a new line. Esc stops Ploceus.
    let mut send = focused && ui.input_mut(|i| !i.modifiers.shift && !i.modifiers.command && i.consume_key(egui::Modifiers::NONE, egui::Key::Enter));
    if steering && (focused || st.had_focus) && st.picker.is_none() && !st.shelf.viewing() && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
        st.stop(now);
    }
    st.had_focus = focused;

    // Ploceus works in another chat: a strip across the box's top.
    let mut top = boxr.top() + 1.0;
    if own && let Some(born) = appear(&mut st.seen_c, "elsewhere".into(), elsewhere.is_some(), now) {
        let title = elsewhere.clone().unwrap_or_default();
        let q = played(ui.ctx(), born, 0.3, EASE);
        let b = Rect::from_min_size(pos2(boxr.left() + 1.0, top), vec2(boxr.width() - 2.0, BANNER));
        let mut bp = p.clone();
        bp.multiply_opacity(q.clamp(0.0, 1.0));
        bp.rect_filled(b, corners(true, false, box_r.nw.saturating_sub(1)), t.bg1);
        widgets::hline(&bp, b.left(), b.right(), b.bottom() - 0.5, t.line);
        let cy = b.center().y;
        working_dots(ui, &bp, pos2(b.left() + 14.0 + 5.0, cy), 10.0, t.text, born);
        let font = sans(12.5, 560);
        let gw = widgets::text_width(ui, "Go to chat", font.clone()) + 16.0;
        let go = Rect::from_min_size(pos2(b.right() - 8.0 - gw, cy - 12.0), vec2(gw, 24.0));
        let gresp = widgets::click_area(ui, go, "composer-go-to-chat");
        let gh = tb(ui, gresp.id.with("hover"), gresp.hovered(), 0.15, EASE);
        bp.rect_filled(go, cr(12.0), alpha(t.bg3, gh));
        put(&bp, go.center(), Align2::CENTER_CENTER, galley(ui, "Go to chat", font, t.text));
        widgets::ring(&bp, &gresp, go, 12.0, t.accent);
        let tx = b.left() + 14.0 + 10.0 + 9.0;
        let mut job = LayoutJob::default();
        let f = |c: Color32, w: u16| TextFormat { font_id: sans(12.5, w), color: c, ..Default::default() };
        job.append("Ploceus is working in ", 0.0, f(t.text2, 400));
        job.append(&title, 0.0, f(t.text, 600));
        job.wrap = TextWrapping { max_width: (go.left() - 8.0 - tx).max(1.0), max_rows: 1, break_anywhere: true, overflow_character: Some('…') };
        put(&bp, pos2(tx, cy), Align2::LEFT_CENTER, ui.fonts_mut(|fo| fo.layout_job(job)));
        if gresp.clicked() {
            if let Some(r) = &st.run {
                let thread = r.thread;
                st.design(design).current = Some(thread);
                st.list = false;
            }
        }
        top += BANNER;
    }

    if own {
        let h = plan::height(st, ui, design);
        plan::show(st, ui, design, Rect::from_min_size(pos2(boxr.left() + 1.0, top), vec2(boxr.width() - 2.0, h)));
        top += h;
    }

    let key = (design, current);
    let mut notes = vec![];
    let tray_h = st.tray_height(ui, design);
    let draft = st.drafts.entry(key).or_default();
    let mut sources = vec![];
    ui.input_mut(|i| {
        if focused {
            i.events.retain(|ev| {
                if let egui::Event::PasteImage(img) = ev {
                    sources.push(Source::Paste(img.clone()));
                    false
                } else {
                    true
                }
            });
        }
        if !covered {
            sources.extend(i.raw.dropped_files.iter().map(|f| Source::File(f.path().to_owned())));
        }
    });
    if !sources.is_empty() {
        if steering {
            notes.push("Attach files after Ploceus finishes this turn".into());
        } else {
            draft.load(ui.ctx(), Some(sources));
            ui.ctx().memory_mut(|m| m.request_focus(id));
        }
    }
    draft.poll(&mut notes);
    if let Some((n, r)) = draft.strip(ui, Rect::from_min_size(pos2(boxr.left(), top), vec2(boxr.width(), tray_h)), now) {
        let all = draft.media();
        st.shelf.open(ui.ctx(), all[n].clone(), Some(all), r, attachments::TILE_R);
    }
    top += tray_h;
    let pending = draft.pending();
    let attached = draft.active().next().is_some();
    let dragging = !covered && ui.input(|i| !i.raw.hovered_files.is_empty());
    if dragging {
        p.rect_stroke(boxr, box_r, Stroke::new(2., t.accent), StrokeKind::Inside);
    }
    let placeholder = if dragging {
        "Drop files to attach"
    } else if pending {
        "Preparing files…"
    } else {
        placeholder
    };
    let ta_h = textarea_height(ui, &st.text, rect.width());
    let inner = Rect::from_min_size(pos2(boxr.left() + TEXT_X, top + 6.0 + 6.0), vec2(ta_width(rect.width()), ta_h - 12.0));
    if card_resp.hovered() && ui.ctx().pointer_hover_pos().is_some_and(|q| inner.expand(6.0).contains(q)) {
        ui.ctx().set_cursor_icon(CursorIcon::Text);
    }
    if st.text.is_empty() {
        put(&p, pos2(inner.left(), inner.top() + TA_LINE / 2.0), Align2::LEFT_CENTER, galley_elide(ui, placeholder, sans(PROSE, PROSE_WEIGHT), t.muted, inner.width()));
    }
    let mut tui = ui.new_child(egui::UiBuilder::new().max_rect(inner).id_salt("composer-ta"));
    tui.set_clip_rect(inner.intersect(ui.clip_rect()));
    let text_color = t.text;
    let mut layouter = |ui: &Ui, buf: &dyn egui::TextBuffer, wrap: f32| text_layout(ui, buf.as_str(), text_color, wrap);
    let rows_h = text_layout(ui, &st.text, t.text, inner.width()).rows.len().max(1) as f32 * TA_LINE;
    let edit = egui::TextEdit::multiline(&mut st.text)
        .id(id)
        .frame(egui::Frame::NONE)
        .margin(egui::Margin::ZERO)
        .font(sans(PROSE, PROSE_WEIGHT))
        .text_color(t.text)
        .desired_rows(1)
        .desired_width(inner.width())
        .min_size(inner.size())
        .layouter(&mut layouter);
    if rows_h > inner.height() + 0.5 {
        // Past its max height the text scrolls.
        egui::ScrollArea::vertical().id_salt("composer-scroll").max_height(inner.height()).auto_shrink([false, false]).stick_to_bottom(true).show(&mut tui, |ui| {
            ui.add(edit);
        });
    } else {
        tui.add(edit);
    }

    // Send, in the box's bottom right corner. While Ploceus works it turns into Stop, or Steer once
    // there's text; where it was stopped, into Play, until there's text. Each state pops in as it
    // takes over.
    let cy = boxr.bottom() - 1.0 - BOX_PAD - CONTROLS / 2.0;
    let send_c = pos2(boxr.right() - 1.0 - BOX_PAD - SEND / 2.0, cy);
    // (In the import window it may be a word: Skip, Next, Import.)
    let go = import.and_then(|i| i.word).map(|(word, main)| {
        let b = Pill::new(word).height(SEND);
        if main { b.primary() } else { b }
    });
    let send_w = go.as_ref().map_or(SEND, |g| g.width(ui));
    let send_r = Rect::from_min_size(pos2(boxr.right() - 1.0 - BOX_PAD - send_w, cy - SEND / 2.0), vec2(send_w, SEND));
    let has_text = attached || !st.text.trim().is_empty();
    let can_send = import.map_or(has_text, |i| i.ready) && !pending && elsewhere.is_none() && !st.capturing();
    if own && !pending && !steering && elsewhere.is_none() && !st.providers.checking() && let Some((_, text)) = st.handed.take_if(|d| d.0 == design) {
        if st.fake || st.providers.has(&st.model) {
            st.send(design, text, now, file.as_deref());
        } else {
            // (With no agent yet it waits in the box.)
            st.suggest(&text);
        }
    }
    let quiet = if t.dark { t.bg2 } else { mix(t.bg2, 0.7, t.surface) };
    if let Some(go) = go {
        send = go.enabled(can_send).show_at(ui, send_r.right_center(), Align2::RIGHT_CENTER).clicked() || send && import.is_some_and(|i| i.empty || i.last);
    } else {
        let mode = if steering && !has_text { "stop" } else if steering { "steer" } else if stopped && !has_text && !pending && elsewhere.is_none() { "play" } else { "send" };
        let mborn = appear(&mut st.seen_c, format!("btn-{own}-{mode}"), true, now).unwrap_or(now);
        for other in ["stop", "steer", "play", "send"] {
            if other != mode {
                appear(&mut st.seen_c, format!("btn-{own}-{other}"), false, now);
            }
        }
        let live = matches!(mode, "stop" | "play") || can_send;
        let resp = ui.interact(send_r, id.with(("send", mode)), if live { Sense::click() } else { Sense::hover() });
        let tip = match mode {
            "stop" => "Stop (Esc)",
            "play" => "Continue where it stopped",
            "steer" => "Steer: Ploceus reads it at its next step (Enter)",
            _ if elsewhere.is_some() => "Ploceus is working in another chat",
            _ => "Send (Enter)",
        };
        let resp = resp.on_hover_text(tip);
        let (bg, fg) = match mode {
            "stop" => (if resp.hovered() { t.line2 } else { t.bg3 }, t.text),
            _ if live => (if resp.hovered() { t.accent_hover } else { t.accent }, t.on_accent),
            // (Quiet, with nothing to send.)
            _ => (quiet, alpha(t.muted, 0.65)),
        };
        let bg = tc(ui, id.with("send-bg"), bg, 0.2, EASE);
        let fg = tc(ui, id.with("send-fg"), fg, 0.2, EASE);
        let press = tween(ui.ctx(), id.with("send-press"), if resp.is_pointer_button_down_on() && live { 0.9 } else { 1.0 }, 0.25, 0.0, SPRING);
        // The icon swaps with a quick spin and pop when the button changes role.
        let q = played(ui.ctx(), mborn, 0.35, SPRING);
        let m = mark(ui);
        p.circle_filled(send_c, SEND / 2.0, bg);
        let (send_icon, size) = match mode {
            "stop" => (icon(icons::SQUARE).filled(), 11.0),
            "play" => (icon(icons::PLAY).filled(), 14.0),
            "steer" => (icon(icons::CORNER_DOWN_RIGHT).stroke(2.4), 16.0),
            _ => (icon(icons::ARROW_UP), GLYPH),
        };
        let mut ip = p.clone();
        ip.multiply_opacity(q.clamp(0.0, 1.0));
        icons::paint_rotated(&ip, send_icon, send_c, size * (0.6 + 0.4 * q), fg, (1.0 - q) * -1.2);
        transform_since(ui, m, send_c, press, egui::Vec2::ZERO);
        widgets::ring(&p, &resp, send_r, SEND / 2.0, t.accent);
        if live && resp.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        if resp.clicked() {
            if mode == "stop" {
                st.stop(now);
            } else if mode == "play" {
                st.go_on = true;
            } else {
                send = true;
            }
        }
    }

    // The rest of the row: plus, and the model with its effort by the send button.
    let ghost = |ui: &mut Ui, c: Pos2, size: f32, salt: &str, enabled: bool| -> (egui::Response, Color32, Color32) {
        let r = Rect::from_center_size(c, vec2(size, size));
        let resp = ui.interact(r, id.with(salt), if enabled { Sense::click() } else { Sense::hover() });
        if enabled && resp.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        let bg = tc(ui, resp.id.with("bg"), if enabled && resp.hovered() { t.bg3 } else { alpha(t.bg3, 0.0) }, 0.18, EASE);
        let fg = tc(ui, resp.id.with("fg"), if !enabled { t.muted } else if resp.hovered() { t.text } else { t.text2 }, 0.18, EASE);
        (resp, bg, fg)
    };

    // Plus, at the left: opens the file picker.
    let plus = pos2(boxr.left() + 1.0 + BOX_PAD + SEND / 2.0, cy);
    let (add, bg, fg) = ghost(ui, plus, PICK, "attach", !steering && !pending);
    p.circle_filled(plus, PICK / 2.0, bg);
    if pending {
        widgets::spinner(ui, plus, 16., t.muted);
    } else {
        icons::paint(&p, icons::PLUS, plus, GLYPH, fg);
    }
    widgets::ring(&p, &add, add.rect, PICK / 2.0, t.accent);
    let plus_r = add.rect;
    let add = add.on_hover_text(if steering { "Add files after this turn" } else { "Add files" });
    if add.clicked() {
        st.picker = None;
        if own {
            st.drafts.entry(key).or_default().load(ui.ctx(), None);
        } else {
            pressed.add = true;
        }
        ui.ctx().memory_mut(|m| m.request_focus(id));
    }

    let has_model = st.providers.has(&st.model);
    // Model and effort: "Sonnet 5.5 Medium", one quiet button, in the letters of what is written over it.
    let nf = sans(PROSE, PROSE_WEIGHT);
    let shown_label = st.model_label();
    let ng = galley(ui, shown_label.clone(), nf.clone(), t.text2);
    let effort = |ui: &Ui, e: String| galley(ui, e, nf.clone(), t.muted);
    let mut eg = effort(ui, st.effort_now().map(|e| effort_name(&e)).unwrap_or_default());
    let (least, tx) = (plus_r.right() + 6.0, send_r.left() - 4.0);
    let wide = |eg: &Galley| 9.0 + ng.size().x + if eg.size().x > 0.0 { 5.0 + eg.size().x } else { 0.0 } + 5.0 + 16.0 + 7.0;
    // (With a long model name in a narrow chat there is no room for the effort.)
    if tx - wide(&eg) < least {
        eg = effort(ui, String::new());
    }
    let trig = Rect::from_min_max(pos2((tx - wide(&eg)).max(least), cy - PICK / 2.0), pos2(tx, cy + PICK / 2.0));
    let trig = if !own {
        // (An import asks for it once it goes.)
        send_r
    } else if has_model {
        let tresp = widgets::click_area(ui, trig, "model-picker").on_hover_text("Model and effort for the next message");
        let th = tb(ui, tresp.id.with("hover"), tresp.hovered() || st.picker.is_some(), 0.15, EASE);
        p.rect_filled(trig, cr(PICK / 2.0), alpha(quiet, th));
        let nr = put(&p, pos2(trig.left() + 9.0, cy), Align2::LEFT_CENTER, galley(ui, shown_label, nf, lerp_color(t.text2, t.text, th)));
        let er = if eg.size().x > 0.0 { put(&p, pos2(nr.right() + 5.0, cy), Align2::LEFT_CENTER, eg) } else { nr };
        let open_k = tb(ui, tresp.id.with("open"), st.picker.is_some(), 0.22, EASE);
        paint_rot(&p, icons::CHEVRON_DOWN, pos2(er.right() + 5.0 + 8.0, cy), 16.0, t.muted, open_k * std::f32::consts::PI);
        widgets::ring(&p, &tresp, trig, PICK / 2.0, t.accent);
        if tresp.clicked() {
            st.picker = if st.picker.is_some() { None } else { Some(Picker::new(now)) };
        }
        trig
    } else {
        st.picker = None;
        if st.providers.checking() {
            put(&p, pos2(tx - 7.0, cy), Align2::RIGHT_CENTER, galley(ui, "Looking for models…", nf, t.muted))
        } else {
            // None is connected: that comes before anything can be sent.
            let b = widgets::Pill::new("Connect an agent").height(30.0).show_at(ui, pos2(tx - 4.0, cy), Align2::RIGHT_CENTER);
            st.open_settings |= b.clicked();
            b.rect
        }
    };

    // While Ploceus works: what Enter does with what is written, if there's room.
    if own && let Some(born) = appear(&mut st.seen_c, "keys".into(), steering && has_text, now) {
        let q = played(ui.ctx(), born, 0.3, EASE);
        let g = galley(ui, "Enter to steer", sans(12.0, 450), t.muted);
        let hint_x = plus_r.right() + 6.0;
        if hint_x + g.size().x < trig.left() - 8.0 {
            let mut hp = p.clone();
            hp.multiply_opacity(q.clamp(0.0, 1.0));
            put(&hp, pos2(hint_x + 4.0 * (1.0 - q), cy), Align2::LEFT_CENTER, g);
        }
    }

    // Screenshot scenes open the menus on the first frame.
    if own && !st.menus_done {
        st.menus_done = true;
        match scene.as_deref() {
            Some("menu-model-picker") => st.picker = Some(Picker::new(now)),
            // `menu-model-picker-2`: with its second tab.
            Some(x) if x.starts_with("menu-model-picker-") => {
                let mut pk = Picker::new(now);
                pk.tab = x.rsplit('-').next().and_then(|n| n.parse().ok()).unwrap_or(0);
                st.picker = Some(pk);
            }
            _ => {}
        }
    }

    if let Some(i) = import {
        let go = send && can_send;
        if go && i.last {
            st.picker.get_or_insert_with(|| Picker { import: true, ..Picker::new(now) });
        } else {
            pressed.send = go;
        }
    } else if send && can_send && !steering && !has_model && !st.providers.checking() {
        // (What was written stays, to be sent once there is an agent.)
        st.open_settings = true;
    } else if send && can_send {
        let text = st.text.trim().to_string();
        st.text.clear();
        st.send(design, text, now, file.as_deref());
    }

    // (Under the import window, it is that one's.)
    // (Settings opens over an import's, which is there again after it.)
    if st.picker.is_some() && own != covered && !settings {
        pressed.send |= picker_popup(st, ui.ctx(), &t, now, trig, rect);
    }
    for n in notes {
        app.notify(n);
    }
    pressed
}

// ---------------------------------------------------------------- ModelPicker.svelte

/// The model picker over its button, as wide as the chat (`panel`) up to a width, and in line with its right edge: the models used lately and each agent's under tabs, a search
/// over all of them, and the efforts. A tab lists the latest of each line of models, and the
/// others once "See more" is clicked. The search has the keyboard: the arrows move through the
/// list, Enter picks, Esc closes. In the import window it asks which is to finish the design, and
/// stays until its button is pressed: true then.
fn picker_popup(st: &mut ChatState, ctx: &egui::Context, t: &Theme, now: f64, trig: Rect, panel: Rect) -> bool {
    const WIDEST: f32 = 400.0;
    // (In the import window it takes the chat's place.)
    let width = if st.picker.as_ref().is_some_and(|p| p.import) { panel.width() } else { panel.width().min(WIDEST) };
    const TABS: f32 = 50.0;
    const FIND: f32 = 44.0;
    const ROW: f32 = 40.0;
    // The rows there is always room for, and the most.
    const LEAST: f32 = 5.0;
    const SHOWN: f32 = 6.5;
    const EFFORT: f32 = 60.0;
    let Some(mut pk) = st.picker.take() else { return false };
    let import = pk.import;
    // What an import has over the tabs and under the efforts.
    let (ask, foot) = if import { (46.0, 52.0) } else { (0.0, 0.0) };
    let mut go = false;
    // Whether the button can be pressed: with no agent at all it can too, and the design's own chat
    // asks to connect one.
    let none = !st.providers.has(&st.model) && !st.providers.checking();
    let can = none || st.providers.has(&st.model);
    // Only those that are connected have a tab.
    let tabs: Vec<usize> = std::iter::once(0).chain(st.providers.list.iter().enumerate().filter(|(_, p)| p.connected()).map(|(i, _)| i + 1)).collect();
    if !tabs.contains(&pk.tab) {
        pk.tab = 0;
    }
    let query = pk.query.trim().to_string();
    let searching = !query.is_empty();
    // (None is "See more", with those that were replaced after it.)
    let rows: Vec<Option<String>> = if searching {
        st.providers.search(&query).iter().map(|m| Some(m.id.clone())).collect()
    } else {
        let all = st.listed(pk.tab);
        let replaced = st.providers.replaced(&all);
        // (The one picked is always there.)
        let (old, new): (Vec<_>, Vec<_>) = all.into_iter().zip(replaced).partition(|(m, old)| *old && *m != st.model);
        let some = |l: Vec<(String, bool)>| l.into_iter().map(|m| Some(m.0));
        let more = (!old.is_empty()).then_some(None);
        some(new).chain(more).chain(some(if pk.more { old } else { vec![] })).collect()
    };

    // The keyboard, before the search box sees it.
    let key = |k| ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, k));
    let (down, up, enter, esc) = (key(egui::Key::ArrowDown), key(egui::Key::ArrowUp), key(egui::Key::Enter), key(egui::Key::Escape));
    let n = rows.len();
    if n > 0 && (down || up) {
        let from = pk.at.or_else(|| rows.iter().position(|m| m.as_ref() == Some(&st.model)).filter(|_| !searching));
        pk.at = Some(match from {
            None => if down { 0 } else { n - 1 },
            Some(i) => (i + if down { 1 } else { n - 1 }) % n,
        });
    }
    pk.at = pk.at.map(|i| i.min(n.saturating_sub(1))).filter(|_| n > 0);
    // (What Enter takes while searching is marked from the start.)
    let on = pk.at.or((searching && n > 0).then_some(0));
    let (mut close, mut picked, mut settings) = (esc, None, false);
    let had_more = pk.more;
    if enter {
        match on.map(|i| rows[i].clone()) {
            Some(None) => pk.more = !pk.more,
            // (With none marked, Enter is the button.)
            None if import => go = !searching && can,
            m => (picked, close) = (m.flatten(), !import),
        }
    }

    let want = 12.0 + ROW * (n as f32).clamp(LEAST, SHOWN);
    pk.tall = pk.tall.max(want);
    let list_h = tween(ctx, gid(("picker-h", pk.opened.to_bits())), pk.tall, 0.22, 0.0, EASE);
    let size = vec2(width, ask + TABS + FIND + list_h + EFFORT + foot);
    let screen = ctx.content_rect();
    // (An import's own button takes the place of the one that was pressed.)
    let end = if import { panel.bottom() } else { trig.top() - 6.0 };
    let at = pos2(panel.right() - width, (end - size.y).max(screen.top() + 8.0));
    // .picker: pop .18s --ease from the bottom right.
    let (op, sc, dy) = pop(played(ctx, pk.opened, 0.18, EASE));
    let rect = Rect::from_min_size(at, size);
    // (The import window goes to the top whenever nothing is open over it, and would stay there.)
    ctx.move_to_top(egui::LayerId::new(egui::Order::Foreground, gid("model-picker-popup")));
    egui::Area::new(gid("model-picker-popup")).order(egui::Order::Foreground).fixed_pos(at).constrain(false).show(ctx, |ui| {
        ui.set_opacity(op);
        let m = mark(ui);
        ui.allocate_rect(rect, Sense::click());
        let p = ui.painter().clone();
        widgets::card(&p, rect, 18.0, t.surface, Some(t.line2), &t.shadow_lg());
        let line = |y: f32| widgets::hline(&p, rect.left() + 1.0, rect.right() - 1.0, y, t.line);

        let (card, rect) = (rect, Rect::from_min_max(pos2(rect.left(), rect.top() + ask), pos2(rect.right(), rect.bottom() - foot)));
        if import {
            put(&p, pos2(rect.left() + 18.0, card.top() + 4.0 + ask / 2.0), Align2::LEFT_CENTER, galley(ui, "Which model should finish it?", sans(15.0, 620), t.text));
            let b = Rect::from_min_max(pos2(rect.left() + 12.0, rect.bottom()), pos2(rect.right() - 12.0, card.bottom() - 12.0));
            go |= widgets::Pill::new(if none { "Import without an agent" } else { "Import" }).primary().height(b.height()).enabled(can).show_in(ui, b).clicked();
        }

        // ---- the tabs, and Settings
        let cy = rect.top() + TABS / 2.0;
        let cell = |i: usize| Rect::from_center_size(pos2(rect.left() + 12.0 + 18.0 + 42.0 * i as f32, cy), vec2(36.0, 34.0));
        for (at, &i) in tabs.iter().enumerate() {
            let r = cell(at);
            let who = i.checked_sub(1).map(|i| &st.providers.list[i]);
            let resp = ui.interact(r, gid(("picker-tab", i)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand).on_hover_text(who.map_or("Used lately", |p| p.name));
            let h = tb(ui, resp.id.with("hover"), resp.hovered(), 0.14, CSS_EASE);
            p.rect_filled(r, cr(10.0), alpha(t.bg2, h));
            let current = pk.tab == i && !searching;
            match who {
                None => paint(&p, icons::CLOCK3, r.center(), 19.0, if current { t.text } else { t.text2 }),
                Some(w) => w.paint_mark(&p, r.center(), 19.0, t),
            }
            if resp.clicked() {
                (pk.tab, pk.at, pk.more) = (i, None, false);
                pk.query.clear();
            }
        }
        // The line under the tab shown slides to it, and goes while searching.
        let ux = tween(ui.ctx(), gid("picker-under"), cell(tabs.iter().position(|i| *i == pk.tab).unwrap_or(0)).center().x - rect.left(), 0.26, 0.0, EASE) + rect.left();
        let uk = tb(ui, gid("picker-under-on"), !searching, 0.16, EASE);
        let gear = Rect::from_center_size(pos2(rect.right() - 12.0 - 17.0, cy), vec2(34.0, 34.0));
        let resp = ui.interact(gear, gid("picker-settings"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand).on_hover_text("Agents and sign-ins");
        let h = tb(ui, resp.id.with("hover"), resp.hovered(), 0.14, CSS_EASE);
        p.rect_filled(gear, cr(10.0), alpha(t.bg2, h));
        paint(&p, icons::SETTINGS, gear.center(), 18.0, lerp_color(t.text2, t.text, h));
        widgets::ring(&p, &resp, gear, 10.0, t.accent);
        settings |= resp.clicked();
        line(rect.top() + TABS);
        p.rect_filled(Rect::from_center_size(pos2(ux, rect.top() + TABS - 0.5), vec2(28.0, 2.5)), cr(1.5), alpha(t.accent, uk));

        // ---- the search
        let find = Rect::from_min_size(pos2(rect.left(), rect.top() + TABS), vec2(width, FIND));
        let id = gid("picker-search");
        let find = widgets::search(ui, find, id, &mut pk.query, "Search all models", false);
        if find.edit.changed() || find.cleared {
            pk.at = None;
        }
        if !close {
            ui.ctx().memory_mut(|m| m.request_focus(id));
        }
        line(rect.top() + TABS + FIND);

        // ---- the list
        let view = Rect::from_min_size(pos2(rect.left() + 6.0, rect.top() + TABS + FIND + 6.0), vec2(width - 12.0, list_h - 12.0));
        if none && rows.is_empty() && !searching {
            put(&p, view.center() - vec2(0.0, 24.0), Align2::CENTER_CENTER, galley(ui, "No agent is connected", sans(13.5, 480), t.text2));
            settings |= widgets::Pill::new("Connect an agent").height(32.0).show_at(ui, view.center() + vec2(0.0, 12.0), Align2::CENTER_CENTER).clicked();
        } else if rows.is_empty() {
            let none = if searching { "No model matches" } else if pk.tab == 0 { "Looking for models…" } else { "Looking for its models…" };
            put(&p, pos2(view.center().x, view.top() + ROW / 2.0), Align2::CENTER_CENTER, galley(ui, none, sans(13.5, 480), t.muted));
        }
        let mut lui = widgets::child(ui, view, "picker-list");
        let area = egui::ScrollArea::vertical().id_salt(("picker-scroll", pk.tab, searching)).auto_shrink([false, false])
            // (Half a row at the foot says there are more; a bar would take the rows' right edge.)
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden);
        let fold = rows.iter().position(Option::is_none).unwrap_or(rows.len());
        let mut toggled = false;
        area.show(&mut lui, |ui| {
            for (i, model) in rows.iter().enumerate() {
                let after = i > fold;
                let (r, resp) = ui.allocate_exact_size(vec2(view.width(), ROW), Sense::click());
                if i + 1 < rows.len() {
                    ui.add_space(-ui.spacing().item_spacing.y);
                }
                let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
                if on == Some(i) && (down || up) {
                    ui.scroll_to_rect(r, None);
                }
                let current = model.as_ref() == Some(&st.model);
                let lit = resp.hovered() || on == Some(i);
                // What "See more" brought comes in, from the top down.
                let come = if after { let k = played(ctx, pk.more_at, 0.3, EASE); (k * 2.0 - (i - fold) as f32 * 0.12).clamp(0.0, 1.0) } else { 1.0 };
                let r = r.translate(vec2(0.0, -8.0 * (1.0 - come)));
                let mut p = ui.painter().clone();
                p.multiply_opacity(come);
                let p = &p;
                if current || lit {
                    p.rect_filled(r.shrink2(vec2(0.0, 1.0)), cr(11.0), match (t.dark, lit) {
                        (true, true) => t.line2,
                        (false, true) | (true, false) => t.bg3,
                        (false, false) => t.bg2,
                    });
                }
                let Some(model) = model else {
                    let g = put(p, pos2(r.left() + 40.0, r.center().y), Align2::LEFT_CENTER, galley(ui, if pk.more { "See less" } else { "See more" }, sans(13.5, 520), lerp_color(t.text2, t.text, if lit { 1.0 } else { 0.0 })));
                    let turn = tb(ui, gid("picker-more"), pk.more, 0.22, EASE);
                    icons::paint_rotated(p, icons::CHEVRON_DOWN, pos2(g.right() + 13.0, r.center().y), 14.0, t.text2, turn * std::f32::consts::PI);
                    toggled |= resp.clicked();
                    continue;
                };
                let who = st.providers.of(model);
                who.paint_mark(p, pos2(r.left() + 10.0 + 9.0, r.center().y), 17.0, t);
                let mut right = r.right() - 12.0;
                if current {
                    paint(p, icons::CHECK, pos2(right - 8.0, r.center().y), 16.0, t.text);
                }
                right -= 24.0;
                // Whose it is, where they are mixed.
                if searching || pk.tab == 0 {
                    let g = galley(ui, who.name, sans(12.5, 440), t.text2);
                    right = put(p, pos2(right, r.center().y), Align2::RIGHT_CENTER, g).left() - 10.0;
                }
                let x = r.left() + 40.0;
                let name = st.providers.label(model).map_or_else(|| st.model_label(), String::from);
                put(p, pos2(x, r.center().y), Align2::LEFT_CENTER, galley_elide(ui, &name, sans(14.0, if current { 580 } else { 480 }), t.text, right - x));
                if resp.clicked() {
                    picked = Some(model.clone());
                    close = !import;
                }
            }
        });

        if toggled {
            (pk.more, pk.at) = (!pk.more, None);
        }
        if pk.more != had_more {
            pk.more_at = now;
        }

        // ---- the effort
        let top = rect.bottom() - EFFORT;
        line(top);
        let (efforts, now_id) = (st.efforts(), st.effort_now());
        let track = Rect::from_min_size(pos2(rect.left() + 12.0, top + 12.0), vec2(width - 24.0, 36.0));
        p.rect(track, cr(18.0), crate::theme::mix(t.track(), 0.35, t.surface), Stroke::new(1.0, t.line), StrokeKind::Inside);
        if efforts.is_empty() {
            put(&p, track.center(), Align2::CENTER_CENTER, galley(ui, "This model has no effort levels", sans(12.5, 480), t.muted));
        }
        // Each as wide as its word and an even share of what is left.
        let mut font = sans(12.5, 560);
        let names: Vec<String> = efforts.iter().map(|e| effort_name(e)).collect();
        let measure = |font: &egui::FontId| {
            let words: Vec<f32> = names.iter().map(|n| widgets::text_width(ui, n, font.clone())).collect();
            let share = (track.width() - 8.0 - words.iter().sum::<f32>()) / words.len().max(1) as f32;
            (words, share)
        };
        let (mut words, mut share) = measure(&font);
        // (Seven of them in the narrowest chat.)
        if share < 9.0 {
            font = sans(11.0, 560);
            (words, share) = measure(&font);
        }
        let mut x = track.left() + 4.0;
        let cells: Vec<Rect> = words.iter().map(|w| {
            let r = Rect::from_min_size(pos2(x, track.top() + 4.0), vec2(w + share, track.height() - 8.0));
            x = r.right();
            r
        }).collect();
        let sel = efforts.iter().position(|e| Some(e) == now_id.as_ref());
        // (Slides between efforts, and is simply there when another model has others.)
        if let Some(sel) = sel {
            let eid = gid(("picker-effort", efforts.len()));
            let tx = tween(ui.ctx(), eid.with("x"), cells[sel].left() - track.left(), 0.28, 0.0, EASE) + track.left();
            let tw = tween(ui.ctx(), eid.with("w"), cells[sel].width(), 0.28, 0.0, EASE);
            let thumb = Rect::from_min_size(pos2(tx, cells[sel].top()), vec2(tw, cells[sel].height()));
            widgets::shadows(&p, thumb, cr(14.0), &t.shadow_sm());
            p.rect(thumb, cr(14.0), t.thumb(), Stroke::new(1.0, t.line2), StrokeKind::Inside);
        }
        for (i, ((id, word), r)) in efforts.iter().zip(&names).zip(&cells).enumerate() {
            let resp = ui.interact(*r, gid(("picker-effort", id)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
            let h = tb(ui, resp.id.with("hover"), Some(i) == sel || resp.hovered(), 0.16, EASE);
            put(&p, r.center(), Align2::CENTER_CENTER, galley(ui, word.as_str(), font.clone(), lerp_color(t.text2, t.text, h)));
            if resp.clicked() {
                st.pick(st.model.clone(), id.to_string());
            }
        }
        transform_since(ui, m, card.max, sc, vec2(0.0, dy));
    });

    // A click outside closes it (its button toggles it).
    if now - pk.opened > 0.05 && ctx.input(|i| i.pointer.any_pressed()) && ctx.pointer_interact_pos().is_some_and(|q| !rect.contains(q) && !trig.contains(q)) {
        close = true;
    }
    if ctx.input(|i| i.modifiers.command && i.key_pressed(egui::Key::B)) {
        close = true;
    }
    if let Some(model) = picked {
        st.pick(model, st.effort.clone());
        pk.at = None;
        if import {
            pk.query.clear();
        }
    }
    if settings {
        st.open_settings = true;
        close = !import;
    }
    if close || go {
        // Back to writing.
        ctx.memory_mut(|m| m.request_focus(gid(if import { "import-text" } else { "composer-text" })));
    } else {
        st.picker = Some(pk);
    }
    go
}

/// A stable id from a salt.
fn gid(salt: impl std::hash::Hash + std::fmt::Debug) -> Id {
    Id::NULL.with(salt)
}

/// A check's target, right-aligned at `right`. The bundled fonts have no ≥ / ≤,
/// so those are drawn as strokes.
fn target(ui: &Ui, p: &Painter, right: Pos2, text: &str, font: FontId, color: Color32) {
    let (op, rest) = match text.chars().next() {
        Some(c @ ('≥' | '≤')) => (Some(c), text[c.len_utf8()..].to_string()),
        _ => (None, text.to_string()),
    };
    let r = put(p, right, Align2::RIGHT_CENTER, galley(ui, rest, font.clone(), color));
    if let Some(c) = op {
        let s = font.size;
        let w = s * 0.42;
        let x1 = r.left() - s * 0.08;
        let x0 = x1 - w;
        let cy = right.y - s * 0.08;
        let hgt = s * 0.2;
        let st = Stroke::new(s * 0.075, color);
        let (tip, back) = if c == '≥' { (x1, x0) } else { (x0, x1) };
        p.line_segment([pos2(back, cy - hgt), pos2(tip, cy)], st);
        p.line_segment([pos2(tip, cy), pos2(back, cy + hgt)], st);
        p.line_segment([pos2(x0, cy + hgt + s * 0.2), pos2(x1, cy + hgt + s * 0.2)], st);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn curves() {
        // CSS `ease` at 50% is 0.8024 (WebKit's UnitBezier).
        assert!((CSS_EASE.at(0.5) - 0.8024).abs() < 1e-3, "{}", CSS_EASE.at(0.5));
        assert!((EASE_IN_OUT.at(0.5) - 0.5).abs() < 1e-4);
        assert_eq!(EASE.at(0.0), 0.0);
        assert_eq!(EASE.at(1.0), 1.0);
        // --spring overshoots.
        let peak = (1..100).map(|i| SPRING.at(i as f32 / 100.0)).fold(0.0, f32::max);
        assert!(peak > 1.05 && peak < 1.15, "{peak}");
        for i in 0..=100 {
            let x = i as f32 / 100.0;
            let y = EASE.at(x);
            assert!((0.0..=1.0001).contains(&y));
        }
    }

    #[test]
    fn model_names_and_costs() {
        assert_eq!(super::model_name("claude-sonnet-5-5"), "Sonnet 5.5");
        assert_eq!(super::model_name("claude-opus-4-1-20250805"), "Opus 4.1");
        assert_eq!(super::model_name("claude-3-5-haiku-20241022"), "Haiku 3.5");
        assert_eq!(super::model_name("claude-opus-5-5[1m]"), "Opus 5.5");
        assert_eq!(super::model_name("gpt-6.2-sol"), "gpt-6.2-sol");
        assert_eq!(super::money(0.0412), "$0.04");
        assert_eq!(super::money(0.003), "<$0.01");
    }

    #[test]
    fn effort_follows_the_model_and_recent_models_lead() {
        let mut st = super::ChatState { providers: crate::providers::Providers::new(true), ..Default::default() };
        let now = |st: &super::ChatState| st.effort_now().map(|e| super::effort_name(&e));
        (st.model, st.effort) = ("claude:opus".into(), "max".into());
        assert_eq!((now(&st).as_deref(), st.efforts().len()), (Some("Max"), 5));
        // One with no levels has none to show; the pick comes back with a model that has it.
        st.model = "claude:haiku".into();
        assert_eq!((now(&st), st.efforts().len()), (None, 0));
        st.model = "claude:sonnet".into();
        assert_eq!(now(&st).as_deref(), Some("Max"));
        // Where the CLI does not say, the usual ones, and the nearest to a sensible start.
        st.model = "endpoint:x".into();
        assert_eq!((st.efforts(), now(&st).as_deref()), (super::USUAL_EFFORTS.map(String::from).to_vec(), Some("Medium")));
        // As the model lists them, in order, with names of our own only where we have one.
        st.providers.list[1].models = vec![crate::providers::Model {
            id: "codex:g".into(), label: "G".into(), default: true,
            efforts: Some(["persistent", "ultra", "low", "brisk"].map(String::from).to_vec()), usual_effort: Some("ultra".into()),
        }];
        st.model = "codex:g".into();
        assert_eq!(st.efforts().iter().map(|e| super::effort_name(e)).collect::<Vec<_>>(), ["Low", "Ultra", "Persistent", "Brisk"]);
        assert_eq!(now(&st).as_deref(), Some("Ultra"), "its usual one, as it has no Max");
        st.recent.clear();
        for m in ["claude:opus", "claude:sonnet", "codex:gone", "claude:opus"] {
            st.model = m.into();
            st.used_model();
        }
        assert_eq!(st.recent, ["claude:opus", "codex:gone", "claude:sonnet"]);
        // Only those that can be used, and the one picked even before it is used.
        assert_eq!(st.listed(0), ["claude:opus", "claude:sonnet"]);
        st.model = "claude:haiku".into();
        assert_eq!(st.listed(0)[0], "claude:haiku");
        assert_eq!((st.listed(1).len(), st.listed(2).len()), (3, 0));
    }

    /// Sending the last answer asks which model finishes the import; one that is picked waits for
    /// the button.
    #[test]
    fn an_import_asks_for_the_model_before_it_goes() {
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        let mut app = crate::app::App::bare();
        app.editor.chat.providers = crate::providers::Providers::new(true);
        app.editor.chat.model = "claude:sonnet".into();
        let (mut text, mut time) = (String::from("It is blue."), 0.0);
        let mut frame = |app: &mut crate::app::App, last: bool, key: Option<egui::Key>| {
            time += 0.5;
            let events = key.map(|key| egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE }).into_iter().collect();
            let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(700.0, 900.0))), time: Some(time), events, ..Default::default() };
            let mut sent = false;
            ctx.run_ui(input, |ui| {
                if !app.editor.chat.picking() {
                    ui.ctx().memory_mut(|m| m.request_focus(super::gid("import-text")));
                }
                let r = Rect::from_min_size(pos2(100.0, 760.0), vec2(440.0, 100.0));
                sent |= super::import_composer(app, ui, r, super::ImportBox { text: &mut text, placeholder: "", ready: true, word: Some(("Import", true)), empty: !last, last }).send;
            }).textures_delta.clear();
            (sent, app.editor.chat.picking(), app.editor.chat.model.clone())
        };
        let on = |m: &str, sent, picking| (sent, picking, m.to_string());
        use egui::Key::{ArrowDown, Enter, Escape};
        frame(&mut app, false, None);
        assert_eq!(frame(&mut app, false, Some(Enter)), on("claude:sonnet", true, false), "an answer before the last");
        assert_eq!(frame(&mut app, true, Some(Enter)), on("claude:sonnet", false, true));
        assert_eq!(frame(&mut app, true, Some(Escape)), on("claude:sonnet", false, false));
        frame(&mut app, true, None);
        frame(&mut app, true, Some(Enter));
        app.editor.chat.picker.as_mut().unwrap().query = "opus".into();
        let (sent, picking, model) = frame(&mut app, true, Some(Enter));
        assert!(!sent && picking && model.contains("opus"), "{model}");
        frame(&mut app, true, Some(ArrowDown));
        frame(&mut app, true, Some(Enter));
        let model = app.editor.chat.model.clone();
        assert_eq!(frame(&mut app, true, Some(Enter)), on(&model, true, false));
        // With no agent it says so, and goes on without one.
        app.editor.chat.providers.list.iter_mut().for_each(|p| p.state = crate::providers::State::SignedOut);
        frame(&mut app, true, None);
        assert!(!frame(&mut app, true, Some(Enter)).0);
        assert!(frame(&mut app, true, Some(Enter)).0);
        // Settings opens over it, and leaves it as it was.
        app.editor.chat.providers.list[0].state = crate::providers::State::Ready;
        frame(&mut app, true, None);
        frame(&mut app, true, Some(Enter));
        app.settings = Some(Default::default());
        let (sent, picking, _) = frame(&mut app, true, Some(Escape));
        assert!(!sent && picking);
        app.settings = None;
        assert!(frame(&mut app, true, Some(Enter)).0);
    }

    #[test]
    fn only_a_connected_agents_model_is_chosen_and_listed() {
        let mut st = super::ChatState { providers: crate::providers::Providers::new(true), ..Default::default() };
        // Codex is not signed in: a model of its that was picked before gives way.
        (st.model, st.recent) = ("codex:".into(), vec![]);
        assert!(!st.listed(0).contains(&st.model));
        st.settle_model();
        assert_eq!(st.model, "claude:sonnet", "the CLI's own first choice");
        // To one used lately, when there is.
        (st.model, st.recent) = ("codex:".into(), vec!["codex:".into(), "claude:opus".into()]);
        st.settle_model();
        assert_eq!(st.model, "claude:opus");
        assert_eq!(st.listed(0), ["claude:opus"]);
        // With none connected nothing is offered, and nothing is chosen instead.
        st.providers.list[0].state = crate::providers::State::SignedOut;
        st.settle_model();
        assert!(!st.providers.has(&st.model) && !st.providers.checking() && st.listed(0).is_empty() && st.listed(1).is_empty());
        // Asked again, one that was connected stays so until it says otherwise.
        st.providers.list[0].state = crate::providers::State::Checking;
        st.settle_model();
        assert!(st.providers.has("claude:opus") && st.listed(1).len() == 3);
    }

    #[test]
    fn a_message_sent_while_it_works_steers_and_the_end_is_told() {
        use super::*;
        let user = |id: u64, steer| Item::User { id, text: format!("m{id}"), attachments: vec![].into(), steer };
        let mut st = ChatState::default();
        st.design(7).threads.push(Thread { id: 9, title: "t".into(), items: vec![user(1, None)], session: None, used: None, ..Default::default() });
        st.design(7).current = Some(9);
        st.run = Some(Run { design: 7, thread: 9, started: 0.0, stage: 0, live: true });
        st.live.insert((7, 9), Default::default());
        st.send(7, "m2".into(), 1.0, None);
        let steer = |st: &mut ChatState| if let Some(Item::User { steer, .. }) = st.thread_mut((7, 9)).unwrap().items.iter().find(|i| matches!(i, Item::User { text, .. } if text == "m2")) { *steer } else { None };
        assert_eq!((steer(&mut st), st.live[&(7, 9)].queue.len()), (Some("pending"), 1));
        st.end_run((7, 9), 5.0, None);
        assert_eq!(steer(&mut st), Some("delivered"));
        assert!(matches!(&st.alerts[..], [Alert { chime: Chime::Done, .. }]));
        // One that an earlier version held back was never said.
        assert_eq!(history(&[user(1, None), user(2, Some("queued"))]), "User: m1");
        assert!(needs_user("You're not signed in to Codex.") && !needs_user("The agent stopped unexpectedly."));
    }

    #[test]
    fn a_new_session_is_told_what_was_said() {
        use super::{HISTORY, Item, history};
        let user = |t: &str| Item::User { id: 1, text: t.into(), attachments: vec![].into(), steer: None };
        let said = [user("a box"), Item::Thinking { id: 2, text: "hm".into(), seconds: 1, streaming: false, started: 0.0 }, Item::Assistant { id: 3, text: "Done.".into() }];
        assert_eq!(history(&said), "User: a box\n\nAssistant: Done.");
        assert_eq!(history(&[]), "");
        let long = history(&[user(&"é".repeat(HISTORY)), Item::Assistant { id: 3, text: "the end".into() }]);
        assert!(long.starts_with("[…]\n") && long.ends_with("the end") && long.chars().count() == HISTORY + 4);
    }

    #[test]
    fn design_tool_labels() {
        let tool = "mcp__ploceus__build";
        assert_eq!(super::tool_view(tool, &serde_json::json!({"inspire":"grip"})).2, "grip");
        assert_eq!(super::tool_view(tool, &serde_json::json!({"concepts":["a","b","c"]})).2, "3 concepts");
        assert!(super::tool_view(tool, &serde_json::json!({"style":"studio"})).2.contains("studio"));
    }

    #[test]
    fn a_step_under_way_says_what_it_is_once() {
        let run = |command: &str, writing, output: Option<&str>| {
            let detail = command.to_string();
            at_work(&Item::Tool { id: 1, name: "bash", label: "Running".into(), detail, status: Status::Running, writing, args: Some(format!("$ {command}")), output: output.map(Into::into), error: false, built: None, pictures: vec![] })
        };
        let own = |line: &str, body: Option<&str>| (line.to_string(), body.map(|b| (b.to_string(), true)));
        assert_eq!(run("python3 tu", true, None), own("Writing a command", Some("python3 tu")));
        assert_eq!(run("python3 tune.py", false, None), own("Running python3 tune.py", None));
        assert_eq!(run("python3 tune.py", false, Some("a\nb")), own("Running python3 tune.py", Some("a\nb")));
        assert_eq!(run("cd x\npython3 y", false, None), own("Running a command", Some("cd x\npython3 y")));
        let named = |writing, output: Option<&str>| at_work(&Item::Tool { id: 1, name: "bash", label: "Running".into(), detail: "Draw the outline".into(), status: Status::Running, writing, args: Some("$ cd x\npython3 y".into()), output: output.map(Into::into), error: false, built: None, pictures: vec![] });
        assert_eq!((named(true, None), named(false, None)), (own("Draw the outline", None), own("Draw the outline", None)));
        assert_eq!(named(false, Some("a\nb")), own("Draw the outline", Some("a\nb")));
    }

    #[test]
    fn a_long_script_leaves_room_for_what_it_printed() {
        use super::io_heights;
        assert_eq!(io_heights(60.0, 80.0), (60.0, 80.0), "both fit");
        assert_eq!(io_heights(900.0, 900.0), (140.0, 180.0));
        assert_eq!(io_heights(900.0, 50.0), (270.0, 50.0), "a short output leaves it the rest");
        assert_eq!(io_heights(60.0, 900.0), (60.0, 260.0));
        assert_eq!(io_heights(900.0, 0.0), (320.0, 0.0));
    }

    #[test]
    fn tool_runs_group() {
        use super::{Item, Seg, Status};
        let tool = |id, name: &'static str, detail: &str| Item::Tool { id, name, label: String::new(), detail: detail.into(), status: Status::Done, writing: false, args: None, output: None, error: false, built: None, pictures: vec![] };
        let items = vec![
            tool(1, "read_file", "a.weave"),
            tool(2, "read_file", "b.md"),
            Item::Assistant { id: 3, text: "Rename the param.".into() },
            tool(4, "edit_file", "design.weave"),
            tool(5, "build", "design.weave"),
            tool(6, "build", "design.weave"),
            Item::Assistant { id: 7, text: "Done.".into() },
            tool(8, "edit_file", "design.weave"),
        ];
        let segs = super::segments(&items);
        let shape: Vec<String> = segs
            .iter()
            .map(|s| match s {
                Seg::Item(i) => format!("item {i}"),
                Seg::Explore { tools, .. } => format!("group {tools:?}"),
                Seg::Edit(i) => format!("edit {i}"),
                Seg::Build { run, item } => format!("build {item} of {run}"),
                _ => "worked".into(),
            })
            .collect();
        assert_eq!(shape, ["group [0, 1]", "item 2", "group [3, 4, 5]", "item 6", "edit 7"]);
        // A shell command that builds has a card, if it is the newest.
        let shell = |id| {
            let mut t = tool(id, "build", "design.weave");
            if let Item::Tool { args, .. } = &mut t {
                *args = Some("$ ploceus build design.weave".into());
            }
            t
        };
        let runs = vec![shell(1), Item::Assistant { id: 2, text: "Now the lid.".into() }, tool(3, "read_file", "a.md"), shell(4), tool(5, "edit_file", "design.weave"), shell(6), tool(7, "read_file", "b.md")];
        let shape: Vec<String> = super::segments(&runs)
            .iter()
            .map(|s| match s {
                Seg::Item(i) => format!("item {i}"),
                Seg::Explore { tools, .. } => format!("group {tools:?}"),
                Seg::Edit(i) => format!("edit {i}"),
                Seg::Build { run, item } => format!("build {item} of {run}"),
                _ => "worked".into(),
            })
            .collect();
        assert_eq!(shape, ["group [0]", "item 1", "group [2, 3, 4]", "build 5 of 3", "group [6]"], "an earlier one is a call like any other");
        // A finished turn folds its work; its reply, your messages and notices stay in view.
        fn show(segs: &[Seg]) -> Vec<String> {
            segs.iter()
                .map(|s| match s {
                    Seg::Item(i) => format!("{i}"),
                    Seg::Explore { tools, .. } => format!("group {tools:?}"),
                    Seg::Edit(i) => format!("edit {i}"),
                    Seg::Build { item, .. } => format!("build {item}"),
                    Seg::Worked { inner, .. } => format!("worked ({})", show(inner).join(", ")),
                    Seg::Foot(i) => format!("foot {i}"),
                })
                .collect()
        }
        let shape = |items: &[Item]| show(&super::segments(items));
        let user = |id| Item::User { id, text: "a".into(), attachments: vec![].into(), steer: None };
        let say = |id| Item::Assistant { id, text: "b".into() };
        let think = |id| Item::Thinking { id, text: "c".into(), seconds: 1, streaming: false, started: 0.0 };
        let end = |id, stopped| Item::Turn { id, seconds: 1, time: String::new(), model: "M", cost: None, others: String::new(), stopped };
        let read = |id| tool(id, "read_file", "a.md");
        let turn = vec![user(1), think(2), say(3), read(4), read(5), say(6), end(7, false), user(8), think(9)];
        assert_eq!(shape(&turn), ["0", "worked (2, group [3, 4])", "5", "7"], "a thought no step came of is not shown");
        assert_eq!(shape(&[user(1), say(2), end(3, false)]), ["0", "1"], "no work, no line");
        assert_eq!(shape(&[user(1), read(2), user(3), think(4), say(5), user(6), end(7, false)]), ["0", "2", "worked (group [1, 3])", "4", "5"], "a message sent meanwhile");
        let oops = Item::Notice { id: 9, text: "d".into(), error: true };
        assert_eq!(shape(&[user(1), read(2), oops, end(3, false)]), ["0", "worked (group [1])", "2"], "an error");
        assert_eq!(shape(&[user(1), say(2), read(3), end(4, true)]), ["0", "1", "worked (group [2])"], "stopped after its last words");
        assert_eq!(shape(&[user(1), end(2, true)]), ["0", "worked ()"], "stopped at once");
    }
}

#[cfg(test)]
mod md_tests {
    use super::*;

    fn plain(text: &str) -> String {
        md_job(text, 14.0, 20.0, Color32::WHITE, Color32::RED, 400, 650, f32::INFINITY).job.text
    }

    #[test]
    fn parses_tables() {
        let b = md_parse("Intro\n\n| A | B |\n|---|--:|\n| 1 | `x\\|y` |\n| 2 |\n\nAfter");
        let MdBlock::Table { align, head, rows } = &b[1] else { panic!("no table") };
        assert_eq!(align, &[Align2::LEFT_TOP, Align2::RIGHT_TOP]);
        assert_eq!(head, &["A", "B"]);
        assert_eq!(rows, &[vec!["1".to_string(), "`x|y`".into()], vec!["2".into(), String::new()]]);
        assert!(matches!(&b[2], MdBlock::Para(s) if s == "After"));
    }

    #[test]
    fn parses_blocks() {
        let b = md_parse("# Title\n```rust\nlet a = 1;\n\nlet b = 2;\n```\n> quoted\n> more\n\n---\n1. one\n   - nested\n     carried on\n2. two\n- [x] done");
        assert!(matches!(&b[0], MdBlock::Heading(1, s) if s == "Title"));
        assert!(matches!(&b[1], MdBlock::Code { lang, text } if lang == "rust" && text == "let a = 1;\n\nlet b = 2;"));
        assert!(matches!(&b[2], MdBlock::Quote(s) if s == "quoted\nmore"));
        assert!(matches!(&b[3], MdBlock::Rule));
        let MdBlock::List(items) = &b[4] else { panic!("no list") };
        let got: Vec<(usize, Option<&str>, &str)> = items.iter().map(|i| (i.depth, i.number.as_deref(), i.text.as_str())).collect();
        assert_eq!(got, [(0, Some("1"), "one"), (1, None, "nested carried on"), (0, Some("2"), "two")]);
        let MdBlock::List(tasks) = &b[5] else { panic!("no task list") };
        assert_eq!(tasks[0].task, Some(true));
        assert!(matches!(&md_parse("#3 bolt")[0], MdBlock::Para(_)));
    }

    #[test]
    fn inline_markers() {
        assert_eq!(plain("**bold** and *em* and ~~gone~~"), "bold and em and gone");
        assert_eq!(plain("5 * 3 * 2 and snake_case_name"), "5 * 3 * 2 and snake_case_name");
        assert_eq!(plain("a `**raw**` b"), "a **raw** b");
        assert_eq!(plain("\\*not em\\*"), "*not em*");
        let i = md_job("see [the **guide**](https://x.io/a) or https://y.io/b.", 14.0, 20.0, Color32::WHITE, Color32::RED, 400, 650, f32::INFINITY);
        assert_eq!(i.job.text, "see the guide or https://y.io/b.");
        assert_eq!(i.links, [(4, 13, "https://x.io/a".to_string()), (17, 31, "https://y.io/b".to_string())]);
    }

    #[test]
    fn a_call_streams_in() {
        use serde_json::json;
        let mut st = super::ChatState { providers: crate::providers::Providers::new(true), ..Default::default() };
        let key = (1, 7);
        let th = super::Thread { id: 7, title: String::new(), items: vec![], session: None, used: None, ..Default::default() };
        st.designs.insert(1, super::Design { threads: vec![th], current: Some(7) });
        st.live.insert(key, Default::default());
        let shell = |command: &str| json!({"type": "tool_use", "id": "t", "name": "mcp__ploceus__shell", "input": {"command": command}});
        let part = |command: &str| {
            let mut e = shell(command);
            e["partial"] = json!(true);
            e
        };
        // Each step: is it being written, its input and its output so far.
        let mut step = |ev| {
            st.apply(key, ev, 1.0);
            let items = &st.designs[&1].threads[0].items;
            items.iter().filter_map(|i| if let super::Item::Tool { writing, args, output, .. } = i { Some((*writing, args.clone().unwrap_or_default(), output.clone())) } else { None }).collect::<Vec<_>>()
        };
        assert_eq!(step(json!({"type": "tool_use", "id": "t", "name": "mcp__ploceus__shell", "input": {}, "partial": true})), [(true, "$ ".into(), None)]);
        assert_eq!(step(part("echo a")), [(true, "$ echo a".into(), None)]);
        assert_eq!(step(shell("echo a; echo b")), [(false, "$ echo a; echo b".into(), None)]);
        assert_eq!(step(json!({"type": "tool_output", "id": "t", "text": "a"})), [(false, "$ echo a; echo b".into(), Some("a".into()))]);
        let done = (false, "$ echo a; echo b".to_string(), Some("Shell exit 0\na\nb".to_string()));
        assert_eq!(step(json!({"type": "tool_result", "id": "t", "text": "Shell exit 0\na\nb"})), [done.clone()]);
        // Late output does not replace the result, and a call given up while written goes.
        assert_eq!(step(json!({"type": "tool_output", "id": "t", "text": "a"})), [done.clone()]);
        let mut other = part("ls");
        other["id"] = json!("u");
        assert_eq!(step(other).len(), 2);
        assert_eq!(step(json!({"type": "tool_dropped", "id": "u"})), [done]);
    }

    #[test]
    fn what_the_agent_writes_is_told() {
        use serde_json::json;
        let mut st = super::ChatState { providers: crate::providers::Providers::new(true), ..Default::default() };
        st.writing_scene(1, "part a {\n", 0.0);
        assert_eq!(st.drafting(1), Some(("design.weave", "part a {\n")));
        assert_eq!(st.drafting(2), None);
        let key = *st.live.keys().next().unwrap();
        // Another tool, with the text by itself; then it is done.
        let mut write = json!({"type": "tool_use", "id": "u", "name": "Write", "input": {"file_path": "lid.weave", "content": "part b {}"}});
        st.apply(key, json!({"type": "tool_result", "id": "t", "text": "ok"}), 1.0);
        assert_eq!(st.drafting(1), None);
        st.apply(key, write.clone(), 1.0);
        assert_eq!(st.drafting(1).map(|d| d.1), Some("part b {}"));
        write["type"] = json!("tool_result");
        st.apply(key, write, 1.0);
        assert_eq!(st.drafting(1), None);
    }

    #[test]
    fn ages_are_short() {
        const DAY: i64 = 86400;
        let of = [-5, 59, 60, 3599, 3600, DAY - 1, DAY, 7 * DAY - 1, 7 * DAY, 36 * DAY, 364 * DAY, 800 * DAY].map(super::age);
        assert_eq!(of, ["now", "now", "1m", "59m", "1h", "23h", "1d", "6d", "1w", "5w", "52w", "2y"]);
    }

    #[test]
    fn asked_again_before_it_is_sent_is_asked_once() {
        let mut st = super::ChatState::default();
        st.text = "Also:".into();
        st.suggest("Take 10% away");
        st.suggest("Take 20% away");
        assert_eq!(st.text, "Also:\nTake 20% away");
        // (What was typed after it stays, and so it does.)
        st.text.push_str(" please");
        st.suggest("Take 30% away");
        assert_eq!(st.text, "Also:\nTake 20% away please\nTake 30% away");
    }

    #[test]
    fn a_deleted_chat_is_not_saved() {
        let mut st = super::ChatState::default();
        let chat = |id: u64| serde_json::json!({"id": id, "title": "t", "used": id, "items": [{"k": "assistant", "id": id + 10, "text": "hi"}]});
        st.load(1, &serde_json::json!({"threads": [chat(1), chat(2)]}), Vec::new);
        assert!(st.saves(0.0).is_empty());
        st.delete((1, 2));
        assert_eq!(st.designs[&1].current, None);
        let saved = st.saves(0.0);
        let ids: Vec<_> = saved[0].1["threads"].as_array().unwrap().iter().map(|t| t["id"].as_u64().unwrap()).collect();
        assert_eq!(ids, [1]);
    }

    /// What was said in the import window is the start of the design's chat: the files, the answer,
    /// then the user's message with what goes along; the agent is told where the design is from.
    #[test]
    fn an_import_goes_on_as_the_designs_chat() {
        let dir = tempfile::tempdir().unwrap();
        let (cad, about) = (dir.path().join("arm.step"), dir.path().join("notes.txt"));
        std::fs::write(&cad, "ISO").unwrap();
        std::fs::write(&about, "it swings").unwrap();
        let mut st = super::ChatState::default();
        st.imported(&egui::Context::default(), 3, super::Imported { title: "Import arm".into(), cad: vec![cad], files: vec![about], said: vec![super::Said::Ploceus("It has 2 parts.".into(), Some(super::found::Card { title: "No material".into(), count: 1, rows: vec![super::found::Row { name: "Arm".into(), ..Default::default() }] })), super::Said::User("It swings.".into())], text: "All steel.".into(), about: "From arm.step.".into() });
        let th = st.designs[&3].threads[0].clone();
        assert!(matches!(&th.items[..], [super::Item::User { attachments, .. }, super::Item::Assistant { text, .. }, super::Item::Found { .. }, super::Item::User { text: answer, .. }] if answer == "It swings." && attachments.len() == 1 && text == "It has 2 parts."));
        assert_eq!((st.designs[&3].current, st.handed.clone()), (Some(th.id), Some((3, "All steel.".into()))));
        assert!(st.drafts.contains_key(&(3, Some(th.id))) && !st.drafts.contains_key(&(super::IMPORT, None)));
        let again = super::load_json(&super::save_json(&[super::Thread { used: Some(1), ..th }]));
        assert_eq!(again[0].about.as_deref(), Some("From arm.step."));
        assert!(matches!(&again[0].items[2], super::Item::Found { card, .. } if card.rows[0].name == "Arm"));
    }

    /// Once its turn is over an import's questions are still there, each over its answer: only what
    /// the agent did after the last of them is folded.
    #[test]
    fn an_imports_questions_stay_when_its_turn_ends() {
        use super::{Item, Seg};
        let user = |id: u64, text: &str| Item::User { id, text: text.into(), attachments: vec![].into(), steer: None };
        let says = |id: u64, text: &str| Item::Assistant { id, text: text.into() };
        let work = |id: u64| Item::Tool { id, name: "bash", label: String::new(), detail: "ls".into(), status: super::Status::Done, writing: false, args: None, output: None, error: false, built: None, pictures: vec![] };
        let card = Item::Found { id: 4, card: super::found::Card { title: "No material".into(), count: 1, rows: vec![] } };
        let turn = |id: u64| Item::Turn { id, seconds: 9, time: String::new(), model: "", cost: None, others: String::new(), stopped: true };
        let items = [user(1, ""), says(2, "It has 2 parts."), says(3, "What is it made of?"), card, user(5, "PLA"), says(6, "Anything else?"), user(7, "No."), says(8, "I’ll look."), work(9), says(10, "Done."), turn(11), user(12, "Thanks"), work(13), says(14, "Sure."), turn(15)];
        let seen: Vec<String> = super::segments(&items).iter().map(|s| match s {
            Seg::Item(i) => super::item_id(&items[*i]).to_string(),
            Seg::Worked { inner, .. } => format!("work of {}", inner.len()),
            _ => "other".into(),
        }).collect();
        assert_eq!(seen, ["1", "2", "3", "4", "5", "6", "7", "work of 2", "10", "12", "work of 1", "14"]);
    }

    #[test]
    fn a_build_gets_its_result() {
        use super::Built;
        use serde_json::json;
        let mut st = super::ChatState { providers: crate::providers::Providers::new(true), ..Default::default() };
        let key = (1, 7);
        let th = super::Thread { id: 7, title: String::new(), items: vec![], session: None, used: Some(1), ..Default::default() };
        st.designs.insert(1, super::Design { threads: vec![th], current: Some(7) });
        st.live.insert(key, Default::default());
        let call = |id: &str, partial: bool| json!({"type": "tool_use", "id": id, "name": "mcp__ploceus__shell", "input": {"command": "ploceus build a.weave"}, "partial": partial});
        let last = |st: &super::ChatState| {
            let Some(super::Item::Tool { name, built, .. }) = st.designs[&1].threads[0].items.iter().rfind(|i| matches!(i, super::Item::Tool { .. })) else { panic!("no call") };
            (*name, *built)
        };
        st.apply(key, call("a", true), 1.0);
        assert_eq!(last(&st), ("bash", None), "still being written");
        st.apply(key, call("a", false), 1.0);
        assert_eq!(last(&st), ("build", None));
        // The counts come from the whole output, not the part that is kept.
        let long = format!("Shell exit 0\n{}end: 0 errors, 2 warnings; 1 check pass", "note\n".repeat(2000));
        st.apply(key, json!({"type": "tool_result", "id": "a", "text": long}), 2.0);
        let done = Some(Built::Counts { errors: 0, warnings: 2, failed: 0 });
        assert_eq!(last(&st), ("build", done));
        let again = super::load_json(&super::save_json(&st.designs[&1].threads));
        assert!(matches!(&again[0].items[..], [super::Item::Tool { built, .. }] if *built == done), "kept with the chat");
        // Stopping keeps a build that was running, as stopped.
        st.apply(key, call("b", false), 3.0);
        st.stop(4.0);
        assert_eq!(last(&st), ("build", Some(Built::Stopped)));
    }
}
