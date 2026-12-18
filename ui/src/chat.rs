//! Chat side pane and composer, laid out like Claude Code's desktop app: your
//! messages as tinted blocks, replies as plain prose, and the work in between
//! as quiet lines that open on click. A run of research calls folds into one
//! summary ("Read a file, rendered a view ›"); each file change gets its own
//! line with its +/− counts and opens to a highlighted diff; commands and other
//! calls open to an IN / OUT card; thinking shows as "Thought for 9s ›". While
//! Panda works, a status line (a turning spark, a shimmering verb, the time)
//! closes the transcript and Esc stops it. The chat list (`ThreadBar.svelte`),
//! model picker and context popover keep the old app's design.
//!
//! Dummy data only: each design keeps its chats here, and sending a message
//! plays a short fake run (thinking, two tool calls, a canned reply).

use std::collections::{HashMap, HashSet};
use std::f32::consts::{FRAC_PI_2, TAU};
use std::sync::Arc;

use egui::text::{LayoutJob, TextFormat, TextWrapping};
use egui::{Align2, Color32, CornerRadius, CursorIcon, FontId, Galley, Id, Painter, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};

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
    /// `steer`: a message sent while Panda worked ("pending" / "delivered").
    User { id: u64, text: String, steer: Option<&'static str> },
    Assistant { id: u64, text: String },
    Thinking { id: u64, text: String, seconds: u32, streaming: bool, started: f64 },
    Tool { id: u64, name: &'static str, label: String, detail: String, status: Status, args: Option<String>, output: Option<String> },
    Checks { id: u64, items: Vec<Check> },
    Turn { id: u64, seconds: u32, time: String, model: &'static str },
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
}

#[derive(Default)]
struct Design {
    threads: Vec<Thread>,
    /// The chat shown; `None` is the fresh, empty "New chat".
    current: Option<u64>,
}

/// A fake run of Panda in one chat.
struct Run {
    design: u32,
    thread: u64,
    started: f64,
    stage: u8,
}

struct Picker {
    opened: f64,
    effort: bool,
}

pub struct ChatState {
    /// Showing the list of chats (ThreadBar overview) instead of one chat.
    pub list: bool,
    designs: HashMap<u32, Design>,
    text: String,
    model: usize,
    effort: usize,
    picking: bool,
    picker: Option<Picker>,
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
    /// A scene's switch to the Effort page, at this time.
    effort_at: Option<f64>,
    list_at: Option<f64>,
    thread_done: bool,
    /// Start the chat scrolled to the top (a screenshot scene).
    scene_top: bool,
    jump: bool,
}

impl Default for ChatState {
    fn default() -> Self {
        Self {
            list: false,
            designs: HashMap::new(),
            text: String::new(),
            model: 0,
            effort: 1,
            picking: false,
            picker: None,
            context: None,
            run: None,
            open: HashSet::new(),
            next_id: 1000,
            mount: None,
            mounted_at: 0.0,
            seen: HashMap::new(),
            seen_c: HashMap::new(),
            menus_done: false,
            effort_at: None,
            list_at: None,
            thread_done: false,
            scene_top: false,
            jump: false,
        }
    }
}

struct Model {
    label: &'static str,
    provider: &'static str,
    note: Option<&'static str>,
    window: f32,
}

const MODELS: [Model; 4] = [
    Model { label: "Auto", provider: "Mistral for edits, Sol for the rest", note: Some("Recommended"), window: 1_048_576.0 },
    Model { label: "GPT-6.2 Sol", provider: "OpenAI", note: None, window: 400_000.0 },
    Model { label: "Gemini Neon", provider: "Google", note: None, window: 1_048_576.0 },
    Model { label: "Mistral 5 Flash", provider: "Mistral", note: Some("Low cost"), window: 1_048_576.0 },
];
const EFFORTS: [(&str, Option<&str>); 4] = [("Low", None), ("Medium", Some("Recommended")), ("High", None), ("Extra", None)];

fn seed(design: u32) -> Design {
    if design != 1 {
        return Design::default();
    }
    let user = |id, text: &str| Item::User { id, text: text.into(), steer: None };
    let assistant = |id, text: &str| Item::Assistant { id, text: text.into() };
    let tool = |id, name, detail: &str, args: Option<&str>, output: Option<&str>| Item::Tool {
        id,
        name,
        label: String::new(),
        detail: detail.into(),
        status: Status::Done,
        args: args.map(String::from),
        output: output.map(String::from),
    };
    let first = Thread {
        id: 1,
        title: "I am making a box to hold sensors to gather…".into(),
        period: "Previous 7 days".into(),
        when: "Wednesday at 2:55 PM".into(),
        stamp: 1.0,
        items: vec![
            user(10, "I am making a box to hold sensors to gather telemetry on my bike: an ESP32 board (52 × 28 mm), a 600 mAh LiPo and an IMU. It should sit on the 31.8 mm downtube and have a door I can slide open to swap the battery."),
            Item::Thinking {
                id: 11,
                text: "**Planning the enclosure**\nThe board, battery and IMU stack to about 24 mm, so a 29 mm tall body with 2 mm walls leaves room for standoffs. A saddle cut to the tube's radius keeps it from rocking, and two strap slots hold it on.\n\n**Choosing the door**\nA sliding door in rails is easier to print than a hinge and needs no screws.".into(),
                seconds: 9,
                streaming: false,
                started: 0.0,
            },
            tool(12, "skill", "panda-shell", None, Some("Hollow parts: shell() a solid with a wall thickness, then cut the openings.")),
            tool(13, "write_file", "sensor_box.panda", Some("part body {\n  box(79, 31.8, 29) |> shell(2.0, open: top)\n  saddle(tube: 31.8) |> cut\n  strap_slot(x: -22) |> cut\n  strap_slot(x: 22) |> cut\n}\n\npart door {\n  plate(79, 31.8, 2.2) |> rails(1.2)\n  vents(count: 4, pitch: 3.2) |> cut\n}"), None),
            tool(14, "render", "Assembled, iso view", None, None),
            assistant(15, "The first render shows the door rails touching the lid lip; widening the slot by 0.4 mm."),
            tool(16, "edit_file", "sensor_box.panda", Some("- rails(1.2)\n+ rails(1.2, clearance: 0.4)"), None),
            tool(17, "render", "Front and top views", None, None),
            assistant(
                18,
                "I modelled a two-part enclosure that saddles the 31.8 mm downtube:\n\n- **Sensor box body**: 79 × 31.8 × 29 mm with 2 mm walls, a curved underside that sits on the tube, and two slots for hook-and-loop straps.\n- **Sliding top door**: runs in 1.2 mm rails with 0.4 mm clearance, so you can swap the battery without tools.\n\nInside there is room for the ESP32 on four `M2` standoffs, the LiPo in a pocket under it, and the IMU at the front, where vibration is lowest. The vents on the door keep the board cool on long rides.\n\nPrint both parts in PETG with the door flat on the bed; neither needs supports. Want me to add a cable gland for an external sensor?",
            ),
            Item::Checks {
                id: 19,
                items: vec![
                    Check { name: "Wall thickness", value: "2.0 mm", target: "≥ 1.6 mm" },
                    Check { name: "Board clearance", value: "1.4 mm", target: "≥ 1 mm" },
                    Check { name: "Door travel", value: "62 mm", target: "≥ 55 mm" },
                    Check { name: "Saddle radius", value: "15.9 mm", target: "= 15.9 mm" },
                    Check { name: "Overhangs", value: "38°", target: "≤ 45°" },
                    Check { name: "Prints without supports", value: "yes", target: "" },
                ],
            },
            Item::Turn { id: 20, seconds: 134, time: "2:58 PM".into(), model: "GPT-6.2 Sol" },
            user(21, "Make the strap slots a little wider, my straps are 15 mm."),
            tool(22, "edit_file", "sensor_box.panda", Some("- strap_slot(x: -22)\n- strap_slot(x: 22)\n+ strap_slot(x: -22, width: 16)\n+ strap_slot(x: 22, width: 16)"), None),
            tool(23, "render", "Underside view", None, None),
            assistant(24, "Done: both strap slots are now **16 mm** wide, leaving 0.5 mm either side of a 15 mm strap. The walls around them are still 2 mm, so the body keeps its stiffness."),
            Item::Turn { id: 25, seconds: 41, time: "3:01 PM".into(), model: "Mistral 5 Flash" },
        ],
    };
    let second = Thread {
        id: 2,
        title: "What are the weak points on this design? Run simulations. I'm printing with PLA, 50% infill".into(),
        period: "Previous 7 days".into(),
        when: "Wednesday at 3:07 PM".into(),
        stamp: 2.0,
        items: vec![
            user(30, "What are the weak points on this design? Run simulations. I'm printing with PLA, 50% infill"),
            tool(31, "bash", "simulate --load strap --material PLA", Some("$ panda simulate --load strap --material PLA --infill 0.5"), Some("Static: max stress 11.2 MPa at the strap slot corners\nSafety factor 2.9")),
            tool(32, "bash", "simulate --load drop --height 1m", Some("$ panda simulate --load drop --height 1m"), Some("Drop: max stress 24.8 MPa at the door rails\nSafety factor 1.3")),
            assistant(
                33,
                "Two places carry most of the load:\n\n1. **Strap slot corners**: the straps pull the body onto the tube, peaking at 11 MPa. That's a safety factor of about 2.9 in PLA, which is fine.\n2. **Door rails**: in a 1 m drop the rails see 25 MPa, a safety factor of only 1.3. A fillet at the rail roots would roughly halve that.\n\nPLA also softens in a hot car, so for summer rides PETG is the safer choice.",
            ),
            Item::Turn { id: 34, seconds: 96, time: "3:09 PM".into(), model: "GPT-6.2 Sol" },
        ],
    };
    Design { threads: vec![first, second], current: None }
}

impl ChatState {
    /// Panda is working on this design now (the builds strip's `live` step).
    pub fn running_on(&self, design: u32) -> bool {
        self.run.as_ref().is_some_and(|r| r.design == design)
    }

    fn design(&mut self, id: u32) -> &mut Design {
        self.designs.entry(id).or_insert_with(|| seed(id))
    }

    fn id(&mut self) -> u64 {
        self.next_id += 1;
        self.next_id
    }

    fn running_in(&self, design: u32, thread: Option<u64>) -> bool {
        self.run.as_ref().is_some_and(|r| r.design == design && Some(r.thread) == thread)
    }

    /// Send `text` in the shown chat; a new chat becomes a thread of its own.
    /// While Panda works in it, the message steers it instead.
    fn send(&mut self, design: u32, text: String, now: f64) {
        let id = self.id();
        let tid = self.id();
        let current = self.design(design).current;
        let steering = self.running_in(design, current);
        let d = self.design(design);
        let thread = match d.current {
            Some(t) => t,
            None => {
                let mut title: String = text.chars().take(44).collect();
                if text.chars().count() > 44 {
                    title = title.trim_end().to_string() + "…";
                }
                d.threads.push(Thread { id: tid, title, period: String::new(), when: String::new(), stamp: 0.0, items: vec![] });
                d.current = Some(tid);
                tid
            }
        };
        let th = d.threads.iter_mut().find(|t| t.id == thread).unwrap();
        th.stamp = now + 100.0;
        th.period = "Today".into();
        th.when = format!("Today at {}", clock(now));
        th.items.push(Item::User { id, text, steer: steering.then_some("pending") });
        if !steering {
            self.run = Some(Run { design, thread, started: now, stage: 0 });
        }
        self.list = false;
    }

    /// Step the fake run along: thinking, a file read, a render, then the reply.
    fn advance(&mut self, now: f64) {
        let Some(run) = &self.run else { return };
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
                detail: "sensor_box.panda".into(),
                status: Status::Running,
                args: None,
                output: Some("part body {\n  box(79, 31.8, 29) |> shell(2.0, open: top)\n  …\n}".into()),
            });
            next = 2;
        } else if stage == 2 && age > 4.2 {
            finish(&mut th.items);
            th.items.push(Item::Tool { id: ids[2], name: "render", label: "Rendering".into(), detail: "Assembled, iso view".into(), status: Status::Running, args: None, output: None });
            next = 3;
        } else if stage == 3 && age > 5.8 {
            finish(&mut th.items);
            th.items.push(Item::Assistant {
                id: ids[3],
                text: "This build of Panda runs on **dummy data**, so nothing in the model changed. A real reply would:\n\n- describe what changed and why,\n- list the parts it rebuilt, and\n- run the design's checks again.\n\nAsk for another change to see the next reply.".into(),
            });
            th.items.push(Item::Turn { id: ids[4], seconds: age.round() as u32, time: clock(now), model: "Mistral 5 Flash" });
            self.run = None;
            return;
        }
        if let Some(r) = &mut self.run {
            r.stage = next;
        }
    }

    fn stop(&mut self, now: f64) {
        let Some(run) = self.run.take() else { return };
        let id = self.id();
        if let Some(th) = self.designs.get_mut(&run.design).and_then(|d| d.threads.iter_mut().find(|t| t.id == run.thread)) {
            th.items.retain(|i| !matches!(i, Item::Tool { status: Status::Running, .. }));
            for it in th.items.iter_mut() {
                if let Item::Thinking { streaming, seconds, started, .. } = it {
                    if *streaming {
                        *streaming = false;
                        *seconds = ((now - *started) as u32).max(1);
                    }
                }
            }
            th.items.push(Item::Turn { id, seconds: (now - run.started).round() as u32, time: clock(now), model: "Mistral 5 Flash" });
        }
    }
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
    List { ordered: bool, items: Vec<String> },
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
    for line in text.lines() {
        let l = line.trim_start();
        let bullet = l.strip_prefix("- ").or_else(|| l.strip_prefix("* "));
        let numbered = l.split_once(". ").filter(|(n, _)| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit())).map(|(_, r)| r);
        if l.is_empty() {
            flush(&mut para, &mut out);
        } else if let Some(h) = l.strip_prefix('#') {
            flush(&mut para, &mut out);
            let level = 1 + h.chars().take_while(|c| *c == '#').count() as u8;
            out.push(MdBlock::Heading(level, h.trim_start_matches('#').trim().to_string()));
        } else if let Some(s) = bullet.or(numbered) {
            flush(&mut para, &mut out);
            let ordered = bullet.is_none();
            match out.last_mut() {
                Some(MdBlock::List { ordered: o, items }) if *o == ordered => items.push(s.to_string()),
                _ => out.push(MdBlock::List { ordered, items: vec![s.to_string()] }),
            }
        } else {
            para.push(l);
        }
    }
    flush(&mut para, &mut out);
    out
}

