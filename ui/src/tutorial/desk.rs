//! What the tour shows: designs of its own, open in an app of their own (`App::for_tour`) and
//! drawn by the editor. All of it works as it does there. What happens by itself stops as soon as
//! it is touched.

use std::path::{Path, PathBuf};
use std::sync::mpsc;

use egui::{Context, Id, Rect, Sense, Ui};
use serde_json::json;

use super::Stop;
use crate::app::App;
use crate::theme::Theme;
use crate::viewer::{Camera, RenderOpts, View};
use crate::widgets;
use crate::{assemble, code, editor, history, model_view, vcs};

/// A design of the tour: its name, and its text.
struct Design {
    name: &'static str,
    text: &'static str,
}

const fn design(name: &'static str, text: &'static str) -> Design {
    Design { name, text }
}

const BLOCK: usize = 0;
const BIRD: usize = 1;
const VASE: usize = 2;
const PAD: usize = 3;
const ENGINE: usize = 4;
const CRANK: usize = 5;
const SINK: usize = 6;
const FORK: usize = 7;
const STAND: usize = 8;
const MARK: usize = 9;

const DESIGNS: [Design; 10] = [
    design("Bearing block", include_str!("../../assets/tour/bearing_block.weave")),
    design("Bird box", BIRDS[2].1),
    design("Twisted vase", include_str!("../../assets/tour/vase.weave")),
    design("Macro pad", include_str!("../../assets/tour/macro_pad.weave")),
    design("Radial engine", include_str!("../../assets/tour/radial_engine.weave")),
    design("Bicycle crank", include_str!("../../assets/tour/bike_crank.weave")),
    design("Heat sink", include_str!("../../assets/tour/heat_sink.weave")),
    design("Tuning fork", include_str!("../../assets/tour/tuning_fork.weave")),
    design("Monitor stand", include_str!("../../assets/tour/monitor_stand.weave")),
    design("Ploceus", include_str!("../../assets/tour/logo.weave")),
];

/// The bird box as it comes to be, two people at it: what each version did, and its text. The
/// second is the other's, and still to pull as the stop starts; the last is made there, and pushed.
const BIRDS: [(&str, &str); 3] = [
    ("Bird box with a 32 mm hole", include_str!("../../assets/tour/birdhouse_1.weave")),
    ("Pitched roof, to keep the rain out", include_str!("../../assets/tour/birdhouse_2.weave")),
    ("Shingled roof that lifts off for cleaning", include_str!("../../assets/tour/birdhouse_3.weave")),
];

/// Where it is shared, as far as the tour goes, and who with. (Nothing goes there.)
const SHARED: &str = "https://github.com/you/bird-box";
const OTHER: (&str, &str) = ("Maya Chen", "maya@example.com");

const ASKED: &str = "Make a block that holds an 8 mm shaft in a 608 bearing, bolted down with two M6 screws.";
const ANSWER: &str = "The bearing presses in from one side, against a shoulder.";

/// The designs' ids, past those of the files that are open.
const FIRST: u32 = 0x2000_0000;

pub struct Desk {
    app: Box<App>,
    /// Where the designs' files are, and whether they are there yet.
    folder: PathBuf,
    writing: Option<mpsc::Receiver<()>>,
    written: bool,
    stop: Option<Stop>,
    /// When this stop had what it shows.
    since: f64,
    /// How much of what happens by itself has.
    done: usize,
    touched: bool,
    /// How far into its stop all of the vase was written.
    wrote: f32,
    /// The one being made in the chat (a new one each time).
    made: u32,
    /// The build of it the view was last framed for.
    framed: usize,
    fixed: Option<f64>,
    /// The loaded part is still to start bending, and since when it could.
    sway: Option<f64>,
    /// The bird box has its last version.
    shared: bool,
    /// Ploceus's own mark, as the tour opens.
    mark: View,
}

