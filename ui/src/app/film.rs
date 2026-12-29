//! Demo videos of the app: `PLOCEUS_FILM=demo.film` plays a script of what somebody does, with
//! `PLOCEUS_SHOT=out.mkv`, and films it. The app runs on the film's own clock, a frame at a time,
//! so that a film is the same however fast the computer is. `landing/films` has the scripts, and
//! `scripts/landing-films` runs them.
//!
//! Each line is a time in seconds, what happens then, and with what:
//!
//! ```text
//! 0    act tab:motion        a `PLOCEUS_ACT` action
//! 1    roll                  film from here (`cut` stops; `end` ends it all)
//! 1.2  move 620 400 0.7      the pointer glides there in 0.7 s
//! 2    click                 (or `down` and `up`)
//! 2.5  type A block          typed where the cursor is
//! 3    key Enter
//! 3    wheel -200 0.5        scrolls that far in 0.5 s
//! 4    hold 1                the clock waits for what is being worked out, and at least 1 s
//! 5    param deep 28         the design's number changed, as the agent would
//! 5    write a.weave 3       the agent wrote the first 3 features of that file
//! 5    pen 8 body = …        the agent writes that as line 8 of the open file, its cursor with it
//! 5    swap 2 in => 3 in     and there changes the one to the other
//! 5    send                  what is typed in the chat, to an agent whose events are `say {…}`
//! ```

use std::io::Write;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use egui::{Color32, Context, Event, Pos2, pos2, vec2};

use super::App;

const FPS: f64 = 30.0;
/// Characters typed a second.
const KEYS: f64 = 42.0;

struct Step {
    at: f64,
    what: String,
    with: String,
}

/// What the agent is writing in the open file: where, how much of what was there goes first, and when
/// its next character is due.
struct Pen {
    at: usize,
    gone: usize,
    left: std::collections::VecDeque<char>,
    next: f64,
}

pub struct Film {
    steps: std::collections::VecDeque<Step>,
    out: String,
    clock: Option<f64>,
    /// The clock when the script began.
    began: Option<f64>,
    rolling: bool,
    /// The clock waits, at least until then.
    held: Option<Instant>,
    pointer: Pos2,
    pressed: bool,
    /// Where the pointer goes: from, to, since and for how long.
    glide: Option<(Pos2, Pos2, f64, f64)>,
    typing: std::collections::VecDeque<char>,
    typed: f64,
    pen: Option<Pen>,
    /// Still to scroll, and by when.
    wheel: Option<(f32, f64)>,
    /// A picture is asked for and not yet in.
    taking: Arc<AtomicBool>,
    /// The clock at the last one. (A frame may be drawn more than once.)
    took: f64,
    ffmpeg: Arc<Mutex<Option<Child>>>,
}

fn parse(text: &str) -> Vec<Step> {
    text.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(|l| {
            let word = |s: &str| s.split_once(char::is_whitespace).map_or((s.to_string(), String::new()), |(a, b)| (a.into(), b.trim().into()));
            let (at, rest) = word(l);
            let (what, with) = word(&rest);
            Step { at: at.parse().unwrap_or_else(|_| panic!("film: no time in `{l}`")), what, with }
        })
        .collect()
}

fn numbers(s: &str) -> Vec<f32> {
    s.split_whitespace().filter_map(|n| n.parse().ok()).collect()
}

impl Film {
    pub fn asked() -> Option<Self> {
        let script = std::env::var("PLOCEUS_FILM").ok()?;
        let text = std::fs::read_to_string(&script).unwrap_or_else(|e| panic!("film: {script}: {e}"));
        Some(Self {
            steps: parse(&text).into(),
            out: std::env::var("PLOCEUS_SHOT").unwrap_or_else(|_| panic!("film: PLOCEUS_SHOT says where to")),
            clock: None,
            began: None,
            rolling: false,
            held: None,
            pointer: pos2(-50.0, -50.0),
            pressed: false,
            glide: None,
            typing: Default::default(),
            typed: 0.0,
            pen: None,
            wheel: None,
            taking: Default::default(),
            took: f64::NAN,
            ffmpeg: Default::default(),
        })
    }