/// Inline Markdown (`**bold**`, `` `code` ``) as a wrapped layout job, and
/// the char ranges of its code spans (drawn as chips behind the text).
#[allow(clippy::too_many_arguments)]
fn md_job(text: &str, size: f32, line_h: f32, color: Color32, weight: u16, bold: u16, width: f32) -> (LayoutJob, Vec<(usize, usize)>) {
    let mut job = LayoutJob::default();
    let mut codes = vec![];
    let (mut strong, mut code, mut after_code) = (false, false, false);
    let mut buf = String::new();
    let mut at = 0usize;
    let push = |job: &mut LayoutJob, s: &str, strong: bool, code: bool, after_code: bool, at: &mut usize, codes: &mut Vec<(usize, usize)>| {
        if s.is_empty() {
            return;
        }
        let n = s.chars().count();
        // Room for the chip's padding either side of a code span.
        let lead = if code || after_code { size * 0.3 } else { 0.0 };
        let fmt = if code {
            codes.push((*at, *at + n));
            TextFormat { font_id: mono(size * 0.84, 450), color, line_height: Some(line_h), ..Default::default() }
        } else {
            TextFormat { font_id: sans(size, if strong { bold } else { weight }), color, line_height: Some(line_h), ..Default::default() }
        };
        job.append(s, lead, fmt);
        *at += n;
    };
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if !code && chars[i] == '*' && chars.get(i + 1) == Some(&'*') {
            push(&mut job, &buf, strong, code, after_code, &mut at, &mut codes);
            after_code &= buf.is_empty();
            buf.clear();
            strong = !strong;
            i += 2;
            continue;
        }
        if chars[i] == '`' {
            push(&mut job, &buf, strong, code, after_code, &mut at, &mut codes);
            after_code = code;
            buf.clear();
            code = !code;
            i += 1;
            continue;
        }
        buf.push(chars[i]);
        i += 1;
    }
    push(&mut job, &buf, strong, code, after_code, &mut at, &mut codes);
    job.wrap = TextWrapping { max_width: width, ..Default::default() };
    (job, codes)
}