impl Default for Desk {
    fn default() -> Self {
        static NTH: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let nth = NTH.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        Self {
            app: Box::new(App::for_tour()),
            folder: std::env::temp_dir().join(format!("ploceus-tour-{}-{nth}", std::process::id())),
            writing: None,
            written: false,
            stop: None,
            since: f64::NAN,
            done: 0,
            touched: false,
            wrote: 0.0,
            made: FIRST + 100,
            framed: 0,
            fixed: None,
            sway: None,
            shared: false,
            mark: View::aimed(false),
        }
    }
}

fn file(folder: &Path, i: usize) -> PathBuf {
    folder.join(DESIGNS[i].name).join("design.weave")
}

/// How round the cards in the view are, and how far they are from its edge.
pub const PANEL: f32 = 14.0;
pub const INSET: f32 = 8.0;
/// How high the mark's place is as the tour opens.
pub const MARK_ROOM: f32 = 228.0;

/// One of the editor's views in `clip`: what it has over it comes as near to the edge as `INSET`.
fn pane(app: &mut App, ui: &mut Ui, clip: Rect, view: fn(&mut App, &mut Ui, Rect)) {
    let mut vui = widgets::child(ui, clip, "tour-view");
    vui.set_clip_rect(clip.intersect(ui.clip_rect()));
    view(app, &mut vui, clip.expand(model_view::EDGE - INSET));
}

/// A view that is a card itself.
fn framed(app: &mut App, ui: &mut Ui, rect: Rect, view: fn(&mut App, &mut Ui, Rect), t: &Theme) {
    let body = rect.shrink(1.0);
    let mut vui = widgets::child(ui, body, "tour-view");
    vui.set_clip_rect(body.intersect(ui.clip_rect()));
    view(app, &mut vui, body);
    editor::round_corners(ui.painter(), rect, PANEL, t.viewer);
    ui.painter().rect_stroke(rect, widgets::cr(PANEL), egui::Stroke::new(1.0, t.line), egui::StrokeKind::Inside);
}

/// The designs' files, the bird box's with its versions.
fn write(folder: &Path) -> Result<(), String> {
    let put = |i: usize, text: &str| {
        let f = file(folder, i);
        std::fs::create_dir_all(f.parent().unwrap_or(folder)).and_then(|_| std::fs::write(f, text)).map_err(|e| e.to_string())
    };
    for (i, d) in DESIGNS.iter().enumerate().filter(|d| d.0 != BIRD) {
        // (The vase is written in front of whoever is looking.)
        put(i, if i == VASE { d.text.split_inclusive('\n').next().unwrap_or_default() } else { d.text })?;
    }
    let bird = folder.join(DESIGNS[BIRD].name);
    vcs::init(&bird, None)?;
    // (Made over the last few days, one of them by the other: that is in git's settings.)
    let config = bird.join(".git/config");
    let own = std::fs::read_to_string(&config).map_err(|e| e.to_string())?;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let mut ids = vec![];
    for (i, (did, text)) in BIRDS.iter().take(2).enumerate() {
        put(BIRD, text)?;
        let at = now - [3 * 86_400 - 4_000, 86_400 + 3_000][i];
        let mut set = format!("{own}\n[gitoxide \"commit\"]\n\tauthorDate = {at} +0000\n\tcommitterDate = {at} +0000\n");
        if i == 1 {
            set += &format!("[user]\n\tname = {}\n\temail = {}\n", OTHER.0, OTHER.1);
        }
        std::fs::write(&config, set).map_err(|e| e.to_string())?;
        ids.push(vcs::commit_all(&bird, did)?.unwrap_or_default());
    }
    std::fs::write(&config, own).map_err(|e| e.to_string())?;
    let branch = vcs::branches(&bird).0.unwrap_or_default();
    vcs::play_origin(&bird, &branch, Some(&ids[1]))?;
    vcs::play_to(&bird, &branch, Some(&ids[0]))?;
    vcs::set_origin(&bird, Some(SHARED))?;
    Ok(())
}