    fn button(&mut self, pressed: bool) -> Event {
        self.pressed = pressed;
        Event::PointerButton { pos: self.pointer, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() }
    }

    /// The window as it is on the film: its time, and what is done to it. (`busy`: something is
    /// being built.)
    pub fn input(&mut self, raw: &mut egui::RawInput, busy: bool) {
        let clock = self.clock.get_or_insert(raw.time.unwrap_or(0.0));
        let waits = self.taking.load(SeqCst) || self.began.is_some() && (busy || self.held.is_some());
        if !waits {
            *clock += 1.0 / FPS;
        }
        let now = *clock;
        raw.time = Some(now);
        raw.predicted_dt = (1.0 / FPS) as f32;
        raw.focused = true;
        // (Whoever is at the computer is not in the film.)
        raw.events.clear();
        if waits {
            return;
        }
        if let Some((from, to, since, long)) = self.glide {
            let k = ((now - since) / long).clamp(0.0, 1.0) as f32;
            self.pointer = from.lerp(to, k * k * k * (k * (k * 6.0 - 15.0) + 10.0));
            raw.events.push(Event::PointerMoved(self.pointer));
            if k >= 1.0 {
                self.glide = None;
            }
        }
        while !self.typing.is_empty() && now >= self.typed {
            self.typed += 1.0 / KEYS;
            raw.events.extend(self.typing.pop_front().map(|c| Event::Text(c.into())));
        }
        if let Some((left, until)) = self.wheel {
            let frames = ((until - now) * FPS).max(1.0) as f32;
            let by = left / frames;
            raw.events.push(Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta: vec2(0.0, by), modifiers: Default::default(), phase: egui::TouchPhase::Move, source: egui::MouseWheelSource::Wheel });
            self.wheel = (frames > 1.0).then_some((left - by, until));
        }
        let Some(began) = self.began else { return };
        // What is input goes in here; the rest waits for `App::film`.
        while let Some(s) = self.steps.front().filter(|s| now >= began + s.at) {
            let n = numbers(&s.with);
            match s.what.as_str() {
                "move" => {
                    let to = pos2(n[0], n[1]);
                    let from = if self.pointer.x < 0.0 { to + vec2(180.0, 140.0) } else { self.pointer };
                    self.glide = Some((from, to, now, n.get(2).copied().unwrap_or(0.6).max(0.01) as f64));
                }
                "down" => {
                    let e = self.button(true);
                    raw.events.push(e);
                }
                "up" => {
                    let e = self.button(false);
                    raw.events.push(e);
                }
                "click" => {
                    let e = self.button(true);
                    raw.events.push(e);
                    // (Held as long as a finger holds it.)
                    let up = Step { at: s_at(&self.steps) + 0.09, what: "up".into(), with: String::new() };
                    self.steps.pop_front();
                    let at = self.steps.iter().position(|s| s.at > up.at).unwrap_or(self.steps.len());
                    self.steps.insert(at, up);
                    continue;
                }
                "type" => {
                    self.typing.extend(s.with.chars());
                    self.typed = now;
                }
                "key" => {
                    let key = egui::Key::from_name(&s.with).unwrap_or_else(|| panic!("film: no key {}", s.with));
                    raw.events.extend([true, false].map(|pressed| Event::Key { key, physical_key: None, pressed, repeat: false, modifiers: Default::default() }));
                }
                "wheel" => self.wheel = Some((n[0], now + n.get(1).copied().unwrap_or(0.4) as f64)),
                _ => return,
            }
            self.steps.pop_front();
        }
    }

    /// The pointer, over everything.
    fn draw(&self, ctx: &Context) {
        if self.pointer.x < 0.0 {
            return;
        }
        let at = |x: f32, y: f32| self.pointer + vec2(x, y) * if self.pressed { 1.12 } else { 1.3 };
        let p = ctx.layer_painter(egui::LayerId::debug());
        let line = [at(0.0, 0.0), at(0.0, 16.0), at(3.7, 12.6), at(6.2, 18.4), at(8.7, 17.3), at(6.2, 11.7), at(11.2, 11.3)];
        // (It is not convex: the arrow, and its tail.)
        let white = egui::Stroke::new(3.2, Color32::WHITE);
        p.add(egui::Shape::closed_line(line.to_vec(), white));
        p.add(egui::Shape::convex_polygon(vec![line[0], line[1], line[2], line[5], line[6]], Color32::BLACK, egui::Stroke::NONE));
        p.add(egui::Shape::convex_polygon(vec![line[2], line[3], line[4], line[5]], Color32::BLACK, egui::Stroke::NONE));
    }

    /// This frame, to the end of the film.
    fn take(&self, ctx: &Context) {
        self.taking.store(true, SeqCst);
        let (taking, ffmpeg, out, c) = (self.taking.clone(), self.ffmpeg.clone(), self.out.clone(), ctx.clone());
        ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::ScreenshotCallback::new(move |img| {
            let [w, h] = img.resolution();
            let bytes: Vec<u8> = img.pixels().iter().flat_map(|c| c.to_array()).collect();
            let mut to = ffmpeg.lock().unwrap();
            let child = to.get_or_insert_with(|| {
                Command::new("ffmpeg")
                    .args(["-hide_banner", "-loglevel", "error", "-y", "-f", "rawvideo", "-pix_fmt", "rgba", "-s", &format!("{w}x{h}"), "-r", &FPS.to_string(), "-i", "-"])
                    .args(["-c:v", "libx264rgb", "-qp", "0", "-preset", "ultrafast", &out])
                    .stdin(Stdio::piped())
                    .spawn()
                    .expect("film: ffmpeg")
            });
            child.stdin.as_mut().unwrap().write_all(&bytes).expect("film: ffmpeg stopped");
            taking.store(false, SeqCst);
            c.request_repaint();
        })));
    }
}