/// Lays out `text` and paints it at `pos` with its code spans on rounded
/// chips. Returns the height.
#[allow(clippy::too_many_arguments)]
fn md_text(ui: &Ui, p: &Painter, t: &Theme, pos: Pos2, text: &str, size: f32, line_h: f32, color: Color32, weight: u16, bold: u16, width: f32) -> f32 {
    let (job, codes) = md_job(text, size, line_h, color, weight, bold, width);
    let g = ui.fonts_mut(|f| f.layout_job(job));
    if color != Color32::TRANSPARENT {
        let pad = size * 0.28;
        for (a, b) in codes {
            // One chip per row the span covers.
            let mut start: Option<Rect> = None;
            let mut last = Rect::NOTHING;
            let flush = |s: Rect, e: Rect| {
                let r = Rect::from_min_max(pos2(s.left() - pad, s.center().y - size * 0.68), pos2(e.right() + pad, s.center().y + size * 0.62)).translate(pos.to_vec2());
                p.rect(r, cr(5.0), t.bg2, Stroke::new(1.0, t.line), StrokeKind::Inside);
            };
            for ci in a..b {
                let l = g.pos_from_cursor(egui::text::CCursor::new(ci));
                let r = g.pos_from_cursor(egui::text::CCursor::new(ci + 1));
                let glyph = if (r.top() - l.top()).abs() < 0.5 { Rect::from_min_max(l.min, pos2(r.left(), l.bottom())) } else { Rect::from_min_max(l.min, pos2(l.left() + size * 0.5, l.bottom())) };
                match start {
                    Some(s) if (s.top() - glyph.top()).abs() < 0.5 => last = glyph,
                    Some(s) => {
                        flush(s, last);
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
                flush(s, last);
            }
        }
    }
    let h = g.size().y;
    p.galley(pos, g, color);
    h
}

/// `.md`: paragraphs, headings and lists. Returns the height used.
#[allow(clippy::too_many_arguments)]
fn md(ui: &Ui, p: &Painter, pos: Pos2, w: f32, text: &str, size: f32, lh_em: f32, color: Color32) -> f32 {
    let t = theme(ui.ctx());
    let line_h = (size * lh_em).round();
    let marker = if color == Color32::TRANSPARENT { color } else { t.text2 };
    let mut y = pos.y;
    let gap = size * 0.85;
    for (k, b) in md_parse(text).iter().enumerate() {
        if k > 0 {
            y += if matches!(b, MdBlock::Heading(..)) { size * 1.25 } else { gap };
        }
        match b {
            MdBlock::Para(s) => {
                y += md_text(ui, p, &t, pos2(pos.x, y), s, size, line_h, color, 400, 650, w);
            }
            MdBlock::Heading(level, s) => {
                let hs = size * [1.36, 1.22, 1.1, 1.0][(*level as usize - 1).min(3)];
                let h = md_text(ui, p, &t, pos2(pos.x, y), s, hs, (hs * 1.3).round(), color, 650, 650, w);
                y += h + size * 0.45 - gap;
            }
            MdBlock::List { ordered, items } => {
                // ul/ol padding-left 1.35em, li padding-left .18em, li + li margin-top .35em.
                let indent = size * 1.35 + size * 0.18;
                for (n, s) in items.iter().enumerate() {
                    if n > 0 {
                        y += size * 0.35;
                    }
                    let h = md_text(ui, p, &t, pos2(pos.x + indent, y), s, size, line_h, color, 400, 650, w - indent);
                    let first = line_h / 2.0;
                    if *ordered {
                        let m = galley(ui, format!("{}.", n + 1), sans(size, 620), marker);
                        put(p, pos2(pos.x + size * 1.35 - size * 0.25, y + first), Align2::RIGHT_CENTER, m);
                    } else {
                        p.circle_filled(pos2(pos.x + size * 0.72, y + first + 0.5), size * 0.16, marker);
                    }
                    y += h;
                }
            }
        }
    }
    y - pos.y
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
// appears. Everything runs on `now()`, which `PANDA_CHAT_T_MS=<ms>` freezes that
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

/// The chat's clock in seconds. With `PANDA_CHAT_T_MS` set it stops that long
/// after its first reading, so every animation a scene starts on its first
/// frame is held at that point.
fn now(ctx: &egui::Context) -> f64 {
    static FREEZE: std::sync::OnceLock<Option<f64>> = std::sync::OnceLock::new();
    let real = ctx.input(|i| i.time);
    match FREEZE.get_or_init(|| std::env::var("PANDA_CHAT_T_MS").ok().and_then(|v| v.trim().parse::<f64>().ok()).map(|ms| ms / 1000.0)) {
        None => real,
        Some(t) => {
            let start = ctx.data_mut(|d| *d.get_temp_mut_or_insert_with(gid("chat-clock-start"), || real));
            real.min(start + t)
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

#[allow(dead_code)]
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
    if let Some(r) = &st.run {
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
            Some("editor-chat-run") => {
                st.design(design).current = Some(1);
                st.send(design, "Make the door 1 mm thicker.".into(), now);
                if let Some(r) = &mut st.run {
                    r.started = now - 3.5;
                }
                st.text = "Also round the corners".into();
            }
            // The run ends 0.1s in: the pill tucks away, "Worked for" slides in.
            Some("editor-chat-end") => {
                st.design(design).current = Some(1);
                st.send(design, "Make the door 1 mm thicker.".into(), now);
                if let Some(r) = &mut st.run {
                    r.started = now - 5.7;
                }
                for _ in 0..3 {
                    st.advance(now);
                }
            }
            // Panda works in the first chat while the second is open.
            Some("editor-chat-elsewhere") => {
                st.design(design).current = Some(1);
                st.send(design, "Make the door 1 mm thicker.".into(), now);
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
    // `.bar`: height 46 → 54 and padding 12 → 18 (220ms --ease) in the overview,
    // where its border fades out (160ms).
    let bk = tb(&cui, gid("chat-bar"), st.list, 0.22, EASE);
    let border = 1.0 - tb(&cui, gid("chat-bar-border"), st.list, 0.16, CSS_EASE);
    // 56 tall, as the stage's tab bar, so the two rules line up.
    let bar = Rect::from_min_size(col.min, vec2(col.width(), 56.0));
    let pad = 12.0 + 6.0 * bk;
    if st.list {
        overview(st, &mut cui, col, bar, pad, border, design, now);
    } else {
        let body = Rect::from_min_max(pos2(col.left(), bar.bottom()), col.max);
        chat_body(st, &mut cui, body, design, now);
        thread_bar(st, &mut cui, bar, pad, border, design, now);
    }
}

/// The chat's header: a breadcrumb, "Chats / title", as Claude Code shows
/// "project / session". "Chats" goes back to the list.
#[allow(clippy::too_many_arguments)]
fn thread_bar(st: &mut ChatState, ui: &mut Ui, bar: Rect, pad: f32, border: f32, design: u32, now: f64) {
    let t = theme(ui.ctx());
    let p = ui.painter().clone();
    widgets::hline(&p, bar.left(), bar.right(), bar.bottom() - 0.5, alpha(t.line, border));
    let cy = bar.center().y;
    let d = st.design(design);
    let current = d.current;
    let title = current.and_then(|id| d.threads.iter().find(|t| t.id == id)).map(|t| t.title.clone()).unwrap_or_else(|| "New chat".into());
    let font = sans(13.5, 520);
    // "Chats": a quiet link with a pill behind it on hover.
    let cg = galley(ui, "Chats", font.clone(), t.text2);
    let crumb = Rect::from_min_size(pos2(bar.left() + pad - 8.0, cy - 13.0), vec2(cg.size().x + 16.0, 26.0));
    let resp = widgets::click_area(ui, crumb, "chat-crumb").on_hover_text("All chats in this design");
    let h = tb(ui, resp.id.with("hover"), resp.hovered(), 0.16, EASE);
    let press = tween(ui.ctx(), resp.id.with("press"), if resp.is_pointer_button_down_on() { 0.95 } else { 1.0 }, 0.2, 0.0, SPRING);
    let m = mark(ui);
    p.rect_filled(crumb, cr(13.0), alpha(t.bg2, h));
    put(&p, pos2(crumb.left() + 8.0, cy), Align2::LEFT_CENTER, galley(ui, "Chats", font.clone(), lerp_color(t.text2, t.text, h)));
    transform_since(ui, m, crumb.center(), press, egui::Vec2::ZERO);
    if resp.clicked() {
        st.list = true;
    }
    let slash = put(&p, pos2(crumb.right() + 2.0, cy), Align2::LEFT_CENTER, galley(ui, "/", font, t.muted));
    let mut right = bar.right() - pad;
    let live = st.running_in(design, current);
    let others = !live && st.run.as_ref().is_some_and(|r| r.design == design);
    if let Some(born) = appear(&mut st.seen, "busy".into(), others, now) {
        // Panda is working in another chat of this design.
        let (op, sc, _) = pop(played(ui.ctx(), born, 0.3, SPRING));
        let r = Rect::from_center_size(pos2(right - 5.5, cy), vec2(11.0, 11.0));
        let mut dp = p.clone();
        dp.multiply_opacity(op);
        let m = mark(ui);
        working_dots(ui, &dp, r.center(), 11.0, t.text, born);
        transform_since(ui, m, r.center(), sc, egui::Vec2::ZERO);
        let _ = ui.interact(r, ui.scope_id().with("busy"), Sense::hover()).on_hover_text("Working in another chat");
        right -= 11.0 + 8.0;
    }
    let x = slash.right() + 8.0;
    // The title cross-fades in when it changes (a new chat gets its name).
    let tid = gid(("chat-title", design, current));
    let born = appear(&mut st.seen, format!("title-{title}"), true, now).unwrap_or(now);
    let q = played(ui.ctx(), born, 0.3, EASE);
    let mut tp = p.clone();
    tp.multiply_opacity(q.clamp(0.0, 1.0));
    let g = galley_elide(ui, &title, sans(13.5, 600), t.text, (right - x).max(10.0));
    let r = put(&tp, pos2(x + 4.0 * (1.0 - q), cy), Align2::LEFT_CENTER, g);
    let _ = ui.interact(r, tid, Sense::hover()).on_hover_text(&title);
}

#[allow(clippy::too_many_arguments)]
fn overview(st: &mut ChatState, ui: &mut Ui, rect: Rect, bar: Rect, pad: f32, border: f32, design: u32, now: f64) {
    let t = theme(ui.ctx());
    let p = ui.painter().clone();
    widgets::hline(&p, bar.left(), bar.right(), bar.bottom() - 0.5, alpha(t.line, border));
    let cy = bar.center().y;
    put(&p, pos2(bar.left() + pad, cy), Align2::LEFT_CENTER, galley_ls(ui, "Chats", sans(19.0, 690), t.text, -0.65 / 19.0));
    // New chat: a small ink pill. background-color 150ms; scale 150ms --ease, .96 pressed.
    let font = sans(13.0, 630);
    let w = 12.0 + 15.0 + 6.0 + widgets::text_width(ui, "New chat", font.clone()) + 12.0;
    let nb = Rect::from_min_size(pos2(bar.right() - pad - w, cy - 15.0), vec2(w, 30.0));
    let resp = widgets::click_area(ui, nb, "chat-new").on_hover_text("New chat in this design");
    let bg = tc(ui, resp.id.with("bg"), if resp.hovered() { t.accent_hover } else { t.accent }, 0.15, CSS_EASE);
    let sc = tween(ui.ctx(), resp.id.with("press"), if resp.is_pointer_button_down_on() { 0.96 } else { 1.0 }, 0.15, 0.0, EASE);
    let m = mark(ui);
    p.rect_filled(nb, cr(15.0), bg);
    paint(&p, icons::SQUARE_PEN, pos2(nb.left() + 12.0 + 7.5, cy), 15.0, t.on_accent);
    put(&p, pos2(nb.left() + 12.0 + 15.0 + 6.0, cy), Align2::LEFT_CENTER, galley(ui, "New chat", font, t.on_accent));
    transform_since(ui, m, nb.center(), sc, egui::Vec2::ZERO);
    if resp.clicked() {
        st.design(design).current = None;
        st.list = false;
    }

    let list = Rect::from_min_max(pos2(rect.left(), bar.bottom()), rect.max);
    let mut lui = ui.new_child(egui::UiBuilder::new().max_rect(list).id_salt("chat-list"));
    lui.set_clip_rect(list.intersect(ui.clip_rect()));
    let mut threads: Vec<Thread> = st.design(design).threads.iter().filter(|t| !t.items.is_empty()).cloned().collect();
    threads.sort_by(|a, b| b.stamp.total_cmp(&a.stamp));
    let running = st.run.as_ref().filter(|r| r.design == design).map(|r| r.thread);
    let mut pick = None;
    let mut delete = None;
    let seen = &mut st.seen;
    egui::ScrollArea::vertical().id_salt(("chat-list-scroll", design)).auto_shrink([false, false]).show(&mut lui, |ui| {
        let top = ui.max_rect().top();
        let x0 = list.left() + 10.0;
        let w = list.width() - 20.0;
        let p = ui.painter().clone();
        let mut y = top;
        if threads.is_empty() {
            let g = widgets::galley_wrap(ui, "Send a message to start your first chat.", sans(13.0, 400), t.text2, w - 20.0);
            put(&p, pos2(list.center().x, y + 24.0), Align2::CENTER_TOP, g);
            y += 24.0 + 19.5 + 24.0;
        }
        let mut k = 0;
        while k < threads.len() {
            let period = threads[k].period.clone();
            let group: Vec<&Thread> = threads[k..].iter().take_while(|t| t.period == period).collect();
            k += group.len();
            // h3: 14.5px / 21.75, margin 7 10 8 (2 when first, 16 after a card).
            y += if k == group.len() { 2.0 } else { 16.0 };
            put(&p, pos2(x0 + 10.0, y + 10.875), Align2::LEFT_CENTER, galley(ui, &period, sans(14.5, 540), t.text2));
            y += 21.75 + 8.0;
            let tfont = sans(15.0, 640);
            let mfont = sans(12.5, 480);
            let tw = w - 2.0 - 24.0 - 22.0 - 9.0;
            let layouts: Vec<(Arc<Galley>, f32)> = group
                .iter()
                .map(|th| {
                    let g = widgets::galley_lh(ui, &th.title, tfont.clone(), t.text, tw, 20.25, 2);
                    let h = 13.0 + g.size().y + 1.0 + 18.75 + 13.0;
                    (g, h)
                })
                .collect();
            let card_h = layouts.iter().map(|l| l.1).sum::<f32>() + (group.len() as f32 - 1.0) + 2.0;
            let card = Rect::from_min_size(pos2(x0, y), vec2(w, card_h));
            p.rect_filled(card, cr(16.0), t.bg1);
            let mut ry = y + 1.0;
            for (n, (th, (g, h))) in group.iter().zip(layouts).enumerate() {
                if n > 0 {
                    widgets::hline(&p, card.left() + 1.0, card.right() - 1.0, ry + 0.5, t.line2);
                    ry += 1.0;
                }
                let row = Rect::from_min_size(pos2(card.left() + 1.0, ry), vec2(w - 2.0, h));
                let resp = ui.interact(row, ui.scope_id().with(("thread", th.id)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
                let over = ui.rect_contains_pointer(row);
                // .row: background .16s; .delete: opacity .15s.
                let hv = tb(ui, resp.id.with("hv"), over, 0.16, CSS_EASE);
                if hv > 0.0 {
                    p.rect_filled(row, corners(n == 0, n + 1 == group.len(), 15), alpha(mix(t.text, 0.05, t.bg1), hv));
                }
                let cy = row.center().y;
                let sym = pos2(row.left() + 12.0 + 11.0, cy);
                if let Some(born) = appear(seen, format!("dots-{}", th.id), running == Some(th.id), now) {
                    working_dots(ui, &p, sym, 14.0, t.text, born);
                } else {
                    paint(&p, icons::MESSAGE_SQUARE_TEXT, sym, 18.0, t.text2);
                }
                let tx = row.left() + 12.0 + 22.0 + 9.0;
                let gh = g.size().y;
                put(&p, pos2(tx, ry + 13.0), Align2::LEFT_TOP, g);
                let my = ry + 13.0 + gh + 1.0 + 9.375;
                let mut mx = tx;
                if running == Some(th.id) {
                    let r = put(&p, pos2(mx, my), Align2::LEFT_CENTER, galley(ui, "Working", sans(12.5, 600), t.text));
                    let r2 = put(&p, pos2(r.right() + 6.0, my), Align2::LEFT_CENTER, galley(ui, "·", mfont.clone(), t.text2));
                    mx = r2.right() + 6.0;
                }
                put(&p, pos2(mx, my), Align2::LEFT_CENTER, galley(ui, &th.when, mfont.clone(), t.text2));
                // Delete appears on hover.
                let db = Rect::from_center_size(pos2(row.right() - 4.0 - 15.0, cy), vec2(30.0, 30.0));
                let busy = running == Some(th.id);
                let dop = tb(ui, resp.id.with("del-op"), over, 0.15, CSS_EASE);
                let mut on_delete = false;
                let dresp = ui.interact(db, ui.scope_id().with(("del", th.id)), if busy || !over { Sense::hover() } else { Sense::click() });
                let dh = over && !busy && dresp.hovered();
                // `.delete:disabled { cursor: default }`; otherwise a button's pointer.
                if dh {
                    ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                } else if over && busy && dresp.hovered() {
                    ui.ctx().set_cursor_icon(CursorIcon::Default);
                }
                let dbg = tc(ui, dresp.id.with("bg"), if dh { bad_on(&t, t.bg) } else { t.bg }, 0.15, CSS_EASE);
                let dfg = tc(ui, dresp.id.with("fg"), if busy { t.muted } else if dh { t.bad } else { t.text2 }, 0.15, CSS_EASE);
                if dop > 0.0 {
                    p.circle_filled(db.center(), 15.0, alpha(dbg, dop));
                    paint(&p, icons::TRASH2, db.center(), 15.0, alpha(dfg, dop));
                }
                if over {
                    let dresp = dresp.on_hover_text(if busy { "Stop Panda before deleting this chat" } else { "Delete" });
                    on_delete = dresp.hovered();
                    if dresp.clicked() && !busy {
                        delete = Some(th.id);
                    }
                }
                if resp.clicked() && !on_delete {
                    pick = Some(th.id);
                }
                if !on_delete && resp.hovered() {
                    let _ = resp.on_hover_text(&th.title);
                }
                ry += h;
            }
            p.rect_stroke(card, cr(16.0), Stroke::new(1.0, t.line), StrokeKind::Inside);
            y += card_h;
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

/// One entry of the transcript: an item, a run of research-like tool calls
/// shown as one line, or a file change shown with its diff.
enum Seg {
    Item(usize),
    Explore { id: u64, tools: Vec<usize> },
    Edit(usize),
}

fn is_edit(name: &str) -> bool {
    matches!(name, "write_file" | "edit_file")
}

fn segments(items: &[Item]) -> Vec<Seg> {
    let mut out: Vec<Seg> = vec![];
    for (i, it) in items.iter().enumerate() {
        match it {
            Item::Tool { name, .. } if is_edit(name) => out.push(Seg::Edit(i)),
            Item::Tool { id, .. } => match out.last_mut() {
                Some(Seg::Explore { tools, .. }) => tools.push(i),
                _ => out.push(Seg::Explore { id: *id, tools: vec![i] }),
            },
            Item::Assistant { text, .. } if text.trim().is_empty() => {}
            _ => out.push(Seg::Item(i)),
        }
    }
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
        (_, Seg::Item(i)) if matches!(items[*i], Item::Turn { .. }) => 8.0,
        (Seg::Item(i), _) if matches!(items[*i], Item::User { .. }) => 16.0,
        (Seg::Item(i), _) if matches!(items[*i], Item::Turn { .. }) => 22.0,
        (a, b) if tooly(items, a) && tooly(items, b) => 2.0,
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
            y += match s {
                Seg::Item(i) => item_row(st, ui, &ctx, &items, *i, pos, cw),
                Seg::Explore { id, tools } => explore_row(st, ui, &ctx, &items, *id, tools, pos, cw),
                Seg::Edit(i) => edit_row(st, ui, &ctx, &items[*i], pos, cw),
            };
        }
        if let Some(born) = status_born {
            y += if segs.is_empty() { 0.0 } else { 14.0 };
            y += status_row(ui, &ctx, born, started, pos2(x0, y), cw);
        }
        y += 16.0;
        ui.allocate_rect(Rect::from_min_max(pos2(body.left(), top), pos2(body.right(), y)), Sense::hover());
    });
    // Jump to the bottom when scrolled up: pops in, gone at once at the bottom.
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
    let para = lh(ui, "Describe a part, share a link, or attach a photo.", sans(14.5, 400), t.text2, pw, 21.75);
    let ph = para.size().y;
    let total = 30.0 + 6.0 + ph + if recent > 0 { 18.0 + 34.0 } else { 0.0 };
    let cx = area.center().x;
    let rise = (1.0 - q) * 8.0;
    let mut y = (area.center().y - total / 2.0).max(area.top());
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
const PROSE_LH: f32 = 1.6;
/// Height of a quiet one-line row (tool calls, thinking, checks).
const LINE: f32 = 26.0;

#[allow(clippy::too_many_arguments)]
fn item_row(st: &mut ChatState, ui: &mut Ui, ctx: &Ctx, items: &[Item], i: usize, pos: Pos2, w: f32) -> f32 {
    let t = &ctx.t;
    match &items[i] {
        Item::User { id, text, steer } => user_row(st, ui, ctx, *id, text, *steer, pos, w),
        Item::Assistant { id, text } => {
            let born = appear(&mut st.seen, format!("a-{id}"), true, ctx.now).unwrap_or(ctx.now);
            let (rui, pos, _) = row_ui(ui, pos, w, born, 0.4, 6.0, ("assistant", id));
            let p = rui.painter().clone();
            md(&rui, &p, pos, w, text, PROSE, PROSE_LH, t.text)
        }
        Item::Checks { id, items: checks } => checks_row(st, ui, ctx, *id, checks, pos, w),
        Item::Turn { id, seconds, time, model } => {
            // A quiet footer: how long the turn took, the model Auto picked, the time.
            let born = appear(&mut st.seen, format!("turn-{id}"), true, ctx.now).unwrap_or(ctx.now);
            let (rui, pos, _) = row_ui(ui, pos, w, born, 0.5, 0.0, ("turn", id));
            let p = rui.painter().clone();
            let cy = pos.y + 9.0;
            let font = sans(12.0, 450);
            let r = put(&p, pos2(pos.x, cy), Align2::LEFT_CENTER, galley(&rui, format!("Worked for {}", duration(*seconds)), font.clone(), t.muted));
            let r = put(&p, pos2(r.right() + 6.0, cy), Align2::LEFT_CENTER, galley(&rui, "·", font.clone(), t.muted));
            let rr = put(&p, pos2(r.right() + 6.0, cy), Align2::LEFT_CENTER, galley(&rui, *model, font.clone(), t.muted));
            let _ = ui.interact(rr, ui.scope_id().with(("route", id)), Sense::hover()).on_hover_text(format!("Auto picked {model}."));
            let r = put(&p, pos2(rr.right() + 6.0, cy), Align2::LEFT_CENTER, galley(&rui, "·", font.clone(), t.muted));
            put(&p, pos2(r.right() + 6.0, cy), Align2::LEFT_CENTER, galley(&rui, time.as_str(), font, t.muted));
            18.0
        }
        Item::Thinking { .. } => thinking(st, ui, ctx, &items[i], pos, w),
        Item::Tool { .. } => 0.0,
    }
}

/// Your message, on the right in a soft gray bubble as Claude Code shows it.
/// A steering message (sent while Panda worked) is outlined instead, with its
/// state above it.
#[allow(clippy::too_many_arguments)]
fn user_row(st: &mut ChatState, ui: &mut Ui, ctx: &Ctx, id: u64, text: &str, steer: Option<&'static str>, pos: Pos2, w: f32) -> f32 {
    let t = &ctx.t;
    let born = appear(&mut st.seen, format!("u-{id}"), true, ctx.now).unwrap_or(ctx.now);
    let (rui, pos, q) = row_ui(ui, pos, w, born, 0.45, 0.0, ("user", id));
    let m = mark(&rui);
    let p = rui.painter().clone();
    let max = (w * 0.82).max(120.0);
    let g = lh(&rui, text, sans(PROSE, 400), t.text, max - 32.0, (PROSE * 1.5).round());
    let size = vec2(g.size().x + 32.0, g.size().y + 22.0);
    let mut y = pos.y;
    if let Some(s) = steer {
        let note = match s {
            "pending" => "Steering · read at Panda’s next step",
            "delivered" => "Steered",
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
        paint(&p, icons::CORNER_DOWN_RIGHT, pos2(pos.x + w - tw - 12.0, y + 8.0), 12.0, col);
        y += 22.0;
    }
    let r = Rect::from_min_size(pos2(pos.x + w - size.x, y), size);
    if steer.is_some() {
        dashed(&p, r, 16.0, t.line2);
    } else {
        p.rect_filled(r, cr(16.0), t.bg2);
    }
    p.galley(r.min + vec2(16.0, 11.0), g, t.text);
    // Grows in from its top right corner as it lands.
    transform_since(&rui, m, r.right_top(), 0.96 + 0.04 * q, vec2(0.0, 8.0 * (1.0 - q)));
    y + size.y - pos.y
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
        let g = shimmer(ui, "Thinking", sans(13.5, 500), t.muted, t.text, age, w);
        let lr = put(&p, pos2(pos.x, cy), Align2::LEFT_CENTER, g);
        if age >= 2.0 {
            put(&p, pos2(lr.right() + 6.0, cy), Align2::LEFT_CENTER, galley(ui, duration(age.round() as u32), sans(13.0, 450), t.muted));
        }
        let plain = plain_of(text);
        if plain.is_empty() {
            return LINE;
        }
        let line = 19.0;
        let cw = w - 14.0;
        let g = lh(ui, &plain, sans(12.5, 400), t.text2, cw, line);
        let full = g.size().y;
        let win = full.min(line * 3.0);
        let top = pos.y + LINE + 2.0;
        p.rect_filled(Rect::from_min_size(pos2(pos.x + 2.0, top), vec2(1.5, win)), 1.0, t.line2);
        let clip = Rect::from_min_size(pos2(pos.x + 14.0, top), vec2(cw, win)).intersect(ui.clip_rect());
        let cp = p.with_clip_rect(clip);
        cp.galley(pos2(pos.x + 14.0, top + win - full), g, t.text2);
        // Older lines fade into the panel as new ones push them up.
        fade(&cp, Rect::from_min_size(pos2(pos.x + 14.0, top), vec2(cw, win * 0.7)), t.bg, true);
        return LINE + 2.0 + win;
    }
    if text.trim().is_empty() {
        return 0.0;
    }
    // "Thought for 9s ›": opens to the whole trace.
    let key = format!("think-{id}");
    let open = st.open.contains(&key);
    let label = if *seconds > 0 { format!("Thought for {}", duration(*seconds)) } else { "Thought".into() };
    let font = sans(13.5, 500);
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
        let mh = md_measure(ui, fw, text, 13.5, 1.55);
        let full = 4.0 + mh + 8.0;
        let (shown, clip) = body_clip(ui, pos.y + LINE, full, k);
        let mut bp = p.with_clip_rect(clip);
        bp.multiply_opacity(slide_opacity(k));
        let top = pos.y + LINE + 4.0 - 4.0 * (1.0 - k);
        bp.rect_filled(Rect::from_min_size(pos2(pos.x + 2.0, top), vec2(1.5, mh)), 1.0, t.line2);
        md(ui, &bp, pos2(pos.x + 14.0, top), fw, text, 13.5, 1.55, t.text2);
        h += shown;
    }
    h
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

/// While Panda works: a turning spark, a verb that shimmers and changes every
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
    let font = sans(13.5, 520);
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
    put(&p, pos2(vr.right().max(x + 60.0) + 8.0, cy), Align2::LEFT_CENTER, galley(&rui, meta, sans(12.5, 450), t.muted));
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

/// "Read a skill, rendered 2 views": each kind once, in the order first used.
fn summary(items: &[Item], tools: &[usize]) -> String {
    let mut kinds: Vec<(&str, &str, usize)> = vec![];
    for &i in tools {
        if let Item::Tool { name, .. } = &items[i] {
            match kinds.iter_mut().find(|k| k.0 == group_of(name)) {
                Some(k) => k.2 += 1,
                None => kinds.push((group_of(name), name, 1)),
            }
        }
    }
    let s = kinds.iter().map(|(_, name, n)| phrase(name, *n)).collect::<Vec<_>>().join(", ");
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

/// A run of research-like calls. One call shows as itself ("Rendered Front
/// view"); several fold into a summary line that opens to the list. While one
/// runs, the line shows it, shimmering.
#[allow(clippy::too_many_arguments)]
fn explore_row(st: &mut ChatState, ui: &mut Ui, ctx: &Ctx, items: &[Item], id: u64, tools: &[usize], pos: Pos2, w: f32) -> f32 {
    let t = &ctx.t;
    let born = appear(&mut st.seen, format!("x-{id}"), true, ctx.now).unwrap_or(ctx.now);
    let (mut rui, pos, _) = row_ui(ui, pos, w, born, 0.3, 4.0, ("explore", id));
    let ui = &mut rui;
    let p = ui.painter().clone();
    let cy = pos.y + LINE / 2.0;
    if let Some(Item::Tool { id: rid, label, detail, .. }) = tools.iter().map(|&i| &items[i]).find(|i| matches!(i, Item::Tool { status: Status::Running, .. })) {
        let sb = appear(&mut st.seen, format!("spin-{rid}"), true, ctx.now).unwrap_or(ctx.now);
        spinner(ui, &p, pos2(pos.x + 7.0, cy), 14.0, t.text2, sb);
        let age = (ctx.now - sb) as f32;
        let g = shimmer(ui, &format!("{label} {detail}"), sans(13.5, 500), t.text2, t.text, age, w - 24.0);
        put(&p, pos2(pos.x + 20.0, cy), Align2::LEFT_CENTER, g);
        return LINE;
    }
    if let [one] = tools {
        return action_line(st, ui, ctx, &items[*one], pos, w);
    }
    let key = format!("x-open-{id}");
    let open = st.open.contains(&key);
    let text = summary(items, tools);
    let font = sans(13.5, 500);
    let tw = widgets::text_width(ui, &text, font.clone()).min(w - 24.0);
    let ls = line_state(ui, Rect::from_min_size(pos2(pos.x - 6.0, pos.y), vec2(tw + 6.0 + 24.0 + 6.0, LINE)), ("explore-line", id), open, true);
    let fg = lerp_color(t.text2, t.text, ls.hover.max(ls.turn * 0.6));
    let end = spans(ui, &p, pos.x, cy, pos.x + w - 20.0, &[(text, font, fg)]);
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
        let h = action_line(st, &mut lui, ctx, &items[i], pos2(pos.x + 14.0 + 6.0 * (1.0 - q), y), w - 14.0);
        y += h;
    }
    let full = y + 4.0 - (pos.y + LINE);
    bui.painter().rect_filled(Rect::from_min_size(pos2(pos.x + 2.0, pos.y + LINE + 4.0), vec2(1.5, full - 10.0)), 1.0, t.line2);
    ui.ctx().data_mut(|d| d.insert_temp(hid, full));
    LINE + shown
}

/// One call on its own line: icon, verb, what it worked on. With arguments or
/// output it opens to an IN / OUT card.
fn action_line(st: &mut ChatState, ui: &mut Ui, ctx: &Ctx, item: &Item, pos: Pos2, w: f32) -> f32 {
    let t = &ctx.t;
    let Item::Tool { id, name, detail, args, output, .. } = item else { return 0.0 };
    let p = ui.painter().clone();
    let cy = pos.y + LINE / 2.0;
    let key = format!("act-{id}");
    let open = st.open.contains(&key);
    let has_body = args.is_some() || output.is_some();
    let vf = sans(13.5, 500);
    let df = if *name == "bash" { mono(12.5, 450) } else { sans(13.5, 500) };
    let vw = widgets::text_width(ui, verb(name), vf.clone());
    let dw = widgets::text_width(ui, detail, df.clone());
    let hit = Rect::from_min_size(pos2(pos.x - 6.0, pos.y), vec2((20.0 + vw + 5.0 + dw + 24.0 + 6.0).min(w + 6.0), LINE));
    let ls = line_state(ui, hit, ("act", id), open, has_body);
    let fg = lerp_color(t.text2, t.text, ls.hover.max(ls.turn * 0.6));
    paint(&p, action_icon(name), pos2(pos.x + 7.0, cy), 14.0, alpha(fg, 0.85));
    let end = spans(ui, &p, pos.x + 20.0, cy, pos.x + w - 20.0, &[(verb(name).to_string(), vf, fg), (detail.clone(), df, t.text)]);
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

/// "Edited sensor_box.panda +2 −2": the file and the lines it gained and lost,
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
        let g = shimmer(ui, &format!("{} {detail}", if label.is_empty() { "Editing" } else { label }), sans(13.5, 500), t.text2, t.text, (ctx.now - sb) as f32, w - 24.0);
        put(&p, pos2(pos.x + 20.0, cy), Align2::LEFT_CENTER, g);
        return LINE;
    }
    let lines = diff_lines(name, args.as_deref());
    let adds = lines.iter().filter(|l| l.sign == '+').count();
    let dels = lines.iter().filter(|l| l.sign == '-').count();
    let key = format!("edit-{id}");
    let open = st.open.contains(&key);
    let has_body = !lines.is_empty();
    let vf = sans(13.5, 500);
    let nf = sans(13.5, 620);
    let cf = mono(12.5, 500);
    let width = 20.0 + widgets::text_width(ui, verb(name), vf.clone()) + 5.0 + widgets::text_width(ui, detail, nf.clone()) + 70.0;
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
/// ones green and removed ones red, highlighted as Panda code. The lines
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

/// One line of Panda code, highlighted: keywords, calls, numbers, strings,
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
    let font = sans(13.5, 500);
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

const TA_FONT: f32 = 15.0;
const TA_LINE: f32 = 22.0;
/// The row of controls under the input box.
const CONTROLS: f32 = 32.0;
const SEND: f32 = 30.0;

fn text_layout(ui: &Ui, text: &str, color: Color32, wrap: f32) -> Arc<Galley> {
    let mut job = LayoutJob::default();
    job.append(text, 0.0, TextFormat { font_id: sans(TA_FONT, 400), color, line_height: Some(TA_LINE), ..Default::default() });
    job.wrap = TextWrapping { max_width: wrap, ..Default::default() };
    ui.fonts_mut(|f| f.layout_job(job))
}

/// The text's width inside a box `width` wide: padding and the send button.
fn ta_width(width: f32) -> f32 {
    width - 2.0 - 14.0 - 8.0 - SEND - 8.0
}

/// The textarea's height: its rows plus 6px padding above and below, 34..240.
fn textarea_height(ui: &Ui, text: &str, width: f32) -> f32 {
    let g = text_layout(ui, text, Color32::WHITE, ta_width(width));
    let rows = g.rows.len().max(1) as f32;
    (rows * TA_LINE + 12.0).clamp(34.0, 240.0)
}

/// The title of the chat Panda works in, when that is not the shown one.
fn busy_elsewhere(st: &ChatState, design: u32) -> Option<String> {
    let run = st.run.as_ref().filter(|r| r.design == design)?;
    let d = st.designs.get(&design)?;
    (d.current != Some(run.thread)).then(|| d.threads.iter().find(|t| t.id == run.thread).map(|t| t.title.clone()).unwrap_or_else(|| "another chat".into()))
}

const BANNER: f32 = 36.0;

fn box_height(app: &App, ui: &Ui, width: f32) -> f32 {
    let st = &app.editor.chat;
    let banner = if app.active.is_some_and(|d| busy_elsewhere(st, d).is_some()) { BANNER } else { 0.0 };
    1.0 + banner + 8.0 + textarea_height(ui, &st.text, width) + 8.0 + 1.0
}

/// Height the composer needs at `width`: the input box (it grows with its
/// text) and the controls under it.
pub fn composer_height(app: &App, ui: &Ui, width: f32) -> f32 {
    box_height(app, ui, width) + 4.0 + CONTROLS
}

/// The composer under the side panel, filling `rect`: a rounded input box with
/// send inside it, and a quiet row of controls below.
pub fn composer(app: &mut App, ui: &mut Ui, rect: Rect) {
    let t = theme(ui.ctx());
    let Some(design) = app.active else { return };
    let now = now(ui.ctx());
    let kind = app.current().map(|p| p.model).unwrap_or(crate::data::ModelKind::Empty);
    // Selecting on the model is offered only when the design has one.
    let can_select = !crate::data::parts(kind).is_empty();
    let scene = app.editor.scene.clone();
    let box_h = box_height(app, ui, rect.width());
    let st = &mut app.editor.chat;
    let elsewhere = busy_elsewhere(st, design);
    let d = st.design(design);
    let current = d.current;
    let has_timeline = current.is_some_and(|id| d.threads.iter().any(|t| t.id == id && !t.items.is_empty()));
    let thread_count = d.threads.len() + usize::from(current.is_none());
    let steering = st.running_in(design, current);
    let placeholder = if steering {
        "Steer Panda: it reads this at its next step"
    } else if elsewhere.is_some() {
        "Wait for Panda to finish in the other chat"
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
    widgets::shadows(&p, boxr, cr(14.0), &sh);
    p.rect(boxr, cr(14.0), t.surface, Stroke::new(1.0, border), StrokeKind::Inside);
    // A click on the box's empty space focuses the text.
    let card_resp = ui.interact(boxr, id.with("card"), Sense::click());
    if card_resp.clicked() {
        ui.ctx().memory_mut(|m| m.request_focus(id));
    }

    // Enter sends; Shift+Enter starts a new line. Esc stops Panda.
    let mut send = focused && ui.input_mut(|i| !i.modifiers.shift && !i.modifiers.command && i.consume_key(egui::Modifiers::NONE, egui::Key::Enter));
    if steering && focused && st.picker.is_none() && st.context.is_none() && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
        st.stop(now);
    }

    // Panda works in another chat: a strip across the box's top.
    let mut top = boxr.top() + 1.0;
    if let Some(born) = appear(&mut st.seen_c, "elsewhere".into(), elsewhere.is_some(), now) {
        let title = elsewhere.clone().unwrap_or_default();
        let q = played(ui.ctx(), born, 0.3, EASE);
        let b = Rect::from_min_size(pos2(boxr.left() + 1.0, top), vec2(boxr.width() - 2.0, BANNER));
        let mut bp = p.clone();
        bp.multiply_opacity(q.clamp(0.0, 1.0));
        bp.rect_filled(b, corners(true, false, 13), t.bg1);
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
        job.append("Panda is working in ", 0.0, f(t.text2, 400));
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

    // The text: padding 6px 10px inside the box's 8px.
    let ta_h = textarea_height(ui, &st.text, rect.width());
    let inner = Rect::from_min_size(pos2(boxr.left() + 1.0 + 14.0, top + 8.0 + 6.0), vec2(ta_width(rect.width()), ta_h - 12.0));
    if card_resp.hovered() && ui.ctx().pointer_hover_pos().is_some_and(|q| inner.expand(6.0).contains(q)) {
        ui.ctx().set_cursor_icon(CursorIcon::Text);
    }
    if st.text.is_empty() {
        put(&p, pos2(inner.left(), inner.top() + TA_LINE / 2.0), Align2::LEFT_CENTER, galley_elide(ui, placeholder, sans(TA_FONT, 400), t.muted, inner.width()));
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
        .font(sans(TA_FONT, 400))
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

    // Send, in the box's bottom right corner. While Panda works it turns into
    // Stop, or Steer once there's text. Each state pops in as it takes over.
    let send_c = pos2(boxr.right() - 1.0 - 8.0 - SEND / 2.0, boxr.bottom() - 1.0 - 8.0 - 17.0);
    let send_r = Rect::from_center_size(send_c, vec2(SEND, SEND));
    let has_text = !st.text.trim().is_empty();
    let can_send = has_text && elsewhere.is_none();
    let mode = if steering && !has_text { "stop" } else if steering { "steer" } else { "send" };
    let mborn = appear(&mut st.seen_c, format!("btn-{mode}"), true, now).unwrap_or(now);
    for other in ["stop", "steer", "send"] {
        if other != mode {
            appear(&mut st.seen_c, format!("btn-{other}"), false, now);
        }
    }
    let resp = ui.interact(send_r, id.with(("send", mode)), if mode == "stop" || can_send { Sense::click() } else { Sense::hover() });
    let resp = resp.on_hover_text(match mode {
        "stop" => "Stop (Esc)",
        "steer" => "Steer: Panda reads it at its next step (Enter)",
        _ if elsewhere.is_some() => "Panda is working in another chat",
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

    // The controls under the box: attach and select on the left; the model,
    // its effort and the context ring on the right.
    let cy = boxr.bottom() + 4.0 + CONTROLS / 2.0;
    let left = rect.left() + 4.0;
    let right = rect.right() - 4.0;
    let ghost = |ui: &mut Ui, c: Pos2, salt: &str, enabled: bool, active: bool| -> (egui::Response, Color32, Color32) {
        let r = Rect::from_center_size(c, vec2(28.0, 28.0));
        let resp = ui.interact(r, id.with(salt), if enabled { Sense::click() } else { Sense::hover() });
        if enabled && resp.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        let bg = tc(ui, resp.id.with("bg"), if active { t.accent } else if enabled && resp.hovered() { t.bg3 } else { alpha(t.bg3, 0.0) }, 0.18, EASE);
        let fg = tc(ui, resp.id.with("fg"), if active { t.on_accent } else if !enabled { t.muted } else if resp.hovered() { t.text } else { t.text2 }, 0.18, EASE);
        (resp, bg, fg)
    };
    let attach_c = pos2(left + 14.0, cy);
    let (aresp, abg, afg) = ghost(ui, attach_c, "attach", !steering, false);
    let aresp = aresp.on_hover_text(if steering { "Attachments can be sent once Panda finishes" } else { "Attach images, CAD models (STEP, IGES, 3MF, STL, OBJ, FreeCAD…), DXF, SVG or PDFs" });
    p.circle_filled(attach_c, 14.0, abg);
    paint(&p, icons::PLUS, attach_c, 16.0, afg);
    let mut notes = vec![];
    if aresp.clicked() {
        notes.push("Attaching files isn't wired up yet: this build shows dummy data.".to_string());
    }
    let mut hint_x = attach_c.x + 14.0 + 8.0;
    if let Some(born) = appear(&mut st.seen_c, "select".into(), can_select, now) {
        let sc = pos2(attach_c.x + 14.0 + 4.0 + 14.0, cy);
        let picking = st.picking;
        let (sresp, bg, fg) = ghost(ui, sc, "select", true, picking);
        let sresp = sresp.on_hover_text(if picking { "Stop selecting (Esc)" } else { "Select a face or edge on the model" });
        let (op, s, dy) = pop(played(ui.ctx(), born, 0.3, SPRING));
        let mut sp = p.clone();
        sp.multiply_opacity(op);
        let m = mark(ui);
        sp.circle_filled(sc, 14.0, bg);
        paint(&sp, icons::POINTER, sc, 17.0, fg);
        transform_since(ui, m, sc, s, vec2(0.0, dy));
        if sresp.clicked() {
            st.picking = !st.picking;
        }
        if st.picking && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            st.picking = false;
        }
        hint_x = sc.x + 14.0 + 8.0;
    }

    // Context ring: a 16px ring whose fill and hue follow how full it is.
    let meter_c = pos2(right - 14.0, cy);
    let window = MODELS[st.model].window;
    let used: f32 = context_parts(st, design, current).iter().sum();
    let share = (used / window).min(1.0);
    let (mresp, mbg, _) = ghost(ui, meter_c, "context-meter", true, false);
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

    // Model and effort: "Auto  Medium", one quiet button.
    let nf = sans(13.0, 520);
    let ng = galley(ui, MODELS[st.model].label, nf.clone(), t.text2);
    let eg = galley(ui, EFFORTS[st.effort].0, sans(13.0, 450), t.muted);
    let tw = 9.0 + ng.size().x + 6.0 + eg.size().x + 4.0 + 12.0 + 7.0;
    let trig = Rect::from_min_size(pos2(mr.left() - 4.0 - tw, cy - 14.0), vec2(tw, 28.0));
    let tresp = widgets::click_area(ui, trig, "model-picker").on_hover_text("Model and effort for the next message");
    let th = tb(ui, tresp.id.with("hover"), tresp.hovered() || st.picker.is_some(), 0.15, EASE);
    p.rect_filled(trig, cr(14.0), alpha(t.bg3, th));
    let nr = put(&p, pos2(trig.left() + 9.0, cy), Align2::LEFT_CENTER, galley(ui, MODELS[st.model].label, nf, lerp_color(t.text2, t.text, th)));
    let er = put(&p, pos2(nr.right() + 6.0, cy), Align2::LEFT_CENTER, eg);
    let open_k = tb(ui, tresp.id.with("open"), st.picker.is_some(), 0.22, EASE);
    paint_rot(&p, icons::CHEVRON_DOWN, pos2(er.right() + 4.0 + 6.0, cy), 14.0, t.muted, open_k * std::f32::consts::PI);
    if tresp.clicked() {
        st.picker = if st.picker.is_some() { None } else { Some(Picker { opened: now, effort: false }) };
        st.context = None;
    }

    // While Panda works: what Enter and Esc do, if there's room.
    if let Some(born) = appear(&mut st.seen_c, "keys".into(), steering, now) {
        let q = played(ui.ctx(), born, 0.3, EASE);
        let hint = if has_text { "Enter to steer" } else { "Esc to stop" };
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
            Some("menu-model-picker") => st.picker = Some(Picker { opened: now, effort: false }),
            Some("menu-model-effort") => {
                st.picker = Some(Picker { opened: now - 1.0, effort: false });
                st.effort_at = Some(now + 0.05);
            }
            Some("menu-context") => st.context = Some(now),
            _ => {}
        }
    }

    if send && can_send {
        let text = st.text.trim().to_string();
        st.text.clear();
        st.send(design, text, now);
    }

    if st.picker.is_some() {
        picker_popup(st, ui.ctx(), &t, now, trig);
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

fn picker_popup(st: &mut ChatState, ctx: &egui::Context, t: &Theme, now: f64, trig: Rect) {
    if let Some(at) = st.effort_at {
        if now >= at {
            st.effort_at = None;
            if let Some(pk) = &mut st.picker {
                pk.effort = true;
            }
        } else {
            ctx.request_repaint();
        }
    }
    let Some(pk) = &st.picker else { return };
    let age = (now - pk.opened) as f32;
    // .picker: pop .18s --ease from the bottom right.
    let (op, sc, dy) = pop(played(ctx, pk.opened, 0.18, EASE));
    // Between the pages: height and the pages' transform 240ms --ease, their
    // opacity 150ms ease.
    let on = if pk.effort { 1.0 } else { 0.0 };
    let hk = tween(ctx, gid("picker-h"), on, 0.24, 0.0, EASE);
    let ek = tween(ctx, gid("picker-x"), on, 0.24, 0.0, EASE);
    let ok = tween(ctx, gid("picker-op"), on, 0.15, 0.0, CSS_EASE);
    let inner_w = 250.0;
    let (mut close, mut pick_model, mut pick_effort, mut set_page) = (false, None, None, None);
    let resp = egui::Area::new(gid("model-picker-popup"))
        .order(egui::Order::Foreground)
        .pivot(Align2::RIGHT_BOTTOM)
        .fixed_pos(pos2(trig.right(), trig.top() - 6.0))
        .constrain(false)
        .show(ctx, |ui| {
            ui.set_opacity(op);
            let m = mark(ui);
            let font = sans(14.0, 400);
            let pillf = sans(11.5, 400);
            // Model rows: label over provider, a note pill, the check.
            struct MRow {
                h: f32,
                text_w: f32,
                lbl: Arc<Galley>,
                sub: Arc<Galley>,
                pill: Option<Arc<Galley>>,
            }
            let rows: Vec<MRow> = MODELS
                .iter()
                .map(|m| {
                    let pill = m.note.map(|n| galley(ui, n, pillf.clone(), t.muted));
                    let pw = pill.as_ref().map_or(0.0, |g| g.size().x + 16.0 + 8.0);
                    let lbl = lh(ui, m.label, font.clone(), t.text, 400.0, 21.0);
                    // The text column shrinks to what the pill and check leave.
                    let room = inner_w - 24.0 - pw - 8.0 - 16.0;
                    let sub = lh(ui, m.provider, sans(12.0, 400), t.muted, room, 15.6);
                    let natural = lbl.size().x.max(widgets::text_width(ui, m.provider, sans(12.0, 400)));
                    MRow { h: (21.0 + sub.size().y + 12.0).max(38.0), text_w: natural.min(room), lbl, sub, pill }
                })
                .collect();
            let models_h: f32 = rows.iter().map(|r| r.h).sum::<f32>() + 11.0 + 38.0;
            let desc = lh(ui, "Higher reasoning effort can take longer and cost more.", sans(12.5, 400), t.muted, inner_w - 24.0, 18.125);
            let effort_h = 38.0 + 2.0 + desc.size().y + 6.0 + 38.0 * EFFORTS.len() as f32;
            let h = models_h + (effort_h - models_h) * hk;
            let (rect, _) = ui.allocate_exact_size(vec2(inner_w + 12.0 + 2.0, h + 12.0 + 2.0), Sense::click());
            let p0 = ui.painter().clone();
            widgets::card(&p0, rect, 16.0, t.surface, None, &t.shadow_lg());
            let clip = rect.shrink(1.0);
            let mut cui = ui.new_child(egui::UiBuilder::new().max_rect(clip).id_salt("picker-pages"));
            cui.set_clip_rect(clip);
            let p = cui.painter().clone();
            // .picker button: background .12s.
            let row_hover = |cui: &mut Ui, rr: Rect, salt: Id, live: bool, op: f32| {
                let resp = cui.interact(rr, salt, if live { Sense::click() } else { Sense::hover() });
                let hv = tb(cui, resp.id, resp.hovered() && live, 0.12, CSS_EASE);
                if hv > 0.0 {
                    cui.painter().rect_filled(rr, cr(10.0), alpha(t.bg2, hv * op));
                }
                if resp.hovered() && live {
                    cui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                }
                resp.clicked()
            };
            // Models page: top-anchored; slides left and fades as Effort opens.
            if ok < 1.0 || ek < 1.0 {
                let op = 1.0 - ok;
                let mut p = p.clone();
                p.multiply_opacity(op);
                let x = rect.left() + 1.0 + 6.0 - 36.0 * ek;
                let mut y = rect.top() + 1.0 + 6.0;
                for (i, r) in rows.iter().enumerate() {
                    let rr = Rect::from_min_size(pos2(x, y), vec2(inner_w, r.h));
                    if row_hover(&mut cui, rr, gid(("picker-model", i)), !pk.effort, op) {
                        pick_model = Some(i);
                    }
                    let cy = rr.center().y;
                    let ty = cy - (21.0 + r.sub.size().y) / 2.0;
                    p.galley(pos2(rr.left() + 12.0, ty), r.lbl.clone(), t.text);
                    p.galley(pos2(rr.left() + 12.0, ty + 21.0), r.sub.clone(), t.muted);
                    let text_w = r.text_w;
                    if let Some(pg) = &r.pill {
                        let pr = Rect::from_min_size(pos2(rr.left() + 12.0 + text_w + 8.0, cy - 9.625), vec2(pg.size().x + 16.0, 19.25));
                        p.rect_filled(pr, cr(9.6), t.bg2);
                        put(&p, pr.center(), Align2::CENTER_CENTER, pg.clone());
                    }
                    if i == st.model {
                        paint(&p, icons::CHECK, pos2(rr.right() - 12.0 - 8.0, cy), 16.0, t.accent);
                    }
                    y += r.h;
                }
                widgets::hline(&p, x + 8.0, x + inner_w - 8.0, y + 5.5, t.line);
                y += 11.0;
                let rr = Rect::from_min_size(pos2(x, y), vec2(inner_w, 38.0));
                if row_hover(&mut cui, rr, gid("picker-effort-row"), !pk.effort, op) {
                    set_page = Some(true);
                }
                let cy = rr.center().y;
                put(&p, pos2(rr.left() + 12.0, cy), Align2::LEFT_CENTER, galley(ui, "Effort", font.clone(), t.text));
                paint(&p, icons::CHEVRON_RIGHT, pos2(rr.right() - 12.0 - 7.5, cy), 15.0, t.muted);
                put(&p, pos2(rr.right() - 12.0 - 15.0 - 4.0, cy), Align2::RIGHT_CENTER, galley(ui, EFFORTS[st.effort].0, font.clone(), t.muted));
            }
            // Effort page: bottom-anchored; slides in from the right.
            if ok > 0.0 || ek > 0.0 {
                let op = ok;
                let mut p = p.clone();
                p.multiply_opacity(op);
                let x = rect.left() + 1.0 + 6.0 + 42.0 * (1.0 - ek);
                let mut y = rect.bottom() - 1.0 - 6.0 - effort_h;
                let rr = Rect::from_min_size(pos2(x, y), vec2(inner_w, 38.0));
                if row_hover(&mut cui, rr, gid("picker-back"), pk.effort, op) {
                    set_page = Some(false);
                }
                let cy = rr.center().y;
                paint(&p, icons::CHEVRON_LEFT, pos2(rr.left() + 12.0 + 7.5, cy), 15.0, t.text);
                put(&p, pos2(rr.left() + 12.0 + 15.0 + 8.0, cy), Align2::LEFT_CENTER, galley(ui, "Effort", font.clone(), t.text));
                y += 38.0 + 2.0;
                p.galley(pos2(x + 12.0, y), desc.clone(), t.muted);
                y += desc.size().y + 6.0;
                for (i, (label, note)) in EFFORTS.iter().enumerate() {
                    let rr = Rect::from_min_size(pos2(x, y), vec2(inner_w, 38.0));
                    if row_hover(&mut cui, rr, gid(("picker-effort-opt", i)), pk.effort, op) {
                        pick_effort = Some(i);
                    }
                    let cy = rr.center().y;
                    let lr = put(&p, pos2(rr.left() + 12.0, cy), Align2::LEFT_CENTER, galley(ui, *label, font.clone(), t.text));
                    if let Some(n) = note {
                        let pg = galley(ui, *n, pillf.clone(), t.muted);
                        let pr = Rect::from_min_size(pos2(lr.right() + 8.0, cy - 9.625), vec2(pg.size().x + 16.0, 19.25));
                        p.rect_filled(pr, cr(9.6), t.bg2);
                        put(&p, pr.center(), Align2::CENTER_CENTER, pg);
                    }
                    if i == st.effort {
                        paint(&p, icons::CHECK, pos2(rr.right() - 12.0 - 8.0, cy), 16.0, t.accent);
                    }
                    y += 38.0;
                }
            }
            p0.rect_stroke(rect, cr(16.0), Stroke::new(1.0, t.line2), StrokeKind::Inside);
            transform_since(ui, m, rect.max, sc, vec2(0.0, dy));
        });
    let full = resp.response.rect;
    // Close on a click outside (the trigger toggles it); Esc steps back first.
    if age > 0.05 && ctx.input(|i| i.pointer.any_pressed()) && ctx.pointer_interact_pos().is_some_and(|q| !full.contains(q) && !trig.contains(q)) {
        close = true;
    }
    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        if st.picker.as_ref().is_some_and(|p| p.effort) {
            set_page = Some(false);
        } else {
            close = true;
        }
    }
    if ctx.input(|i| i.modifiers.command && i.key_pressed(egui::Key::B)) {
        close = true;
    }
    if let Some(i) = pick_model {
        st.model = i;
        close = true;
    }
    if let Some(i) = pick_effort {
        st.effort = i;
        close = true;
    }
    if let (Some(e), Some(pk)) = (set_page, &mut st.picker) {
        pk.effort = e;
    }
    // It closes at once ({#if open}, no outro).
    if close {
        st.picker = None;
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
    let model = &MODELS[st.model];
    let window = model.window;
    let parts = context_parts(st, design, current);
    let used: f32 = parts.iter().sum();
    let available = (window - used).max(0.0);
    let resp = egui::Area::new(gid("context-popover")).order(egui::Order::Foreground).pivot(Align2::RIGHT_BOTTOM).fixed_pos(anchor).constrain(false).show(ctx, |ui| {
        ui.set_opacity(op);
        let m = mark(ui);
        let foot = lh(ui, "Panda trims older images and tool output as the chat grows.", sans(12.0, 400), t.text2, width - 2.0 - 32.0 - 14.0 - 8.0, 17.4);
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
        put(&p, pos2(tx, ty + 26.0 + 19.5 + 2.0 + 9.0), Align2::LEFT_CENTER, galley(ui, format!("{}· Estimated", model.label), sans(12.0, 400), t.text2));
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
}