/// The bearing block's text as it is written, a feature at a time.
fn block(features: usize) -> String {
    let text = DESIGNS[BLOCK].text;
    let ends: Vec<usize> = text
        .split_inclusive('\n')
        .scan(0, |at, l| {
            *at += l.len();
            Some((*at, l.starts_with("  ") && l.contains(" = ")))
        })
        .filter_map(|(at, is)| is.then_some(at))
        .collect();
    if features >= ends.len() { text.into() } else { format!("{}}}\n", &text[..ends[features.max(1) - 1]]) }
}
const FEATURES: usize = 7;

/// The vase's text once `n` characters of it are written, and whether that is where a feature
/// ends: there is something to build. (Not before it is hollow: solid, it is a waste of plastic.)
fn vase(n: usize) -> (String, bool) {
    let text = DESIGNS[VASE].text;
    let Some((n, _)) = text.char_indices().nth(n) else { return (text.into(), true) };
    let (part, so_far) = (text.find("\npart ").unwrap_or(0), &text[..n]);
    let Some(body) = text[part..].find("{\n").map(|b| part + b + 2).filter(|b| n >= *b) else { return (so_far.into(), false) };
    (format!("{}\n}}\n", so_far.trim_end_matches('\n')), so_far[body..].contains("hollow") && so_far.ends_with('\n'))
}
/// How many of its characters are written `s` seconds in: what the part goes by fast, and the part
/// so that it is seen to be built.
fn written(s: f32) -> usize {
    let text = DESIGNS[VASE].text;
    let part = text.find("\npart ").map_or(0, |b| text[..b].chars().count()) as f32;
    let first = part / 520.0;
    if s < first { (s.max(0.0) * 520.0) as usize } else { (part + (s - first) * 110.0) as usize }
}

/// Where the agent is in `text`, as it writes: after the last of it, but for the closing brace of
/// what is not all there.
fn writing_at(text: &str, all: bool) -> usize {
    let text = text.trim_end_matches('\n');
    if all { text.len() } else { text.strip_suffix("\n}").unwrap_or(text).len() }
}

/// Where the number of `param name` in `text` ends.
fn number_at(text: &str, name: &str) -> Option<usize> {
    let line = text.find(&format!("param {name} "))?;
    let number = line + text[line..].find("= ")? + 2;
    Some(number + text[number..].find(|c: char| !c.is_ascii_digit() && c != '.')?)
}

/// `text` with the number of `param name` changed.
fn with_param(text: &str, name: &str, to: f32) -> String {
    let mut out = String::with_capacity(text.len());
    for l in text.split_inclusive('\n') {
        let is = l.strip_prefix("param ").is_some_and(|r| r.split_whitespace().next() == Some(name));
        match l.split_once("= ") {
            Some((head, tail)) if is => {
                let end = tail.find(|c: char| !c.is_ascii_digit() && c != '.').unwrap_or(tail.len());
                out.push_str(&format!("{head}= {to}{}", &tail[end..]));
            }
            _ => out.push_str(l),
        }
    }
    out
}

/// How deep the crank is made for it to hold.
const DEEPER: f32 = 28.0;

impl Desk {
    /// The design a stop is about.
    fn about(stop: Stop) -> Option<usize> {
        Some(match stop {
            Stop::Welcome => MARK,
            Stop::Share => BIRD,
            Stop::Adjust => VASE,
            Stop::Parts => PAD,
            Stop::Motion => ENGINE,
            Stop::Strength => CRANK,
            Stop::Heat => SINK,
            Stop::Shake => FORK,
            Stop::Make => STAND,
            Stop::Describe | Stop::Yours => return None,
        })
    }

    fn id(i: usize) -> u32 {
        FIRST + i as u32
    }

    /// Have a design open and built.
    fn open(&mut self, i: usize) {
        if self.written && !self.app.docs.contains_key(&Self::id(i)) {
            self.app.tour_design(Self::id(i), Some(file(&self.folder, i)));
        }
    }

