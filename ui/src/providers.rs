//! The coding agents Ploceus can work with: Claude Code, Codex and Antigravity, each the CLI the
//! user installed, on the user's own sign-in. What is installed, signed in and offered comes from
//! the CLIs themselves, through a sidecar of its own (`ui/agent/ploceus_agent.py`, `providers`);
//! signing in runs the CLI's own sign-in. Ploceus never sees a password or keeps a token.
//! A custom endpoint (`endpoint.rs`) is the fourth: an address and its key, run through one of them.
//!
//! `Providers` lives in the chat's state (`chat.rs`), which picks its models from it. Settings
//! and the tour draw it with [`rows`].

use egui::{Align2, Color32, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use serde_json::{Value, json};

use crate::agent;
use crate::endpoint::{self, Endpoint};
use crate::icons;
use crate::theme::{Theme, sans};
use crate::widgets::{self, Pill, cr, galley, galley_elide, put};

/// The custom endpoint's id.
pub const ENDPOINT: &str = "endpoint";

pub struct Model {
    /// "<provider>:<the CLI's name for it>", as the sidecar takes it.
    pub id: String,
    pub label: String,
    /// The CLI's own first choice.
    pub default: bool,
    /// The efforts it can run with; none where its CLI does not say.
    pub efforts: Option<Vec<String>>,
    /// The effort it runs with when none is asked for, where the CLI says.
    pub usual_effort: Option<String>,
}

/// A model's line, and how new it is in it, from its name alone: "Opus 5.6" is 5.6 of "opus",
/// "GPT-6.2-Sol" 6.2 of "gpt sol", "qwen3-coder" 3 of "qwen coder". A date tells two of one version
/// apart ("claude-haiku-4-5-20251001"). A size stays with the line: "llama-3.1-8b" is not a
/// "llama-3.1-70b".
fn line_of(name: &str) -> (String, Vec<u32>, Vec<u32>) {
    let (mut line, mut version, mut date): (Vec<String>, Vec<u32>, Vec<u32>) = Default::default();
    // (The version is the first run of numbers: what comes after it is another thing's.)
    let (mut open, mut dated) = (true, false);
    for word in name.to_lowercase().split(|c: char| !c.is_alphanumeric() && c != '.').map(|w| w.trim_matches('.')).filter(|w| !w.is_empty()) {
        let at = word.find(|c: char| c.is_ascii_digit()).unwrap_or(word.len());
        let (letters, digits) = word.split_at(at);
        let numbers: Option<Vec<u32>> = digits.split('.').map(|n| n.parse().ok()).collect();
        match numbers {
            // (A day or a month after a year.)
            Some(n) if letters.is_empty() && (dated && n.len() == 1 && n[0] < 100 || digits.len() >= 4 && n.len() == 1) => {
                date.extend(n);
                dated = true;
            }
            Some(n) if open && (letters.is_empty() || version.is_empty()) => {
                version.extend(n);
                if !letters.is_empty() && letters != "v" {
                    line.push(letters.into());
                }
            }
            _ => {
                open &= version.is_empty();
                dated = false;
                if !matches!(word, "preview" | "latest" | "beta" | "experimental" | "exp") {
                    line.push(word.into());
                }
            }
        }
    }
    (line.join(" "), version, date)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum State {
    /// Not heard from yet.
    Checking,
    NotInstalled,
    SignedOut,
    /// A custom endpoint there is none of yet.
    NotSetUp,
    Ready,
}

pub struct Provider {
    pub id: &'static str,
    pub name: &'static str,
    /// What the CLI is called, where the user has to know it.
    product: &'static str,
    /// The company's mark (`brands`) and whether it is in colour or tinted like text.
    mark: (&'static str, bool),
    pub state: State,
    /// It could be used when it was last heard from.
    known: bool,
    version: String,
    account: String,
    problem: String,
    install: String,
    pub models: Vec<Model>,
}

impl Provider {
    /// It can be used: signed in, and not found otherwise while it is asked again.
    pub fn connected(&self) -> bool {
        self.state == State::Ready || self.state == State::Checking && self.known
    }

    pub fn paint_mark(&self, p: &egui::Painter, at: egui::Pos2, size: f32, t: &Theme) {
        let icon = if self.id == ENDPOINT { icons::icon(self.mark.0) } else { icons::brand(self.mark.0) };
        icons::paint(p, icon, at, size, if self.mark.1 { Color32::WHITE } else { t.text });
    }
}

/// The endpoint being typed in.
#[derive(Default)]
struct Form {
    url: String,
    key: String,
    models: String,
    via: usize,
    saved: Option<Endpoint>,
    error: String,
}

const VIA: [(&str, &str); 2] = [("claude", "Claude Code"), ("codex", "Codex")];

/// A sign-in under way in the browser.
struct Login {
    provider: &'static str,
    url: String,
    takes_code: bool,
    code: String,
    sent: bool,
}

pub struct Providers {
    pub list: Vec<Provider>,
    session: Option<agent::Session>,
    /// Commands for the sidecar, sent once it runs.
    queue: Vec<Value>,
    login: Option<Login>,
    form: Option<Form>,
    /// The last sign-in's or the setup's problem: (provider, or none for all; what to say).
    error: Option<(Option<&'static str>, String)>,
    asked: bool,
    /// Signed in just now: the chats' agents start again with it.
    pub changed: bool,
    /// Screenshot scenes have fixed ones.
    fake: bool,
    /// What those that can be used said last, by provider: kept for the next start, so that there
    /// are models to pick from before the CLIs have answered.
    heard: serde_json::Map<String, Value>,
}

fn heard_file() -> Option<std::path::PathBuf> {
    crate::app::config_dir().map(|d| d.join("models.json"))
}

impl Providers {
    pub fn new(fake: bool) -> Self {
        let p = |id, name, product, mark, models: &[(&str, &str)]| Provider {
            id,
            name,
            product,
            mark,
            state: State::Checking,
            known: false,
            version: String::new(),
            account: String::new(),
            problem: String::new(),
            install: String::new(),
            // Until its CLI says what it offers.
            models: models.iter().enumerate().map(|(i, (m, l))| Model { id: format!("{id}:{m}"), label: l.to_string(), default: i == 0, efforts: None, usual_effort: None }).collect(),
        };
        let mut s = Self {
            list: vec![
                p("claude", "Claude", "Claude Code", (crate::brands::CLAUDE_COLOR, true), &[("sonnet", "Sonnet"), ("opus", "Opus")]),
                p("codex", "Codex", "Codex", (crate::brands::OPENAI, false), &[("", "Codex default")]),
                p("antigravity", "Antigravity", "Antigravity CLI", (crate::brands::GOOGLE_COLOR, true), &[("", "Antigravity default")]),
                p(ENDPOINT, "Custom endpoint", "", (icons::SERVER, false), &[]),
            ],
            session: None,
            queue: vec![],
            login: None,
            form: None,
            error: None,
            asked: false,
            changed: false,
            fake,
            heard: Default::default(),
        };
        if !fake && !cfg!(test) {
            s.recall(heard_file().and_then(|f| serde_json::from_str(&std::fs::read_to_string(f).ok()?).ok()).unwrap_or_default());
        }
        if fake || endpoint::load().is_none() {
            s.list[3].state = State::NotSetUp;
        }
        if fake {
            // (`PLOCEUS_AGENTS=none` or `all`: how many of them are signed in.)
            let agents = std::env::var("PLOCEUS_AGENTS").unwrap_or_default();
            for ev in [
                json!({"type": "provider", "id": "claude", "installed": true, "version": "2.1.356", "signed_in": agents != "none", "account": "Claude Max",
                       "models": [{"id": "opus", "resolved": "claude-opus-5-5", "efforts": ["low", "medium", "high", "xhigh", "max"]},
                                  {"id": "sonnet", "resolved": "claude-sonnet-5-5", "default": true, "efforts": ["low", "medium", "high", "xhigh", "max"]},
                                  {"id": "haiku", "resolved": "claude-haiku-5-5", "efforts": []}]}),
                json!({"type": "provider", "id": "codex", "installed": true, "version": "0.179.0", "signed_in": agents == "all", "account": "ChatGPT Plus",
                       "models": [{"id": "gpt-6-luna", "label": "GPT-6-Luna", "default": true}, {"id": "gpt-6-sol", "label": "GPT-6-Sol"}]}),
                json!({"type": "provider", "id": "antigravity", "installed": false, "install": "https://antigravity.google"}),
            ] {
                s.apply(&ev);
            }
        }
        s
    }

    /// Start from what was heard the last time, till the CLIs say how it is now.
    fn recall(&mut self, heard: serde_json::Map<String, Value>) {
        self.heard = heard.clone();
        for ev in heard.values() {
            self.apply(ev);
        }
        for p in self.list.iter_mut().filter(|p| p.state != State::NotSetUp) {
            p.state = State::Checking;
        }
    }

    fn at(&mut self, id: &str) -> Option<&mut Provider> {
        self.list.iter_mut().find(|p| p.id == id)
    }

    /// The provider a model id belongs to.
    pub fn of(&self, model: &str) -> &Provider {
        let id = model.split(':').next().unwrap_or("");
        self.list.iter().find(|p| p.id == id).unwrap_or(&self.list[0])
    }

    /// A model's name for people, by its full id or by the CLI's own name for it.
    pub fn label(&self, model: &str) -> Option<&str> {
        self.list.iter().flat_map(|p| &p.models).find(|m| m.id == model || m.id.split_once(':').is_some_and(|(_, m)| m == model)).map(|m| m.label.as_str())
    }

    pub fn model(&self, id: &str) -> Option<&Model> {
        self.list.iter().flat_map(|p| &p.models).find(|m| m.id == id)
    }

    /// The models that can be used now whose name, maker or id has every word of `query`; those
    /// whose name starts with it first.
    pub fn search(&self, query: &str) -> Vec<&Model> {
        let q = query.trim().to_lowercase();
        let mut found: Vec<&Model> = self
            .list
            .iter()
            .filter(|p| p.connected())
            .flat_map(|p| p.models.iter().map(move |m| (m, format!("{} {} {} {}", m.label, p.name, p.product, m.id).to_lowercase())))
            .filter(|(_, text)| q.split_whitespace().all(|w| text.contains(w)))
            .map(|(m, _)| m)
            .collect();
        found.sort_by_key(|m| !m.label.to_lowercase().starts_with(&q));
        found
    }

    /// Of these models, by id, those that a later one among them of the same line has replaced. (One
    /// whose name has no version replaces none and is not replaced.)
    pub fn replaced(&self, ids: &[String]) -> Vec<bool> {
        let of: Vec<_> = ids.iter().map(|id| (self.of(id).id, line_of(self.label(id).unwrap_or(id)))).collect();
        let mut newest = std::collections::HashMap::new();
        for (who, (line, version, date)) in &of {
            let top = newest.entry((who, line)).or_insert((version, date));
            *top = (*top).max((version, date));
        }
        of.iter().map(|(who, (line, version, date))| !version.is_empty() && (version, date) < newest[&(who, line)]).collect()
    }

    /// The model to start with when the user has picked none: the first signed-in CLI's own.
    pub fn first_choice(&self) -> Option<&str> {
        let p = self.list.iter().find(|p| p.connected())?;
        p.models.iter().find(|m| m.default).or(p.models.first()).map(|m| m.id.as_str())
    }

    /// Some have not said yet whether they can be used.
    pub fn checking(&self) -> bool {
        self.list.iter().any(|p| p.state == State::Checking)
    }

    /// The model can be used: its provider is connected and offers it.
    pub fn has(&self, model: &str) -> bool {
        self.of(model).connected() && self.model(model).is_some()
    }

    pub fn any_ready(&self) -> bool {
        self.list.iter().any(|p| p.state == State::Ready)
    }

    /// Ask the CLIs, the first time it is wanted.
    pub fn want(&mut self) {
        if !self.asked {
            self.refresh(None);
        }
    }

    /// The same, and again while none can be used: one may have been signed in to since.
    pub fn want_one(&mut self) {
        if !self.asked || !self.checking() && !self.list.iter().any(Provider::connected) {
            self.refresh(None);
        }
    }

    /// Ask the CLIs again (one, or all).
    pub fn refresh(&mut self, only: Option<&'static str>) {
        if self.fake {
            return;
        }
        self.asked = true;
        self.error = None;
        if endpoint::load().is_none() {
            self.list[3].state = State::NotSetUp;
            self.list[3].models.clear();
            self.list[3].known = false;
        } else if only.is_none_or(|o| o == ENDPOINT) && self.list[3].state == State::NotSetUp {
            self.list[3].state = State::Checking;
        }
        for p in self.list.iter_mut().filter(|p| only.is_none_or(|o| o == p.id) && p.state != State::NotSetUp) {
            p.state = State::Checking;
        }
        self.queue.push(match only {
            Some(id) => json!({"type": "providers", "only": id}),
            None => json!({"type": "providers"}),
        });
    }

    fn sign_in(&mut self, id: &'static str) {
        self.error = None;
        self.login = Some(Login { provider: id, url: String::new(), takes_code: false, code: String::new(), sent: false });
        self.queue.push(json!({"type": "login", "provider": id}));
    }

    pub fn poll(&mut self, ctx: &egui::Context) {
        if self.fake || (self.session.is_none() && self.queue.is_empty()) {
            return;
        }
        if self.session.is_none() {
            match agent::setup() {
                agent::Setup::Ready => match agent::Session::start(ctx) {
                    Ok(s) => self.session = Some(s),
                    Err(e) => self.give_up(e),
                },
                agent::Setup::Missing => agent::ensure_setup(ctx),
                agent::Setup::Installing(_) => ctx.request_repaint_after(std::time::Duration::from_millis(400)),
                agent::Setup::Failed(e) => self.give_up(e),
            }
        }
        let Some(s) = &mut self.session else { return };
        for m in self.queue.drain(..) {
            s.send(&m);
        }
        for ev in s.poll() {
            if ev["type"] == "login" && ev["open"] == true {
                if let Some(url) = ev["url"].as_str() {
                    ctx.open_url(egui::OpenUrl::new_tab(url));
                }
            }
            self.apply(&ev);
        }
        // Nothing left to ask: the sidecar ends, and starts again when wanted.
        if self.queue.is_empty() && self.login.is_none() && self.list.iter().all(|p| p.state != State::Checking) {
            self.session = None;
        }
    }

    /// The sidecar cannot run: say so, and try again when asked to.
    fn give_up(&mut self, why: String) {
        self.queue.clear();
        self.login = None;
        self.session = None;
        self.error = Some((None, why));
        for p in &mut self.list {
            if p.state == State::Checking {
                (p.state, p.known) = (State::SignedOut, false);
            }
        }
    }

    fn apply(&mut self, ev: &Value) {
        let text = |k: &str| ev[k].as_str().unwrap_or("").to_string();
        match ev["type"].as_str().unwrap_or("") {
            "provider" => {
                let Some(p) = self.at(&text("id")) else { return };
                if p.id == ENDPOINT && ev["installed"] == false {
                    (p.state, p.known) = (State::NotSetUp, false);
                    return;
                }
                p.state = match (ev["installed"].as_bool(), ev["signed_in"].as_bool()) {
                    (Some(false), _) => State::NotInstalled,
                    (_, Some(true)) => State::Ready,
                    _ => State::SignedOut,
                };
                p.known = p.state == State::Ready;
                (p.version, p.account, p.problem, p.install) = (text("version"), text("account"), text("problem"), text("install"));
                let models: Vec<Model> = ev["models"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|m| {
                        let label = m["resolved"].as_str().map(crate::chat::model_name).or(m["label"].as_str().map(String::from))?;
                        Some(Model { id: format!("{}:{}", p.id, m["id"].as_str()?), label,
                            default: m["default"] == true,
                            efforts: m["efforts"].as_array().map(|e| e.iter().filter_map(|e| e.as_str().map(String::from)).collect()),
                            usual_effort: m["default_effort"].as_str().map(String::from),
                        })
                    })
                    .collect();
                if !models.is_empty() {
                    p.models = models;
                }
                let (id, ready) = (p.id, p.known);
                self.hear(id, ready.then_some(ev));
            }
            "login" => {
                let Some(l) = self.login.as_mut().filter(|l| ev["provider"] == l.provider) else { return };
                match ev["state"].as_str().unwrap_or("") {
                    "waiting" => (l.url, l.takes_code) = (text("url"), ev["takes_code"] == true),
                    "done" => {
                        self.login = None;
                        self.changed = true;
                    }
                    "failed" => {
                        self.error = Some((Some(l.provider), text("message")));
                        self.login = None;
                    }
                    "cancelled" => self.login = None,
                    _ => {}
                }
            }
            "exit" => self.give_up("Ploceus's agent helper stopped. Check again.".into()),
            _ => {}
        }
    }

    /// Keep what a provider said: its models, and nothing of whose account it is.
    fn hear(&mut self, id: &str, ev: Option<&Value>) {
        // (The endpoint's are in its own file.)
        if self.fake || id == ENDPOINT {
            return;
        }
        let new = ev.map(|ev| json!({"type": "provider", "id": id, "installed": true, "signed_in": true, "models": ev["models"]}));
        if self.heard.get(id) == new.as_ref() {
            return;
        }
        match new {
            Some(new) => self.heard.insert(id.into(), new),
            None => self.heard.remove(id),
        };
        if !cfg!(test)
            && let Some(f) = heard_file()
        {
            let _ = f.parent().map(std::fs::create_dir_all);
            let _ = std::fs::write(f, Value::Object(self.heard.clone()).to_string());
        }
    }

    /// What a provider's second line says, and whether it is a problem.
    fn line(&self, p: &Provider) -> (String, bool) {
        if let Some(l) = self.login.as_ref().filter(|l| l.provider == p.id) {
            let s = match (l.url.is_empty(), l.sent) {
                (_, true) => "Finishing the sign-in…",
                (true, _) => "Opening the sign-in page…",
                _ => "Finish signing in in your browser.",
            };
            return (s.into(), false);
        }
        if let Some((_, e)) = self.error.as_ref().filter(|(id, _)| id.is_none_or(|id| id == p.id)) {
            return (e.clone(), true);
        }
        if !p.problem.is_empty() {
            return (p.problem.clone(), true);
        }
        match p.state {
            State::Checking => ("Checking…".into(), false),
            State::NotSetUp => ("OpenRouter, a gateway, or a model server of your own".into(), false),
            _ if p.id == ENDPOINT => (format!("{} · {} model{}", p.account, p.models.len(), if p.models.len() == 1 { "" } else { "s" }), false),
            State::NotInstalled => (format!("{} isn't installed", p.product), false),
            State::SignedOut => (format!("{} {} · Not signed in", p.product, p.version), false),
            State::Ready => (format!("{} {} · {}", p.product, p.version, p.account), false),
        }
    }
}

const ROW: f32 = 54.0;
const CODE: f32 = 46.0;
const FORM: f32 = 36.0 * 3.0 + 8.0 * 3.0 + 26.0 + 14.0 + 20.0 + 32.0 + 8.0;

/// How tall [`rows`] is now, with a sign-in's field for its code or the endpoint's form.
pub fn height(s: &Providers) -> f32 {
    // (The endpoint's form has the place to itself.)
    ROW * if s.form.is_some() { 1.0 } else { s.list.len() as f32 } + if s.login.as_ref().is_some_and(|l| l.takes_code && s.form.is_none()) { CODE } else { 0.0 } + if s.form.is_some() { FORM } else { 0.0 }
}

/// The providers one under another: mark, name, how it stands, and what to do about it.
pub fn rows(ui: &mut Ui, r: Rect, s: &mut Providers, t: &Theme) {
    s.want();
    let p = ui.painter().clone();
    let mut y = r.top();
    let (mut sign_in, mut again, mut cancel, mut send, mut edit) = (None, None, false, false, false);
    for i in 0..s.list.len() {
        if s.form.is_some() && s.list[i].id != ENDPOINT {
            continue;
        }
        let (line, bad) = s.line(&s.list[i]);
        let it = &s.list[i];
        let cy = y + ROW / 2.0;
        if y > r.top() {
            widgets::hline(&p, r.left(), r.right(), y, t.line);
        }
        it.paint_mark(&p, pos2(r.left() + 10.0, cy), 20.0, t);
        // What can be done, from the right.
        let mut right = r.right();
        let mut button = |ui: &mut Ui, pill: Pill| {
            let resp = pill.height(30.0).show_at(ui, pos2(right, cy), Align2::RIGHT_CENTER);
            right = resp.rect.left() - 8.0;
            resp.clicked()
        };
        let login = s.login.as_ref().filter(|l| l.provider == it.id);
        if let Some(l) = login {
            cancel |= button(ui, Pill::new("Cancel").ghost());
            if !l.url.is_empty() && !l.sent && button(ui, Pill::new("Open page").icon_right(icons::EXTERNAL_LINK)) {
                ui.ctx().open_url(egui::OpenUrl::new_tab(&l.url));
            }
        } else {
            match it.state {
                State::Checking => {
                    widgets::spinner(ui, pos2(right - 10.0, cy), 16.0, t.muted);
                    right -= 28.0;
                }
                _ if it.id == ENDPOINT && s.form.is_some() => {}
                State::NotSetUp => edit |= button(ui, Pill::new("Set up")),
                State::Ready => {
                    icons::paint(&p, icons::CIRCLE_CHECK, pos2(right - 10.0, cy), 18.0, t.ok);
                    right -= 28.0;
                    if it.id == ENDPOINT {
                        right -= 4.0;
                        let resp = Pill::new("Edit").ghost().height(30.0).show_at(ui, pos2(right, cy), Align2::RIGHT_CENTER);
                        right = resp.rect.left() - 8.0;
                        edit |= resp.clicked();
                    }
                }
                State::SignedOut if it.id == ENDPOINT => {
                    edit |= button(ui, Pill::new("Edit"));
                    if button(ui, Pill::new("Check again").ghost()) {
                        again = Some(it.id);
                    }
                }
                State::NotInstalled => {
                    if !it.install.is_empty() && button(ui, Pill::new("Install").icon_right(icons::EXTERNAL_LINK)) {
                        ui.ctx().open_url(egui::OpenUrl::new_tab(&it.install));
                    }
                    if button(ui, Pill::new("Check again").ghost()) {
                        again = Some(it.id);
                    }
                }
                State::SignedOut if bad => {
                    if button(ui, Pill::new("Check again")) {
                        again = Some(it.id);
                    }
                }
                State::SignedOut => {
                    // (One at a time: each opens a page in the browser.)
                    if button(ui, Pill::new("Sign in").primary().enabled(s.login.is_none())) {
                        sign_in = Some(it.id);
                    }
                }
            }
        }
        let x = r.left() + 34.0;
        let room = (right - 8.0 - x).max(40.0);
        put(&p, pos2(x, cy - 9.0), Align2::LEFT_CENTER, galley(ui, it.name, sans(14.0, 620), t.text));
        let g = galley_elide(ui, &line, sans(12.5, 440), if bad { t.bad } else { t.text2 }, room);
        let lr = put(&p, pos2(x, cy + 10.0), Align2::LEFT_CENTER, g);
        ui.interact(lr, ui.scope_id().with(("provider-line", i)), Sense::hover()).on_hover_text(line);
        y += ROW;
        if let Some(l) = s.login.as_mut().filter(|l| l.takes_code && l.provider == s.list[i].id) {
            let pill = Pill::new("Continue").primary().height(34.0).enabled(!l.code.trim().is_empty() && !l.sent);
            let b = pill.show_at(ui, pos2(r.right(), y + 17.0), Align2::RIGHT_CENTER);
            let field = Rect::from_min_max(pos2(x, y), pos2(b.rect.left() - 8.0, y + 34.0));
            send = b.clicked() | text_field(ui, field, "provider-code", &mut l.code, "If the page shows a code, paste it here", false, t);
            y += CODE;
        }
    }
    if edit {
        let saved = endpoint::load();
        let e = saved.clone().unwrap_or_default();
        s.form = Some(Form { url: e.url, models: e.models.join(", "), via: usize::from(e.via == "codex"), saved, ..Form::default() });
    }
    if let Some(done) = s.form.as_mut().and_then(|f| form(ui, Rect::from_min_max(pos2(r.left() + 34.0, y), pos2(r.right(), y + FORM)), f, t)) {
        s.form = None;
        if done {
            s.changed = true;
            s.refresh(Some(ENDPOINT));
        }
    }
    if let Some(id) = sign_in {
        s.sign_in(id);
    }
    if again.is_some() {
        s.refresh(again);
    }
    if cancel {
        s.login = None;
        s.queue.push(json!({"type": "login_cancel"}));
    }
    if send
        && let Some(l) = s.login.as_mut().filter(|l| !l.code.trim().is_empty() && !l.sent)
    {
        s.queue.push(json!({"type": "login_code", "code": std::mem::take(&mut l.code)}));
        l.sent = true;
    }
}

/// The endpoint's form. `Some(true)` once it is saved or removed, `Some(false)` when cancelled.
fn form(ui: &mut Ui, r: Rect, f: &mut Form, t: &Theme) -> Option<bool> {
    let row = |y: f32, right: f32| Rect::from_min_max(pos2(r.left(), y), pos2(right, y + 36.0));
    let mut y = r.top();
    // OpenRouter's address is one click, while there is none.
    let mut right = r.right();
    if f.url.trim().is_empty() {
        let b = Pill::new("Use OpenRouter").height(34.0).show_at(ui, pos2(right, y + 18.0), Align2::RIGHT_CENTER);
        right = b.rect.left() - 8.0;
        if b.clicked() {
            f.url = endpoint::OPENROUTER.into();
        }
    }
    let mut enter = text_field(ui, row(y, right), "endpoint-url", &mut f.url, "Address, such as http://localhost:11434", false, t);
    y += 44.0;
    let kept = f.saved.as_ref().is_some_and(|s| !s.key.is_empty() && endpoint::read(&f.url, "", "", "", Some(s)).is_ok_and(|e| !e.key.is_empty()));
    let hint = if kept { "Key saved. Paste a new one to replace it" } else { "API key, if it needs one" };
    enter |= text_field(ui, row(y, r.right()), "endpoint-key", &mut f.key, hint, true, t);
    y += 44.0;
    enter |= text_field(ui, row(y, r.right()), "endpoint-models", &mut f.models, "Models, separated by commas, by the endpoint's own names", false, t);
    y += 44.0;
    put(ui.painter(), pos2(r.left(), y + 13.0), Align2::LEFT_CENTER, galley(ui, "Runs through", sans(13.0, 560), t.text));
    let opts = VIA.map(|(_, l)| widgets::SegOpt::label(l));
    widgets::segmented(ui, pos2(r.right(), y + 13.0), Align2::RIGHT_CENTER, "endpoint-via", &opts, &mut f.via, true);
    y += 26.0 + 14.0;
    let (note, bad) = match (f.error.is_empty(), f.via) {
        (false, _) => (f.error.as_str(), true),
        (_, 0) => ("For endpoints that speak Anthropic's Messages API.", false),
        _ => ("For endpoints that speak OpenAI's Responses API.", false),
    };
    put(ui.painter(), pos2(r.left(), y), Align2::LEFT_CENTER, galley_elide(ui, note, sans(12.0, 440), if bad { t.bad } else { t.text2 }, r.width()));
    y += 20.0;
    let save = Pill::new("Save endpoint").primary().height(32.0).show_at(ui, pos2(r.right(), y + 16.0), Align2::RIGHT_CENTER);
    let cancel = Pill::new("Close").ghost().height(32.0).show_at(ui, pos2(save.rect.left() - 8.0, y + 16.0), Align2::RIGHT_CENTER);
    if f.saved.is_some() && Pill::new("Remove").danger().height(32.0).show_at(ui, pos2(r.left(), y + 16.0), Align2::LEFT_CENTER).clicked() {
        match endpoint::remove() {
            Ok(()) => return Some(true),
            Err(e) => f.error = e,
        }
    }
    if save.clicked() || enter {
        let done = endpoint::read(&f.url, &f.key, &f.models, VIA[f.via.min(1)].0, f.saved.as_ref()).map_err(String::from).and_then(|e| endpoint::save(&e));
        match done {
            Ok(()) => return Some(true),
            Err(e) => f.error = e,
        }
    }
    cancel.clicked().then_some(false)
}

/// A one-line field. True when Enter submits it.
fn text_field(ui: &mut Ui, rect: Rect, id: &str, value: &mut String, hint: &str, secret: bool, t: &Theme) -> bool {
    let id = egui::Id::NULL.with(id);
    let focused = ui.ctx().memory(|m| m.has_focus(id));
    ui.painter().rect(rect, cr(10.0), t.bg1, Stroke::new(1.0, if focused { t.muted } else { t.line2 }), StrokeKind::Inside);
    let edit = egui::TextEdit::singleline(value)
        .id(id)
        .password(secret)
        .frame(egui::Frame::NONE)
        .font(sans(13.0, 480))
        .text_color(t.text)
        .hint_text(egui::RichText::new(hint).color(t.muted).font(sans(13.0, 480)))
        .align(Align2::LEFT_CENTER)
        .margin(egui::Margin::ZERO);
    let resp = ui.put(rect.shrink2(vec2(12.0, 0.0)), edit);
    resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_later_model_of_a_line_replaces_the_ones_before() {
        let mut s = Providers::new(false);
        let left = |s: &mut Providers, id: &str, names: &[&str]| -> Vec<String> {
            ready(s, id, names.iter().map(|n| json!({"id": n, "label": n})).collect());
            let ids: Vec<String> = names.iter().map(|n| format!("{id}:{n}")).collect();
            let out = s.replaced(&ids);
            names.iter().zip(out).filter(|(_, o)| !o).map(|(n, _)| n.to_string()).collect()
        };
        assert_eq!(left(&mut s, "claude", &["Opus 5.6", "Fable 5.2", "Opus 5.5", "Haiku 4.5", "Opus 5", "Haiku 5.5", "Opus 10"]), ["Fable 5.2", "Haiku 5.5", "Opus 10"]);
        assert_eq!(left(&mut s, "codex", &["GPT-6-Luna", "GPT-6.2-Sol", "GPT-6-Sol", "GPT-5.3-Codex", "o3", "o4-mini", "Codex default"]), ["GPT-6-Luna", "GPT-6.2-Sol", "GPT-5.3-Codex", "o3", "o4-mini", "Codex default"]);
        assert_eq!(
            left(&mut s, "endpoint", &["claude-haiku-4-5-20251001", "claude-haiku-4-5-20260301", "llama-3.1-8b", "llama-3.3-70b", "llama-3.1-70b", "qwen3-coder", "qwen2.5-coder", "gemini-3-pro-preview", "gemini-2.5-pro", "deepseek-v3", "deepseek-v3.2"]),
            ["claude-haiku-4-5-20260301", "llama-3.1-8b", "llama-3.3-70b", "qwen3-coder", "gemini-3-pro-preview", "deepseek-v3.2"]
        );
    }

    fn ready(s: &mut Providers, id: &str, models: Value) {
        s.apply(&json!({"type": "provider", "id": id, "installed": true, "signed_in": true, "version": "1.2.3", "account": "Plan", "models": models}));
    }

    /// The models of the last time are there from the start, till a CLI says it is signed out.
    #[test]
    fn models_heard_before_are_there_while_the_clis_are_asked() {
        let mut s = Providers::new(false);
        ready(&mut s, "claude", json!([{"id": "opus", "label": "Opus"}]));
        assert!(!Value::Object(s.heard.clone()).to_string().contains("Plan"));
        let mut next = Providers::new(false);
        next.recall(s.heard.clone());
        assert!(next.checking() && next.has("claude:opus") && !next.has("codex:"));
        next.apply(&json!({"type": "provider", "id": "claude", "installed": true, "signed_in": false}));
        assert!(!next.has("claude:opus") && next.heard.is_empty());
    }

    #[test]
    fn the_first_signed_in_cli_is_the_first_choice() {
        let mut s = Providers::new(false);
        assert_eq!(s.first_choice(), None);
        s.apply(&json!({"type": "provider", "id": "claude", "installed": true, "signed_in": false, "models": []}));
        ready(&mut s, "codex", json!([{"id": "a", "label": "A"}, {"id": "b", "label": "B", "default": true}]));
        assert_eq!(s.first_choice(), Some("codex:b"));
        assert_eq!((s.label("codex:a"), s.label("b"), s.label("zz")), (Some("A"), Some("B"), None));
        assert_eq!(s.of("codex:a").id, "codex");
        // Signed out, Claude's plain names stay to pick from.
        assert_eq!(s.label("claude:opus"), Some("Opus"));
        ready(&mut s, "claude", json!([{"id": "sonnet", "label": "Sonnet", "resolved": "claude-sonnet-5-5", "default": true}]));
        assert_eq!(s.label("claude:sonnet"), Some("Sonnet 5.5"));
    }

    #[test]
    fn search_finds_by_name_maker_and_id() {
        let mut s = Providers::new(false);
        ready(&mut s, "codex", json!([{"id": "gpt-6-luna", "label": "GPT-6-Luna", "efforts": ["low"], "default_effort": "low"}, {"id": "gpt-5", "label": "GPT-5"}]));
        ready(&mut s, "antigravity", json!([{"id": "gemini-x", "label": "Gemini X"}]));
        let ids = |q: &str| s.search(q).iter().map(|m| m.id.clone()).collect::<Vec<_>>();
        assert_eq!(ids("luna"), ["codex:gpt-6-luna"]);
        assert_eq!(ids("CODEX 5"), ["codex:gpt-5"]);
        assert_eq!(ids("g").len(), 3);
        assert_eq!(ids("gem")[0], "antigravity:gemini-x");
        assert!(ids("zzz").is_empty() && ids("opus").is_empty(), "Claude is not signed in");
        let m = s.model("codex:gpt-6-luna").unwrap();
        assert_eq!((m.efforts.as_deref(), m.usual_effort.as_deref()), (Some(&["low".to_string()][..]), Some("low")));
        assert_eq!(s.model("codex:gpt-5").unwrap().efforts, None);
    }

    #[test]
    fn a_sign_in_goes_through_its_states() {
        let mut s = Providers::new(false);
        s.sign_in("claude");
        assert_eq!(s.queue.pop().unwrap(), json!({"type": "login", "provider": "claude"}));
        s.apply(&json!({"type": "login", "provider": "claude", "state": "waiting", "url": "https://claude.ai/x", "takes_code": true}));
        assert!(height(&s) > ROW * 4.0);
        // Another's is not this one's.
        s.apply(&json!({"type": "login", "provider": "codex", "state": "done"}));
        assert!(s.login.is_some() && !s.changed);
        s.apply(&json!({"type": "login", "provider": "claude", "state": "failed", "message": "No."}));
        assert_eq!(s.line(&s.list[0]), ("No.".into(), true));
        s.sign_in("claude");
        s.apply(&json!({"type": "login", "provider": "claude", "state": "done"}));
        assert!(s.login.is_none() && s.changed);
    }
}