fn s_at(steps: &std::collections::VecDeque<Step>) -> f64 {
    steps.front().map_or(0.0, |s| s.at)
}

impl App {
    /// Whether what is on screen is still being worked out.
    pub(super) fn film_busy(&self) -> bool {
        self.docs.values().any(|d| d.building().is_some() || d.latest.is_none())
    }

    /// The film's next steps, and its next frame.
    pub(super) fn film(&mut self, ctx: &Context) {
        let Some(mut film) = self.film.take() else { return };
        ctx.request_repaint();
        let busy = self.film_busy();
        if film.began.is_none() && self.frame > 60 && !busy {
            film.began = film.clock;
        }
        let working = busy || self.docs.values().any(|d| d.testing(None)) || self.active.is_some_and(|id| self.editor.simulation.working(id));
        // (Half a minute at most: something it no longer shows may never be done.)
        if film.held.is_some_and(|until| Instant::now() >= until && (!working || Instant::now() >= until + Duration::from_secs(30))) {
            film.held = None;
        }
        let now = film.clock.unwrap_or(0.0);
        while film.held.is_none() && film.began.is_some_and(|b| film.steps.front().is_some_and(|s| now >= b + s.at)) {
            let s = &film.steps[0];
            if ["move", "down", "up", "click", "type", "key", "wheel"].contains(&s.what.as_str()) {
                break;
            }
            let Step { what, with, .. } = film.steps.pop_front().unwrap();
            match what.as_str() {
                "roll" => film.rolling = true,
                "cut" => film.rolling = false,
                "hold" => film.held = Some(Instant::now() + Duration::from_secs_f32(numbers(&with).first().copied().unwrap_or(0.2))),
                "act" => self.act(ctx, &with),
                "pen" | "swap" => {
                    let text = &self.docs[&self.active.expect("film: no design is open")].text;
                    // (It is there a moment before it writes.)
                    let pen = |at, gone, new: String| Some(Pen { at, gone, left: new.chars().collect(), next: now + 0.35 });
                    film.pen = if what == "pen" {
                        let (n, new) = with.split_once(' ').expect("film: pen line text");
                        let at = text.split_inclusive('\n').take(n.parse::<usize>().expect("film: pen line text") - 1).map(str::len).sum();
                        let new = if new == "-" { String::new() } else { new.replace('~', " ") };
                        pen(at, 0, format!("\n{new}"))
                    } else {
                        let (old, new) = with.split_once(" => ").expect("film: swap old => new");
                        let at = text.find(old).unwrap_or_else(|| panic!("film: no `{old}`"));
                        pen(at + old.len(), old.len(), new.into())
                    };
                }
                "end" => {
                    if let Some(mut c) = film.ffmpeg.lock().unwrap().take() {
                        drop(c.stdin.take());
                        let _ = c.wait();
                    }
                    self.leaving.0 = true;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    return;
                }
                _ => self.film_design(&what, &with, now),
            }
        }
        if !busy {
            self.film_pen(&mut film, now);
        }
        film.draw(ctx);
        if film.rolling && film.held.is_none() && !busy && film.took != now && !film.taking.load(SeqCst) {
            film.took = now;
            film.take(ctx);
        }
        self.film = Some(film);
    }