    fn built(&self, id: u32) -> bool {
        self.app.docs.get(&id).is_some_and(|d| d.latest.is_some())
    }

    fn retext(&mut self, id: u32, text: String, now: f64) {
        if let Some(d) = self.app.docs.get_mut(&id) {
            d.text = text;
            // (Its file is as good as written too, as an agent would.)
            d.disk = d.text.clone();
            // (At once: there is no more typing to wait for.)
            d.edited(now - 1.0);
        }
    }

    /// The crank was made to hold.
    pub fn fixed(&self) -> bool {
        self.fixed.is_some()
    }

    fn enter(&mut self, stop: Stop, now: f64) {
        self.stop = Some(stop);
        self.since = f64::NAN;
        self.touched = false;
        self.done = 0;
        self.sway = (stop == Stop::Strength).then_some(f64::NAN);
        self.app.menu = None;
        history::end_preview(&mut self.app);
        if stop == Stop::Describe {
            self.made += 1;
            self.app.editor.chat = crate::chat::ChatState::for_replay();
            self.app.tour_design(self.made, None);
        }
        let Some(id) = Self::about(stop).map(Self::id).or((stop == Stop::Describe).then_some(self.made)) else { return };
        self.app.active = Some(id);
        let e = &mut self.app.editor;
        e.switch_to(id);
        e.mounted_at = now;
        // (The tower on the block's base.)
        e.model.grows = (stop == Stop::Describe).then_some((glam::vec3(-14.0, -13.0, 0.0), glam::vec3(14.0, 13.0, 62.0)));
        e.go(match stop {
            Stop::Share => "history",
            Stop::Adjust => "code",
            Stop::Motion => "motion",
            Stop::Strength | Stop::Heat | Stop::Shake => "checks",
            Stop::Make => "assembly",
            _ => "model",
        });
        for page in match stop {
            Stop::Strength => &["strength"][..],
            Stop::Heat => &["heat", "part:sink", "warming"],
            Stop::Shake => &["vibration"],
            _ => &[],
        } {
            e.simulation.act(id, page);
        }
        match stop {
            Stop::Parts => e.model.layout = 0,
            Stop::Motion => e.model.assembly.at_speed("crank", 40.0),
            Stop::Make => e.assemble.start_guide(),
            _ => {}
        }
    }

