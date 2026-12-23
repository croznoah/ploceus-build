//! Chat side pane and composer, laid out like Claude Code's desktop app: your
//! messages as tinted blocks, replies as plain prose, and the work in between
//! as quiet lines that open on click. A run of research calls folds into one
//! summary ("Read a file, rendered a view ›"); each file change gets its own
//! line with its +/− counts and opens to a highlighted diff; commands and other
//! calls open to an IN / OUT card; thinking shows as "Thought for 9s ›". While
//! Ploceus works, a status line (a turning spark, a shimmering verb, the time)
//! closes the transcript and Esc stops it. The chat list (`ThreadBar.svelte`),
//! model picker and context popover keep the old app's design.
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

mod attachments;
mod build;
mod capture;
use attachments::{Draft, Sent, Source, Upload};
use build::Built;
use crate::agent;
use crate::alerts::Chime;
use crate::prefs::WhileWorking;
use crate::providers::Providers;
use crate::app::App;
use crate::icons::{self, icon};
use crate::theme::{Theme, alpha, hex, mix, mono, sans};
use crate::widgets::{self, cr, galley, galley_elide, galley_ls, lerp_color, put, theme};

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
    /// `steer`: a message sent while Ploceus worked ("pending" / "delivered"), or one that waits
    /// for it to finish ("queued"; always after everything else).
    User { id: u64, text: String, attachments: Arc<[Sent]>, steer: Option<&'static str> },
    Assistant { id: u64, text: String },
    Thinking { id: u64, text: String, seconds: u32, streaming: bool, started: f64 },
    /// `writing`: the agent is still writing its input (`args` is what there is so far). While it
    /// runs, `output` is the end of what it has printed. `error`: the call failed (its group's
    /// summary line shows a mark).
    /// `built`: for a shell call that builds the design, how that went.
    Tool { id: u64, name: &'static str, label: String, detail: String, status: Status, writing: bool, args: Option<String>, output: Option<String>, error: bool, built: Option<Built> },
    Checks { id: u64, items: Vec<Check> },
    /// `cost`: what the turn cost (API-equivalent), for real runs; `others`: other
    /// models it used, for the hover text.
    /// The end of a turn: its work folds into one line (`Seg::Worked`). `stopped`: Esc or the
    /// stop button ended it.
    Turn { id: u64, seconds: u32, time: String, model: &'static str, cost: Option<f64>, others: String, stopped: bool },
    /// Something the user should know: the agent being set up, or an error in plain words.
    Notice { id: u64, text: String, error: bool },
}

#[derive(Clone)]
struct Thread {
    id: u64,
    title: String,
    /// The overview's day heading and "last used" line.
    period: String,
    when: String,
    /// Sort key, newest first.
    stamp: f64,
    items: Vec<Item>,
    /// The CLI's session for this chat, "<provider>:<session>" (to resume it).
    session: Option<String>,
    /// When it was last used (unix seconds); none for the sample chats, which are not saved.
    used: Option<i64>,
}

#[derive(Default)]
struct Design {
    threads: Vec<Thread>,
    /// The chat shown; `None` is the fresh, empty "New chat".
    current: Option<u64>,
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
}

impl Picker {
    fn new(opened: f64) -> Self {
        Self { opened, tab: 0, query: String::new(), at: None, tall: 0.0 }
    }
}

pub struct ChatState {
    /// Showing the list of chats (ThreadBar overview) instead of one chat.
    pub list: bool,
    designs: HashMap<u32, Design>,
    text: String,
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
    /// The plus button's card is open.
    attach: bool,
    /// The context popover: when it opened.
    context: Option<f64>,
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
    jump: bool,
    /// A message was just sent: glide the chat to the bottom.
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
    /// Agent turns that ended, for the app to save as versions.
    pub turns_done: Vec<TurnDone>,
    pub alerts: Vec<Alert>,
    /// A turn ended in this chat: its first waiting message goes next.
    next_up: Option<(u32, u64)>,
    /// A waiting message's button was pressed: the message, and whether to send it now or drop it.
    queued_act: Option<(u64, bool)>,
    /// The chat last drawn with Ploceus at work in it, and on which pass: a turn that ends
    /// in view folds its work away, one from before is folded already.
    watched: Option<(u64, u64)>,
    /// Each design's file as last shown, for messages that go while it is not.
    paths: HashMap<u32, Option<PathBuf>>,
    /// Screenshot scenes play the fake run instead of the agent.
    fake: bool,
    /// The CLIs the agent can run on, and what they offer.
    pub providers: Providers,
    /// The user picked the model (now or before): it is not chosen for them.
    picked: bool,
    /// The picker was asked for a provider that is not signed in: the app opens Settings.
    pub open_settings: bool,
    /// Designs whose chats changed since saved, and when each was last saved.
    dirty: HashSet<u32>,
    saved_at: HashMap<u32, f64>,
}

impl Default for ChatState {
    fn default() -> Self {
        let fake = std::env::var_os("PLOCEUS_SCENE").is_some();
        let providers = Providers::new(fake);
        // (A choice from before there were providers names a model of Claude's alone.)
        let saved = crate::access::choice().filter(|_| !fake);
        let model = saved.as_ref().map(|c| &c.model).and_then(|m| if m.contains(':') { Some(m.clone()) } else { Some(format!("claude:{m}")) }).filter(|m| providers.list.iter().any(|p| m.starts_with(&format!("{}:", p.id))));
        Self {
            list: false,
            designs: HashMap::new(),
            text: String::new(),
            picked: model.is_some(),
            model: model.unwrap_or_else(|| "claude:sonnet".into()),
            providers,
            open_settings: false,
            effort: saved.as_ref().map(|c| c.effort.clone()).unwrap_or_else(|| "medium".into()),
            recent: saved.map(|c| c.recent).unwrap_or_default(),
            capture: None,
            drafts: HashMap::new(),
            had_focus: false,
            picker: None,
            attach: false,
            context: None,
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
            jump: false,
            glide_req: false,
            glide: None,
            scroll: (0.0, 0.0),
            live: HashMap::new(),
            folders: HashMap::new(),
            files: vec![],
            turns_done: vec![],
            alerts: vec![],
            next_up: None,
            queued_act: None,
            watched: None,
            paths: HashMap::new(),
            fake,
            dirty: HashSet::new(),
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

/// Whether an item is a message still waiting for its turn.
fn queued(i: &Item) -> bool {
    matches!(i, Item::User { steer: Some("queued"), .. })
}

/// Waiting messages stay last, whatever the turn before them adds.
fn queued_last(items: &mut [Item]) {
    if items.iter().any(queued) {
        items.sort_by_key(queued);
    }
}

/// What was said in a chat so far, for a session that starts new in it: another provider's, or in
/// place of one that is gone. The latest part, when it is long.
fn history(items: &[Item]) -> String {
    let said: Vec<String> = items
        .iter()
        .filter_map(|i| match i {
            i if queued(i) => None,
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
        if !self.text.is_empty() {
            self.text.push('\n');
        }
        self.text.push_str(prompt);
    }

    /// Another model or effort for new messages, kept for the next time.
    fn pick(&mut self, model: String, effort: String) {
        (self.model, self.effort, self.picked) = (model, effort, true);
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
        use crate::providers::State;
        let ready = |id: &String| self.providers.of(id).state == State::Ready && self.providers.model(id).is_some();
        if tab > 0 {
            return self.providers.list.get(tab - 1).filter(|p| p.state != State::NotInstalled && p.state != State::SignedOut && p.state != State::NotSetUp).map(|p| p.models.iter().map(|m| m.id.clone()).collect()).unwrap_or_default();
        }
        // (The one picked is there from the start, before anything was sent to it.)
        let mut l: Vec<String> = self.recent.iter().filter(|m| ready(m)).cloned().collect();
        if !l.contains(&self.model) {
            l.insert(0, self.model.clone());
        }
        l
    }

    /// Keep to a model that is there: the first signed-in CLI's, until the user picks one, and
    /// never one its CLI stopped offering.
    fn settle_model(&mut self) {
        use crate::providers::State;
        let p = self.providers.of(&self.model);
        let gone = p.state == State::Ready && self.providers.label(&self.model).is_none();
        let other = if gone {
            p.models.iter().find(|m| m.default).or(p.models.first()).map(|m| m.id.clone())
        } else if (!self.picked || p.state == State::NotSetUp) && matches!(p.state, State::NotInstalled | State::SignedOut | State::NotSetUp) {
            self.providers.first_choice().map(String::from)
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

    /// Send `text` in the shown chat; a new chat becomes a thread of its own.
    /// While Ploceus works in it, the message steers it instead. `file` is the
    /// design's `.weave` file (the agent works in its folder); without one the
    /// agent gets a new folder and its `design.weave` becomes the design's file.
    fn send(&mut self, design: u32, text: String, now: f64, file: Option<&Path>) {
        let current = self.design(design).current;
        let sent = self.take_attachments((design, current));
        self.list = false;
        self.glide_req = true;
        self.send_in(design, current, text, sent, now, file);
    }

    /// Hold `text` until the turn that runs in the shown chat ends.
    fn queue(&mut self, design: u32, text: String) {
        let id = self.id();
        let Some(current) = self.design(design).current else { return };
        if let Some(th) = self.thread_mut((design, current)) {
            th.items.push(Item::User { id, text, attachments: vec![].into(), steer: Some("queued") });
        }
        self.dirty.insert(design);
        self.glide_req = true;
    }

    /// Take a waiting message out of its chat: its words.
    fn unqueue(&mut self, key: (u32, u64), id: Option<u64>) -> Option<String> {
        let th = self.thread_mut(key)?;
        let i = th.items.iter().position(|i| queued(i) && id.is_none_or(|id| item_id(i) == id))?;
        let Item::User { text, .. } = th.items.remove(i) else { return None };
        self.dirty.insert(key.0);
        Some(text)
    }

    /// Send `text` in chat `current` of `design`, whichever is shown.
    fn send_in(&mut self, design: u32, current: Option<u64>, text: String, sent: (Arc<[Sent]>, Vec<Upload>, Vec<serde_json::Value>), now: f64, file: Option<&Path>) {
        let id = self.id();
        let tid = self.id();
        let steering = self.running_in(design, current);
        let (attachments, uploads, files) = sent;
        let fake = self.fake;
        let d = self.design(design);
        let thread = match current {
            Some(t) => t,
            None => {
                let subject = if text.is_empty() { attachments.first().map_or("New chat", |a| a.name.as_str()) } else { &text };
                let mut title: String = subject.chars().take(44).collect();
                if subject.chars().count() > 44 {
                    title = title.trim_end().to_string() + "…";
                }
                d.threads.push(Thread { id: tid, title, period: String::new(), when: String::new(), stamp: 0.0, items: vec![], session: None, used: None });
                d.current = Some(tid);
                tid
            }
        };
        let Some(th) = d.threads.iter_mut().find(|t| t.id == thread) else { return };
        th.stamp = now + 100.0;
        th.period = "Today".into();
        th.when = format!("Today at {}", if fake { clock(now) } else { clock_now() });
        let before = if steering { String::new() } else { history(&th.items) };
        th.items.push(Item::User { id, text: text.clone(), attachments, steer: steering.then_some("pending") });
        queued_last(&mut th.items);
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
            None => (self.folders.entry(design).or_insert_with(agent::new_design_folder).clone(), "design.weave".into()),
        };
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
        live.stopping = false;
        live.queue.push(serde_json::json!({
            "type": "user",
            "text": text,
            "attachments": files,
            "uuid": uuid,
            "cwd": cwd,
            "file": name,
            "model": self.model,
            "effort": effort,
            "resume": live.session_id,
            "history": before,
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

    /// Start sidecars, send what is queued, and play the agents' events into the chats.
    pub fn poll(&mut self, ctx: &egui::Context) {
        self.providers.poll(ctx);
        self.settle_model();
        if std::mem::take(&mut self.providers.changed) {
            self.restart_idle();
        }
        let now = ctx.input(|i| i.time);
        if self.run.is_none()
            && let Some(key) = self.next_up.take()
            && let Some(text) = self.unqueue(key, None)
        {
            let file = self.paths.get(&key.0).cloned().flatten();
            self.send_in(key.0, Some(key.1), text, Default::default(), now, file.as_deref());
            ctx.request_repaint();
        }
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

    fn thread_mut(&mut self, key: (u32, u64)) -> Option<&mut Thread> {
        self.designs.get_mut(&key.0).and_then(|d| d.threads.iter_mut().find(|t| t.id == key.1))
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

    /// A design's saved chats, read back when its file opens: its latest chat is shown.
    pub fn load(&mut self, design: u32, v: &serde_json::Value) {
        let threads = load_json(v);
        if threads.is_empty() {
            return;
        }
        let top = threads.iter().flat_map(|t| std::iter::once(t.id).chain(t.items.iter().map(item_id))).max().unwrap_or(0);
        self.next_id = self.next_id.max(top + 1);
        let current = threads.iter().max_by_key(|t| t.used).map(|t| t.id);
        self.designs.insert(design, Design { threads, current });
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
        let (mut model, mut cost, mut others) = ("Sonnet", None, String::new());
        if let Some(l) = self.live.get_mut(&key) {
            // The model the turn ran on, as its CLI reported it; the rest in the hover.
            let name = |m: &String| self.providers.label(m).map_or_else(|| model_name(m), String::from);
            model = l.run_models.first().map_or(l.model, |m| crate::real::intern(&name(m)));
            others = l.run_models.iter().skip(1).map(name).collect::<Vec<_>>().join(", ");
            cost = l.run_cost.take();
            l.run_models.clear();
        }
        let time = clock_now();
        if let Some(th) = self.thread_mut(key) {
            settle(&mut th.items, now);
            // What this turn was asked (its first message after the last turn) and its last words.
            let from = th.items.iter().rposition(|i| matches!(i, Item::Turn { .. })).map_or(0, |i| i + 1);
            let turn = &th.items[from..];
            let prompt = turn.iter().find_map(|i| if let Item::User { text, .. } = i { Some(text.clone()) } else { None }).unwrap_or_default();
            let reply = turn.iter().rev().find_map(|i| if let Item::Assistant { text, .. } = i { Some(text.clone()) } else { None }).unwrap_or_default();
            th.items.push(Item::Turn { id, seconds: (now - run.started).round().max(1.0) as u32, time, model, cost, others, stopped: false });
            queued_last(&mut th.items);
            if run.live {
                let said = match trouble {
                    Some(_) => th.items.iter().rev().find_map(|i| if let Item::Notice { text, error: true, .. } = i { Some(text.clone()) } else { None }).unwrap_or_default(),
                    None => reply.clone(),
                };
                // (With another message waiting it is not done yet: that one goes now.)
                let goes_on = trouble.is_none() && th.items.iter().any(queued);
                self.alerts.extend((!goes_on).then(|| Alert { design: key.0, thread: key.1, chime: trouble.unwrap_or(Chime::Done), said }));
                self.turns_done.push(TurnDone { design: key.0, thread: key.1, prompt, reply, model: model.to_string(), stopped: false });
            }
        }
    }

    /// One event from a chat's sidecar.
    fn apply(&mut self, key: (u32, u64), ev: serde_json::Value, now: f64) {
        let kind = ev["type"].as_str().unwrap_or("");
        let text = ev["text"].as_str().unwrap_or("").to_string();
        let new_id = self.id();
        let running = self.run.as_ref().is_some_and(|r| (r.design, r.thread) == key);
        let (mut start, mut end, mut file) = (false, false, None);
        let (mut trouble, mut stopped) = (None, false);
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
                "tool_use" => {
                    live.text = None;
                    close_thinking(items, &mut live.thinking, now);
                    let (mut name, mut label, mut detail, args) = tool_view(ev["name"].as_str().unwrap_or(""), &ev["input"]);
                    let writing = ev["partial"].as_bool() == Some(true);
                    // (While it is written, a command shows as one: it may yet do more than build.)
                    if name == "bash"
                        && !writing
                        && let Some((kind, file)) = build::in_command(&detail)
                    {
                        label = if kind == "render" { "Rendering" } else { "Building" }.into();
                        (name, detail) = (kind, file);
                    }
                    let call = ev["id"].as_str().unwrap_or("");
                    // (The same call again: more of its input, or the whole of it.)
                    let there = live.tools.get(call).and_then(|&id| idx(items, id));
                    let id = there.map_or(new_id, |i| item_id(&items[i]));
                    let item = Item::Tool { id, name, label, detail, status: Status::Running, writing, args, output: None, error: false, built: None };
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
                        let Item::Tool { status, output, name, error, built, .. } = &mut items[i] else { return };
                        *status = Status::Done;
                        *error = ev["is_error"].as_bool() == Some(true);
                        *built = builds.then(|| Built::read(&text, *error));
                        let mut o = text;
                        if ev["images"].as_u64().unwrap_or(0) > 0 {
                            o += "\n[the views of the design, as a picture]";
                        }
                        if !is_edit(name) || ev["is_error"].as_bool() == Some(true) {
                            *output = Some(clip_text(&o, 4000));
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
                    // (Stopped: now that it has, the next waiting message can go.)
                    stopped = aborted;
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
            self.files.push((key.0, f));
        }
        // Work that arrives with no run on (a queued message's turn) shows as one.
        if start && !running && self.run.is_none() {
            self.run = Some(Run { design: key.0, thread: key.1, started: now, stage: 0, live: true });
        }
        if end {
            self.end_run(key, now, trouble);
            // The next waiting message goes when a turn ends well. After trouble it waits for a
            // click, since it would most likely run into the same.
            if trouble.is_none() {
                self.next_up = Some(key);
            }
        } else if let Some(th) = self.thread_mut(key) {
            queued_last(&mut th.items);
        }
        if stopped {
            self.next_up = Some(key);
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
                output: Some("part body {\n  box(79, 31.8, 29) |> shell(2.0, open: top)\n  …\n}".into()),
                error: false,
                built: None,
            });
            next = 2;
        } else if stage == 2 && age > 4.2 {
            finish(&mut th.items);
            th.items.push(Item::Tool { id: ids[2], name: "render", label: "Rendering".into(), detail: "Assembled, iso view".into(), status: Status::Running, writing: false, args: None, output: None, error: false, built: None });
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
        let mut model = "Mistral 5 Flash";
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
            queued_last(&mut th.items);
            if run.live {
                self.turns_done.push(TurnDone { design: run.design, thread: run.thread, prompt, reply: String::new(), model: model.to_string(), stopped: true });
            }
        }
    }
}

// ---------------------------------------------------------------- saved chats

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
                Item::Tool { id, name, label, detail, args, output, error, built, .. } => {
                    json!({"k": "tool", "id": id, "name": name, "label": label, "detail": detail, "args": args, "output": output, "error": error, "built": built.map(Built::save)})
                }
                Item::Checks { id, items } => json!({"k": "checks", "id": id, "items": items.iter().map(|c| json!([c.name, c.value, c.target])).collect::<Vec<_>>()}),
                Item::Turn { id, seconds, time, model, cost, others, stopped } => {
                    json!({"k": "turn", "id": id, "seconds": seconds, "time": time, "model": model, "cost": cost, "others": others, "stopped": stopped})
                }
                Item::Notice { id, text, error } => json!({"k": "notice", "id": id, "text": text, "error": error}),
            })
            .collect()
    };
    let threads: Vec<serde_json::Value> = threads
        .iter()
        .filter(|t| t.used.is_some() && !t.items.is_empty())
        .map(|t| json!({"id": t.id, "title": t.title, "used": t.used, "session": t.session, "items": items(&t.items)}))
        .collect();
    json!({"version": 1, "threads": threads})
}

fn load_json(v: &serde_json::Value) -> Vec<Thread> {
    let st = |v: &serde_json::Value| crate::real::intern(v.as_str().unwrap_or(""));
    let text = |v: &serde_json::Value| v.as_str().unwrap_or("").to_string();
    let opt = |v: &serde_json::Value| v.as_str().map(String::from);
    let now = agent::unix_now();
    let today = agent::Local::at(now);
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
                },
                "checks" => Item::Checks {
                    id,
                    items: i["items"].as_array().into_iter().flatten().map(|c| Check { name: st(&c[0]), value: st(&c[1]), target: st(&c[2]) }).collect(),
                },
                "turn" => Item::Turn { id, seconds: n("seconds"), time: text(&i["time"]), model: st(&i["model"]), cost: i["cost"].as_f64(), others: text(&i["others"]), stopped: i["stopped"].as_bool().unwrap_or(false) },
                "notice" => Item::Notice { id, text: text(&i["text"]), error: i["error"].as_bool().unwrap_or(false) },
                _ => continue,
            });
        }
        settle(&mut items, 0.0);
        let used = t["used"].as_i64().unwrap_or(now);
        let (period, when) = when_used(&today, &agent::Local::at(used));
        out.push(Thread {
            id: t["id"].as_u64().unwrap_or(0),
            title: text(&t["title"]),
            period,
            when,
            stamp: (used - now) as f64,
            items,
            session: opt(&t["session"]),
            used: Some(used),
        });
    }
    out
}

/// The overview's day heading and "last used" line for a chat used at `t`.
fn when_used(today: &agent::Local, t: &agent::Local) -> (String, String) {
    const DAYS: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let ago = today.days - t.days;
    let day = match ago {
        ..=0 => "Today".to_string(),
        1 => "Yesterday".to_string(),
        2..=6 => DAYS[t.weekday as usize % 7].to_string(),
        _ => format!("{} {}", MONTHS[(t.month as usize + 11) % 12], t.day),
    };
    let period = match ago {
        ..=0 => "Today",
        1 => "Yesterday",
        2..=6 => "Previous 7 days",
        7..=29 => "Previous 30 days",
        _ => "Older",
    };
    (period.to_string(), format!("{day} at {}", t.clock()))
}

fn item_id(i: &Item) -> u64 {
    match i {
        Item::User { id, .. }
        | Item::Assistant { id, .. }
        | Item::Thinking { id, .. }
        | Item::Tool { id, .. }
        | Item::Checks { id, .. }
        | Item::Turn { id, .. }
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
        "Bash" | "mcp__ploceus__shell" => ("bash", "Running".into(), s("command"), Some(format!("$ {}", s("command")))),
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
            p.rect(r, cr(5.0), t.bg2, Stroke::new(1.0, t.line), StrokeKind::Inside);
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
fn md(ui: &Ui, p: &Painter, pos: Pos2, w: f32, text: &str, size: f32, lh_em: f32, color: Color32) -> f32 {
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

/// A fenced code block: monospace on a tinted card, the language in the
/// corner, Ploceus-style highlighting for languages that look like it.
#[allow(clippy::too_many_arguments)]
fn md_code(ui: &Ui, p: &Painter, t: &Theme, pos: Pos2, w: f32, lang: &str, text: &str, size: f32, color: Color32) -> f32 {
    let paint = color != Color32::TRANSPARENT;
    let fs = (size * 0.84).round();
    let lh = (fs * PROSE_LH).round();
    let (px, py) = ((size * 0.85).round(), (size * 0.65).round());
    let font = mono(fs, PROSE_WEIGHT);
    let highlight = paint && matches!(lang.to_ascii_lowercase().as_str(), "weave" | "ploceus" | "rust" | "rs" | "js" | "javascript" | "ts" | "typescript" | "c" | "cpp" | "c++" | "java" | "go" | "json" | "swift" | "kotlin");
    let mut job = LayoutJob::default();
    let pal = palette(t);
    for (k, line) in text.split('\n').enumerate() {
        if k > 0 {
            job.append("\n", 0.0, TextFormat { font_id: font.clone(), color, line_height: Some(lh), ..Default::default() });
        }
        if highlight {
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
    let label = (!lang.is_empty()).then(|| galley(ui, lang.to_string(), sans(size * 0.78, 560), if paint { t.muted } else { color }));
    let label_w = label.as_ref().map_or(0.0, |l| l.size().x + px * 0.6);
    job.wrap = TextWrapping { max_width: (w - 2.0 * px - label_w).max(size * 4.0), ..Default::default() };
    let g = ui.fonts_mut(|f| f.layout_job(job));
    let h = g.size().y + 2.0 * py;
    if paint {
        let card = Rect::from_min_size(pos, vec2(w, h));
        p.rect(card, cr(8.0), t.bg2, Stroke::new(1.0, t.line), StrokeKind::Inside);
        if let Some(l) = label {
            put(p, pos2(card.right() - px * 0.7, card.top() + py + lh / 2.0), Align2::RIGHT_CENTER, l);
        }
        widgets::selectable_galley(ui, p, pos2(pos.x + px, pos.y + py), g, t.text, ("md-code", text, pos.x.to_bits()));
    }
    h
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
fn md_measure(ui: &Ui, w: f32, text: &str, size: f32, lh_em: f32) -> f32 {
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
fn working_dots(ui: &Ui, p: &Painter, center: Pos2, size: f32, color: Color32, born: f64) {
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

/// `LoaderCircle class="spin"`: `spin .9s linear infinite` from `born`.
fn spinner(ui: &Ui, p: &Painter, center: Pos2, size: f32, color: Color32, born: f64) {
    let age = (now(ui.ctx()) - born) as f32;
    paint_rot(p, icons::LOADER_CIRCLE, center, size, color, (age / 0.9).fract() * TAU);
    ui.ctx().request_repaint();
}

/// A ring arc from `a0` to `a1` (radians from 12 o'clock, clockwise).
#[allow(clippy::too_many_arguments)]
fn arc(p: &Painter, c: Pos2, r: f32, width: f32, a0: f32, a1: f32, color: Color32, round: bool) {
    if a1 <= a0 {
        return;
    }
    let n = ((a1 - a0) / 0.04).ceil().max(2.0) as usize;
    let at = |a: f32, rr: f32| c + vec2(a.sin(), -a.cos()) * rr;
    let mut mesh = egui::Mesh::default();
    for i in 0..=n {
        let a = a0 + (a1 - a0) * i as f32 / n as f32;
        mesh.colored_vertex(at(a, r - width / 2.0), color);
        mesh.colored_vertex(at(a, r + width / 2.0), color);
        if i > 0 {
            let k = (i * 2) as u32;
            mesh.add_triangle(k - 2, k - 1, k);
            mesh.add_triangle(k - 1, k, k + 1);
        }
    }
    p.add(mesh);
    if round {
        p.circle_filled(at(a0, r), width / 2.0, color);
        p.circle_filled(at(a1, r), width / 2.0, color);
    }
}

/// CSS `hsl(h s l)`.
fn hsl(h: f32, s: f32, l: f32) -> Color32 {
    let a = s * l.min(1.0 - l);
    let f = |n: f32| {
        let k = (n + h / 30.0) % 12.0;
        (255.0 * (l - a * (k - 3.0).min(9.0 - k).clamp(-1.0, 1.0))).round() as u8
    };
    Color32::from_rgb(f(0.0), f(8.0), f(4.0))
}

/// `--bad-bg` composited over `base`.
fn bad_on(t: &Theme, base: Color32) -> Color32 {
    let a = t.bad_bg.a() as f32 / 255.0;
    mix(Color32::from_rgb(t.bad.r(), t.bad.g(), t.bad.b()), a, base)
}

fn corners(top: bool, bottom: bool, r: u8) -> CornerRadius {
    CornerRadius { nw: if top { r } else { 0 }, ne: if top { r } else { 0 }, sw: if bottom { r } else { 0 }, se: if bottom { r } else { 0 } }
}

// ================================================================ pane

/// The side pane's chat column.
pub fn show(app: &mut App, ui: &mut Ui, rect: Rect) {
    let Some(design) = app.active else { return };
    let now = now(ui.ctx());
    let scene = app.editor.scene.clone();
    let st = &mut app.editor.chat;
    st.advance(now);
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
                for k in ["think-11", "edit-13", "checks-19"] {
                    st.open.insert(k.into());
                }
            }
        }
        match scene.as_deref() {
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
    // The column remounts for another design, and between chat and overview.
    if st.mount != Some((design, st.list)) {
        st.mount = Some((design, st.list));
        st.mounted_at = now;
        st.seen.clear();
    }
    // `.chat-col`: show-chat / show-list, .22s --ease from 12px to the side.
    let q = played(ui.ctx(), st.mounted_at, 0.22, EASE);
    let dx = (1.0 - q) * if st.list { -12.0 } else { 12.0 };
    let col = rect.translate(vec2(dx, 0.0));
    let mut cui = ui.new_child(egui::UiBuilder::new().max_rect(col).id_salt(("chat-col", st.list)));
    cui.set_clip_rect(rect.intersect(ui.clip_rect()));
    cui.set_opacity(ui.opacity() * q.clamp(0.0, 1.0));
    // 56 tall with 12 padding, as the stage's tab bar, so the two rules line up.
    let border = 1.0;
    let bar = Rect::from_min_size(col.min, vec2(col.width(), 56.0));
    let pad = 12.0;
    if st.list {
        overview(st, &mut cui, col, bar, pad, border, design, now);
    } else {
        let current = st.design(design).current;
        st.open_chat(design, current);
        let body = Rect::from_min_max(pos2(col.left(), bar.bottom()), col.max);
        chat_body(st, &mut cui, body, design, now);
        thread_bar(st, &mut cui, bar, pad, border, design, now);
    }
}

/// The chat's header, 56 tall like the stage's tab bar beside it (the two rules
/// line up): a back arrow to the list of chats, the chat's title, and Ploceus's
/// working dots on the right while it works in another chat of this design.
#[allow(clippy::too_many_arguments)]
fn thread_bar(st: &mut ChatState, ui: &mut Ui, bar: Rect, pad: f32, border: f32, design: u32, now: f64) {
    let t = theme(ui.ctx());
    let p = ui.painter().clone();
    widgets::hline(&p, bar.left(), bar.right(), bar.bottom() - 0.5, alpha(t.line, border));
    let cy = bar.center().y;
    let d = st.design(design);
    let current = d.current;
    let title = current.and_then(|id| d.threads.iter().find(|t| t.id == id)).map(|t| t.title.clone()).unwrap_or_else(|| "New chat".into());

    let back = widgets::IconBtn::new(ic(icons::ARROW_LEFT, 16.0)).ghost().size(30.0).icon_size(16.0).show(ui, pos2(bar.left() + pad + 15.0, cy), "chat-back").on_hover_text("All chats in this design");
    if back.clicked() {
        st.list = true;
    }

    // Right: the working dots when Ploceus works in another chat.
    let mut right = bar.right() - pad - 4.0;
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
    let x = bar.left() + pad + 30.0 + 8.0;
    let born = appear(&mut st.seen, format!("title-{title}"), true, now).unwrap_or(now);
    let q = played(ui.ctx(), born, 0.3, EASE);
    let mut tp = p.clone();
    tp.multiply_opacity(q.clamp(0.0, 1.0));
    let g = galley_elide(ui, &title, sans(14.5, 620), t.text, (right - x).max(20.0));
    let r = put(&tp, pos2(x + 4.0 * (1.0 - q), cy), Align2::LEFT_CENTER, g);
    let _ = ui.interact(r, gid(("chat-title", design, current)), Sense::hover()).on_hover_text(&title);
}

/// The list of this design's chats, in the History panel's manner: a header
/// ("Chats" and New chat), then rows grouped under day labels,
/// each with its title and when it was last used. The open chat
/// is highlighted; rows rise in on mount and show a delete button on hover.
#[allow(clippy::too_many_arguments)]
fn overview(st: &mut ChatState, ui: &mut Ui, rect: Rect, bar: Rect, pad: f32, border: f32, design: u32, now: f64) {
    let t = theme(ui.ctx());
    let p = ui.painter().clone();
    widgets::hline(&p, bar.left(), bar.right(), bar.bottom() - 0.5, alpha(t.line, border));
    let cy = bar.center().y;
    let mut threads: Vec<Thread> = st.design(design).threads.iter().filter(|t| !t.items.is_empty()).cloned().collect();
    threads.sort_by(|a, b| b.stamp.total_cmp(&a.stamp));
    let current = st.design(design).current;

    // Header: the title and New chat.
    put(&p, pos2(bar.left() + pad + 6.0, cy), Align2::LEFT_CENTER, galley(ui, "Chats", sans(15.0, 650), t.text));
    let nb = widgets::Pill::new("New chat").icon(ic(icons::SQUARE_PEN, 14.0)).icon_size(14.0).height(30.0).pad(12.0).font(sans(13.0, 600));
    let nw = nb.width(ui);
    if nb.show_in(ui, Rect::from_min_size(pos2(bar.right() - pad - nw, cy - 15.0), vec2(nw, 30.0))).on_hover_text("New chat in this design").clicked() {
        st.design(design).current = None;
        st.list = false;
    }

    let list = Rect::from_min_max(pos2(rect.left(), bar.bottom()), rect.max);
    let mut lui = ui.new_child(egui::UiBuilder::new().max_rect(list).id_salt("chat-list"));
    lui.set_clip_rect(list.intersect(ui.clip_rect()));
    let running = st.run.as_ref().filter(|r| r.design == design).map(|r| r.thread);
    let mounted = st.mounted_at;
    let mut pick = None;
    let mut delete = None;
    let seen = &mut st.seen;
    egui::ScrollArea::vertical().id_salt(("chat-list-scroll", design)).auto_shrink([false, false]).show(&mut lui, |ui| {
        let top = ui.max_rect().top();
        let x0 = list.left() + 10.0;
        let w = list.width() - 20.0;
        let p = ui.painter().clone();
        let mut y = top + 6.0;
        if threads.is_empty() {
            let c = pos2(list.center().x, top + list.height() * 0.38);
            p.circle_filled(c - vec2(0.0, 34.0), 22.0, t.bg2);
            paint(&p, icons::MESSAGE_SQUARE_TEXT, c - vec2(0.0, 34.0), 20.0, t.text2);
            put(&p, c + vec2(0.0, 6.0), Align2::CENTER_CENTER, galley(ui, "No chats yet", sans(14.0, 620), t.text));
            put(&p, c + vec2(0.0, 28.0), Align2::CENTER_CENTER, galley(ui, "Send a message to start one.", sans(13.0, 450), t.text2));
            y += 1.0;
        }
        let tfont = sans(13.5, 560);
        let mfont = sans(12.0, 500);
        let tw = w - 12.0 - 40.0;
        let mut k = 0;
        let mut n_row = 0usize;
        while k < threads.len() {
            let period = threads[k].period.clone();
            let group: Vec<&Thread> = threads[k..].iter().take_while(|t| t.period == period).collect();
            k += group.len();
            // Day labels as History's: 12 / 650 muted.
            y += 12.0;
            let rise = played(ui.ctx(), mounted + 0.03 * n_row as f64, 0.35, EASE);
            let mut hp = p.clone();
            hp.multiply_opacity(rise.clamp(0.0, 1.0));
            put(&hp, pos2(x0 + 12.0, y + 9.0 + 6.0 * (1.0 - rise)), Align2::LEFT_CENTER, galley(ui, &period, sans(12.0, 650), t.muted));
            y += 18.0 + 6.0;
            for th in group {
                let g = widgets::galley_lh(ui, &th.title, tfont.clone(), t.text, tw, 19.0, 2);
                let h = 10.0 + g.size().y + 3.0 + 18.0 + 10.0;
                let row = Rect::from_min_size(pos2(x0, y), vec2(w, h));
                // Rows rise in one after another (`rise`: 8px, .35s --ease, 30ms apart).
                let rise = played(ui.ctx(), mounted + 0.03 * (n_row + 1) as f64, 0.35, EASE);
                n_row += 1;
                let mut rp = p.clone();
                rp.multiply_opacity(rise.clamp(0.0, 1.0));
                let dy = 8.0 * (1.0 - rise);
                let resp = ui.interact(row, ui.scope_id().with(("thread", th.id)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
                let over = ui.rect_contains_pointer(row);
                let chosen = current == Some(th.id);
                let target = if chosen { t.bg2 } else if over { t.bg1 } else { alpha(t.bg1, 0.0) };
                let bg = tc(ui, resp.id.with("bg"), target, 0.2, EASE);
                let rr = row.translate(vec2(0.0, dy));
                if bg.a() > 0 {
                    rp.rect_filled(rr, cr(14.0), bg);
                }
                let tx = rr.left() + 12.0;
                let gh = g.size().y;
                put(&rp, pos2(tx, rr.top() + 10.0), Align2::LEFT_TOP, g);
                let my = rr.top() + 10.0 + gh + 3.0 + 9.0;
                let msgs = th.items.iter().filter(|i| matches!(i, Item::User { .. })).count();
                let meta = format!("{} · {} message{}", th.when, msgs, if msgs == 1 { "" } else { "s" });
                put(&rp, pos2(tx, my), Align2::LEFT_CENTER, galley(ui, &meta, mfont.clone(), t.muted));

                // Right centre: Ploceus's working dots while it works in this chat;
                // otherwise delete, on hover.
                let busy = running == Some(th.id);
                let db = Rect::from_center_size(pos2(rr.right() - 8.0 - 14.0, rr.center().y), vec2(28.0, 28.0));
                if let Some(born) = appear(seen, format!("dots-{}", th.id), busy, now) {
                    working_dots(ui, &rp, db.center(), 12.0, t.text, born);
                    let _ = ui.interact(db, ui.scope_id().with(("working", th.id)), Sense::hover()).on_hover_text("Ploceus is working in this chat");
                }
                let dop = if busy { 0.0 } else { tb(ui, resp.id.with("del-op"), over, 0.15, CSS_EASE) };
                let dresp = ui.interact(db, ui.scope_id().with(("del", th.id)), if busy || !over { Sense::hover() } else { Sense::click() });
                let dh = over && !busy && dresp.hovered();
                if dh {
                    ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                } else if over && busy && dresp.hovered() {
                    ui.ctx().set_cursor_icon(CursorIcon::Default);
                }
                let dbg = tc(ui, dresp.id.with("bg"), if dh { bad_on(&t, t.bg) } else { alpha(t.bg, 0.0) }, 0.15, CSS_EASE);
                let dfg = tc(ui, dresp.id.with("fg"), if busy { t.muted } else if dh { t.bad } else { t.text2 }, 0.15, CSS_EASE);
                if dop > 0.0 {
                    rp.circle_filled(db.center(), 14.0, alpha(dbg, dop));
                    paint(&rp, icons::TRASH2, db.center(), 15.0, alpha(dfg, dop));
                }
                let mut on_delete = false;
                if over && !busy {
                    let dresp = dresp.on_hover_text(if busy { "Stop Ploceus before deleting this chat" } else { "Delete" });
                    on_delete = dresp.hovered();
                    if dresp.clicked() && !busy {
                        delete = Some(th.id);
                    }
                }
                if resp.clicked() && !on_delete {
                    pick = Some(th.id);
                }
                y += h + 2.0;
            }
        }
        y += 14.0;
        ui.allocate_rect(Rect::from_min_max(pos2(list.left(), top), pos2(list.right(), y)), Sense::hover());
    });
    let d = st.design(design);
    if let Some(id) = delete {
        d.threads.retain(|t| t.id != id);
        if d.current == Some(id) {
            d.current = None;
        }
    }
    if let Some(id) = pick {
        d.current = Some(id);
        st.list = false;
    }
}

struct Ctx {
    t: Theme,
    pal: Palette,
    now: f64,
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
}

fn is_edit(name: &str) -> bool {
    matches!(name, "write_file" | "edit_file")
}

/// A run of calls and thinking as one line.
fn fold(items: &[Item], run: Vec<usize>, out: &mut Vec<Seg>) {
    let tools: Vec<usize> = run.iter().copied().filter(|&i| matches!(items[i], Item::Tool { .. })).collect();
    match tools.len() {
        0 => out.extend(run.into_iter().map(Seg::Item)),
        // One call keeps its own line (a file change, its diff); thinking around it shows as itself.
        1 => {
            for i in run {
                out.push(if i == tools[0] {
                    if matches!(&items[i], Item::Tool { name, .. } if is_edit(name)) { Seg::Edit(i) } else { Seg::Explore { id: item_id(&items[i]), tools: vec![i] } }
                } else {
                    Seg::Item(i)
                });
            }
        }
        _ => out.push(Seg::Explore { id: item_id(&items[tools[0]]), tools: run }),
    }
}

/// The transcript: each finished turn with its work folded, then the turn under way as it is.
fn segments(items: &[Item]) -> Vec<Seg> {
    let mut out = vec![];
    let mut from = 0;
    for (at, it) in items.iter().enumerate() {
        if let Item::Turn { stopped, .. } = it {
            turn_segments(items, from, at, *stopped, &mut out);
            from = at + 1;
        }
    }
    out.extend(rows(items, from..items.len()));
    out
}

/// A finished turn, `items[from..turn]`: what was asked, its work as one line, and its reply.
/// The reply is the last thing said, wherever the turn ended; your messages and notices stay
/// in view too.
fn turn_segments(items: &[Item], from: usize, turn: usize, stopped: bool, out: &mut Vec<Seg>) {
    let said = |i: usize| matches!(&items[i], Item::Assistant { text, .. } if !text.trim().is_empty());
    let last = (from..turn).rev().find(|&i| said(i));
    let first = last.map(|l| (from..l).rev().take_while(|&i| matches!(items[i], Item::Assistant { .. })).last().unwrap_or(l));
    let reply = |i: usize| first.zip(last).is_some_and(|(a, b)| (a..=b).contains(&i));
    let user = |i: usize| matches!(items[i], Item::User { .. });
    let (work, shown): (Vec<usize>, Vec<usize>) = (from..turn).partition(|&i| match &items[i] {
        Item::Assistant { .. } => said(i) && !reply(i),
        Item::User { .. } | Item::Notice { .. } => false,
        _ => true,
    });
    if work.is_empty() && !stopped {
        out.extend(rows(items, shown));
        return;
    }
    // The line goes where the work began, after any message sent while it went on.
    let began = work.first().copied().unwrap_or_else(|| (from..turn).find(|&i| !user(i)).unwrap_or(turn));
    let ended = work.last().copied().unwrap_or(began);
    let (before, after): (Vec<usize>, Vec<usize>) = shown.into_iter().partition(|&i| i < began || (user(i) && i < ended));
    out.extend(rows(items, before));
    out.push(Seg::Worked { turn, inner: rows(items, work) });
    out.extend(rows(items, after));
}

/// The items at `at`, runs of tool calls folded.
fn rows(items: &[Item], at: impl IntoIterator<Item = usize>) -> Vec<Seg> {
    let mut out: Vec<Seg> = vec![];
    // A run of tool calls and the thinking between them (no prose) folds into one line.
    let mut run: Vec<usize> = vec![];
    let flush = |run: &mut Vec<usize>, out: &mut Vec<Seg>| {
        // Thinking still streaming at the end stays in view, after the line.
        let mut tail = vec![];
        while let Some(&last) = run.last()
            && matches!(items[last], Item::Thinking { streaming: true, .. })
        {
            tail.insert(0, run.pop().unwrap());
        }
        let first = run.iter().find(|&&i| matches!(items[i], Item::Tool { .. })).map(|&i| item_id(&items[i]));
        let after = match (run.iter().rposition(|&i| build::is_build(&items[i])), first) {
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
        out.extend(tail.into_iter().map(Seg::Item));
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
        Seg::Item(i) => matches!(items[*i], Item::Thinking { .. } | Item::Checks { .. }),
        _ => true,
    }
}

fn seg_gap(items: &[Item], prev: &Seg, cur: &Seg) -> f32 {
    match (prev, cur) {
        (Seg::Item(i), _) if matches!(items[*i], Item::User { .. }) => 16.0,
        (_, Seg::Item(i)) if matches!(items[*i], Item::User { .. }) => 24.0,
        (a, b) if tooly(items, a) && tooly(items, b) => if matches!(a, Seg::Build { .. }) || matches!(b, Seg::Build { .. }) { 6.0 } else { 2.0 },
        _ => 12.0,
    }
}

fn chat_body(st: &mut ChatState, ui: &mut Ui, body: Rect, design: u32, now: f64) {
    let t = theme(ui.ctx());
    let d = st.design(design);
    let current = d.current;
    let items: Vec<Item> = current.and_then(|id| d.threads.iter().find(|t| t.id == id)).map(|t| t.items.clone()).unwrap_or_default();
    let recent = d.threads.iter().filter(|t| !t.items.is_empty() && Some(t.id) != current).count();
    let running = st.running_in(design, current);

    let empty = items.is_empty() && !running;
    if let Some(born) = appear(&mut st.seen, "empty".into(), empty, now) {
        appear(&mut st.seen, "status".into(), false, now);
        appear(&mut st.seen, "jump".into(), false, now);
        empty_state(st, ui, body, recent, born);
        return;
    }

    let segs = segments(&items);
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
    let status_born = appear(&mut st.seen, "status".into(), running, now);
    let started = st.run.as_ref().map(|r| r.started).unwrap_or(now);

    let mut sui = ui.new_child(egui::UiBuilder::new().max_rect(body).id_salt(("chat-scroll-ui", design, current)));
    sui.set_clip_rect(body.intersect(ui.clip_rect()));
    let mut area = egui::ScrollArea::vertical().id_salt(("chat-scroll", design, current)).auto_shrink([false, false]).stick_to_bottom(!st.scene_top);
    if st.scene_top {
        area = area.vertical_scroll_offset(0.0);
        st.scene_top = false;
    }
    if std::mem::take(&mut st.jump) {
        area = area.vertical_scroll_offset(1.0e7);
        st.glide = None;
    }
    // After sending: ease from where the chat was to the bottom (which may still be
    // growing as the reply comes in), 450ms.
    if std::mem::take(&mut st.glide_req) {
        st.glide = Some((now, st.scroll.0));
    }
    if let Some((at, from)) = st.glide {
        let k = ((now - at) / 0.45).clamp(0.0, 1.0) as f32;
        if k >= 1.0 {
            area = area.vertical_scroll_offset(1.0e7);
            st.glide = None;
        } else {
            area = area.vertical_scroll_offset(from + (st.scroll.1 - from).max(0.0) * EASE.at(k));
            ui.ctx().request_repaint();
        }
    }
    let ctx = Ctx { t, pal: palette(&t), now };
    let out = area.show(&mut sui, |ui| {
        let top = ui.max_rect().top();
        // A centred column, 20px in from the card, at most 760 wide.
        let cw = (body.width() - 40.0).min(760.0);
        let x0 = body.center().x - cw / 2.0;
        let mut y = top + 18.0;
        for (n, s) in segs.iter().enumerate() {
            if n > 0 {
                y += seg_gap(&items, &segs[n - 1], s);
            }
            let pos = pos2(x0, y);
            y += seg_row(st, ui, &ctx, &items, s, pos, cw);
        }
        if let Some(born) = status_born {
            y += if segs.is_empty() { 0.0 } else { 14.0 };
            y += status_row(ui, &ctx, born, started, pos2(x0, y), cw);
        }
        y += 16.0;
        ui.allocate_rect(Rect::from_min_max(pos2(body.left(), top), pos2(body.right(), y)), Sense::hover());
    });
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
        transform_since(ui, m, c, sc, vec2(0.0, dy));
        if resp.clicked() {
            st.jump = true;
        }
    }
}

/// `.empty`: "What are we building?", centred in the column; rise .5s --ease.
fn empty_state(st: &mut ChatState, ui: &mut Ui, body: Rect, recent: usize, born: f64) {
    let t = theme(ui.ctx());
    let mut p = ui.painter().clone();
    let vh5 = ui.ctx().content_rect().height() * 0.05;
    let area = Rect::from_min_max(pos2(body.left() + 18.0, body.top() + 18.0 + 20.0), pos2(body.right() - 18.0, body.bottom() - 12.0 - vh5));
    let q = played(ui.ctx(), born, 0.5, EASE);
    p.multiply_opacity(q.clamp(0.0, 1.0));
    let pw = 310.0f32.min(area.width());
    let para = lh(ui, "Describe a part, or share a link to one.", sans(14.5, 400), t.text2, pw, 21.75);
    let ph = para.size().y;
    // The mono bird above the heading.
    const MARK: f32 = 64.0;
    const MARK_GAP: f32 = 30.0;
    let total = MARK + MARK_GAP + 30.0 + 6.0 + ph + if recent > 0 { 18.0 + 34.0 } else { 0.0 };
    let cx = area.center().x;
    let rise = (1.0 - q) * 8.0;
    let mut y = (area.center().y - total / 2.0).max(area.top());
    icons::mono_mark(&p, Rect::from_min_size(pos2(cx - MARK / 2.0, y + rise), vec2(MARK, MARK)), t.text);
    y += MARK + MARK_GAP;
    put(&p, pos2(cx, y + 15.0 + rise), Align2::CENTER_CENTER, galley_ls(ui, "What are we building?", sans(20.0, 560), t.text, -0.3 / 20.0));
    y += 30.0 + 6.0;
    put(&p, pos2(cx, y + rise), Align2::CENTER_TOP, para);
    y += ph;
    if recent > 0 {
        y += 18.0;
        let font = sans(13.0, 560);
        let w = 14.0 + 15.0 + 7.0 + widgets::text_width(ui, "Recent chats", font.clone()) + 14.0;
        let r = Rect::from_min_size(pos2(cx - w / 2.0, y), vec2(w, 34.0));
        let resp = widgets::click_area(ui, r, "recent-chats");
        let h = tb(ui, resp.id.with("hover"), resp.hovered(), 0.15, CSS_EASE);
        let r = r.translate(vec2(0.0, rise));
        p.rect(r, cr(17.0), alpha(t.bg1, h), Stroke::new(1.0, t.line2), StrokeKind::Inside);
        let fg = lerp_color(t.text2, t.text, h);
        paint(&p, icons::HISTORY, pos2(r.left() + 14.0 + 7.5, r.center().y), 15.0, fg);
        put(&p, pos2(r.left() + 14.0 + 15.0 + 7.0, r.center().y), Align2::LEFT_CENTER, galley(ui, "Recent chats", font, fg));
        if resp.clicked() {
            st.list = true;
        }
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
/// Commands and counts in such a row: the fixed-width face runs large, so this reads as `PROSE`.
const LINE_MONO: f32 = PROSE - 1.0;

fn seg_row(st: &mut ChatState, ui: &mut Ui, ctx: &Ctx, items: &[Item], s: &Seg, pos: Pos2, w: f32) -> f32 {
    match s {
        Seg::Item(i) => item_row(st, ui, ctx, items, *i, pos, w),
        Seg::Explore { id, tools } => explore_row(st, ui, ctx, items, *id, tools, pos, w),
        Seg::Edit(i) => edit_row(st, ui, ctx, &items[*i], pos, w),
        Seg::Build { run, item } => build::row(st, ui, ctx, &items[*item], *run, pos, w),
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
        Item::Thinking { .. } => thinking(st, ui, ctx, &items[i], pos, w),
        Item::Tool { .. } | Item::Turn { .. } => 0.0,
        Item::Notice { id, text, error } => {
            // An icon in the margin and the words beside it: red for an error.
            let born = appear(&mut st.seen, format!("n-{id}"), true, ctx.now).unwrap_or(ctx.now);
            let (rui, pos, _) = row_ui(ui, pos, w, born, 0.4, 6.0, ("notice", id));
            let p = rui.painter().clone();
            let (ic, col) = if *error { (icons::CIRCLE_ALERT, t.bad) } else { (icons::INFO, t.text2) };
            paint(&p, ic, pos2(pos.x + 8.0, pos.y + 11.0), 15.0, col);
            md(&rui, &p, pos2(pos.x + 24.0, pos.y), w - 24.0, text, 13.5, PROSE_LH, t.text2)
        }
    }
}

/// Your message, on the right on the fill and shadow of the open design's tab: a pill
/// on one line, and the same corners on more. A steering message (sent while Ploceus
/// worked) has a dashed outline, with its state above it.
#[allow(clippy::too_many_arguments)]
fn user_row(st: &mut ChatState, ui: &mut Ui, ctx: &Ctx, id: u64, text: &str, attachments: &[Sent], steer: Option<&'static str>, pos: Pos2, w: f32) -> f32 {
    let t = &ctx.t;
    let born = appear(&mut st.seen, format!("u-{id}"), true, ctx.now).unwrap_or(ctx.now);
    let (rui, pos, q) = row_ui(ui, pos, w, born, 0.45, 0.0, ("user", id));
    let m = mark(&rui);
    let p = rui.painter().clone();
    let max = (w * 0.82).max(120.0);
    let line = (PROSE * PROSE_LH).round();
    let g = lh(&rui, text, sans(PROSE, PROSE_WEIGHT), t.text, max - 32.0, line);
    let size = vec2(g.size().x + 32.0, g.size().y + 22.0);
    let mut y = pos.y;
    if let Some(s) = steer {
        let note = match s {
            "pending" => "Steering · read at Ploceus’s next step",
            "delivered" => "Steered",
            "queued" if st.run.is_some() => "Queued · goes when Ploceus finishes",
            "queued" => "Queued",
            _ => "Not read yet · goes with your next message",
        };
        // Pending pulses (opacity 1 → .4 → 1 every 1.6s).
        let op = if s == "pending" {
            rui.ctx().request_repaint();
            let ph = ((ctx.now - born) as f32 / 1.6).fract() * 2.0;
            1.0 - 0.6 * if ph < 1.0 { EASE.at(ph) } else { 1.0 - EASE.at(ph - 1.0) }
        } else {
            1.0
        };
        let col = alpha(t.text2, op);
        let ng = galley(&rui, note, sans(11.5, 560), col);
        let tw = ng.size().x;
        put(&p, pos2(pos.x + w, y + 8.0), Align2::RIGHT_CENTER, ng);
        paint(&p, if s == "queued" { icons::CLOCK3 } else { icons::CORNER_DOWN_RIGHT }, pos2(pos.x + w - tw - 12.0, y + 8.0), 12.0, col);
        y += 22.0;
    }
    if !attachments.is_empty() {
        y = attachments::sent_rows(&rui, attachments, id, pos.x + w, y, w);
        if text.is_empty() {
            transform_since(&rui, m, pos + vec2(w, 0.), 0.96 + 0.04 * q, vec2(0.0, 8.0 * (1.0 - q)));
            return y - pos.y;
        }
        y += 8.;
    }
    let r = Rect::from_min_size(pos2(pos.x + w - size.x, y), size);
    let round = (line + 22.0) / 2.0;
    widgets::shadows(&p, r, cr(round), &t.shadow_sm());
    p.rect_filled(r, cr(round), t.bg);
    if steer.is_some() {
        dashed(&p, r, round, t.line2);
    } else {
        p.rect_stroke(r, cr(round), Stroke::new(1.0, t.line), StrokeKind::Inside);
    }
    widgets::selectable_galley(&rui, &p, r.min + vec2(16.0, 11.0), g, t.text, ("user", id));
    let mut end = y + size.y;
    if steer == Some("queued") {
        // What can still be done with it, under it.
        let cy = end + 6.0 + 9.0;
        let mut x = pos.x + w;
        for (label, now) in [("Remove", false), ("Send now", true)] {
            let g = galley(&rui, label, sans(12.0, 560), t.text2);
            let hit = Rect::from_min_max(pos2(x - g.size().x - 12.0, cy - 11.0), pos2(x, cy + 11.0));
            let resp = rui.interact(hit, gid(("queued", id, label)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
            let hv = tb(&rui, resp.id.with("hover"), resp.hovered(), 0.15, EASE);
            p.rect_filled(hit, cr(11.0), alpha(t.bg2, hv));
            put(&p, hit.center(), Align2::CENTER_CENTER, galley(&rui, label, sans(12.0, 560), lerp_color(t.text2, t.text, hv)));
            if resp.clicked() {
                st.queued_act = Some((id, now));
            }
            x = hit.left() - 2.0;
        }
        end = cy + 11.0;
    }
    // Grows in from its top right corner as it lands.
    transform_since(&rui, m, r.right_top(), 0.96 + 0.04 * q, vec2(0.0, 8.0 * (1.0 - q)));
    end - pos.y
}

/// A 1.5px dashed rounded border.
fn dashed(p: &Painter, rect: Rect, radius: f32, color: Color32) {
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
    p.extend(egui::Shape::dashed_line(&pts, Stroke::new(1.5, color), 4.5, 3.0));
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

/// Text that a bright band sweeps across every 1.8s, as running steps shimmer.
fn shimmer(ui: &Ui, text: &str, font: FontId, base: Color32, hi: Color32, age: f32, max_w: f32) -> Arc<Galley> {
    let lw = widgets::text_width(ui, text, font.clone()).max(1.0);
    let band = lw * (-0.3 + 1.9 * (age / 1.8).fract());
    let mut job = LayoutJob::default();
    let mut acc = 0.0;
    for ch in text.chars() {
        let s = ch.to_string();
        let cw = widgets::text_width(ui, &s, font.clone());
        let d = ((acc + cw / 2.0 - band) / (0.28 * lw).max(30.0)).abs();
        acc += cw;
        job.append(&s, 0.0, TextFormat { font_id: font.clone(), color: lerp_color(base, hi, (1.0 - d).clamp(0.0, 1.0)), ..Default::default() });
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

fn thinking(st: &mut ChatState, ui: &mut Ui, ctx: &Ctx, item: &Item, pos: Pos2, w: f32) -> f32 {
    let Item::Thinking { id, text, seconds, streaming, started } = item else { return 0.0 };
    let t = &ctx.t;
    let born = appear(&mut st.seen, format!("t-{id}-{}", if *streaming { "live" } else { "done" }), true, ctx.now).unwrap_or(ctx.now);
    let (mut rui, pos, _) = row_ui(ui, pos, w, born, 0.3, 4.0, ("thinking", id, *streaming));
    let ui = &mut rui;
    let p = ui.painter().clone();
    let cy = pos.y + LINE / 2.0;
    if *streaming {
        // "Thinking" with the newest lines of the trace fading up under it.
        let age = (ctx.now - *started).max(0.0) as f32;
        let g = shimmer(ui, "Thinking", sans(PROSE, 500), t.muted, t.text, age, w);
        let lr = put(&p, pos2(pos.x, cy), Align2::LEFT_CENTER, g);
        if age >= 2.0 {
            put(&p, pos2(lr.right() + 6.0, cy), Align2::LEFT_CENTER, galley(ui, duration(age.round() as u32), sans(PROSE, 450), t.muted));
        }
        let plain = plain_of(text);
        if plain.is_empty() {
            return LINE;
        }
        return LINE + newest_lines(ui, t, &plain, sans(PROSE, PROSE_WEIGHT), (PROSE * PROSE_LH).round(), 3, pos2(pos.x, pos.y + LINE), w);
    }
    if text.trim().is_empty() {
        return 0.0;
    }
    // "Thought for 9s ›": opens to the whole trace.
    let key = format!("think-{id}");
    let open = st.open.contains(&key);
    let label = if *seconds > 0 { format!("Thought for {}", duration(*seconds)) } else { "Thought".into() };
    let font = sans(PROSE, 500);
    let lw = widgets::text_width(ui, &label, font.clone());
    let hit = Rect::from_min_size(pos2(pos.x - 6.0, pos.y), vec2(lw + 6.0 + 22.0 + 6.0, LINE));
    let ls = line_state(ui, hit, ("think", id), open, true);
    let fg = lerp_color(t.text2, t.text, ls.hover.max(ls.turn * 0.6));
    let lr = put(&p, pos2(pos.x, cy), Align2::LEFT_CENTER, galley(ui, &label, font, fg));
    chevron(&p, lr.right() + 3.0, cy, ls.turn, alpha(fg, 0.8));
    if ls.resp.clicked() {
        toggle(&mut st.open, &key);
    }
    let k = tb(ui, gid(("think-k", id)), open, 0.26, CUBIC_OUT);
    let mut h = LINE;
    if k > 0.0 {
        let fw = w - 14.0;
        let mh = md_measure(ui, fw, text, PROSE, PROSE_LH);
        let full = 4.0 + mh + 8.0;
        let (shown, clip) = body_clip(ui, pos.y + LINE, full, k);
        let mut bp = p.with_clip_rect(clip);
        bp.multiply_opacity(slide_opacity(k));
        let top = pos.y + LINE + 4.0 - 4.0 * (1.0 - k);
        bp.rect_filled(Rect::from_min_size(pos2(pos.x + 2.0, top), vec2(1.5, mh)), 1.0, t.line2);
        md(ui, &bp, pos2(pos.x + 14.0, top), fw, text, PROSE, PROSE_LH, t.text2);
        h += shown;
    }
    h
}

/// The last `n` lines of a text that is still growing, under a row. Returns their height.
fn newest_lines(ui: &Ui, t: &Theme, text: &str, font: FontId, line: f32, n: usize, pos: Pos2, w: f32) -> f32 {
    let cw = w - 14.0;
    // (A few more than fit, for the fade; not all of a long text, which is laid out anew as it grows.)
    let from = text.trim_end().rmatch_indices('\n').nth(n + 2).map_or(0, |(i, _)| i + 1);
    let g = lh(ui, text[from..].trim_end(), font, t.text2, cw, line);
    let full = g.size().y;
    let win = full.min(line * n as f32);
    let top = pos.y + 2.0;
    let p = ui.painter();
    p.rect_filled(Rect::from_min_size(pos2(pos.x + 2.0, top), vec2(1.5, win)), 1.0, t.line2);
    let area = Rect::from_min_size(pos2(pos.x + 14.0, top), vec2(cw, win));
    let cp = p.with_clip_rect(area.intersect(ui.clip_rect()));
    cp.galley(pos2(pos.x + 14.0, top + win - full), g, t.text2);
    // Older lines fade into the panel as new ones push them up.
    if full > win {
        fade(&cp, Rect::from_min_size(area.min, vec2(cw, win * 0.7)), t.bg, true);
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

// ---------------------------------------------------------------- the status line

/// Words for the working line, one at a time.
const VERBS: [&str; 10] = ["Sketching", "Measuring", "Modelling", "Drafting", "Filleting", "Extruding", "Tinkering", "Calibrating", "Chamfering", "Pondering"];

/// While Ploceus works: a turning spark, a verb that shimmers and changes every
/// few seconds, the time so far and how to stop.
fn status_row(ui: &mut Ui, ctx: &Ctx, born: f64, started: f64, pos: Pos2, w: f32) -> f32 {
    let t = &ctx.t;
    let (rui, pos, _) = row_ui(ui, pos, w, born, 0.35, 6.0, "status-row");
    let p = rui.painter().clone();
    let age = (ctx.now - started).max(0.0) as f32;
    let cy = pos.y + LINE / 2.0;
    // The spark turns and breathes.
    let breathe = 0.5 - 0.5 * (age * TAU / 1.6).cos();
    let spark = pos2(pos.x + 7.0, cy);
    let m = mark(&rui);
    paint_rot(&p, icons::SPARKLE, spark, 15.0, lerp_color(t.text2, t.text, breathe), age * 1.4);
    transform_since(&rui, m, spark, 0.85 + 0.2 * breathe, egui::Vec2::ZERO);
    // A new verb every 4s: the old one lifts away as the next rises in.
    let seed = ((started * 7.0) as usize) % VERBS.len();
    let step = (age / 4.0) as usize;
    let into = age - step as f32 * 4.0;
    let x = pos.x + 22.0;
    let font = sans(PROSE, 520);
    let swap = if step > 0 { EASE.at(into / 0.35) } else { 1.0 };
    let clip = Rect::from_min_max(pos2(x - 2.0, pos.y), pos2(pos.x + w, pos.y + LINE)).intersect(rui.clip_rect());
    let vp = p.with_clip_rect(clip);
    if swap < 1.0 {
        let mut op = vp.clone();
        op.multiply_opacity(1.0 - swap);
        let old = format!("{}…", VERBS[(seed + step - 1) % VERBS.len()]);
        put(&op, pos2(x, cy - 10.0 * swap), Align2::LEFT_CENTER, galley(&rui, old, font.clone(), t.text2));
    }
    let verb = format!("{}…", VERBS[(seed + step) % VERBS.len()]);
    let g = shimmer(&rui, &verb, font, t.text2, t.text, age, w - 140.0);
    let mut np = vp.clone();
    np.multiply_opacity(swap);
    let vr = put(&np, pos2(x, cy + 10.0 * (1.0 - swap)), Align2::LEFT_CENTER, g);
    let meta = format!("{} · esc to stop", duration(age as u32));
    put(&p, pos2(vr.right().max(x + 60.0) + 8.0, cy), Align2::LEFT_CENTER, galley(&rui, meta, sans(PROSE, 450), t.muted));
    rui.ctx().request_repaint();
    LINE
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
        "skill" => icons::BOOK_OPEN,
        "build" => icons::BOX,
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
        "skill" => "Read skill",
        "build" => "Built",
        "glob" => "Listed",
        _ => "Used",
    }
}

/// How a run of calls of one kind reads in a summary: "read 2 files".
fn phrase(name: &str, n: usize) -> String {
    let (one, many) = match name {
        "web_search" => ("searched the web", "ran {} searches"),
        "browser_open" | "browser_read" | "browser_action" => ("browsed a page", "browsed {} pages"),
        "download" => ("downloaded a file", "downloaded {} files"),
        "view_image" => ("inspected an image", "inspected {} images"),
        "bash" => ("ran a command", "ran {} commands"),
        "read_file" => ("read a file", "read {} files"),
        "render" => ("rendered a view", "rendered {} views"),
        "compare" => ("made a comparison", "made {} comparisons"),
        "rectify" => ("took a measurement", "took {} measurements"),
        "skill" => ("read a skill", "read {} skills"),
        "build" => ("built the design", "built it {} times"),
        "glob" => ("listed files", "listed files {} times"),
        _ => ("used a tool", "used {} tools"),
    };
    if n == 1 { one.to_string() } else { many.replace("{}", &n.to_string()) }
}

fn group_of(name: &str) -> &str {
    match name {
        "browser_open" | "browser_read" | "browser_action" => "browser",
        n => n,
    }
}

/// "Read 2 files, edited design.weave, built it 3 times": each kind once, in
/// the order first used. File changes name the file when there is one.
fn summary(items: &[Item], tools: &[usize]) -> String {
    let mut kinds: Vec<(&str, &str, usize, Vec<&str>)> = vec![];
    for &i in tools {
        if let Item::Tool { name, detail, .. } = &items[i] {
            match kinds.iter_mut().find(|k| k.0 == group_of(name)) {
                Some(k) => {
                    k.2 += 1;
                    if !k.3.contains(&detail.as_str()) {
                        k.3.push(detail);
                    }
                }
                None => kinds.push((group_of(name), name, 1, vec![detail.as_str()])),
            }
        }
    }
    let s = kinds
        .iter()
        .map(|(_, name, n, files)| match (*name, files.as_slice()) {
            ("edit_file", [f]) if !f.is_empty() => format!("edited {f}"),
            ("write_file", [f]) if !f.is_empty() => format!("wrote {f}"),
            ("edit_file", fs) => format!("edited {} files", fs.len()),
            ("write_file", fs) => format!("wrote {} files", fs.len()),
            _ => phrase(name, *n),
        })
        .collect::<Vec<_>>()
        .join(", ");
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

/// A run of calls with no prose between them. One call shows as itself
/// ("Rendered Front view"); several fold into a summary line ("Read 2 files,
/// edited design.weave") that opens to the list, each call still openable. While
/// one runs, the line shows it, shimmering, and a command shows itself as it is written, then what
/// it prints. A failed call marks the line.
#[allow(clippy::too_many_arguments)]
fn explore_row(st: &mut ChatState, ui: &mut Ui, ctx: &Ctx, items: &[Item], id: u64, tools: &[usize], pos: Pos2, w: f32) -> f32 {
    let t = &ctx.t;
    let born = appear(&mut st.seen, format!("x-{id}"), true, ctx.now).unwrap_or(ctx.now);
    let (mut rui, pos, _) = row_ui(ui, pos, w, born, 0.3, 4.0, ("explore", id));
    let ui = &mut rui;
    let p = ui.painter().clone();
    let cy = pos.y + LINE / 2.0;
    if let Some(Item::Tool { id: rid, name, label, detail, writing, args, output, .. }) = tools.iter().map(|&i| &items[i]).find(|i| matches!(i, Item::Tool { status: Status::Running, .. })) {
        let sb = appear(&mut st.seen, format!("spin-{rid}"), true, ctx.now).unwrap_or(ctx.now);
        spinner(ui, &p, pos2(pos.x + 7.0, cy), 14.0, t.text2, sb);
        let age = (ctx.now - sb) as f32;
        let command = *name == "bash";
        let line = match (command && *writing, label.as_str()) {
            (true, _) => "Writing a command".to_string(),
            (_, "") => format!("Working on {detail}"),
            _ => format!("{label} {}", detail.lines().next().unwrap_or("")),
        };
        put(&p, pos2(pos.x + 20.0, cy), Align2::LEFT_CENTER, shimmer(ui, &line, sans(PROSE, 500), t.text2, t.text, age, w - 24.0));
        // (The command stays until it prints something.)
        let body = output.as_deref().or(args.as_deref().map(|a| a.trim_start_matches("$ "))).filter(|b| command && !b.trim().is_empty());
        return LINE + body.map_or(0.0, |b| newest_lines(ui, t, b, mono(12.0, 400), 19.0, 5, pos2(pos.x, pos.y + LINE), w));
    }
    if let [one] = tools {
        return action_line(st, ui, ctx, &items[*one], pos, w);
    }
    let key = format!("x-open-{id}");
    let open = st.open.contains(&key);
    let text = summary(items, tools);
    let font = sans(PROSE, 500);
    let failed = tools.iter().any(|&i| matches!(items[i], Item::Tool { error: true, .. }));
    let x0 = if failed { pos.x + 20.0 } else { pos.x };
    let tw = widgets::text_width(ui, &text, font.clone()).min(w - 24.0);
    let ls = line_state(ui, Rect::from_min_size(pos2(pos.x - 6.0, pos.y), vec2(x0 - pos.x + tw + 6.0 + 24.0 + 6.0, LINE)), ("explore-line", id), open, true);
    let fg = lerp_color(t.text2, t.text, ls.hover.max(ls.turn * 0.6));
    if failed {
        paint(&p, icons::CIRCLE_ALERT, pos2(pos.x + 7.0, cy), 14.0, t.bad);
        let _ = ui.interact(Rect::from_center_size(pos2(pos.x + 7.0, cy), vec2(16.0, 16.0)), ui.scope_id().with(("x-err", id)), Sense::hover()).on_hover_text("A call here failed: open the list to see it.");
    }
    let end = spans(ui, &p, x0, cy, pos.x + w - 20.0, &[(text, font, fg)]);
    chevron(&p, end + 3.0, cy, ls.turn, alpha(fg, 0.8));
    if ls.resp.clicked() {
        toggle(&mut st.open, &key);
    }
    let k = tb(ui, gid(("x-k", id)), open, 0.26, CUBIC_OUT);
    if k <= 0.0 {
        return LINE;
    }
    // The list: each call on its own line, under a rule, rising in turn.
    let hid = gid(("x-full", id));
    let prev = ui.ctx().data(|d| d.get_temp::<f32>(hid)).unwrap_or(LINE * tools.len() as f32 + 4.0);
    let (shown, clip) = body_clip(ui, pos.y + LINE, prev, k);
    let mut bui = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_size(pos2(pos.x, pos.y + LINE), vec2(w, 4000.0))).id_salt(("x-body", id)));
    bui.set_clip_rect(clip);
    bui.set_opacity(bui.opacity() * slide_opacity(k));
    let opened = appear(&mut st.seen, format!("x-opened-{id}"), open, ctx.now);
    let mut y = pos.y + LINE + 2.0;
    for (n, &i) in tools.iter().enumerate() {
        let q = opened.map(|o| played(bui.ctx(), o + 0.03 * n as f64, 0.25, EASE)).unwrap_or(1.0);
        let mut lui = bui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_size(pos2(pos.x + 14.0 + 6.0 * (1.0 - q), y), vec2(w - 14.0, 4000.0))).id_salt(("x-line", id, n)));
        lui.set_opacity(lui.opacity() * q.clamp(0.0, 1.0));
        let lp = pos2(pos.x + 14.0 + 6.0 * (1.0 - q), y);
        let h = match &items[i] {
            Item::Tool { name, .. } if is_edit(name) => edit_row(st, &mut lui, ctx, &items[i], lp, w - 14.0),
            Item::Thinking { .. } => thinking(st, &mut lui, ctx, &items[i], lp, w - 14.0),
            _ => action_line(st, &mut lui, ctx, &items[i], lp, w - 14.0),
        };
        y += h;
    }
    let full = y + 4.0 - (pos.y + LINE);
    bui.painter().rect_filled(Rect::from_min_size(pos2(pos.x + 2.0, pos.y + LINE + 4.0), vec2(1.5, full - 10.0)), 1.0, t.line2);
    ui.ctx().data_mut(|d| d.insert_temp(hid, full));
    LINE + shown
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
    let mut y = top + 2.0 * folded;
    for (n, s) in inner.iter().enumerate() {
        if n > 0 {
            y += seg_gap(items, &inner[n - 1], s);
        }
        let q = opened.map_or(1.0, |o| played(bui.ctx(), o + 0.03 * n.min(12) as f64, 0.25, EASE));
        let lp = pos2(pos.x + 14.0 * folded + 6.0 * (1.0 - q), y);
        let mut lui = bui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_size(lp, vec2(w - 14.0, 4000.0))).id_salt(("work-seg", id, n)));
        lui.set_opacity(lui.opacity() * q.clamp(0.0, 1.0));
        y += seg_row(st, &mut lui, ctx, items, s, lp, w - 14.0);
    }
    let full = y + 4.0 * folded - top;
    bui.painter().rect_filled(Rect::from_min_size(pos2(pos.x + 2.0, top + 4.0), vec2(1.5, (full - 10.0).max(0.0))), 1.0, alpha(t.line2, folded));
    ui.ctx().data_mut(|d| d.insert_temp(hid, full));
    line + if k >= 1.0 { full } else { shown }
}

/// One call on its own line: icon, verb, what it worked on. With arguments or
/// output it opens to an IN / OUT card.
fn action_line(st: &mut ChatState, ui: &mut Ui, ctx: &Ctx, item: &Item, pos: Pos2, w: f32) -> f32 {
    let t = &ctx.t;
    let Item::Tool { id, name, detail, args, output, error, built, .. } = item else { return 0.0 };
    let failed = built.is_some_and(Built::bad);
    let verb = match (failed, *name) {
        (true, "render") => "Failed to render",
        (true, _) => "Failed to build",
        _ => verb(name),
    };
    let p = ui.painter().clone();
    let cy = pos.y + LINE / 2.0;
    let key = format!("act-{id}");
    let open = st.open.contains(&key);
    let has_body = args.is_some() || output.is_some();
    let vf = sans(PROSE, 500);
    let df = if *name == "bash" { mono(LINE_MONO, 450) } else { sans(PROSE, 500) };
    let vw = widgets::text_width(ui, verb, vf.clone());
    let dw = widgets::text_width(ui, detail, df.clone());
    let hit = Rect::from_min_size(pos2(pos.x - 6.0, pos.y), vec2((20.0 + vw + 5.0 + dw + 24.0 + 6.0).min(w + 6.0), LINE));
    let ls = line_state(ui, hit, ("act", id), open, has_body);
    let fg = lerp_color(t.text2, t.text, ls.hover.max(ls.turn * 0.6));
    let (icon, ic) = if *error || failed { (icons::CIRCLE_ALERT, t.bad) } else { (action_icon(name), alpha(fg, 0.85)) };
    paint(&p, icon, pos2(pos.x + 7.0, cy), 14.0, ic);
    let end = spans(ui, &p, pos.x + 20.0, cy, pos.x + w - 20.0, &[(verb.to_string(), vf, fg), (detail.clone(), df, t.text)]);
    if has_body {
        chevron(&p, end + 3.0, cy, ls.turn, alpha(fg, 0.8));
        if ls.resp.clicked() {
            toggle(&mut st.open, &key);
        }
    }
    let k = tb(ui, gid(("act-k", id)), open, 0.24, CUBIC_OUT);
    if k <= 0.0 || !has_body {
        return LINE;
    }
    let full = io_card(ui, ctx, args.as_deref(), output.as_deref(), pos2(pos.x, pos.y + LINE + 4.0), w, true) + 8.0;
    let (shown, clip) = body_clip(ui, pos.y + LINE, full, k);
    let mut cui = ui.new_child(egui::UiBuilder::new().max_rect(clip).id_salt(("io", id)));
    cui.set_clip_rect(clip);
    cui.set_opacity(cui.opacity() * slide_opacity(k));
    io_card(&cui, ctx, args.as_deref(), output.as_deref(), pos2(pos.x, pos.y + LINE + 4.0 - 4.0 * (1.0 - k)), w, false);
    LINE + shown
}

/// A call's arguments and output in a card, labelled IN and OUT in a gutter.
/// Returns the card's height; with `measure` nothing is painted.
fn io_card(ui: &Ui, ctx: &Ctx, args: Option<&str>, output: Option<&str>, pos: Pos2, w: f32, measure: bool) -> f32 {
    let t = &ctx.t;
    let gutter = 46.0;
    let cw = w - 2.0 - gutter - 12.0;
    let parts: Vec<(&str, &str, Color32)> = args.map(|a| ("IN", a, t.text)).into_iter().chain(output.map(|o| ("OUT", o, t.text2))).collect();
    let gs: Vec<(&str, Arc<Galley>)> = parts.iter().map(|(l, s, c)| (*l, lh(ui, s, mono(12.0, 400), *c, cw, 18.5))).collect();
    let inner: f32 = gs.iter().map(|(_, g)| g.size().y + 16.0).sum::<f32>() + gs.len().saturating_sub(1) as f32;
    let h = (inner + 2.0).min(320.0);
    if measure {
        return h;
    }
    let p = ui.painter().clone();
    let card = Rect::from_min_size(pos, vec2(w, h));
    p.rect(card, cr(10.0), t.bg1, Stroke::new(1.0, t.line), StrokeKind::Inside);
    let cp = p.with_clip_rect(card.shrink(1.0).intersect(p.clip_rect()));
    let mut y = card.top() + 1.0;
    for (n, (label, g)) in gs.into_iter().enumerate() {
        if n > 0 {
            widgets::hline(&cp, card.left() + 1.0, card.right() - 1.0, y + 0.5, t.line);
            y += 1.0;
        }
        let gh = g.size().y;
        put(&cp, pos2(card.left() + 1.0 + 12.0, y + 8.0 + 9.25), Align2::LEFT_CENTER, galley(ui, label, mono(10.5, 600), t.muted));
        cp.galley(pos2(card.left() + 1.0 + gutter, y + 8.0), g, t.text);
        y += gh + 16.0;
    }
    if inner + 2.0 > h {
        fade(&cp, Rect::from_min_max(pos2(card.left(), card.bottom() - 36.0), card.max), t.bg1, false);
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
    let Item::Tool { id, name, label, detail, status, args, .. } = item else { return 0.0 };
    let born = appear(&mut st.seen, format!("e-{id}"), true, ctx.now).unwrap_or(ctx.now);
    let (mut rui, pos, _) = row_ui(ui, pos, w, born, 0.3, 4.0, ("edit", id));
    let ui = &mut rui;
    let p = ui.painter().clone();
    let cy = pos.y + LINE / 2.0;
    if *status == Status::Running {
        let sb = appear(&mut st.seen, format!("spin-{id}"), true, ctx.now).unwrap_or(ctx.now);
        spinner(ui, &p, pos2(pos.x + 7.0, cy), 14.0, t.text2, sb);
        let g = shimmer(ui, &format!("{} {detail}", if label.is_empty() { "Editing" } else { label }), sans(PROSE, 500), t.text2, t.text, (ctx.now - sb) as f32, w - 24.0);
        put(&p, pos2(pos.x + 20.0, cy), Align2::LEFT_CENTER, g);
        return LINE;
    }
    let lines = diff_lines(name, args.as_deref());
    let adds = lines.iter().filter(|l| l.sign == '+').count();
    let dels = lines.iter().filter(|l| l.sign == '-').count();
    let key = format!("edit-{id}");
    let open = st.open.contains(&key);
    let has_body = !lines.is_empty();
    let vf = sans(PROSE, 500);
    let nf = sans(PROSE, 620);
    let cf = mono(LINE_MONO, 500);
    let width = 20.0 + widgets::text_width(ui, verb(name), vf.clone()) + 5.0 + widgets::text_width(ui, detail, nf.clone()) + 78.0;
    let ls = line_state(ui, Rect::from_min_size(pos2(pos.x - 6.0, pos.y), vec2(width.min(w + 6.0), LINE)), ("edit-line", id), open, has_body);
    let fg = lerp_color(t.text2, t.text, ls.hover.max(ls.turn * 0.6));
    paint(&p, action_icon(name), pos2(pos.x + 7.0, cy), 14.0, alpha(fg, 0.85));
    let mut parts = vec![(verb(name).to_string(), vf, fg), (detail.clone(), nf, t.text)];
    if adds > 0 {
        parts.push((format!("+{adds}"), cf.clone(), t.ok));
    }
    if dels > 0 {
        parts.push((format!("−{dels}"), cf, t.bad));
    }
    let end = spans(ui, &p, pos.x + 20.0, cy, pos.x + w - 20.0, &parts);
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
    let full = diff_card(ui, ctx, *id, detail, &lines, opened, pos2(pos.x, pos.y + LINE + 4.0), w, true) + 8.0;
    let (shown, clip) = body_clip(ui, pos.y + LINE, full, k);
    let mut cui = ui.new_child(egui::UiBuilder::new().max_rect(clip).id_salt(("diff", id)));
    cui.set_clip_rect(clip);
    cui.set_opacity(cui.opacity() * slide_opacity(k));
    diff_card(&cui, ctx, *id, detail, &lines, opened, pos2(pos.x, pos.y + LINE + 4.0 - 4.0 * (1.0 - k)), w, false);
    LINE + shown
}

const DIFF_LH: f32 = 20.0;
const DIFF_MAX: usize = 16;

/// The change as a card: the file's name on top, then numbered lines, added
/// ones green and removed ones red, highlighted as Ploceus code. The lines
/// slide in one after another as it opens.
#[allow(clippy::too_many_arguments)]
fn diff_card(ui: &Ui, ctx: &Ctx, id: u64, file: &str, lines: &[DiffLine], opened: Option<f64>, pos: Pos2, w: f32, measure: bool) -> f32 {
    let (t, pal) = (&ctx.t, &ctx.pal);
    let head = 32.0;
    let shown_lines = lines.len().min(DIFF_MAX);
    let h = 1.0 + head + 1.0 + 6.0 + shown_lines as f32 * DIFF_LH + 6.0 + 1.0;
    if measure {
        return h;
    }
    let p = ui.painter().clone();
    let card = Rect::from_min_size(pos, vec2(w, h));
    p.rect_filled(card, cr(10.0), t.bg1);
    let hr = Rect::from_min_size(card.min + vec2(1.0, 1.0), vec2(w - 2.0, head));
    put(&p, pos2(hr.left() + 12.0, hr.center().y), Align2::LEFT_CENTER, galley_elide(ui, file, mono(12.0, 450), t.text2, w - 24.0));
    widgets::hline(&p, card.left() + 1.0, card.right() - 1.0, hr.bottom() + 0.5, t.line);
    let cp = p.with_clip_rect(Rect::from_min_max(pos2(card.left() + 1.0, hr.bottom() + 1.0), card.max - vec2(1.0, 1.0)).intersect(p.clip_rect()));
    // Numbers count up from where the change sits in the file.
    let mut num = if lines.iter().all(|l| l.sign == '+') { 1 } else { 8 + (id % 17) as usize };
    let code = mono(12.0, 400);
    let gutter = 12.0 + widgets::text_width(ui, "000", code.clone()) + 10.0;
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
        put(&lp, pos2(row.left() + gutter - 10.0, cy), Align2::RIGHT_CENTER, galley(ui, num.to_string(), code.clone(), t.muted));
        let sc = match l.sign {
            '+' => t.ok,
            '-' => t.bad,
            _ => t.muted,
        };
        put(&lp, pos2(row.left() + gutter + dx, cy), Align2::LEFT_CENTER, galley(ui, l.sign.to_string(), code.clone(), sc));
        let g = ui.fonts_mut(|f| f.layout_job(code_job(t, pal, &l.text, code.clone())));
        put(&lp, pos2(row.left() + gutter + 16.0 + dx, cy), Align2::LEFT_CENTER, g);
        if l.sign != '-' {
            num += 1;
        }
        y += DIFF_LH;
    }
    if lines.len() > DIFF_MAX {
        fade(&cp, Rect::from_min_max(pos2(card.left(), card.bottom() - 40.0), card.max), t.bg1, false);
    }
    p.rect_stroke(card, cr(10.0), Stroke::new(1.0, t.line), StrokeKind::Inside);
    h
}

/// One line of Ploceus code, highlighted: keywords, calls, numbers, strings,
/// comments, named arguments and the pipe.
fn code_job(t: &Theme, pal: &Palette, line: &str, font: FontId) -> LayoutJob {
    const KEYWORDS: [&str; 14] = ["part", "let", "fn", "import", "use", "if", "else", "for", "in", "return", "true", "false", "assembly", "component"];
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
            let color = if KEYWORDS.contains(&word.as_str()) {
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
    let ls = line_state(ui, Rect::from_min_size(pos2(pos.x - 6.0, pos.y), vec2(20.0 + tw + 30.0, LINE)), ("checks-line", id), open, true);
    let fg = lerp_color(t.text2, t.text, ls.hover.max(ls.turn * 0.6));
    paint(&p, icons::CIRCLE_CHECK, pos2(pos.x + 7.0, cy), 14.0, t.ok);
    let end = spans(ui, &p, pos.x + 20.0, cy, pos.x + w - 20.0, &[(title, font, fg)]);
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

/// What you type looks as it will once sent.
const TA_FONT: f32 = PROSE;
const TA_LINE: f32 = (PROSE * PROSE_LH).round();
/// The row of controls under the input box.
const CONTROLS: f32 = 32.0;
const SEND: f32 = 30.0;
/// The box's corners.
const BOX_R: f32 = 14.0;
/// From the box's left edge to its text: the plus button and the room around it.
const TEXT_X: f32 = 1.0 + 8.0 + SEND + 6.0;

fn text_layout(ui: &Ui, text: &str, color: Color32, wrap: f32) -> Arc<Galley> {
    let mut job = LayoutJob::default();
    job.append(text, 0.0, TextFormat { font_id: sans(TA_FONT, PROSE_WEIGHT), color, line_height: Some(TA_LINE), ..Default::default() });
    job.wrap = TextWrapping { max_width: wrap, ..Default::default() };
    ui.fonts_mut(|f| f.layout_job(job))
}

/// The text's width inside a box `width` wide: between the plus and send buttons.
fn ta_width(width: f32) -> f32 {
    width - TEXT_X - 8.0 - SEND - 8.0 - 1.0
}

/// The textarea's height: its rows plus 6px padding above and below, 34..240.
fn textarea_height(ui: &Ui, text: &str, width: f32) -> f32 {
    let g = text_layout(ui, text, Color32::WHITE, ta_width(width));
    let rows = g.rows.len().max(1) as f32;
    (rows * TA_LINE + 12.0).clamp(34.0, 240.0)
}

/// The title of the chat Ploceus works in, when that is not the shown one.
fn busy_elsewhere(st: &ChatState, design: u32) -> Option<String> {
    let run = st.run.as_ref().filter(|r| r.design == design)?;
    let d = st.designs.get(&design)?;
    (d.current != Some(run.thread)).then(|| d.threads.iter().find(|t| t.id == run.thread).map(|t| t.title.clone()).unwrap_or_else(|| "another chat".into()))
}

const BANNER: f32 = 36.0;

fn box_height(app: &App, ui: &Ui, width: f32) -> f32 {
    let st = &app.editor.chat;
    let banner = if app.active.is_some_and(|d| busy_elsewhere(st, d).is_some()) { BANNER } else { 0.0 };
    app.active.map_or(0., |d| st.tray_height(ui, d)) + 1.0 + banner + 8.0 + textarea_height(ui, &st.text, width) + 8.0 + 1.0
}

/// Height the composer needs at `width`: the input box (it grows with its
/// text) and the controls under it.
pub fn composer_height(app: &App, ui: &Ui, width: f32) -> f32 {
    box_height(app, ui, width) + 4.0 + CONTROLS
}

/// The composer under the side panel, filling `rect`: a rounded input box with
/// plus and send inside it, and a quiet row of controls below. Plus slides a card up
/// from behind the box, which squares its top corners to meet it.
pub fn composer(app: &mut App, ui: &mut Ui, rect: Rect) {
    let t = theme(ui.ctx());
    let Some(design) = app.active else { return };
    let now = now(ui.ctx());
    let kind = app.current().map(|p| p.model).unwrap_or(crate::data::ModelKind::Empty);
    // Capture is available for designs with a rendered model.
    let can_capture = !crate::data::parts(kind).is_empty();
    let scene = app.editor.scene.clone();
    let box_h = box_height(app, ui, rect.width());
    let file = app.current().and_then(|p| p.file.clone());
    let st = &mut app.editor.chat;
    let elsewhere = busy_elsewhere(st, design);
    let d = st.design(design);
    let current = d.current;
    let has_timeline = current.is_some_and(|id| d.threads.iter().any(|t| t.id == id && !t.items.is_empty()));
    let thread_count = d.threads.len() + usize::from(current.is_none());
    let steering = st.running_in(design, current);
    st.paths.insert(design, file.clone());
    if let Some((id, send)) = st.queued_act.take()
        && let Some(thread) = current
        && let Some(text) = st.unqueue((design, thread), Some(id))
        && send
    {
        st.send_in(design, current, text, Default::default(), now, file.as_deref());
    }
    let working = crate::prefs::get().while_working;
    let queues = working == WhileWorking::Queue;
    let placeholder = if steering && queues {
        "Queue the next message"
    } else if steering {
        "Steer Ploceus: it reads this at its next step"
    } else if elsewhere.is_some() {
        "Wait for Ploceus to finish in the other chat"
    } else if !has_timeline {
        if thread_count > 1 { "Start a new conversation about this design" } else { "Describe a part or paste a link" }
    } else {
        "Describe a change or ask a question"
    };

    let p = ui.painter().clone();
    let id = gid("composer-text");
    let focused = ui.ctx().memory(|m| m.has_focus(id));
    let boxr = Rect::from_min_size(rect.min, vec2(rect.width(), box_h));
    // The box: its border darkens with focus and takes the user colour while steering.
    let border = tc(ui, id.with("border"), if steering { mix(t.text, 0.35, t.line2) } else if focused { mix(t.text, 0.3, t.line2) } else { t.line2 }, 0.2, EASE);
    let lift = tb(ui, id.with("lift"), focused, 0.25, EASE);
    let mut sh = t.shadow_sm();
    for s in sh.iter_mut() {
        s.color = alpha(s.color, 0.6 + 0.4 * lift);
    }
    // How far the plus button's card is up.
    st.attach &= !steering && st.capture.is_none();
    let rise = tb(ui, id.with("attach-card"), st.attach, 0.28, EASE).clamp(0.0, 1.0);
    let card = Rect::from_min_max(pos2(boxr.left(), boxr.top() - ATTACH_H * rise), pos2(boxr.right(), boxr.top() + BOX_R));
    let box_r = CornerRadius { nw: (BOX_R * (1.0 - rise)).round() as u8, ne: (BOX_R * (1.0 - rise)).round() as u8, ..cr(BOX_R) };
    widgets::shadows(&p, boxr, box_r, &sh);
    if rise > 0.0 {
        // (Its foot, behind the box's corners while they turn; the rest is drawn over the chat.)
        p.with_clip_rect(p.clip_rect().intersect(boxr)).rect(card, corners(true, false, BOX_R as u8), t.surface, Stroke::new(1.0, border), StrokeKind::Inside);
    }
    p.rect(boxr, box_r, t.surface, Stroke::new(1.0, border), StrokeKind::Inside);
    // A click on the box's empty space focuses the text.
    let card_resp = ui.interact(boxr, id.with("card"), Sense::click());
    if card_resp.clicked() {
        ui.ctx().memory_mut(|m| m.request_focus(id));
    }

    // Enter sends; Shift+Enter starts a new line. Esc stops Ploceus.
    let mut send = focused && ui.input_mut(|i| !i.modifiers.shift && !i.modifiers.command && i.consume_key(egui::Modifiers::NONE, egui::Key::Enter));
    // While Ploceus works, Ctrl+Enter does what Enter does not: steers, or waits.
    let mut how = working;
    if focused && steering && ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::Enter)) {
        (send, how) = (true, working.other());
    }
    if steering && (focused || st.had_focus) && st.picker.is_none() && st.context.is_none() && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
        st.stop(now);
    }
    st.had_focus = focused;

    // Ploceus works in another chat: a strip across the box's top.
    let mut top = boxr.top() + 1.0;
    if let Some(born) = appear(&mut st.seen_c, "elsewhere".into(), elsewhere.is_some(), now) {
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
        sources.extend(i.raw.dropped_files.iter().map(|f| Source::File(f.path().to_owned())));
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
    draft.strip(ui, Rect::from_min_size(pos2(boxr.left(), top), vec2(boxr.width(), tray_h)), now);
    top += tray_h;
    let pending = draft.pending();
    let attached = draft.active().next().is_some();
    let dragging = ui.input(|i| !i.raw.hovered_files.is_empty());
    if dragging {
        p.rect_stroke(boxr, box_r, Stroke::new(2., t.accent), StrokeKind::Inside);
    }
    let placeholder = if dragging {
        "Drop files to attach"
    } else if pending {
        "Preparing attachments…"
    } else {
        placeholder
    };
    // The text: padding 6px 10px inside the box's 8px.
    let ta_h = textarea_height(ui, &st.text, rect.width());
    let inner = Rect::from_min_size(pos2(boxr.left() + TEXT_X, top + 8.0 + 6.0), vec2(ta_width(rect.width()), ta_h - 12.0));
    if card_resp.hovered() && ui.ctx().pointer_hover_pos().is_some_and(|q| inner.expand(6.0).contains(q)) {
        ui.ctx().set_cursor_icon(CursorIcon::Text);
    }
    if st.text.is_empty() {
        put(&p, pos2(inner.left(), inner.top() + TA_LINE / 2.0), Align2::LEFT_CENTER, galley_elide(ui, placeholder, sans(TA_FONT, PROSE_WEIGHT), t.muted, inner.width()));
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
        .font(sans(TA_FONT, PROSE_WEIGHT))
        .text_color(t.text)
        .desired_rows(1)
        .desired_width(inner.width())
        .layouter(&mut layouter);
    if rows_h > inner.height() + 0.5 {
        // Past its max height the text scrolls.
        egui::ScrollArea::vertical().id_salt("composer-scroll").max_height(inner.height()).auto_shrink([false, false]).stick_to_bottom(true).show(&mut tui, |ui| {
            ui.add(edit);
        });
    } else {
        tui.put(inner, edit);
    }

    // Send, in the box's bottom right corner. While Ploceus works it turns into
    // Stop, or Steer once there's text. Each state pops in as it takes over.
    let send_c = pos2(boxr.right() - 1.0 - 8.0 - SEND / 2.0, boxr.bottom() - 1.0 - 8.0 - 17.0);
    let send_r = Rect::from_center_size(send_c, vec2(SEND, SEND));
    let has_text = attached || !st.text.trim().is_empty();
    let can_send = has_text && !pending && elsewhere.is_none() && st.capture.is_none();
    let mode = if steering && !has_text { "stop" } else if steering && queues { "queue" } else if steering { "steer" } else { "send" };
    let mborn = appear(&mut st.seen_c, format!("btn-{mode}"), true, now).unwrap_or(now);
    for other in ["stop", "queue", "steer", "send"] {
        if other != mode {
            appear(&mut st.seen_c, format!("btn-{other}"), false, now);
        }
    }
    let resp = ui.interact(send_r, id.with(("send", mode)), if mode == "stop" || can_send { Sense::click() } else { Sense::hover() });
    let resp = resp.on_hover_text(match mode {
        "stop" => "Stop (Esc)",
        "steer" => "Steer: Ploceus reads it at its next step (Enter). Ctrl+Enter sends it when Ploceus finishes",
        "queue" => "Queue: it goes when Ploceus finishes (Enter). Ctrl+Enter steers with it now",
        _ if elsewhere.is_some() => "Ploceus is working in another chat",
        _ => "Send (Enter)",
    });
    let live = mode == "stop" || can_send;
    let (bg, fg) = match mode {
        "stop" => (if resp.hovered() { t.bg3 } else { t.bg2 }, t.text),
        _ if can_send => (if resp.hovered() { t.accent_hover } else { t.accent }, t.on_accent),
        _ => (t.bg2, t.muted),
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
        "steer" => (icon(icons::CORNER_DOWN_RIGHT).stroke(2.4), 16.0),
        "queue" => (icon(icons::CLOCK3).stroke(2.2), 16.0),
        _ => (icon(icons::ARROW_UP).stroke(2.4), 17.0),
    };
    let mut ip = p.clone();
    ip.multiply_opacity(q.clamp(0.0, 1.0));
    icons::paint_rotated(&ip, send_icon, send_c, size * (0.6 + 0.4 * q), fg, (1.0 - q) * -1.2);
    transform_since(ui, m, send_c, press, egui::Vec2::ZERO);
    if live && resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    if resp.clicked() {
        if mode == "stop" {
            st.stop(now);
        } else {
            send = true;
        }
    }

    // The controls under the box: the model, its effort and the context ring.
    let cy = boxr.bottom() + 4.0 + CONTROLS / 2.0;
    let right = rect.right() - 4.0;
    let ghost = |ui: &mut Ui, c: Pos2, size: f32, salt: &str, enabled: bool, active: bool| -> (egui::Response, Color32, Color32) {
        let r = Rect::from_center_size(c, vec2(size, size));
        let resp = ui.interact(r, id.with(salt), if enabled { Sense::click() } else { Sense::hover() });
        if enabled && resp.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        let bg = tc(ui, resp.id.with("bg"), if active { t.accent } else if enabled && resp.hovered() { t.bg3 } else { alpha(t.bg3, 0.0) }, 0.18, EASE);
        let fg = tc(ui, resp.id.with("fg"), if active { t.on_accent } else if !enabled { t.muted } else if resp.hovered() { t.text } else { t.text2 }, 0.18, EASE);
        (resp, bg, fg)
    };

    // Plus, in the box at the left, halfway down the text: opens the card, and turns into a
    // cross that closes it (or leaves the screenshot being taken).
    let plus = pos2(boxr.left() + 1.0 + 8.0 + SEND / 2.0, boxr.bottom() - 1.0 - 8.0 - ta_h / 2.0);
    let capturing = st.capture.is_some();
    let lit = st.attach || capturing;
    let (add, bg, fg) = ghost(ui, plus, SEND, "attach", !steering && !pending, lit);
    p.circle_filled(plus, SEND / 2.0, bg);
    let turn = tween(ui.ctx(), id.with("attach-turn"), if lit { 1.0 } else { 0.0 }, 0.3, 0.0, SPRING);
    if pending {
        widgets::spinner(ui, plus, 16., t.muted);
    } else {
        icons::paint_rotated(&p, icons::PLUS, plus, 20., fg, turn * std::f32::consts::FRAC_PI_4);
    }
    let plus_r = add.rect;
    let add = if st.attach { add } else { add.on_hover_text(if capturing { "Cancel screenshot (Esc)" } else if steering { "Add files after this turn" } else { "Add files or a screenshot" }) };
    if add.clicked() {
        if capturing {
            st.capture = None;
        } else {
            st.attach = !st.attach;
            (st.picker, st.context) = (None, None);
        }
    }
    let hint_x = boxr.left() + 14.0;

    // Context ring: a 16px ring whose fill and hue follow how full it is.
    let meter_c = pos2(right - 14.0, cy);
    let window = st.providers.of(&st.model).window;
    let used: f32 = context_parts(st, design, current).iter().sum();
    let share = (used / window).min(1.0);
    let (mresp, mbg, _) = ghost(ui, meter_c, 28.0, "context-meter", true, false);
    let mresp = mresp.on_hover_text(format!("Context: {} used ({} of {} tokens)", pct(used, window), compact(used), compact(window)));
    let mbg = if st.context.is_some() { t.bg3 } else { mbg };
    p.circle_filled(meter_c, 14.0, mbg);
    arc(&p, meter_c, 6.5, 1.8, 0.0, TAU, mix(t.text, 0.16, Color32::TRANSPARENT), false);
    let shown = tween(ui.ctx(), id.with("share"), share, 0.5, 0.0, EASE);
    let fill = tc(ui, id.with("fill"), fill_color(share), 0.5, EASE);
    if used > 0.0 {
        arc(&p, meter_c, 6.5, 1.8, 0.0, (TAU * shown).max(0.001), fill, true);
    }
    let mr = Rect::from_center_size(meter_c, vec2(28.0, 28.0));
    if mresp.clicked() {
        st.context = if st.context.is_some() { None } else { Some(now) };
        st.picker = None;
    }

    // Model and effort: "Sonnet 5.5  Medium", one quiet button.
    let nf = sans(13.0, 520);
    let shown_label = st.model_label();
    let ng = galley(ui, shown_label.clone(), nf.clone(), t.text2);
    let eg = galley(ui, st.effort_now().map(|e| effort_name(&e)).unwrap_or_default(), sans(13.0, 450), t.muted);
    let tw = 9.0 + ng.size().x + 6.0 + eg.size().x + 4.0 + 12.0 + 7.0;
    let trig = Rect::from_min_size(pos2(mr.left() - 4.0 - tw, cy - 14.0), vec2(tw, 28.0));
    let tresp = widgets::click_area(ui, trig, "model-picker").on_hover_text("Model and effort for the next message");
    let th = tb(ui, tresp.id.with("hover"), tresp.hovered() || st.picker.is_some(), 0.15, EASE);
    p.rect_filled(trig, cr(14.0), alpha(t.bg3, th));
    let nr = put(&p, pos2(trig.left() + 9.0, cy), Align2::LEFT_CENTER, galley(ui, shown_label, nf, lerp_color(t.text2, t.text, th)));
    let er = put(&p, pos2(nr.right() + 6.0, cy), Align2::LEFT_CENTER, eg);
    let open_k = tb(ui, tresp.id.with("open"), st.picker.is_some(), 0.22, EASE);
    paint_rot(&p, icons::CHEVRON_DOWN, pos2(er.right() + 4.0 + 6.0, cy), 14.0, t.muted, open_k * std::f32::consts::PI);
    if tresp.clicked() {
        st.picker = if st.picker.is_some() { None } else { Some(Picker::new(now)) };
        st.context = None;
    }

    // While Ploceus works: what Enter and Esc do, if there's room.
    let tool_active = st.capture.is_some();
    if let Some(born) = appear(&mut st.seen_c, "keys".into(), steering || tool_active, now) {
        let q = played(ui.ctx(), born, 0.3, EASE);
        let hint = if tool_active { "Esc to cancel" } else if has_text && queues { "Enter to queue" } else if has_text { "Enter to steer" } else { "Esc to stop" };
        let g = galley(ui, hint, sans(12.0, 450), t.muted);
        if hint_x + g.size().x < trig.left() - 8.0 {
            let mut hp = p.clone();
            hp.multiply_opacity(q.clamp(0.0, 1.0));
            put(&hp, pos2(hint_x + 4.0 * (1.0 - q), cy), Align2::LEFT_CENTER, g);
        }
    }

    // Screenshot scenes open the menus on the first frame.
    if !st.menus_done {
        st.menus_done = true;
        match scene.as_deref() {
            Some("menu-model-picker") => st.picker = Some(Picker::new(now)),
            // `menu-model-picker-2`: with its second tab.
            Some(x) if x.starts_with("menu-model-picker-") => {
                let mut pk = Picker::new(now);
                pk.tab = x.rsplit('-').next().and_then(|n| n.parse().ok()).unwrap_or(0);
                st.picker = Some(pk);
            }
            Some("menu-context") => st.context = Some(now),
            Some("menu-attach") => st.attach = true,
            _ => {}
        }
    }

    if send && can_send {
        let text = st.text.trim().to_string();
        st.text.clear();
        if steering && how == WhileWorking::Queue {
            st.queue(design, text);
        } else {
            st.send(design, text, now, file.as_deref());
        }
    }

    if rise > 0.0 {
        match attach_card(ui.ctx(), &t, card, boxr.top(), rise, border, plus_r, st.attach, can_capture) {
            Some(Attach::Files) => {
                st.attach = false;
                st.drafts.entry(key).or_default().load(ui.ctx(), None);
                ui.ctx().memory_mut(|m| m.request_focus(id));
            }
            Some(Attach::Screenshot) => {
                st.attach = false;
                let simulation = app.editor.tab == "simulation";
                let view = if simulation { app.editor.simulation.viewport(design) } else { app.editor.model.views.get(&design) };
                let tab = match app.editor.tab {
                    tab @ ("simulation" | "motion") => tab,
                    _ => "model",
                };
                st.capture = view.zip(app.rs.as_ref()).and_then(|(v, rs)| capture::Capture::freeze(ui.ctx(), key, tab, v, rs, now));
                if st.capture.is_some() {
                    app.editor.tab = tab;
                    ui.ctx().memory_mut(|m| m.surrender_focus(id));
                } else {
                    app.editor.tab = "model";
                    notes.push("The 3D view is still loading. Try capturing again.".into());
                }
            }
            Some(Attach::Close { write }) => {
                st.attach = false;
                if write {
                    ui.ctx().memory_mut(|m| m.request_focus(id));
                }
            }
            None => {}
        }
    }
    if st.picker.is_some() {
        picker_popup(st, ui.ctx(), &t, now, trig, rect);
    }
    if let Some(opened) = st.context {
        let width = 300.0f32.min(rect.width());
        if context_popup(st, ui.ctx(), &t, now, opened, pos2(rect.right(), mr.top() - 8.0), width, mr, design, current) {
            st.context = None;
        }
    }
    for n in notes {
        app.notify(n);
    }
}

/// The plus button's card holds its options side by side, each a card of its own this tall,
/// with this much room around and between them.
const ATTACH_TILE: f32 = 80.0;
const ATTACH_PAD: f32 = 10.0;
const ATTACH_H: f32 = 1.0 + ATTACH_PAD + ATTACH_TILE + ATTACH_PAD;

enum Attach {
    Files,
    Screenshot,
    /// `write`: back to the text.
    Close { write: bool },
}

/// What the plus button offers, on a card that rises (`rise`, 0..1) from behind the composer's
/// box, whose top is at `seam`. `border` is the box's, so the two read as one. Esc, or a press
/// anywhere but here and on `plus`, closes it.
#[allow(clippy::too_many_arguments)]
fn attach_card(ctx: &egui::Context, t: &Theme, card: Rect, seam: f32, rise: f32, border: Color32, plus: Rect, open: bool, can_capture: bool) -> Option<Attach> {
    let seen = Rect::from_min_max(card.min, pos2(card.right(), seam));
    let mut out = None;
    egui::Area::new(gid("attach-card")).order(egui::Order::Foreground).fixed_pos(seen.min).constrain(false).show(ctx, |ui| {
        ui.allocate_rect(seen, Sense::click());
        let screen = ctx.content_rect();
        ui.set_clip_rect(Rect::from_min_max(screen.min, pos2(screen.right(), seam)));
        let p = ui.painter().clone();
        let round = corners(true, false, BOX_R as u8);
        widgets::shadows(&p, card, round, &t.shadow_sm());
        p.rect(card, round, t.surface, Stroke::new(1.0, border), StrokeKind::Inside);
        let tiles = [
            (icons::UPLOAD, "Upload files", true, Attach::Files),
            (icons::SCREENSHOT, "Take a screenshot", can_capture, Attach::Screenshot),
        ];
        let w = (card.width() - 2.0 - 3.0 * ATTACH_PAD) / 2.0;
        for (n, (icon, label, enabled, pick)) in tiles.into_iter().enumerate() {
            let at = pos2(card.left() + 1.0 + ATTACH_PAD + (w + ATTACH_PAD) * n as f32, card.top() + 1.0 + ATTACH_PAD);
            let r = Rect::from_min_size(at, vec2(w, ATTACH_TILE));
            let resp = ui.interact(r, gid(("attach-tile", n)), if open && enabled { Sense::click() } else { Sense::hover() });
            let resp = if enabled { resp.on_hover_cursor(CursorIcon::PointingHand) } else { resp.on_hover_text("There is no model to capture yet") };
            let h = tb(ui, resp.id.with("hover"), open && enabled && resp.hovered(), 0.16, EASE);
            let press = tween(ui.ctx(), resp.id.with("press"), if resp.is_pointer_button_down_on() && enabled { 0.97 } else { 1.0 }, 0.25, 0.0, SPRING);
            let m = mark(ui);
            let mut tp = p.clone();
            tp.multiply_opacity(rise);
            tp.rect(r, cr(12.0), lerp_color(t.bg1, t.bg2, h), Stroke::new(1.0, lerp_color(t.line, t.line2, h)), StrokeKind::Inside);
            let (ink, fg) = if enabled { (lerp_color(t.text2, t.text, h), t.text) } else { (t.muted, t.muted) };
            paint(&tp, icon, pos2(r.center().x, r.top() + 29.0), 20.0, ink);
            put(&tp, pos2(r.center().x, r.bottom() - 23.0), Align2::CENTER_CENTER, galley(ui, label, sans(PROSE, PROSE_WEIGHT), fg));
            transform_since(ui, m, r.center(), press, egui::Vec2::ZERO);
            if resp.clicked() {
                out = Some(pick);
            }
        }
    });
    if open && out.is_none() {
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
            out = Some(Attach::Close { write: true });
        } else if ctx.input(|i| i.pointer.any_pressed()) && ctx.pointer_interact_pos().is_some_and(|q| !seen.contains(q) && !plus.contains(q)) {
            out = Some(Attach::Close { write: false });
        }
    }
    out
}

/// Tokens per part: system, tools, your messages, images, replies, tool results.
fn context_parts(st: &ChatState, design: u32, current: Option<u64>) -> [f32; 6] {
    let mut parts = [5800.0, 4000.0, 0.0, 0.0, 0.0, 0.0];
    let Some(th) = current.and_then(|c| st.designs.get(&design)?.threads.iter().find(|t| t.id == c)) else { return parts };
    for it in &th.items {
        match it {
            Item::User { text, .. } => parts[2] += (text.len() as f32 / 3.6 + 12.0).round(),
            Item::Assistant { text, .. } | Item::Thinking { text, .. } => parts[4] += (text.len() as f32 / 3.8 + 20.0).round(),
            Item::Tool { args, output, .. } => {
                parts[4] += 60.0 + args.as_ref().map_or(0.0, |a| (a.len() as f32 / 3.4).round());
                parts[5] += 900.0 + output.as_ref().map_or(0.0, |o| (o.len() as f32 / 3.4).round());
            }
            _ => {}
        }
    }
    parts
}

/// `Intl.NumberFormat("en", { notation: "compact", maximumFractionDigits: 1 })`, "k" lower case.
fn compact(n: f32) -> String {
    let one = |v: f32| {
        let r = (v * 10.0).round() / 10.0;
        if r.fract() == 0.0 { format!("{}", r as i64) } else { format!("{r:.1}") }
    };
    if n < 999.5 {
        format!("{}", n.round() as i64)
    } else if n < 999_950.0 {
        format!("{}k", one(n / 1000.0))
    } else {
        format!("{}M", one(n / 1_000_000.0))
    }
}

fn pct(n: f32, window: f32) -> String {
    let v = (n / window).min(1.0) * 100.0;
    if v > 0.0 && v < 1.0 { "<1%".into() } else { format!("{}%", v.round() as i64) }
}

/// The ring's hue slides from blue (empty) through green and amber to red (full).
fn fill_color(share: f32) -> Color32 {
    const STOPS: [(f32, f32); 5] = [(0.0, 217.0), (0.45, 160.0), (0.7, 40.0), (0.85, 18.0), (1.0, 0.0)];
    let i = STOPS.iter().position(|(at, _)| *at >= share).unwrap_or(4).max(1);
    let ((a, ha), (b, hb)) = (STOPS[i - 1], STOPS[i]);
    let hue = ha + (hb - ha) * (share - a) / if b - a == 0.0 { 1.0 } else { b - a };
    hsl(hue.round(), 0.88, 0.56)
}

// ---------------------------------------------------------------- ModelPicker.svelte

/// The model picker over its button, as wide as the chat (`panel`) and in line with it: the models used lately and each agent's under tabs, a search
/// over all of them, and the effort. The search has the keyboard: the arrows move through the
/// list, Enter picks, Esc closes.
fn picker_popup(st: &mut ChatState, ctx: &egui::Context, t: &Theme, now: f64, trig: Rect, panel: Rect) {
    use crate::providers::State;
    let width = panel.width();
    const TABS: f32 = 50.0;
    const FIND: f32 = 44.0;
    const ROW: f32 = 40.0;
    const SHOWN: f32 = 6.5;
    const EFFORT: f32 = 84.0;
    let Some(mut pk) = st.picker.take() else { return };
    let query = pk.query.trim().to_string();
    let searching = !query.is_empty();
    let rows: Vec<String> = if searching { st.providers.search(&query).iter().map(|m| m.id.clone()).collect() } else { st.listed(pk.tab) };
    // An agent that is not signed in has something to do instead of a list.
    let away = (!searching && pk.tab > 0).then(|| &st.providers.list[pk.tab - 1]).filter(|p| matches!(p.state, State::NotInstalled | State::SignedOut | State::NotSetUp)).map(|p| (p.name, p.state));

    // The keyboard, before the search box sees it.
    let key = |k| ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, k));
    let (down, up, enter, esc) = (key(egui::Key::ArrowDown), key(egui::Key::ArrowUp), key(egui::Key::Enter), key(egui::Key::Escape));
    let n = rows.len();
    if n > 0 && (down || up) {
        let from = pk.at.or_else(|| rows.iter().position(|m| *m == st.model).filter(|_| !searching));
        pk.at = Some(match from {
            None => if down { 0 } else { n - 1 },
            Some(i) => (i + if down { 1 } else { n - 1 }) % n,
        });
    }
    pk.at = pk.at.map(|i| i.min(n.saturating_sub(1))).filter(|_| n > 0);
    // (What Enter takes while searching is marked from the start.)
    let on = pk.at.or((searching && n > 0).then_some(0));
    let (mut close, mut picked, mut settings) = (esc, None, false);
    if enter {
        picked = on.map(|i| rows[i].clone());
        close = true;
    }

    let want = if away.is_some() { 104.0 } else { 12.0 + ROW * (n.max(1) as f32).min(SHOWN) };
    pk.tall = pk.tall.max(want);
    let list_h = tween(ctx, gid(("picker-h", pk.opened.to_bits())), pk.tall, 0.22, 0.0, EASE);
    let size = vec2(width, TABS + FIND + list_h + EFFORT);
    let screen = ctx.content_rect();
    let at = pos2(panel.left(), (trig.top() - 6.0 - size.y).max(screen.top() + 8.0));
    // .picker: pop .18s --ease from the bottom right.
    let (op, sc, dy) = pop(played(ctx, pk.opened, 0.18, EASE));
    let rect = Rect::from_min_size(at, size);
    egui::Area::new(gid("model-picker-popup")).order(egui::Order::Foreground).fixed_pos(at).constrain(false).show(ctx, |ui| {
        ui.set_opacity(op);
        let m = mark(ui);
        ui.allocate_rect(rect, Sense::click());
        let p = ui.painter().clone();
        widgets::card(&p, rect, 18.0, t.surface, Some(t.line2), &t.shadow_lg());
        let line = |y: f32| widgets::hline(&p, rect.left() + 1.0, rect.right() - 1.0, y, t.line);

        // ---- the tabs, and Settings
        let cy = rect.top() + TABS / 2.0;
        let cell = |i: usize| Rect::from_center_size(pos2(rect.left() + 12.0 + 18.0 + 42.0 * i as f32, cy), vec2(36.0, 34.0));
        for i in 0..=st.providers.list.len() {
            let r = cell(i);
            let who = i.checked_sub(1).map(|i| &st.providers.list[i]);
            let resp = ui.interact(r, gid(("picker-tab", i)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand).on_hover_text(who.map_or("Used lately", |p| p.name));
            let h = tb(ui, resp.id.with("hover"), resp.hovered(), 0.14, CSS_EASE);
            p.rect_filled(r, cr(10.0), alpha(t.bg2, h));
            let current = pk.tab == i && !searching;
            let mut ip = p.clone();
            match who {
                None => paint(&ip, icons::CLOCK3, r.center(), 19.0, if current { t.text } else { t.text2 }),
                Some(w) => {
                    if matches!(w.state, State::NotInstalled | State::SignedOut | State::NotSetUp) {
                        ip.multiply_opacity(0.4);
                    }
                    w.paint_mark(&ip, r.center(), 19.0, t);
                }
            }
            if resp.clicked() {
                (pk.tab, pk.at) = (i, None);
                pk.query.clear();
            }
        }
        // The line under the tab shown slides to it, and goes while searching.
        let ux = tween(ui.ctx(), gid("picker-under"), cell(pk.tab).center().x - rect.left(), 0.26, 0.0, EASE) + rect.left();
        let uk = tb(ui, gid("picker-under-on"), !searching, 0.16, EASE);
        let gear = Rect::from_center_size(pos2(rect.right() - 12.0 - 17.0, cy), vec2(34.0, 34.0));
        let resp = ui.interact(gear, gid("picker-settings"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand).on_hover_text("Agents and sign-ins");
        let h = tb(ui, resp.id.with("hover"), resp.hovered(), 0.14, CSS_EASE);
        p.rect_filled(gear, cr(10.0), alpha(t.bg2, h));
        paint(&p, icons::SETTINGS, gear.center(), 18.0, lerp_color(t.text2, t.text, h));
        settings |= resp.clicked();
        line(rect.top() + TABS);
        p.rect_filled(Rect::from_center_size(pos2(ux, rect.top() + TABS - 0.5), vec2(28.0, 2.5)), cr(1.5), alpha(t.accent, uk));

        // ---- the search
        let find = Rect::from_min_size(pos2(rect.left(), rect.top() + TABS), vec2(width, FIND));
        paint(&p, icons::SEARCH, pos2(find.left() + 14.0 + 9.0, find.center().y), 16.0, t.muted);
        let id = gid("picker-search");
        let field = Rect::from_min_max(pos2(find.left() + 42.0, find.top() + 2.0), pos2(find.right() - 14.0, find.bottom() - 2.0));
        let edit = egui::TextEdit::singleline(&mut pk.query)
            .id(id)
            .frame(egui::Frame::NONE)
            .font(sans(14.0, 440))
            .text_color(t.text)
            .hint_text(egui::RichText::new("Search all models…").color(t.muted).font(sans(14.0, 440)))
            .align(Align2::LEFT_CENTER)
            .margin(egui::Margin::ZERO);
        if ui.put(field, edit).changed() {
            pk.at = None;
        }
        if !close {
            ui.ctx().memory_mut(|m| m.request_focus(id));
        }
        line(find.bottom());

        // ---- the list
        let view = Rect::from_min_size(pos2(rect.left() + 6.0, find.bottom() + 6.0), vec2(width - 12.0, list_h - 12.0));
        if let Some((name, state)) = away {
            let (what, act) = match state {
                State::NotInstalled => (format!("{name} isn’t installed"), "Open Settings"),
                State::NotSetUp => ("OpenRouter, a gateway, or a model server of your own".into(), "Set it up in Settings"),
                _ if name == "Custom endpoint" => ("The endpoint needs a look".into(), "Open Settings"),
                _ => (format!("{name} isn’t signed in"), "Open Settings"),
            };
            put(&p, pos2(view.center().x, view.top() + 24.0), Align2::CENTER_CENTER, galley_elide(ui, &what, sans(13.5, 480), t.text2, view.width() - 24.0));
            settings |= widgets::Pill::new(act).height(32.0).show_at(ui, pos2(view.center().x, view.top() + 60.0), Align2::CENTER_CENTER).clicked();
        } else if rows.is_empty() {
            let none = if searching { "No model matches" } else { "Looking for its models…" };
            put(&p, pos2(view.center().x, view.top() + ROW / 2.0), Align2::CENTER_CENTER, galley(ui, none, sans(13.5, 480), t.muted));
        }
        let mut lui = widgets::child(ui, view, "picker-list");
        let area = egui::ScrollArea::vertical().id_salt(("picker-scroll", pk.tab, searching)).auto_shrink([false, false])
            // (Half a row at the foot says there are more; a bar would take the rows' right edge.)
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden);
        area.show(&mut lui, |ui| {
            for (i, model) in rows.iter().enumerate() {
                let (r, resp) = ui.allocate_exact_size(vec2(view.width(), ROW), Sense::click());
                if i + 1 < rows.len() {
                    ui.add_space(-ui.spacing().item_spacing.y);
                }
                let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
                if on == Some(i) && (down || up) {
                    ui.scroll_to_rect(r, None);
                }
                let current = *model == st.model;
                let lit = resp.hovered() || on == Some(i);
                let p = ui.painter();
                if current || lit {
                    p.rect_filled(r.shrink2(vec2(0.0, 1.0)), cr(11.0), match (t.dark, lit) {
                        (true, true) => t.line2,
                        (false, true) | (true, false) => t.bg3,
                        (false, false) => t.bg2,
                    });
                }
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
                    close = true;
                }
            }
        });

        // ---- the effort
        let top = rect.bottom() - EFFORT;
        line(top);
        put(&p, pos2(rect.left() + 16.0, top + 18.0), Align2::LEFT_CENTER, galley(ui, "Effort", sans(12.5, 560), t.text2));
        let (efforts, now_id) = (st.efforts(), st.effort_now());
        let track = Rect::from_min_size(pos2(rect.left() + 12.0, top + 34.0), vec2(width - 24.0, 36.0));
        p.rect(track, cr(18.0), t.bg2, Stroke::new(1.0, t.line), StrokeKind::Inside);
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
            p.rect(thumb, cr(14.0), t.surface, Stroke::new(1.0, t.line2), StrokeKind::Inside);
        }
        for (i, ((id, word), r)) in efforts.iter().zip(&names).zip(&cells).enumerate() {
            let resp = ui.interact(*r, gid(("picker-effort", id)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
            let h = tb(ui, resp.id.with("hover"), Some(i) == sel || resp.hovered(), 0.16, EASE);
            put(&p, r.center(), Align2::CENTER_CENTER, galley(ui, word.as_str(), font.clone(), lerp_color(t.text2, t.text, h)));
            if resp.clicked() {
                st.pick(st.model.clone(), id.to_string());
            }
        }
        transform_since(ui, m, rect.max, sc, vec2(0.0, dy));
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
    }
    if settings {
        st.open_settings = true;
        close = true;
    }
    if close {
        // Back to writing.
        ctx.memory_mut(|m| m.request_focus(gid("composer-text")));
    } else {
        st.picker = Some(pk);
    }
}

// ---------------------------------------------------------------- ContextMeter.svelte

const PARTS: [(&str, u32); 6] = [
    ("System prompt", 0x8e8f99),
    ("Tool definitions", 0x8b5cf6),
    ("Your messages", 0x3b82f6),
    ("Images", 0xf59e0b),
    ("Replies & tool calls", 0x10b981),
    ("Tool results", 0x06b6d4),
];

/// The breakdown popover, right-aligned to the panel above the meter. Returns
/// true when it should close.
#[allow(clippy::too_many_arguments)]
fn context_popup(st: &ChatState, ctx: &egui::Context, t: &Theme, now: f64, opened: f64, anchor: Pos2, width: f32, meter: Rect, design: u32, current: Option<u64>) -> bool {
    let age = (now - opened) as f32;
    // .pop: pop .22s --ease from the bottom right; it closes at once.
    let (op, sc, dy) = pop(played(ctx, opened, 0.22, EASE));
    let window = st.providers.of(&st.model).window;
    let parts = context_parts(st, design, current);
    let used: f32 = parts.iter().sum();
    let available = (window - used).max(0.0);
    let resp = egui::Area::new(gid("context-popover")).order(egui::Order::Foreground).pivot(Align2::RIGHT_BOTTOM).fixed_pos(anchor).constrain(false).show(ctx, |ui| {
        ui.set_opacity(op);
        let m = mark(ui);
        let foot = lh(ui, "Ploceus trims older images and tool output as the chat grows.", sans(12.0, 400), t.text2, width - 2.0 - 32.0 - 14.0 - 8.0, 17.4);
        // li: padding 5px 1px, 13px / 19.5.
        let li = 29.5;
        let h = 1.0 + 102.0 + 1.0 + 9.0 + li * 6.0 + 9.0 + 1.0 + 43.5 + 1.0 + 24.0 + foot.size().y + 1.0;
        let (rect, _) = ui.allocate_exact_size(vec2(width, h), Sense::click());
        let p = ui.painter().clone();
        widgets::card(&p, rect, 20.0, t.surface, None, &t.shadow_lg());
        let l = rect.left() + 1.0;
        // .top: padding 18px 16px 16px; a 68px conic chart with a 54px hole.
        let track = mix(t.text, 0.10, t.surface);
        let cc = pos2(l + 16.0 + 34.0, rect.top() + 1.0 + 18.0 + 34.0);
        let total = window.max(used);
        arc(&p, cc, 30.5, 7.0, 0.0, TAU, track, false);
        let mut acc = 0.0;
        for ((_, col), tokens) in PARTS.iter().zip(parts) {
            if tokens <= 0.0 {
                continue;
            }
            let a0 = acc / total * TAU;
            acc += tokens;
            arc(&p, cc, 30.5, 7.0, a0, (acc / total * TAU).max(a0 + 0.012), hex(*col), false);
        }
        let share = used / window;
        let lvl = if share >= 0.9 { t.bad } else if share >= 0.7 { t.warn } else { t.text };
        put(&p, cc, Align2::CENTER_CENTER, galley_ls(ui, &pct(used, window), sans(17.0, 710), lvl, -0.5 / 17.0));
        let tx = l + 16.0 + 68.0 + 14.0;
        let ty = cc.y - 65.5 / 2.0;
        put(&p, pos2(tx, ty + 12.0), Align2::LEFT_CENTER, galley_ls(ui, "Context window", sans(16.0, 700), t.text, -0.35 / 16.0));
        put(&p, pos2(tx, ty + 26.0 + 9.75), Align2::LEFT_CENTER, galley(ui, format!("{} of {} tokens used", compact(used), compact(window)), sans(13.0, 520), t.text));
        put(&p, pos2(tx, ty + 26.0 + 19.5 + 2.0 + 9.0), Align2::LEFT_CENTER, galley(ui, format!("{} · Estimated", st.model_label()), sans(12.0, 400), t.text2));
        // ul: margin 0 16px, padding-top 9, a rule above.
        let ul_l = l + 16.0;
        let ul_r = rect.right() - 1.0 - 16.0;
        let mut y = rect.top() + 1.0 + 102.0;
        widgets::hline(&p, ul_l, ul_r, y + 0.5, t.line);
        y += 1.0 + 9.0;
        // grid 9px | 1fr | auto | 38px, gap 9.
        let row = |y: f32, h: f32, color: Color32, label: &str, n: &str, pc: &str, zero: bool, free: bool| {
            let cy = y + h / 2.0;
            let x = ul_l + 1.0;
            p.circle_filled(pos2(x + 4.5, cy), 4.5, if zero { alpha(color, 0.45) } else { color });
            let fg = if zero { t.text2 } else { t.text };
            let wt = if free { 650 } else { 510 };
            put(&p, pos2(x + 9.0 + 9.0, cy), Align2::LEFT_CENTER, galley(ui, label, sans(13.0, wt), fg));
            put(&p, pos2(ul_r - 1.0, cy), Align2::RIGHT_CENTER, galley(ui, pc, sans(13.0, wt), t.text2));
            put(&p, pos2(ul_r - 1.0 - 38.0 - 9.0, cy), Align2::RIGHT_CENTER, galley(ui, n, sans(13.0, if free { 650 } else { 630 }), fg));
        };
        for ((label, col), tokens) in PARTS.iter().zip(parts) {
            row(y, li, hex(*col), label, &compact(tokens), &pct(tokens, window), tokens <= 0.0, false);
            y += li;
        }
        // .free: border-top, margin-top 9, padding-block 12.
        y += 9.0;
        widgets::hline(&p, ul_l, ul_r, y + 0.5, t.line);
        y += 1.0;
        row(y, 43.5, track, "Available", &compact(available), &pct(available, window), false, true);
        y += 43.5;
        // .foot: padding 12px 16px, bg-1, a rule above.
        let fr = Rect::from_min_max(pos2(rect.left() + 1.0, y), pos2(rect.right() - 1.0, rect.bottom() - 1.0));
        p.rect_filled(fr, corners(false, true, 19), t.bg1);
        widgets::hline(&p, fr.left(), fr.right(), y + 0.5, t.line);
        paint(&p, icons::INFO, pos2(fr.left() + 16.0 + 7.0, y + 1.0 + 12.0 + 2.0 + 7.0), 14.0, t.text2);
        p.galley(pos2(fr.left() + 16.0 + 14.0 + 8.0, y + 1.0 + 12.0), foot, t.text2);
        p.rect_stroke(rect, cr(20.0), Stroke::new(1.0, t.line2), StrokeKind::Inside);
        transform_since(ui, m, rect.max, sc, vec2(0.0, dy));
    });
    let full = resp.response.rect;
    let away = age > 0.05 && ctx.input(|i| i.pointer.any_pressed()) && ctx.pointer_interact_pos().is_some_and(|q| !full.contains(q) && !meter.contains(q));
    away || ctx.input(|i| i.key_pressed(egui::Key::Escape))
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

    #[test]
    fn waiting_messages_stay_last_and_go_in_order() {
        use super::*;
        let user = |id: u64, steer| Item::User { id, text: format!("m{id}"), attachments: vec![].into(), steer };
        let mut st = ChatState::default();
        let items = vec![user(1, None), user(2, Some("queued")), user(3, Some("queued"))];
        st.design(7).threads.push(Thread { id: 9, title: "t".into(), period: String::new(), when: String::new(), stamp: 0.0, items, session: None, used: None });
        st.design(7).current = Some(9);
        st.run = Some(Run { design: 7, thread: 9, started: 0.0, stage: 0, live: true });
        // What the turn adds goes above them, and they are not part of what was said.
        let th = st.thread_mut((7, 9)).unwrap();
        th.items.push(Item::Assistant { id: 4, text: "ok".into() });
        queued_last(&mut th.items);
        assert_eq!(th.items.iter().map(item_id).collect::<Vec<_>>(), [1, 4, 2, 3]);
        assert_eq!(history(&th.items), "User: m1\n\nAssistant: ok");
        st.end_run((7, 9), 5.0, None);
        assert!(st.alerts.is_empty(), "not done while one waits");
        assert_eq!((st.unqueue((7, 9), None).as_deref(), st.unqueue((7, 9), Some(3)).as_deref(), st.unqueue((7, 9), None)), (Some("m2"), Some("m3"), None));
        st.run = Some(Run { design: 7, thread: 9, started: 0.0, stage: 0, live: true });
        st.end_run((7, 9), 5.0, None);
        assert!(matches!(&st.alerts[..], [Alert { chime: Chime::Done, .. }]));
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
    fn tool_runs_group() {
        use super::{Item, Seg, Status};
        let tool = |id, name: &'static str, detail: &str| Item::Tool { id, name, label: String::new(), detail: detail.into(), status: Status::Done, writing: false, args: None, output: None, error: false, built: None };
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
                Seg::Worked { .. } => "worked".into(),
            })
            .collect();
        assert_eq!(shape, ["group [0, 1]", "item 2", "group [3, 4, 5]", "item 6", "edit 7"]);
        // A shell command that builds has a card, the newest of its run.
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
                Seg::Worked { .. } => "worked".into(),
            })
            .collect();
        assert_eq!(shape, ["build 0 of 1", "item 1", "group [2, 3, 4]", "build 5 of 3", "group [6]"]);
        assert_eq!(super::summary(&items, &[0, 1]), "Read 2 files");
        // A finished turn folds its work; its reply, your messages and notices stay in view.
        fn show(segs: &[Seg]) -> Vec<String> {
            segs.iter()
                .map(|s| match s {
                    Seg::Item(i) => format!("{i}"),
                    Seg::Explore { tools, .. } => format!("group {tools:?}"),
                    Seg::Edit(i) => format!("edit {i}"),
                    Seg::Build { item, .. } => format!("build {item}"),
                    Seg::Worked { inner, .. } => format!("worked ({})", show(inner).join(", ")),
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
        assert_eq!(shape(&turn), ["0", "worked (1, 2, group [3, 4])", "5", "7", "8"], "the turn under way is not folded");
        assert_eq!(shape(&[user(1), say(2), end(3, false)]), ["0", "1"], "no work, no line");
        assert_eq!(shape(&[user(1), read(2), user(3), think(4), say(5), user(6), end(7, false)]), ["0", "2", "worked (group [1], 3)", "4", "5"], "a message sent meanwhile");
        let oops = Item::Notice { id: 9, text: "d".into(), error: true };
        assert_eq!(shape(&[user(1), read(2), oops, end(3, false)]), ["0", "worked (group [1])", "2"], "an error");
        assert_eq!(shape(&[user(1), say(2), read(3), end(4, true)]), ["0", "1", "worked (group [2])"], "stopped after its last words");
        assert_eq!(shape(&[user(1), end(2, true)]), ["0", "worked ()"], "stopped at once");
        assert_eq!(super::summary(&items, &[3, 4, 5]), "Edited design.weave, built it 2 times");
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
        let th = super::Thread { id: 7, title: String::new(), period: String::new(), when: String::new(), stamp: 0.0, items: vec![], session: None, used: None };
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
    fn a_build_gets_its_result() {
        use super::Built;
        use serde_json::json;
        let mut st = super::ChatState { providers: crate::providers::Providers::new(true), ..Default::default() };
        let key = (1, 7);
        let th = super::Thread { id: 7, title: String::new(), period: String::new(), when: String::new(), stamp: 0.0, items: vec![], session: None, used: Some(1) };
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