    /// The agent's writing, as far as it is by `now`. (It is built once it is all there.)
    fn film_pen(&mut self, film: &mut Film, now: f64) {
        let Some(pen) = &mut film.pen else { return };
        let Some(d) = self.active.and_then(|id| self.docs.get_mut(&id)) else { return };
        while now >= pen.next && (pen.gone > 0 || !pen.left.is_empty()) {
            pen.next += 1.0 / KEYS;
            if pen.gone > 0 {
                pen.at -= 1;
                pen.gone -= 1;
                d.text.remove(pen.at);
            } else if let Some(c) = pen.left.pop_front() {
                d.text.insert(pen.at, c);
                // (A new line's end comes first, and it writes before that.)
                pen.at += if c == '\n' { 0 } else { c.len_utf8() };
            }
        }
        d.disk = d.text.clone();
        self.editor.explorer.agent = Some((pen.at, now));
        if pen.gone == 0 && pen.left.is_empty() {
            std::fs::write(&d.path, &d.text).expect("film: write");
            d.edited(now - 1.0);
            film.pen = None;
        }
    }

    /// What the agent does to the design that is open.
    fn film_design(&mut self, what: &str, with: &str, now: f64) {
        let Some(id) = self.active else { panic!("film: {what}: no design is open") };
        match what {
            "send" => self.editor.chat.replay_send(id, now),
            "say" => self.editor.chat.replay(id, serde_json::from_str(with).unwrap_or_else(|e| panic!("film: {with}: {e}")), now),
            "solves" => self.docs.get_mut(&id).into_iter().for_each(|d| d.solves = true),
            "sway" => self.editor.simulation.sway(id),
            "speed" => {
                let (joint, rpm) = with.split_once(' ').expect("film: speed joint rpm");
                self.editor.model.assembly.at_speed(joint, rpm.parse().unwrap());
            }
            "param" | "write" => {
                let (name, n) = with.rsplit_once(' ').unwrap_or_else(|| panic!("film: {what} {with}"));
                let text = if what == "param" {
                    crate::tutorial::with_param(&self.docs[&id].text, name, n.parse().unwrap())
                } else {
                    crate::tutorial::features(&std::fs::read_to_string(name).unwrap_or_else(|e| panic!("film: {name}: {e}")), n.parse().unwrap())
                };
                if let Some(d) = self.docs.get_mut(&id) {
                    std::fs::write(&d.path, &text).expect("film: write");
                    (d.text, d.disk) = (text.clone(), text);
                    // (At once: there is no more typing to wait for.)
                    d.edited(now - 1.0);
                } else {
                    let dir = std::env::temp_dir().join(format!("ploceus-film-{}", std::process::id()));
                    std::fs::create_dir_all(&dir).expect("film: folder");
                    let f = dir.join(std::path::Path::new(name).file_name().unwrap());
                    std::fs::write(&f, text).expect("film: write");
                    self.agent_file(id, &f);
                }
            }
            // (Framed again as it grows.)
            "frame" => _ = self.editor.model.framed_for.insert(id, usize::MAX),
            _ => panic!("film: what is `{what}`?"),
        }
    }
}