    /// What happens by itself, `s` seconds in: each thing once, in turn.
    fn play(&mut self, ctx: &Context, stop: Stop, s: f32, now: f64) {
        let id = Self::about(stop).map_or(self.made, Self::id);
        match stop {
            Stop::Describe => {
                // Typed, sent, built a feature at a time, and answered.
                const KEYS: f32 = 100.0;
                let (typed, sent, build) = (0.4 + ASKED.len() as f32 / KEYS, 0.3, 0.24);
                let at = |n: usize| match n {
                    0 => typed,
                    1 => typed + sent,
                    2 => typed + sent + 0.3,
                    n if n < 3 + FEATURES => typed + sent + 0.6 + (n - 3) as f32 * build,
                    n if n == 3 + FEATURES => typed + sent + 0.8 + FEATURES as f32 * build,
                    n => typed + sent + 1.1 + FEATURES as f32 * build + (n - 4 - FEATURES) as f32 * 0.03,
                };
                if s < typed {
                    let n = ((s - 0.3).max(0.0) * KEYS) as usize;
                    *self.app.editor.chat.drafted() = ASKED[..n.min(ASKED.len())].into();
                }
                let words: Vec<&str> = ANSWER.split_inclusive(' ').collect();
                while self.done <= 4 + FEATURES + words.len() && s >= at(self.done) {
                    let n = self.done;
                    self.done += 1;
                    let id = self.made;
                    let chat = &mut self.app.editor.chat;
                    match n {
                        0 => *chat.drafted() = ASKED.into(),
                        1 => chat.replay_send(id, now),
                        2 => chat.replay(id, json!({"type": "tool_use", "id": "b", "name": "mcp__ploceus__shell", "input": {"command": "ploceus build design.weave"}}), now),
                        3 => {
                            let f = self.folder.join(format!("New design {id}")).join("design.weave");
                            let wrote = std::fs::create_dir_all(f.parent().unwrap_or(&self.folder)).and_then(|_| std::fs::write(&f, block(1)));
                            if wrote.is_ok() {
                                self.app.tour_design(id, Some(f));
                            }
                        }
                        n if n < 3 + FEATURES => self.retext(id, block(n - 2), now),
                        n if n == 3 + FEATURES => chat.replay(id, json!({"type": "tool_result", "id": "b", "text": "end: 0 errors, 0 warnings; 1 check pass"}), now),
                        n => match words.get(n - 4 - FEATURES) {
                            Some(w) => chat.replay(id, json!({"type": "text_delta", "text": w}), now),
                            None => chat.replay(id, json!({"type": "result"}), now),
                        },
                    }
                }
            }
            Stop::Share => {
                // What the other made is pulled, what is made next pushed, and the two compared.
                const AT: [f32; 4] = [0.5, 3.7, 5.5, 7.7];
                let here = self.shared;
                if self.done < AT.len() && s >= AT[self.done] {
                    match self.done {
                        0 if !here => history::play_sync(&mut self.app, ctx, false),
                        1 if !here => {
                            let f = file(&self.folder, BIRD);
                            if std::fs::write(&f, BIRDS[2].1).is_ok() && f.parent().is_some_and(|d| vcs::commit_all(d, BIRDS[2].0).is_ok()) {
                                history::bump();
                                self.app.docs.values_mut().for_each(|d| d.touch());
                                self.shared = true;
                            }
                        }
                        2 => history::play_sync(&mut self.app, ctx, true),
                        3 => history::preview(&mut self.app, 1, true),
                        _ => {}
                    }
                    self.done += 1;
                }
            }
            Stop::Adjust => {
                // It is written, built as each feature is there, and then changed.
                let len = DESIGNS[VASE].text.chars().count();
                if self.done <= len {
                    let n = written(s - 0.4).min(len);
                    // (Where a feature ended since the last frame, it is built as it was then.)
                    let ended = (self.done..=n).rev().find(|n| *n > 0 && vase(*n).1);
                    if let Some(at) = ended {
                        self.retext(id, vase(at).0, now);
                        self.done = at + 1;
                    } else if n > self.done
                        && let Some(d) = self.app.docs.get_mut(&id)
                    {
                        d.text = vase(n).0;
                        d.disk = d.text.clone();
                        self.done = n;
                    }
                    let at = self.app.docs.get(&id).map_or(0, |d| writing_at(&d.text, self.done > len));
                    self.app.editor.code.agent = Some((at, now));
                    self.wrote = s;
                    return;
                }
                // (It goes to a number, and then changes it.)
                const TURNS: [(f32, &str, f32); 3] = [(0.9, "turn", 150.0), (1.9, "ridges", 5.0), (2.9, "height", 110.0)];
                if let Some((at, name, to)) = TURNS.get(self.done - len - 1)
                    && let Some(mut text) = self.app.docs.get(&id).map(|d| d.text.clone())
                    && s >= self.wrote + at - 0.3
                {
                    if s >= self.wrote + at {
                        self.done += 1;
                        text = with_param(&text, name, *to);
                        self.retext(id, text.clone(), now);
                    }
                    self.app.editor.code.agent = number_at(&text, name).map(|n| (n, now));
                }
            }
            Stop::Parts if self.done == 0 && s >= 0.4 => {
                self.done = 1;
                self.app.editor.model.layout = 1;
            }
            Stop::Motion if self.done == 0 && s >= 0.6 => {
                self.done = 1;
                self.app.editor.model.assembly.playing.insert("crank".into(), true);
            }
            Stop::Make => self.app.editor.assemble.run_guide(now),
            _ => {}
        }
    }

    /// Get on with what is needed for `stop`, and for the one after it once that is built.
    fn ready(&mut self, ctx: &Context, stop: Stop) {
        if !self.written {
            let rx = self.writing.get_or_insert_with(|| {
                let (tx, rx) = mpsc::channel();
                let (folder, ctx) = (self.folder.clone(), ctx.clone());
                let _ = std::thread::Builder::new().name("ploceus-tour".into()).spawn(move || {
                    if let Err(e) = write(&folder) {
                        eprintln!("ploceus-build: the tour's designs: {e}");
                    }
                    let _ = tx.send(());
                    ctx.request_repaint();
                });
                rx
            });
            self.written = !matches!(rx.try_recv(), Err(mpsc::TryRecvError::Empty));
        }
        if let Some(i) = Self::about(stop) {
            self.open(i);
        }
        if self.app.docs.values().all(|d| d.latest.is_some())
            && (stop != Stop::Describe || self.done > 3 + FEATURES)
            && let Some(i) = super::STOPS.iter().skip_while(|s| **s != stop).nth(1).and_then(|s| Self::about(*s))
        {
            self.open(i);
        }
    }

    /// The stop, on the card `area`.
    pub fn show(&mut self, ui: &mut Ui, area: Rect, stop: Stop, app: &mut App, t: &Theme) {
        let ctx = ui.ctx().clone();
        let now = ui.input(|i| i.time);
        if self.stop != Some(stop) {
            self.enter(stop, now);
        }
        self.ready(&ctx, stop);
        self.app.tour_begin(&ctx, app);

        let here = ui.rect_contains_pointer(area);
        self.touched |= here && ui.input(|i| i.pointer.any_pressed());
        let there = Self::about(stop).is_none_or(|i| self.built(Self::id(i)));
        if there && self.since.is_nan() {
            self.since = now;
        }
        if there && (!self.touched || stop == Stop::Describe) {
            self.play(&ctx, stop, (now - self.since) as f32, now);
            // (Until it has all happened, a look now and then.)
            ctx.request_repaint_after(std::time::Duration::from_millis(if matches!(stop, Stop::Describe | Stop::Adjust | Stop::Make) { 16 } else { 100 }));
        }
        // (All of the vase is there once it is touched.)
        let len = DESIGNS[VASE].text.chars().count();
        if stop == Stop::Adjust && there && self.touched && self.done <= len {
            self.done = len + 1;
            self.retext(Self::id(VASE), DESIGNS[VASE].text.into(), now);
        }
        if self.touched {
            self.app.editor.code.agent = None;
        }
        // The load comes on and off, once what it does is there to be seen.
        if let Some(since) = self.sway {
            let build = self.app.docs.get(&Self::id(CRANK)).filter(|d| d.building().is_none()).and_then(|d| d.latest.as_ref());
            if !build.is_some_and(|b| self.app.editor.simulation.settled(Self::id(CRANK), &b.revision)) {
                self.sway = Some(f64::NAN);
            } else if since.is_nan() {
                self.sway = Some(now);
            } else if now - since > 0.7 {
                self.sway = None;
                self.app.editor.simulation.sway(Self::id(CRANK));
            }
            ctx.request_repaint_after(std::time::Duration::from_millis(50));
        }
        // What the Strength page asks the agent for is done.
        if stop == Stop::Strength && !self.app.editor.chat.drafted().is_empty() {
            self.app.editor.chat.drafted().clear();
            if self.fixed.is_none() {
                self.fixed = Some(now);
                self.sway = Some(f64::NAN);
                self.retext(Self::id(CRANK), with_param(DESIGNS[CRANK].text, "deep", DEEPER), now);
            }
        }

        // (Not over the card's line.)
        let inside = area.shrink(1.0);
        match stop {
            Stop::Welcome => self.mark(ui, area, t),
            Stop::Describe => {
                // It is kept in view as it grows.
                let built = self.app.docs.get(&self.made).and_then(|d| d.latest.as_ref()).map_or(0, |b| std::sync::Arc::as_ptr(b) as usize);
                if built != self.framed && !self.touched {
                    self.framed = built;
                    self.app.editor.model.framed_for.insert(self.made, usize::MAX);
                }
                let chat = Rect::from_min_max(area.min + egui::Vec2::splat(INSET), egui::pos2(area.left() + INSET + (area.width() * 0.33).clamp(300.0, 350.0), area.bottom() - INSET));
                ui.painter().rect(chat, widgets::cr(PANEL), t.bg, egui::Stroke::new(1.0, t.line), egui::StrokeKind::Inside);
                // (Floating: the card is drawn already.)
                editor::side_panel(&mut self.app, ui, chat, chat, true);
                // (It is played back: there is nobody to write to.)
                ui.interact(chat, Id::NULL.with("tour-chat"), Sense::click_and_drag());
                pane(&mut self.app, ui, inside.with_min_x(chat.right() + 1.0), model_view::show);
            }
            _ if Self::about(stop).is_some_and(|i| self.app.docs.contains_key(&Self::id(i))) => {
                match stop {
                    Stop::Adjust => framed(&mut self.app, ui, area.shrink(INSET), code::show, t),
                    Stop::Share => pane(&mut self.app, ui, inside, history::show),
                    Stop::Make => pane(&mut self.app, ui, inside, assemble::show),
                    _ => pane(&mut self.app, ui, inside, model_view::show),
                }
            }
            _ => {}
        }
        self.app.tour_end(&ctx, app);
    }

    /// Ploceus's own mark, a design as any other: it comes together from the ground up, each part
    /// onto the one before, in the middle of the foot of `area`.
    fn mark(&mut self, ui: &mut Ui, area: Rect, t: &Theme) {
        let id = Self::id(MARK);
        let (Some(p), Some(renderer), Some(rs)) = (self.app.projects.iter().find(|p| p.id == id), self.app.renderer.as_mut(), self.app.rs.as_ref()) else { return };
        if self.since.is_nan() {
            return;
        }
        let s = (ui.input(|i| i.time) - self.since) as f32;
        const PARTS: [(&str, f32); 6] = [("plate", 0.0), ("ground", 0.16), ("bird", 0.34), ("tip", 0.52), ("under", 0.6), ("dot", 0.74)];
        let k = |from: f32| widgets::cubic_out(((s - 0.15 - from) / 0.85).clamp(0.0, 1.0));
        let o = RenderOpts {
            background: Some(t.bg),
            dark: t.dark,
            offsets: PARTS.iter().map(|(n, d)| (*n, glam::Vec3::Z * (1.0 - k(*d)) * (40.0 + 150.0 * d))).collect(),
            opacity: PARTS.iter().map(|(n, d)| (*n, (k(*d) * 2.5).min(1.0))).collect(),
            ..Default::default()
        };
        // It turns a little to and fro.
        let turn = 7.0 * (s * 0.55).sin() - 26.0 * (1.0 - widgets::cubic_out((s / 2.0).min(1.0)));
        let mut cam = Camera { yaw: (-106.0 + turn).to_radians(), pitch: 47f32.to_radians(), ..Camera::iso() };
        let foot = Rect::from_min_size(egui::pos2(0.0, area.height() - MARK_ROOM), egui::vec2(area.width(), MARK_ROOM));
        cam.fit_in(glam::vec3(-52.0, -52.0, 0.0), glam::vec3(52.0, 52.0, 24.0), area.size(), foot, 0.98);
        (self.mark.cam, self.mark.fitted) = (cam, true);
        let none = ui.interact(Rect::NOTHING, ui.scope_id().with("tour-mark"), Sense::hover());
        self.mark.show(ui, renderer, rs, area, &none, p.model, p.theme, o);
        ui.request_repaint();
    }

    /// Something of its own is open over it, that Esc is for.
    pub fn busy(&self) -> bool {
        self.app.menu.is_some() || self.app.assemble.is_some()
    }

    pub fn clear(&mut self, app: &mut App) {
        self.app.tour_clear(app);
        self.leave();
    }

    /// Take its files away.
    pub fn leave(&mut self) {
        history::forget_versions(&self.folder.join(DESIGNS[BIRD].name));
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_param_takes_a_new_number() {
        assert_eq!(with_param("param a = 80 deg in 0..180 \"x = 1\"\nparam ab = 2\n", "a", 12.5), "param a = 12.5 deg in 0..180 \"x = 1\"\nparam ab = 2\n");
    }

    /// Every design the tour shows builds, with nothing to put right but what a stop is about.
    #[test]
    fn every_design_of_the_tour_builds() {
        let mut all: Vec<(String, String, bool)> = DESIGNS.iter().enumerate().map(|(i, d)| (d.name.into(), d.text.into(), i != CRANK)).collect();
        all.extend(BIRDS.iter().map(|(did, text)| (did.to_string(), text.to_string(), true)));
        all.extend((1..FEATURES).map(|n| (format!("half {n}"), block(n), true)));
        all.push(("the crank made deeper".into(), with_param(DESIGNS[CRANK].text, "deep", DEEPER), true));
        // As far as its numbers go in the Code tab by themselves.
        all.push(("the vase changed".into(), with_param(&with_param(&with_param(DESIGNS[VASE].text, "turn", 150.0), "ridges", 5.0), "height", 110.0), true));
        std::thread::scope(|s| {
            for (name, text, holds) in &all {
                s.spawn(move || {
                    let b = crate::real::test(text, Path::new("design.weave"), &[]);
                    let said: Vec<_> = b.diags.iter().map(|d| format!("{}: {}", d.code, d.message)).collect();
                    // (Half a design has loose ends.)
                    assert!(b.errors == 0 && (name.starts_with("half") || b.warnings == 0), "{name}: {said:?}");
                    assert_eq!(b.checks.iter().all(|c| c.pass == Some(true)), *holds, "{name}");
                });
            }
        });
        assert_eq!(block(FEATURES), DESIGNS[BLOCK].text);
        assert_ne!(block(FEATURES - 1), block(FEATURES));
    }

    #[test]
    fn the_bird_box_is_shared() {
        let dir = std::env::temp_dir().join(format!("ploceus-tour-test-{}", std::process::id()));
        write(&dir).unwrap();
        let bird = dir.join(DESIGNS[BIRD].name);
        let branch = vcs::branches(&bird).0.unwrap();
        let text = || std::fs::read_to_string(file(&dir, BIRD)).unwrap();
        assert_eq!((vcs::apart(&bird), text().as_str()), (Some((0, 1)), BIRDS[0].1));
        vcs::play_to(&bird, &branch, None).unwrap();
        assert_eq!((vcs::apart(&bird), text().as_str()), (Some((0, 0)), BIRDS[1].1));
        assert!(vcs::changes(&bird).is_empty());
        std::fs::write(file(&dir, BIRD), BIRDS[2].1).unwrap();
        vcs::commit_all(&bird, BIRDS[2].0).unwrap();
        assert_eq!(vcs::apart(&bird), Some((1, 0)));
        vcs::play_origin(&bird, &branch, None).unwrap();
        assert_eq!(vcs::apart(&bird), Some((0, 0)));
        let log = vcs::log(&bird, 10).unwrap();
        assert_eq!(log.iter().map(|v| v.summary.as_str()).collect::<Vec<_>>(), BIRDS.iter().rev().map(|b| b.0).collect::<Vec<_>>());
        assert_eq!(log.iter().map(|v| v.author == OTHER.0).collect::<Vec<_>>(), [false, true, false]);
        assert!(log.windows(2).all(|v| v[0].time > v[1].time + 80_000));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
