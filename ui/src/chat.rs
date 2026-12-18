//! Chat side pane (`ThreadBar.svelte`, `Chat.svelte`, `ToolGroup.svelte`,
//! `Thinking.svelte`, `Work.svelte`, `ChecksCard.svelte`, `WorkingDots.svelte`,
//! `chat-blocks.js`) and the composer card (`Composer.svelte`,
//! `ModelPicker.svelte`, `ContextMeter.svelte`).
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
    Assistant { id: u64, text: String, progress: bool },
    Thinking { id: u64, text: String, seconds: u32, streaming: bool, started: f64 },
    Tool { id: u64, name: &'static str, label: String, detail: String, status: Status, args: Option<String>, output: Option<String> },
    Checks { id: u64, items: Vec<Check> },
    Turn { id: u64, seconds: u32, time: String, model: &'static str },
}

impl Item {
    fn id(&self) -> u64 {
        match self {
            Item::User { id, .. }
            | Item::Assistant { id, .. }
            | Item::Thinking { id, .. }
            | Item::Tool { id, .. }
            | Item::Checks { id, .. }
            | Item::Turn { id, .. } => *id,
        }
    }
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

#[derive(Clone)]
struct Pill {
    design: u32,
    thread: Option<u64>,
    action: String,
    metrics: String,
    born: f64,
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
    /// The live pill as last drawn, and its exit (`out:scale`) once the run ends.
    pill: Option<Pill>,
    pill_exit: Option<(Pill, f64)>,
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
            pill: None,
            pill_exit: None,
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
    let assistant = |id, text: &str| Item::Assistant { id, text: text.into(), progress: false };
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
                progress: false,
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

// ================================================================ chat-blocks.js

/// One entry of `chatBlocks()`: an item, or a run of tool calls (with notes).
#[derive(Clone)]
enum Block {
    Item(usize),
    Tools { id: u64, items: Vec<usize> },
}

impl Block {
    fn id(&self, items: &[Item]) -> u64 {
        match self {
            Block::Item(i) => items[*i].id(),
            Block::Tools { id, .. } => *id,
        }
    }
}

/// One row of `groupWork()`.
enum Row {
    Item(usize),
    Work { id: u64, items: Vec<Block>, turn: Option<usize> },
}

fn chat_blocks(items: &[Item]) -> Vec<Block> {
    let mut blocks: Vec<Block> = vec![];
    let action = |blocks: &mut Vec<Block>, i: usize| {
        if let Some(Block::Tools { items, .. }) = blocks.last_mut() {
            items.push(i);
        } else {
            blocks.push(Block::Tools { id: items[i].id(), items: vec![i] });
        }
    };
    for (i, item) in items.iter().enumerate() {
        let next_is_tool = matches!(items.get(i + 1), Some(Item::Tool { .. }));
        match item {
            Item::Tool { .. } => action(&mut blocks, i),
            Item::Assistant { progress: true, .. } => blocks.push(Block::Item(i)),
            Item::Assistant { text, .. } if next_is_tool => {
                if !text.is_empty() {
                    action(&mut blocks, i)
                }
            }
            _ => blocks.push(Block::Item(i)),
        }
    }
    blocks
}

fn group_work(items: &[Item], blocks: Vec<Block>) -> Vec<Row> {
    let mut rows: Vec<Row> = vec![];
    let mut pending: Vec<Block> = vec![];
    let is_steer = |b: &Block| matches!(b, Block::Item(i) if matches!(items[*i], Item::User { steer: Some(_), .. }));
    let is_checks = |b: &Block| matches!(b, Block::Item(i) if matches!(items[*i], Item::Checks { .. }));
    let flush = |rows: &mut Vec<Row>, pending: &mut Vec<Block>, turn: Option<usize>| {
        let last = pending.iter().rposition(|b| !is_checks(b) && !is_steer(b));
        let complete = turn.is_some()
            && last.is_some_and(|l| matches!(&pending[l], Block::Item(i) if matches!(&items[*i], Item::Assistant { progress: false, text, .. } if !text.trim().is_empty())));
        let activity = |k: usize, b: &Block| match b {
            Block::Tools { .. } => true,
            Block::Item(i) => match &items[*i] {
                Item::Thinking { .. } => true,
                Item::Assistant { progress, .. } => *progress || Some(k) != last,
                _ => false,
            },
        };
        let work: Vec<Block> = if complete { pending.iter().enumerate().filter(|(k, b)| activity(*k, b)).map(|(_, b)| b.clone()).collect() } else { vec![] };
        if !work.is_empty() {
            let id = work[0].id(items);
            let mut work = Some(work);
            for (k, b) in pending.iter().enumerate() {
                if Some(k) == last {
                    rows.push(Row::Work { id, items: work.take().unwrap(), turn });
                }
                if let (false, Block::Item(i)) = (activity(k, b), b) {
                    rows.push(Row::Item(*i));
                }
            }
        } else {
            for (k, b) in pending.iter().enumerate() {
                if !activity(k, b) {
                    if let Block::Item(i) = b {
                        rows.push(Row::Item(*i));
                    }
                } else if let Some(Row::Work { items: w, .. }) = rows.last_mut() {
                    w.push(b.clone());
                } else {
                    rows.push(Row::Work { id: b.id(items), items: vec![b.clone()], turn: None });
                }
            }
            if let Some(t) = turn {
                rows.push(Row::Item(t));
            }
        }
        pending.clear();
    };
    for b in blocks {
        match &b {
            Block::Item(i) if matches!(items[*i], Item::Turn { .. }) => flush(&mut rows, &mut pending, Some(*i)),
            Block::Item(i) if matches!(items[*i], Item::User { steer: None, .. }) => {
                flush(&mut rows, &mut pending, None);
                rows.push(Row::Item(*i));
            }
            _ => pending.push(b),
        }
    }
    flush(&mut rows, &mut pending, None);
    rows
}

// ================================================================ text helpers

fn lh(ui: &Ui, text: &str, font: FontId, color: Color32, width: f32, line_h: f32) -> Arc<Galley> {
    widgets::galley_lh(ui, text, font, color, width, line_h, usize::MAX)
}

fn lh_rows(ui: &Ui, text: &str, font: FontId, color: Color32, width: f32, line_h: f32, rows: usize) -> Arc<Galley> {
    widgets::galley_lh(ui, text, font, color, width, line_h, rows)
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

/// Inline Markdown (`**bold**`, `` `code` ``) as a wrapped layout job.
#[allow(clippy::too_many_arguments)]
fn md_job(t: &Theme, text: &str, size: f32, line_h: f32, color: Color32, weight: u16, bold: u16, width: f32) -> LayoutJob {
    let mut job = LayoutJob::default();
    let (mut strong, mut code) = (false, false);
    let mut buf = String::new();
    let push = |job: &mut LayoutJob, s: &str, strong: bool, code: bool| {
        if s.is_empty() {
            return;
        }
        let fmt = if code {
            TextFormat { font_id: mono(size * 0.86, 400), color, background: t.bg2, line_height: Some(line_h), expand_bg: 2.0, ..Default::default() }
        } else {
            TextFormat { font_id: sans(size, if strong { bold } else { weight }), color, line_height: Some(line_h), ..Default::default() }
        };
        job.append(s, 0.0, fmt);
    };
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if !code && chars[i] == '*' && chars.get(i + 1) == Some(&'*') {
            push(&mut job, &buf, strong, code);
            buf.clear();
            strong = !strong;
            i += 2;
            continue;
        }
        if chars[i] == '`' {
            push(&mut job, &buf, strong, code);
            buf.clear();
            code = !code;
            i += 1;
            continue;
        }
        buf.push(chars[i]);
        i += 1;
    }
    push(&mut job, &buf, strong, code);
    job.wrap = TextWrapping { max_width: width, ..Default::default() };
    job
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
                let g = ui.fonts_mut(|f| f.layout_job(md_job(&t, s, size, line_h, color, 400, 700, w)));
                let h = g.size().y;
                p.galley(pos2(pos.x, y), g, color);
                y += h;
            }
            MdBlock::Heading(level, s) => {
                let hs = size * [1.36, 1.22, 1.1, 1.0][(*level as usize - 1).min(3)];
                let g = ui.fonts_mut(|f| f.layout_job(md_job(&t, s, hs, (hs * 1.3).round(), color, 700, 700, w)));
                let h = g.size().y;
                p.galley(pos2(pos.x, y), g, color);
                y += h + size * 0.45 - gap;
            }
            MdBlock::List { ordered, items } => {
                // ul/ol padding-left 1.35em, li padding-left .18em, li + li margin-top .35em.
                let indent = size * 1.35 + size * 0.18;
                for (n, s) in items.iter().enumerate() {
                    if n > 0 {
                        y += size * 0.35;
                    }
                    let g = ui.fonts_mut(|f| f.layout_job(md_job(&t, s, size, line_h, color, 400, 700, w - indent)));
                    let h = g.size().y;
                    let first = line_h / 2.0;
                    p.galley(pos2(pos.x + indent, y), g, color);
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
    icons::paint_rotated(p, icons::LOADER_CIRCLE, center, size, color, (age / 0.9).fract() * TAU);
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
                for k in ["work-11", "tools-12", "checks-19", "think-11"] {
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
        st.pill = None;
        st.pill_exit = None;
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
    let bar = Rect::from_min_size(col.min, vec2(col.width(), 46.0 + 8.0 * bk));
    let pad = 12.0 + 6.0 * bk;
    if st.list {
        overview(st, &mut cui, col, bar, pad, border, design, now);
    } else {
        let body = Rect::from_min_max(pos2(col.left(), bar.bottom()), col.max);
        chat_body(st, &mut cui, body, design, now);
        thread_bar(st, &mut cui, bar, pad, border, design, now);
    }
}

/// Hover and press for the round `.icon-btn` (background, color and
/// transform .18s --ease; `:active` scale .92). Returns (hover, scale).
fn icon_btn(ui: &Ui, resp: &egui::Response) -> (f32, f32) {
    let h = tb(ui, resp.id.with("hover"), resp.hovered(), 0.18, EASE);
    let s = tween(ui.ctx(), resp.id.with("press"), if resp.is_pointer_button_down_on() { 0.92 } else { 1.0 }, 0.18, 0.0, EASE);
    (h, s)
}

/// The live pill: dots, the action, the run's time. Painted at `right`.
#[allow(clippy::too_many_arguments)]
fn pill_ui(ui: &Ui, t: &Theme, bar: Rect, right: f32, cy: f32, pill: &Pill, born: f64, op: f32) -> Rect {
    let mut p = ui.painter().clone();
    p.multiply_opacity(op);
    let font = sans(12.0, 540);
    let mg = galley(ui, &pill.metrics, font.clone(), t.muted);
    // .live: 10 pad, dots 10, gap 7, action, gap 7, | 7 + metrics, 10 pad.
    // `.step` ("Working") hides under 580px and the metrics under 390px.
    let show_metrics = bar.width() > 390.0;
    let fixed = 10.0 + 10.0 + 7.0 + if show_metrics { 7.0 + 1.0 + 7.0 + mg.size().x } else { 0.0 } + 10.0;
    let aw = widgets::text_width(ui, &pill.action, font.clone()).min(bar.width() * 0.55 - fixed);
    let w = fixed + aw;
    let r = Rect::from_min_size(pos2(right - w, cy - 14.0), vec2(w, 28.0));
    p.rect(r, cr(14.0), t.surface, Stroke::new(1.0, t.line2), StrokeKind::Inside);
    let mut x = r.left() + 10.0;
    working_dots(ui, &p, pos2(x + 5.0, cy), 10.0, t.text, born);
    x += 10.0 + 7.0;
    put(&p, pos2(x, cy), Align2::LEFT_CENTER, galley_elide(ui, &pill.action, font.clone(), t.text, aw + 1.0));
    x += aw + 7.0;
    if show_metrics {
        p.vline(x + 0.5, (cy - 7.0)..=(cy + 7.0), Stroke::new(1.0, t.line2));
        put(&p, pos2(x + 1.0 + 7.0, cy), Align2::LEFT_CENTER, mg);
    }
    r
}

#[allow(clippy::too_many_arguments)]
fn thread_bar(st: &mut ChatState, ui: &mut Ui, bar: Rect, pad: f32, border: f32, design: u32, now: f64) {
    let t = theme(ui.ctx());
    let p = ui.painter().clone();
    widgets::hline(&p, bar.left(), bar.right(), bar.bottom() - 0.5, alpha(t.line, border));
    let cy = bar.center().y;
    let back = Rect::from_center_size(pos2(bar.left() + pad + 15.0, cy), vec2(30.0, 30.0));
    let resp = widgets::click_area(ui, back, "chat-back").on_hover_text("Back to chats");
    let (h, s) = icon_btn(ui, &resp);
    let m = mark(ui);
    p.rect(back, cr(15.0), alpha(t.bg2, h), Stroke::new(1.0, t.line2), StrokeKind::Inside);
    icons::paint(&p, icons::ARROW_LEFT, back.center(), 17.0, t.text);
    transform_since(ui, m, back.center(), s, egui::Vec2::ZERO);
    if resp.clicked() {
        st.list = true;
    }
    let d = st.design(design);
    let current = d.current;
    let title = current.and_then(|id| d.threads.iter().find(|t| t.id == id)).map(|t| t.title.clone()).unwrap_or_else(|| "New chat".into());
    let live = st.running_in(design, current);
    let mut right = bar.right() - pad;
    let pill_born = appear(&mut st.seen, "pill".into(), live, now);
    if let (true, Some(run)) = (live, &st.run) {
        let items = &st.designs[&design].threads.iter().find(|t| Some(t.id) == current).unwrap().items;
        let action = items
            .iter()
            .rev()
            .find_map(|i| match i {
                Item::Tool { status: Status::Running, label, .. } => Some(label.clone()),
                Item::Thinking { streaming: true, .. } => Some("Thinking".to_string()),
                _ => None,
            })
            .unwrap_or_else(|| "Working".into());
        let metrics = duration((now - run.started) as u32);
        st.pill = Some(Pill { design, thread: current, action, metrics, born: pill_born.unwrap_or(now) });
        st.pill_exit = None;
    } else if let Some(pl) = st.pill.take() {
        if pl.design == design && pl.thread == current {
            st.pill_exit = Some((pl, now));
        }
    }
    if let (true, Some(pl)) = (live, st.pill.clone()) {
        // `.pill`: pop .3s --spring as it appears.
        let (op, sc, dy) = pop(played(ui.ctx(), pl.born, 0.3, SPRING));
        let m = mark(ui);
        let r = pill_ui(ui, &t, bar, right, cy, &pl, pl.born, op);
        transform_since(ui, m, r.center(), sc, vec2(0.0, dy));
        let _ = ui.interact(r, ui.scope_id().with("live-pill"), Sense::hover()).on_hover_text(format!("{} · {}", pl.action, pl.metrics));
        right = r.left() - 6.0;
    } else if let Some((pl, t0)) = st.pill_exit.clone() {
        // out:scale { start: .94, 180ms, cubicOut }: it still holds its place.
        let x = ((now - t0) as f32 / 0.18).max(0.0);
        if x >= 1.0 {
            st.pill_exit = None;
        } else {
            ui.ctx().request_repaint();
            let u = CUBIC_OUT.at(x);
            let m = mark(ui);
            let r = pill_ui(ui, &t, bar, right, cy, &pl, pl.born, 1.0 - u);
            transform_since(ui, m, r.center(), 1.0 - 0.06 * u, egui::Vec2::ZERO);
            right = r.left() - 6.0;
        }
    }
    let others = !live && st.pill_exit.is_none() && st.run.as_ref().is_some_and(|r| r.design == design);
    if let Some(born) = appear(&mut st.seen, "busy".into(), others, now) {
        // Panda is working in another chat of this design.
        let r = Rect::from_center_size(pos2(right - 5.5, cy), vec2(11.0, 11.0));
        working_dots(ui, &p, r.center(), 11.0, t.text, born);
        let _ = ui.interact(r, ui.scope_id().with("busy"), Sense::hover()).on_hover_text("Working in another chat");
        right -= 11.0 + 6.0;
    }
    let x = back.right() + 3.0 + 6.0;
    let font = sans(13.0, 600);
    let g = if live { lh_rows(ui, &title, font, t.text, right - x, 16.25, 2) } else { galley_elide(ui, &title, font, t.text, right - x) };
    put(&p, pos2(x, cy), Align2::LEFT_CENTER, g);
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
    icons::paint(&p, icons::SQUARE_PEN, pos2(nb.left() + 12.0 + 7.5, cy), 15.0, t.on_accent);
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
                    icons::paint(&p, icons::MESSAGE_SQUARE_TEXT, sym, 18.0, t.text2);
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
                    icons::paint(&p, icons::TRASH2, db.center(), 15.0, alpha(dfg, dop));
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
    now: f64,
    live_tools: Option<u64>,
}

fn chat_body(st: &mut ChatState, ui: &mut Ui, body: Rect, design: u32, now: f64) {
    let t = theme(ui.ctx());
    let d = st.design(design);
    let current = d.current;
    let items: Vec<Item> = current.and_then(|id| d.threads.iter().find(|t| t.id == id)).map(|t| t.items.clone()).unwrap_or_default();
    let recent = d.threads.iter().filter(|t| !t.items.is_empty() && Some(t.id) != current).count();
    let running = st.running_in(design, current);

    let empty = items.is_empty() && !running;
    let empty_born = appear(&mut st.seen, "empty".into(), empty, now);
    if let Some(born) = empty_born {
        appear(&mut st.seen, "wait".into(), false, now);
        appear(&mut st.seen, "jump".into(), false, now);
        empty_state(st, ui, body, recent, born);
        return;
    }

    let blocks = chat_blocks(&items);
    let live_tools = match blocks.last() {
        Some(Block::Tools { id, .. }) if running => Some(*id),
        _ => None,
    };
    let rows = group_work(&items, blocks);
    // Between steps nothing streams yet: hold the place with "Thinking".
    let waiting = running
        && match items.iter().rev().find(|i| !matches!(i, Item::User { steer: Some(_), .. })) {
            None | Some(Item::User { .. }) | Some(Item::Thinking { streaming: false, .. }) | Some(Item::Tool { status: Status::Done, .. }) => true,
            Some(Item::Assistant { .. }) | Some(Item::Checks { .. }) => true,
            _ => false,
        };
    let wait_born = appear(&mut st.seen, "wait".into(), waiting, now);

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
    let ctx = Ctx { t, now, live_tools };
    let out = area.show(&mut sui, |ui| {
        let top = ui.max_rect().top();
        // .scroll padding 18px 18px 12px; .col max-width 780, gap 14.
        let cw = (body.width() - 36.0).min(780.0);
        let x0 = body.center().x - cw / 2.0;
        let mut y = top + 18.0;
        for (n, row) in rows.iter().enumerate() {
            if n > 0 {
                y += 14.0;
            }
            let pos = pos2(x0, y);
            y += match row {
                Row::Item(i) => item_row(st, ui, &ctx, &items, *i, pos, cw),
                Row::Work { id, items: work, turn } => work_row(st, ui, &ctx, &items, *id, work, *turn, pos, cw),
            };
        }
        if let Some(born) = wait_born {
            if !rows.is_empty() {
                y += 14.0;
            }
            y += thinking_live(ui, &ctx, None, born, pos2(x0, y), cw);
        }
        y += 12.0;
        ui.allocate_rect(Rect::from_min_max(pos2(body.left(), top), pos2(body.right(), y)), Sense::hover());
    });
    // The jump-to-bottom button when scrolled up: pop .3s --spring as it
    // appears, gone at once when back at the bottom.
    let pinned = out.content_size.y - out.state.clamped_offset().y - out.inner_rect.height() < 80.0;
    if let Some(born) = appear(&mut st.seen, "jump".into(), !pinned, now) {
        let (op, sc, dy) = pop(played(ui.ctx(), born, 0.3, SPRING));
        let c = pos2(body.center().x, body.bottom() - 14.0 - 18.0);
        let r = Rect::from_center_size(c, vec2(36.0, 36.0));
        let mut p = ui.painter().clone();
        p.multiply_opacity(op);
        let m = mark(ui);
        widgets::shadows(&p, r, cr(18.0), &t.shadow());
        p.rect(r, cr(18.0), t.surface, Stroke::new(1.0, t.line2), StrokeKind::Inside);
        icons::paint(&p, icons::ARROW_DOWN, c, 15.0, t.text);
        transform_since(ui, m, c, sc, vec2(0.0, dy));
        if widgets::click_area(ui, r, "chat-jump").clicked() {
            st.jump = true;
        }
    }
}

/// `.empty`: "What are we building?", centred in the column; rise .5s --ease.
fn empty_state(st: &mut ChatState, ui: &mut Ui, body: Rect, recent: usize, born: f64) {
    let t = theme(ui.ctx());
    let mut p = ui.painter().clone();
    // .scroll padding 18 18 12, .col:has(.empty) padding 20px 0 5vh.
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
        // .recent: background .15s, color .15s.
        let h = tb(ui, resp.id.with("hover"), resp.hovered(), 0.15, CSS_EASE);
        let r = r.translate(vec2(0.0, rise));
        p.rect(r, cr(17.0), alpha(t.bg1, h), Stroke::new(1.0, t.line2), StrokeKind::Inside);
        let fg = lerp_color(t.text2, t.text, h);
        icons::paint(&p, icons::HISTORY, pos2(r.left() + 14.0 + 7.5, r.center().y), 15.0, fg);
        put(&p, pos2(r.left() + 14.0 + 15.0 + 7.0, r.center().y), Align2::LEFT_CENTER, galley(ui, "Recent chats", font, fg));
        if resp.clicked() {
            st.list = true;
        }
    }
}

/// A child ui for one timeline row, playing a rise as it appears: opacity
/// from 0 and `rise` px up, over `secs` with --ease, from `born`.
fn row_ui(ui: &mut Ui, pos: Pos2, w: f32, born: f64, secs: f32, rise: f32, salt: impl std::hash::Hash + std::fmt::Debug) -> (Ui, Pos2, f32) {
    let q = played(ui.ctx(), born, secs, EASE);
    let pos = pos + vec2(0.0, (1.0 - q) * rise);
    let mut c = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_size(pos, vec2(w, 4000.0))).id_salt(salt));
    c.set_clip_rect(ui.clip_rect());
    c.set_opacity(ui.opacity() * q.clamp(0.0, 1.0));
    (c, pos, q)
}

#[allow(clippy::too_many_arguments)]
fn item_row(st: &mut ChatState, ui: &mut Ui, ctx: &Ctx, items: &[Item], i: usize, pos: Pos2, w: f32) -> f32 {
    let t = &ctx.t;
    match &items[i] {
        Item::User { id, text, steer } => {
            // msg-in .4s --ease: from 10px down, scale .97 about the bottom right.
            let born = appear(&mut st.seen, format!("u-{id}"), true, ctx.now).unwrap_or(ctx.now);
            let (rui, pos, q) = row_ui(ui, pos, w, born, 0.4, 0.0, ("user", id));
            let m = mark(&rui);
            let p = rui.painter().clone();
            let max = w * 0.9;
            let fg = if steer.is_some() { t.text } else { t.on_accent };
            let g = lh(&rui, text, sans(15.0, 480), fg, max - 32.0, 22.5);
            let size = vec2(g.size().x + 32.0, g.size().y + 20.0);
            let mut y = pos.y;
            if let Some(s) = steer {
                let note = match *s {
                    "pending" => "Steering · read at Panda’s next step",
                    "delivered" => "Steered",
                    _ => "Not read yet · goes with your next message",
                };
                // .steer-tag.pending: pulse 1.6s --ease infinite (opacity 1 → .4 → 1).
                let (col, op) = if *s == "pending" {
                    rui.ctx().request_repaint();
                    let ph = ((ctx.now - born) as f32 / 1.6).fract() * 2.0;
                    let k = if ph < 1.0 { EASE.at(ph) } else { 1.0 - EASE.at(ph - 1.0) };
                    (t.text2, 1.0 - 0.6 * k)
                } else {
                    (t.muted, 1.0)
                };
                let col = alpha(col, op);
                let tg = galley(&rui, note, sans(11.5, 600), col);
                let tw = tg.size().x;
                put(&p, pos2(pos.x + w, y + 8.625), Align2::RIGHT_CENTER, tg);
                icons::paint(&p, icon(icons::CORNER_DOWN_RIGHT).stroke(2.2), pos2(pos.x + w - tw - 5.0 - 6.0, y + 8.625), 12.0, col);
                y += 17.25 - 2.0 + 8.0;
            }
            let r = Rect::from_min_size(pos2(pos.x + w - size.x, y), size);
            if steer.is_some() {
                p.rect_filled(r, cr(22.0), t.surface);
                dashed(&p, r, 22.0, mix(t.accent, 0.55, Color32::TRANSPARENT));
            } else {
                widgets::shadows(&p, r, cr(22.0), &t.shadow_sm());
                p.rect_filled(r, cr(22.0), t.accent);
            }
            p.galley(r.min + vec2(16.0, 10.0), g, fg);
            transform_since(&rui, m, r.right_bottom(), 0.97 + 0.03 * q, vec2(0.0, 10.0 * (1.0 - q)));
            y + size.y - pos.y
        }
        Item::Assistant { id, text, .. } => {
            let born = appear(&mut st.seen, format!("a-{id}"), true, ctx.now).unwrap_or(ctx.now);
            let (rui, pos, _) = row_ui(ui, pos, w, born, 0.35, 8.0, ("assistant", id));
            let p = rui.painter().clone();
            md(&rui, &p, pos + vec2(2.0, 2.0), w - 4.0, text, 15.0, 1.6, t.text) + 4.0
        }
        Item::Checks { id, items: checks } => checks_card(st, ui, t, *id, checks, pos, w),
        Item::Turn { id, seconds, time, model } => {
            // .turn: margin -2px 2px 6px; Timer, duration, route, a rule, the time.
            let p = ui.painter().clone();
            let cy = pos.y - 2.0 + 9.0;
            let x = pos.x + 2.0;
            let font = sans(12.0, 520);
            icons::paint(&p, icons::TIMER, pos2(x + 7.0, cy), 14.0, t.text2);
            let r = put(&p, pos2(x + 14.0 + 6.0, cy), Align2::LEFT_CENTER, galley(ui, duration(*seconds), sans(12.0, 610), t.text2));
            let rr = put(&p, pos2(r.right() + 12.0, cy), Align2::LEFT_CENTER, galley(ui, format!("Auto · {model}"), font.clone(), t.text2));
            let _ = ui.interact(rr, ui.scope_id().with(("route", id)), Sense::hover()).on_hover_text(format!("Auto picked {model}."));
            let tr = put(&p, pos2(pos.x + w - 2.0, cy), Align2::RIGHT_CENTER, galley(ui, time.as_str(), font, t.text2));
            widgets::hline(&p, rr.right() + 12.0, tr.left() - 12.0, cy.round() + 0.5, t.line2);
            18.0 - 2.0 + 6.0
        }
        Item::Thinking { .. } => thinking(st, ui, ctx, &items[i], pos, w),
        Item::Tool { .. } => 0.0,
    }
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

// ---------------------------------------------------------------- Work.svelte

#[allow(clippy::too_many_arguments)]
fn work_row(st: &mut ChatState, ui: &mut Ui, ctx: &Ctx, items: &[Item], id: u64, work: &[Block], turn: Option<usize>, pos: Pos2, w: f32) -> f32 {
    let t = &ctx.t;
    let key = format!("work-{id}");
    let open = st.open.contains(&key);
    let mut y = pos.y;
    // Both parts `transition:slide` 260ms cubicOut: the header as the turn
    // ends, the body as it opens and closes (and folds away when the turn ends).
    let hk = tb(ui, gid(("work-head", id)), turn.is_some(), 0.26, CUBIC_OUT);
    let mut turn_info = None;
    if let Some(Item::Turn { seconds, time, .. }) = turn.map(|i| &items[i]) {
        turn_info = Some((*seconds, time.clone()));
    }
    if hk > 0.0 {
        let head_h = 25.5;
        let shown = head_h * hk;
        let r = Rect::from_min_size(pos2(pos.x, y), vec2(w, shown));
        let resp = ui.interact(r, ui.scope_id().with(("work", id)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        // button: color 160ms; its chevron rotates in 240ms --ease.
        let fg = tc(ui, resp.id.with("fg"), if resp.hovered() { t.text } else { t.text2 }, 0.16, CSS_EASE);
        let rot = tb(ui, gid(("work-rot", id)), open, 0.24, EASE);
        let clip = Rect::from_min_max(pos2(ui.clip_rect().left(), y), pos2(ui.clip_rect().right(), y + shown)).intersect(ui.clip_rect());
        let mut p = ui.painter().clone().with_clip_rect(clip);
        p.multiply_opacity(slide_opacity(hk));
        let cy = y + head_h / 2.0;
        let (seconds, time) = turn_info.clone().unwrap_or((0, String::new()));
        let lr = put(&p, pos2(pos.x + 2.0, cy), Align2::LEFT_CENTER, galley(ui, format!("Worked for {}", duration(seconds)), sans(13.0, 610), fg));
        icons::paint_rotated(&p, icons::CHEVRON_RIGHT, pos2(lr.right() + 5.0 + 7.5, cy), 15.0, fg, rot * FRAC_PI_2);
        let tr = put(&p, pos2(pos.x + w - 2.0, cy), Align2::RIGHT_CENTER, galley(ui, time.as_str(), sans(12.0, 520), fg));
        widgets::hline(&p, lr.right() + 5.0 + 15.0 + 5.0 + 6.0, tr.left() - 5.0 - 6.0, cy.round() + 0.5, t.line2);
        if resp.clicked() && turn.is_some() {
            toggle(&mut st.open, &key);
        }
        y += shown;
    }
    let k = tb(ui, gid(("work-body", id)), turn.is_none() || open, 0.26, CUBIC_OUT);
    if k <= 0.0 {
        return y - pos.y;
    }
    // .details.open (only while opened): margin 10px 0 0 4px; padding 2px 0
    // 2px 14px; border-left 1px.
    let boxed = open;
    let (dx, dy) = if boxed { (4.0 + 1.0 + 14.0, 10.0 + 2.0) } else { (0.0, 0.0) };
    let hid = gid(("work-full", id));
    let prev = ui.ctx().data(|d| d.get_temp::<f32>(hid)).unwrap_or(0.0);
    let clip_h = if k < 1.0 { prev * k } else { f32::INFINITY };
    let vis = ui.clip_rect();
    let mut bui = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_size(pos2(pos.x, y), vec2(w, 4000.0))).id_salt(("work-body-ui", id)));
    bui.set_clip_rect(Rect::from_min_max(pos2(vis.left(), vis.top().max(y.min(vis.bottom()))), pos2(vis.right(), (y + clip_h).min(vis.bottom()))).intersect(vis));
    if k < 1.0 {
        bui.set_opacity(bui.opacity() * slide_opacity(k));
    }
    let iw = w - dx;
    let mut yy = y + dy;
    for (n, b) in work.iter().enumerate() {
        if n > 0 {
            yy += 14.0;
        }
        let at = pos2(pos.x + dx, yy);
        yy += match b {
            Block::Tools { id: gid, items: tools } => tool_group(st, &mut bui, ctx, items, *gid, tools, at, iw),
            Block::Item(i) => match &items[*i] {
                Item::Thinking { .. } => thinking(st, &mut bui, ctx, &items[*i], at, iw),
                Item::Assistant { id, text, .. } => {
                    let born = appear(&mut st.seen, format!("a-{id}"), true, ctx.now).unwrap_or(ctx.now);
                    let (rui, at, _) = row_ui(&mut bui, at, iw, born, 0.35, 8.0, ("work-assistant", id));
                    let bp = rui.painter().clone();
                    md(&rui, &bp, at + vec2(2.0, 2.0), iw - 4.0, text, 15.0, 1.6, t.text) + 4.0
                }
                _ => 0.0,
            },
        };
    }
    if boxed {
        yy += 2.0;
        bui.painter().vline(pos.x + 4.0 + 0.5, (y + 10.0)..=yy, Stroke::new(1.0, t.line2));
    }
    let full = yy - y;
    if k >= 1.0 || prev == 0.0 {
        ui.ctx().data_mut(|d| d.insert_temp(hid, full));
    }
    if k < 1.0 {
        y += prev.max(1.0).min(full.max(prev)) * k;
    } else {
        y += full;
    }
    y - pos.y
}

// ---------------------------------------------------------------- Thinking.svelte

fn heading_of(text: &str) -> Option<String> {
    text.lines()
        .filter_map(|l| {
            let inner = l.trim().strip_prefix("**")?.strip_suffix("**")?;
            (inner.len() >= 3 && inner.len() <= 80 && !inner.contains('*')).then(|| inner.trim().to_string())
        })
        .next_back()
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

fn thinking(st: &mut ChatState, ui: &mut Ui, ctx: &Ctx, item: &Item, pos: Pos2, w: f32) -> f32 {
    let Item::Thinking { id, text, seconds, streaming, .. } = item else { return 0.0 };
    // The live and the done trace are different elements: each rises (.3s) as it appears.
    let born = appear(&mut st.seen, format!("t-{id}-{}", if *streaming { "live" } else { "done" }), true, ctx.now).unwrap_or(ctx.now);
    if *streaming {
        return thinking_live(ui, ctx, Some(item), born, pos, w);
    }
    if text.trim().is_empty() {
        return 0.0;
    }
    let (mut ui, pos, _) = row_ui(ui, pos, w, born, 0.3, 8.0, ("thinking", id));
    let ui = &mut ui;
    let t = &ctx.t;
    let key = format!("think-{id}");
    let open = st.open.contains(&key);
    let p = ui.painter().clone();
    let label = heading_of(text).unwrap_or_else(|| "Thinking summary".into());
    let font = sans(13.0, 560);
    let time = (*seconds > 0).then(|| duration(*seconds));
    let lw = widgets::text_width(ui, &label, font.clone());
    let tw = time.as_ref().map(|s| widgets::text_width(ui, s, sans(13.0, 500)) + 7.0).unwrap_or(0.0);
    // button.head: padding 2px 6px 2px 2px, margin-left -2px, gap 7.
    let bw = (2.0 + 13.0 + 7.0 + lw + tw + 7.0 + 13.0 + 6.0).min(w + 2.0);
    let r = Rect::from_min_size(pos2(pos.x - 2.0, pos.y), vec2(bw, 24.0));
    let resp = widgets::click_area(ui, r, ("think", id));
    // :hover and [aria-expanded] colour the head at once (no transition).
    let fg = if resp.hovered() || open { t.text } else { t.text2 };
    let cy = r.center().y;
    let mut x = r.left() + 2.0;
    icons::paint(&p, icons::SPARKLE, pos2(x + 6.5, cy), 13.0, fg);
    x += 13.0 + 7.0;
    let lr = put(&p, pos2(x, cy), Align2::LEFT_CENTER, galley_elide(ui, &label, font, fg, bw - 2.0 - 13.0 - 7.0 - tw - 7.0 - 13.0 - 6.0 + 1.0));
    x = lr.right() + 7.0;
    if let Some(s) = &time {
        let r2 = put(&p, pos2(x, cy), Align2::LEFT_CENTER, galley(ui, s, sans(13.0, 500), alpha(fg, 0.8)));
        x = r2.right() + 7.0;
    }
    // .chev: transform .2s --ease.
    let rot = tb(ui, resp.id.with("rot"), open, 0.2, EASE);
    icons::paint_rotated(&p, icons::CHEVRON_RIGHT, pos2(x + 6.5, cy), 13.0, fg, rot * FRAC_PI_2);
    if resp.clicked() {
        toggle(&mut st.open, &key);
    }
    let mut hgt = 24.0;
    // .full: transition:slide 220ms cubicOut. Its margin (6 / 4), padding (2 / 2)
    // and height all scale with t.
    let k = tb(ui, resp.id.with("body"), open, 0.22, CUBIC_OUT);
    if k > 0.0 {
        // .full: margin 6px 0 4px 8px; padding 2px 0 2px 12px; border-left 2px; 14px/1.55.
        let top = pos.y + 24.0;
        let fx = pos.x + 8.0 + 2.0 + 12.0;
        let fw = w - 22.0;
        let mh = md_measure(ui, fw, text, 14.0, 1.55).min(360.0);
        let box_top = top + 6.0 * k;
        let box_h = (mh + 4.0) * k;
        let clip = Rect::from_min_max(pos2(ui.clip_rect().left(), box_top), pos2(ui.clip_rect().right(), box_top + box_h)).intersect(ui.clip_rect());
        let mut fp = p.with_clip_rect(clip);
        fp.multiply_opacity(slide_opacity(k));
        fp.rect_filled(Rect::from_min_size(pos2(pos.x + 8.0, box_top), vec2(2.0, box_h)), 0.0, t.line2);
        md(ui, &fp, pos2(fx, box_top + 2.0 * k), fw, text, 14.0, 1.55, t.text2);
        hgt += (6.0 + mh + 4.0 + 4.0) * k;
    }
    hgt
}

/// The streaming trace (or the bare "Thinking" placeholder), shown since `born`.
fn thinking_live(ui: &mut Ui, ctx: &Ctx, item: Option<&Item>, born: f64, pos: Pos2, w: f32) -> f32 {
    let (mut ui, pos, _) = row_ui(ui, pos, w, born, 0.3, 8.0, ("thinking-live", item.map(|i| i.id())));
    let ui = &mut ui;
    let t = &ctx.t;
    let p = ui.painter().clone();
    let age = (ctx.now - born) as f32;
    ui.ctx().request_repaint();
    let (text, started) = match item {
        Some(Item::Thinking { text, started, .. }) => (text.as_str(), *started),
        _ => ("", ctx.now),
    };
    let label = heading_of(text).unwrap_or_else(|| "Thinking".into());
    let cy = pos.y + 12.0;
    let x = pos.x + 2.0;
    // .spark: spin 3.2s linear infinite.
    icons::paint_rotated(&p, icons::SPARKLE, pos2(x + 6.5, cy), 13.0, t.text2, (age / 3.2).fract() * TAU);
    // .shimmer, 1.8s linear: a 250%-wide gradient (muted 35%, text 50%, muted
    // 65%) moves from background-position 100% to -150%, so its bright middle
    // runs from -0.25 to 3.5 label widths. Coloured per glyph.
    let font = sans(13.0, 560);
    let lw = widgets::text_width(ui, &label, font.clone());
    let ph = (age / 1.8).fract();
    let band = lw * (-0.25 + 3.75 * ph);
    let mut job = LayoutJob::default();
    let mut acc = 0.0;
    for ch in label.chars() {
        let s = ch.to_string();
        let cw = widgets::text_width(ui, &s, font.clone());
        let d = ((acc + cw / 2.0 - band) / (0.375 * lw)).abs();
        acc += cw;
        job.append(&s, 0.0, TextFormat { font_id: font.clone(), color: lerp_color(t.muted, t.text, (1.0 - d).clamp(0.0, 1.0)), ..Default::default() });
    }
    job.wrap = TextWrapping { max_width: w - 60.0, max_rows: 1, break_anywhere: true, overflow_character: Some('…') };
    let g = ui.fonts_mut(|f| f.layout_job(job));
    let lr = put(&p, pos2(x + 13.0 + 7.0, cy), Align2::LEFT_CENTER, g);
    let elapsed = (ctx.now - started).max(0.0).round() as u32;
    if elapsed >= 2 {
        put(&p, pos2(lr.right() + 7.0, cy), Align2::LEFT_CENTER, galley(ui, duration(elapsed), sans(13.0, 500), alpha(t.muted, 0.8)));
    }
    let mut h = 24.0;
    let plain = plain_of(text);
    if !plain.is_empty() {
        // .clip: margin 4px 0 0 20px, 12.5px/1.5, four lines, newest at the bottom.
        let line = 18.75;
        let cw = w - 20.0;
        let g = lh(ui, &plain, sans(12.5, 400), alpha(t.text2, 0.85), cw, line);
        let full = g.size().y;
        let win = full.min(line * 4.0);
        let top = pos.y + 24.0 + 4.0;
        let clip = Rect::from_min_size(pos2(pos.x + 20.0, top), vec2(cw, win)).intersect(ui.clip_rect());
        let cp = p.with_clip_rect(clip);
        cp.galley(pos2(pos.x + 20.0, top + win - full), g, t.text2);
        // mask-image: linear-gradient(to bottom, transparent 0, #000 60%), over the panel's bg.
        let r = Rect::from_min_size(pos2(pos.x + 20.0, top), vec2(cw, win * 0.6));
        let mut mesh = egui::Mesh::default();
        for (q, c) in [(r.left_top(), t.bg), (r.right_top(), t.bg), (r.right_bottom(), Color32::TRANSPARENT), (r.left_bottom(), Color32::TRANSPARENT)] {
            mesh.colored_vertex(q, c);
        }
        mesh.add_triangle(0, 1, 2);
        mesh.add_triangle(0, 2, 3);
        cp.add(mesh);
        h += 4.0 + win;
    }
    h
}

// ---------------------------------------------------------------- ToolGroup.svelte

fn action_icon(name: &str) -> (&'static str, &'static str) {
    match name {
        "web_search" => (icons::SEARCH, "Searched"),
        "browser_open" => (icons::GLOBE, "Opened"),
        "browser_read" => (icons::GLOBE, "Read page"),
        "browser_action" => (icons::MOUSE_POINTER_CLICK, "Used browser"),
        "download" => (icons::DOWNLOAD, "Downloaded"),
        "view_image" => (icons::EYE, "Inspected"),
        "bash" => (icons::SQUARE_TERMINAL, "Ran command"),
        "write_file" => (icons::FILE_PEN, "Wrote"),
        "edit_file" => (icons::FILE_PEN, "Edited"),
        "read_file" => (icons::FILE_TEXT, "Read"),
        "render" => (icons::BOX, "Rendered"),
        "compare" => (icons::SCAN_SEARCH, "Compared"),
        "rectify" => (icons::RULER, "Measured"),
        "skill" => (icons::BOOK_OPEN, "Read skill"),
        _ => (icons::FILE_TEXT, "Action"),
    }
}

fn plural(name: &str) -> &'static str {
    match name {
        "web_search" => "searches",
        "browser_open" => "pages opened",
        "browser_read" => "page reads",
        "browser_action" => "browser actions",
        "download" => "downloads",
        "view_image" => "image checks",
        "bash" => "commands",
        "render" => "renders",
        "compare" => "comparisons",
        "rectify" => "measurements",
        "write_file" => "file writes",
        "edit_file" => "edits",
        "read_file" => "file reads",
        "skill" => "skills",
        _ => "actions",
    }
}

const CATEGORIES: [(&str, &str, &[&str]); 4] = [
    ("Research", icons::GLOBE, &["web_search", "browser_open", "browser_read", "browser_action", "download", "view_image", "rectify"]),
    ("Files", icons::FILE_PEN, &["write_file", "read_file", "edit_file", "skill"]),
    ("Terminal", icons::SQUARE_TERMINAL, &["bash"]),
    ("Renders", icons::BOX, &["render", "compare"]),
];

#[allow(clippy::too_many_arguments)]
fn tool_group(st: &mut ChatState, ui: &mut Ui, ctx: &Ctx, items: &[Item], gid: u64, log: &[usize], pos: Pos2, w: f32) -> f32 {
    let t = &ctx.t;
    let p = ui.painter().clone();
    let key = format!("tools-{gid}");
    let open = st.open.contains(&key);
    let live = ctx.live_tools == Some(gid);
    let tools: Vec<&Item> = log.iter().map(|i| &items[*i]).filter(|i| matches!(i, Item::Tool { .. })).collect();
    let current = tools.iter().rev().find(|i| matches!(i, Item::Tool { status: Status::Running, .. })).copied();
    // .head: padding 9px 12px, 12.5px / 18.75.
    let head = Rect::from_min_size(pos + vec2(1.0, 1.0), vec2(w - 2.0, 36.75));
    let resp = ui.interact(head, ui.scope_id().with(("tools", gid)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    // button:hover: accent-bg at once (no transition).
    let h = if resp.hovered() { 1.0 } else { 0.0 };
    let cy = head.center().y;
    // .log: transition:slide 220ms cubicOut (its border-top and padding scale too).
    let k = tb(ui, self::gid(("tools-body", gid)), open, 0.22, CUBIC_OUT);
    let mut body_h = 0.0;
    if k > 0.0 {
        let full = tool_log(st, ui, ctx, items, log, pos2(pos.x + 1.0, head.bottom()), w - 2.0, true);
        body_h = full.min(440.0f32.min(ui.ctx().content_rect().height() * 0.44)) * k;
    }
    let card = Rect::from_min_size(pos, vec2(w, 1.0 + 36.75 + body_h + 1.0));
    p.rect_filled(card, cr(15.0), t.bg1);
    if h > 0.0 {
        p.rect_filled(head, corners(true, body_h < 0.5, 14), alpha(t.accent_bg, h));
    }
    if k > 0.0 {
        let clip = Rect::from_min_max(pos2(card.left() + 1.0, head.bottom()), pos2(card.right() - 1.0, head.bottom() + body_h)).intersect(ui.clip_rect());
        let mut lui = ui.new_child(egui::UiBuilder::new().max_rect(clip).id_salt(("tool-log", gid)));
        lui.set_clip_rect(clip);
        lui.set_opacity(lui.opacity() * slide_opacity(k));
        let lp = lui.painter().clone();
        lp.rect_filled(Rect::from_min_size(pos2(card.left() + 1.0, head.bottom()), vec2(w - 2.0, body_h)), corners(false, true, 14), t.surface);
        widgets::hline(&lp, card.left() + 1.0, card.right() - 1.0, head.bottom() + 0.5, alpha(t.line, k.min(1.0)));
        tool_log(st, &mut lui, ctx, items, log, pos2(pos.x + 1.0, head.bottom() - (1.0 - k) * 5.0), w - 2.0, false);
    }
    let fg = t.text2;
    let mut x = head.left() + 12.0;
    if let Some(born) = appear(&mut st.seen, format!("spin-g-{gid}"), current.is_some() || live, ctx.now) {
        spinner(ui, &p, pos2(x + 7.5, cy), 15.0, fg, born);
    } else {
        icons::paint(&p, icons::WRENCH, pos2(x + 7.5, cy), 15.0, fg);
    }
    x += 15.0 + 9.0;
    let label = match current {
        Some(Item::Tool { label, .. }) => label.clone(),
        _ if !tools.is_empty() => format!("{} action{}", tools.len(), if tools.len() == 1 { "" } else { "s" }),
        _ => "Work notes".into(),
    };
    let lr = put(&p, pos2(x, cy), Align2::LEFT_CENTER, galley(ui, &label, sans(12.5, 610), t.text));
    x = lr.right() + 9.0;
    let chev_x = head.right() - 12.0 - 7.0;
    if let Some(Item::Tool { detail, .. }) = current {
        put(&p, pos2(x, cy), Align2::LEFT_CENTER, galley_elide(ui, detail, sans(12.0, 400), fg, (chev_x - 7.0 - 9.0 - x).max(1.0)));
    } else {
        for (title, ic, names) in CATEGORIES {
            let n = tools.iter().filter(|i| matches!(i, Item::Tool { name, .. } if names.contains(name))).count();
            if n == 0 {
                continue;
            }
            icons::paint(&p, ic, pos2(x + 6.5, cy), 13.0, fg);
            let r = put(&p, pos2(x + 13.0 + 4.0, cy), Align2::LEFT_CENTER, galley(ui, n.to_string(), sans(12.0, 400), fg));
            let hr = Rect::from_min_max(pos2(x, cy - 8.0), pos2(r.right(), cy + 8.0));
            let _ = ui.interact(hr, ui.scope_id().with(("cat", gid, title)), Sense::hover()).on_hover_text(title);
            x = r.right() + 10.0;
        }
    }
    let rot = tb(ui, self::gid(("tools-rot", gid)), open, 0.2, EASE);
    icons::paint_rotated(&p, icons::CHEVRON_RIGHT, pos2(chev_x, cy), 14.0, t.muted, rot * FRAC_PI_2);
    if resp.clicked() {
        toggle(&mut st.open, &key);
    }
    p.rect_stroke(card, cr(15.0), Stroke::new(1.0, t.line), StrokeKind::Inside);
    card.height()
}

/// The open log: notes, single actions, and batches of three or more alike.
/// With `measure` nothing is painted or clicked. Returns the log's height.
#[allow(clippy::too_many_arguments)]
fn tool_log(st: &mut ChatState, ui: &mut Ui, ctx: &Ctx, items: &[Item], log: &[usize], pos: Pos2, w: f32, measure: bool) -> f32 {
    let t = &ctx.t;
    let p = if measure { ui.painter().with_clip_rect(Rect::NOTHING) } else { ui.painter().clone() };
    let mut batches: Vec<Vec<usize>> = vec![];
    for &i in log {
        let same = match (&items[i], batches.last().map(|b| &items[b[0]])) {
            (Item::Tool { name: a, status: Status::Done, .. }, Some(Item::Tool { name: b, status: Status::Done, .. })) => a == b,
            _ => false,
        };
        if same {
            batches.last_mut().unwrap().push(i);
        } else {
            batches.push(vec![i]);
        }
    }
    // border-top 1 + padding 4.
    let x = pos.x + 4.0;
    let iw = w - 8.0;
    let mut y = pos.y + 1.0 + 4.0;
    for batch in batches {
        match &items[batch[0]] {
            Item::Assistant { text, .. } => {
                // .note: padding 9px, gap 9, a 14px icon 2px down.
                let g = lh(ui, text, sans(12.5, 400), t.text2, iw - 18.0 - 14.0 - 9.0, 18.75);
                let gh = g.size().y;
                icons::paint(&p, icons::MESSAGE_SQUARE_TEXT, pos2(x + 9.0 + 7.0, y + 9.0 + 2.0 + 7.0), 14.0, t.text2);
                p.galley(pos2(x + 9.0 + 14.0 + 9.0, y + 9.0), g, t.text2);
                y += gh + 18.0;
            }
            Item::Tool { id, name, .. } if batch.len() > 2 => {
                let key = format!("batch-{id}");
                let open = st.open.contains(&key);
                let r = Rect::from_min_size(pos2(x, y), vec2(iw, 32.75));
                let h = if measure {
                    0.0
                } else {
                    let resp = ui.interact(r, ui.scope_id().with(("batch", id)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
                    if resp.clicked() {
                        toggle(&mut st.open, &key);
                    }
                    if resp.hovered() { 1.0 } else { 0.0 }
                };
                if h > 0.0 {
                    p.rect_filled(r, cr(9.0), alpha(t.bg1, h));
                }
                let cy = r.center().y;
                icons::paint(&p, action_icon(name).0, pos2(x + 8.0 + 7.5, cy), 15.0, t.text);
                put(&p, pos2(x + 8.0 + 15.0 + 9.0, cy), Align2::LEFT_CENTER, galley(ui, format!("{} {}", batch.len(), plural(name)), sans(12.5, 510), t.text));
                let rot = tb(ui, gid(("batch-rot", id)), open, 0.2, EASE);
                icons::paint_rotated(&p, icons::CHEVRON_RIGHT, pos2(r.right() - 8.0 - 7.0, cy), 14.0, t.muted, rot * FRAC_PI_2);
                y += 32.75;
                // ::details-content: block-size .22s --ease both ways; the
                // content stays until it has closed.
                let k = tb(ui, gid(("batch-k", id)), open, 0.22, EASE);
                if k > 0.0 {
                    let full: f32 = batch.iter().map(|&i| action(st, ui, &p, ctx, &items[i], pos2(x + 17.0, y), iw - 17.0, true)).sum();
                    let shown = full * k;
                    let bp = p.with_clip_rect(Rect::from_min_max(pos2(p.clip_rect().left(), y), pos2(p.clip_rect().right(), y + shown)).intersect(p.clip_rect()));
                    let mut yy = y;
                    for &i in &batch {
                        let h = action(st, ui, &bp, ctx, &items[i], pos2(x + 16.0 + 1.0, yy), iw - 17.0, measure);
                        bp.vline(x + 16.0 + 0.5, yy..=yy + h, Stroke::new(1.0, t.line));
                        yy += h;
                    }
                    y += shown;
                }
            }
            _ => {
                for &i in &batch {
                    y += action(st, ui, &p, ctx, &items[i], pos2(x, y), iw, measure);
                }
            }
        }
    }
    y + 4.0 - pos.y
}

#[allow(clippy::too_many_arguments)]
fn action(st: &mut ChatState, ui: &mut Ui, p: &Painter, ctx: &Ctx, item: &Item, pos: Pos2, w: f32, measure: bool) -> f32 {
    let t = &ctx.t;
    let Item::Tool { id, name, label, detail, status, args, output } = item else { return 0.0 };
    let key = format!("act-{id}");
    let open = st.open.contains(&key);
    let busy = *status == Status::Running;
    // .log button: padding 7px 8px, radius 9.
    let r = Rect::from_min_size(pos, vec2(w, 32.75));
    let h = if measure {
        0.0
    } else {
        let resp = ui.interact(r, ui.scope_id().with(("act", id)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        if resp.clicked() {
            toggle(&mut st.open, &key);
        }
        // button:hover: accent-bg at once (no transition).
        if resp.hovered() && ui.ctx().pointer_hover_pos().is_some_and(|q| p.clip_rect().contains(q)) { 1.0 } else { 0.0 }
    };
    if h > 0.0 {
        p.rect_filled(r, cr(9.0), alpha(t.accent_bg, h));
    }
    let cy = r.center().y;
    let (ic, lbl) = action_icon(name);
    let mut x = r.left() + 8.0;
    let born = if measure { None } else { appear(&mut st.seen, format!("spin-a-{id}"), busy, ctx.now) };
    if let (true, Some(born)) = (busy, born) {
        spinner(ui, p, pos2(x + 7.5, cy), 15.0, t.text2, born);
    } else {
        icons::paint(p, ic, pos2(x + 7.5, cy), 15.0, t.text2);
    }
    x += 15.0 + 9.0;
    let lr = put(p, pos2(x, cy), Align2::LEFT_CENTER, galley(ui, if busy { label.as_str() } else { lbl }, sans(12.5, 510), t.text));
    x = lr.right() + 9.0;
    let chev = r.right() - 8.0 - 7.0;
    put(p, pos2(x, cy), Align2::LEFT_CENTER, galley_elide(ui, detail, sans(12.0, 400), t.text2, (chev - 7.0 - 9.0 - x).max(1.0)));
    let rot = tb(ui, gid(("act-rot", id)), open, 0.2, EASE);
    icons::paint_rotated(p, icons::CHEVRON_RIGHT, pos2(chev, cy), 14.0, t.muted, rot * FRAC_PI_2);
    let mut hgt = 32.75;
    let pres: Vec<&String> = args.iter().chain(output.iter()).collect();
    // .output: transition:slide 220ms cubicOut (height, borders, margin-bottom).
    let k = tb(ui, gid(("act-k", id)), open, 0.22, CUBIC_OUT);
    if k > 0.0 && !pres.is_empty() {
        // .output: margin 0 8px 8px, border, radius 10; pre 11.5px/1.55, padding 8px 10px.
        let ow = w - 16.0;
        let gs: Vec<Arc<Galley>> = pres.iter().map(|s| lh(ui, s, mono(11.5, 400), t.text2, ow - 2.0 - 20.0, 17.825)).collect();
        let inner: f32 = gs.iter().map(|g| g.size().y + 16.0).sum::<f32>() + gs.len().saturating_sub(1) as f32;
        let oh = (inner + 2.0).min(360.0);
        let orc = Rect::from_min_size(pos2(r.left() + 8.0, r.bottom()), vec2(ow, oh * k));
        let mut p = p.clone();
        p.multiply_opacity(slide_opacity(k));
        p.rect(orc, cr(10.0), t.bg, Stroke::new(k.min(1.0), t.line), StrokeKind::Inside);
        let cp = p.with_clip_rect(orc.shrink(1.0).intersect(p.clip_rect()));
        let mut yy = orc.top() + 1.0;
        for (n, g) in gs.into_iter().enumerate() {
            if n > 0 {
                widgets::hline(&cp, orc.left() + 1.0, orc.right() - 1.0, yy + 0.5, t.line);
                yy += 1.0;
            }
            let gh = g.size().y;
            cp.galley(pos2(orc.left() + 1.0 + 10.0, yy + 8.0), g, t.text2);
            yy += gh + 16.0;
        }
        hgt += (oh + 8.0) * k;
    }
    hgt
}

// ---------------------------------------------------------------- ChecksCard.svelte

fn checks_card(st: &mut ChatState, ui: &mut Ui, t: &Theme, id: u64, checks: &[Check], pos: Pos2, w: f32) -> f32 {
    let key = format!("checks-{id}");
    let shown = st.open.contains(&key);
    let p = ui.painter().clone();
    // .checks: margin 2px 0 8px; .head padding 11px 12px, 13px / 19.5.
    let top = pos.y + 2.0;
    let head = Rect::from_min_size(pos2(pos.x + 1.0, top + 1.0), vec2(w - 2.0, 41.5));
    let resp = ui.interact(head, ui.scope_id().with(("checks", id)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    // .head: background-color 150ms.
    let h = tb(ui, resp.id.with("hover"), resp.hovered(), 0.15, CSS_EASE);
    // .body: transition:slide 210ms cubicOut (border-top and padding-top scale too).
    let k = tb(ui, resp.id.with("body"), shown, 0.21, CUBIC_OUT);
    let name_f = sans(12.5, 400);
    let val_f = mono(12.0, 400);
    let tgt_f = sans(11.5, 400);
    let lab_f = sans(11.0, 600);
    let inner = w - 2.0 - 24.0;
    let tw = checks.iter().map(|c| widgets::text_width(ui, c.target, tgt_f.clone())).fold(widgets::text_width(ui, "Target", lab_f.clone()), f32::max).min(inner * 0.3);
    let vw = checks.iter().map(|c| widgets::text_width(ui, c.value, val_f.clone())).fold(widgets::text_width(ui, "Actual", lab_f.clone()), f32::max).min(inner * 0.27);
    let row_h = 18.75 + 8.0;
    let body_full = 1.0 + 4.0 + (16.5 + 8.0) + checks.len() as f32 * row_h + 6.0;
    let body_h = body_full * k;
    let card = Rect::from_min_size(pos2(pos.x, top), vec2(w, 1.0 + 41.5 + body_h + 1.0));
    if h > 0.0 {
        p.rect_filled(head, corners(true, body_h < 0.5, 11), alpha(t.bg2, h));
    }
    let cy = head.center().y;
    icons::paint(&p, icons::CIRCLE_CHECK, pos2(head.left() + 12.0 + 7.5, cy), 15.0, t.ok);
    let title = format!("{} check{} passed", checks.len(), if checks.len() == 1 { "" } else { "s" });
    put(&p, pos2(head.left() + 12.0 + 15.0 + 8.0, cy), Align2::LEFT_CENTER, galley(ui, &title, sans(13.0, 600), t.text));
    let rot = tb(ui, resp.id.with("rot"), shown, 0.21, EASE);
    icons::paint_rotated(&p, icons::CHEVRON_RIGHT, pos2(head.right() - 12.0 - 7.0, cy), 14.0, t.muted, rot * FRAC_PI_2);
    if resp.clicked() {
        toggle(&mut st.open, &key);
    }
    if k > 0.0 {
        let bt = head.bottom();
        let clip = Rect::from_min_max(pos2(card.left(), bt), pos2(card.right(), bt + body_h)).intersect(ui.clip_rect());
        let mut bp = p.with_clip_rect(clip);
        bp.multiply_opacity(slide_opacity(k));
        widgets::hline(&bp, card.left() + 1.0, card.right() - 1.0, bt + 0.5, alpha(t.line, k.min(1.0)));
        let l = card.left() + 1.0 + 12.0;
        let rgt = card.right() - 1.0 - 12.0;
        let vx = rgt - tw - 10.0;
        let mut y = bt + (1.0 + 4.0) * k;
        let ly = y + 4.0 + 8.25;
        put(&bp, pos2(l, ly), Align2::LEFT_CENTER, galley(ui, "Check", lab_f.clone(), t.muted));
        put(&bp, pos2(vx, ly), Align2::RIGHT_CENTER, galley(ui, "Actual", lab_f.clone(), t.muted));
        put(&bp, pos2(rgt, ly), Align2::RIGHT_CENTER, galley(ui, "Target", lab_f, t.muted));
        y += 16.5 + 8.0;
        for c in checks {
            let ry = y + 4.0 + 9.375;
            put(&bp, pos2(l, ry), Align2::LEFT_CENTER, galley_elide(ui, c.name, name_f.clone(), t.text, vx - vw - 10.0 - l));
            put(&bp, pos2(vx, ry), Align2::RIGHT_CENTER, galley(ui, c.value, val_f.clone(), t.text));
            target(ui, &bp, pos2(rgt, ry), c.target, tgt_f.clone(), t.muted);
            y += row_h;
        }
    }
    p.rect_stroke(card, cr(12.0), Stroke::new(1.0, t.line), StrokeKind::Inside);
    2.0 + card.height() + 8.0
}

// ================================================================ Composer.svelte

const TA_FONT: f32 = 16.0;
const TA_LINE: f32 = 22.0;

fn text_layout(ui: &Ui, text: &str, color: Color32, wrap: f32) -> Arc<Galley> {
    let mut job = LayoutJob::default();
    job.append(text, 0.0, TextFormat { font_id: sans(TA_FONT, 400), color, line_height: Some(TA_LINE), ..Default::default() });
    job.wrap = TextWrapping { max_width: wrap, ..Default::default() };
    ui.fonts_mut(|f| f.layout_job(job))
}

/// The textarea's height: its rows plus 6px padding above and below, 34..260.
fn textarea_height(ui: &Ui, text: &str, width: f32) -> f32 {
    let g = text_layout(ui, text, Color32::WHITE, width - 2.0 - 20.0 - 20.0);
    let rows = g.rows.len().max(1) as f32;
    (rows * TA_LINE + 12.0).clamp(34.0, 260.0)
}

/// The title of the chat Panda works in, when that is not the shown one.
fn busy_elsewhere(st: &ChatState, design: u32) -> Option<String> {
    let run = st.run.as_ref().filter(|r| r.design == design)?;
    let d = st.designs.get(&design)?;
    (d.current != Some(run.thread)).then(|| d.threads.iter().find(|t| t.id == run.thread).map(|t| t.title.clone()).unwrap_or_else(|| "another chat".into()))
}

/// Height the composer card needs at `width` (it grows with its text).
pub fn composer_height(app: &App, ui: &Ui, width: f32) -> f32 {
    let st = &app.editor.chat;
    // .elsewhere: 40 tall, margin -2px 0 8px.
    let banner = if app.active.is_some_and(|d| busy_elsewhere(st, d).is_some()) { 40.0 - 2.0 + 8.0 } else { 0.0 };
    // border + padding 12 + textarea + margin 12 + row 36 + padding 10 + border
    1.0 + 12.0 + banner + textarea_height(ui, &st.text, width) + 12.0 + 36.0 + 10.0 + 1.0
}

/// The composer card under the side panel, filling `rect`.
pub fn composer(app: &mut App, ui: &mut Ui, rect: Rect) {
    let t = theme(ui.ctx());
    let Some(design) = app.active else { return };
    let now = now(ui.ctx());
    let kind = app.current().map(|p| p.model).unwrap_or(crate::data::ModelKind::Empty);
    // Selecting on the model is offered only when the design has one.
    let can_select = !crate::data::parts(kind).is_empty();
    let scene = app.editor.scene.clone();
    let st = &mut app.editor.chat;
    let elsewhere = busy_elsewhere(st, design);
    let d = st.design(design);
    let current = d.current;
    let has_timeline = current.is_some_and(|id| d.threads.iter().any(|t| t.id == id && !t.items.is_empty()));
    let thread_count = d.threads.len() + usize::from(current.is_none());
    let steering = st.running_in(design, current);
    let placeholder = if steering {
        "Steer Panda: it reads this at its next step…"
    } else if elsewhere.is_some() {
        "Wait for Panda to finish in the other chat…"
    } else if !has_timeline {
        if thread_count > 1 { "Start a new conversation about this design…" } else { "Describe a part or paste a link…" }
    } else {
        "Ask for changes or paste a link…"
    };

    let p = ui.painter().clone();
    let id = gid("composer-text");
    let focused = ui.ctx().memory(|m| m.has_focus(id));
    // .composer: border-color .2s --ease (focus-within, steering).
    let border = tc(ui, id.with("border"), if steering { mix(t.accent, 0.3, t.line) } else if focused { t.line2 } else { t.line }, 0.2, EASE);
    p.rect(rect, cr(20.0), t.bg, Stroke::new(1.0, border), StrokeKind::Inside);
    // A click on the card's empty space focuses the text.
    let card_resp = ui.interact(rect, id.with("card"), Sense::click());
    if card_resp.clicked() {
        ui.ctx().memory_mut(|m| m.request_focus(id));
    }

    // Enter sends; Shift+Enter starts a new line.
    let mut send = focused && ui.input_mut(|i| !i.modifiers.shift && !i.modifiers.command && i.consume_key(egui::Modifiers::NONE, egui::Key::Enter));

    // .elsewhere: Panda works in another chat (rise .3s as it appears).
    let mut top = rect.top() + 1.0 + 12.0;
    if let Some(born) = appear(&mut st.seen_c, "elsewhere".into(), elsewhere.is_some(), now) {
        let title = elsewhere.clone().unwrap_or_default();
        let q = played(ui.ctx(), born, 0.3, EASE);
        let b = Rect::from_min_size(pos2(rect.left() + 1.0 + 10.0, top - 2.0), vec2(rect.width() - 2.0 - 20.0, 40.0));
        let bt = b.translate(vec2(0.0, 8.0 * (1.0 - q)));
        let mut bp = p.clone();
        bp.multiply_opacity(q.clamp(0.0, 1.0));
        bp.rect_filled(bt, cr(12.0), t.bg2);
        let cy = bt.center().y;
        working_dots(ui, &bp, pos2(bt.left() + 12.0 + 5.5, cy), 11.0, t.text, born);
        let font = sans(12.0, 580);
        let gw = widgets::text_width(ui, "Go to chat", font.clone()) + 20.0;
        let go = Rect::from_min_size(pos2(bt.right() - 8.0 - gw, cy - 13.0), vec2(gw, 26.0));
        let gresp = widgets::click_area(ui, go, "composer-go-to-chat");
        bp.rect(go, cr(13.0), if gresp.hovered() { t.bg3 } else { Color32::TRANSPARENT }, Stroke::new(1.0, t.line2), StrokeKind::Inside);
        put(&bp, go.center(), Align2::CENTER_CENTER, galley(ui, "Go to chat", font, t.text));
        let tx = bt.left() + 12.0 + 11.0 + 7.0;
        let mut job = LayoutJob::default();
        let f = |c: Color32, w: u16| TextFormat { font_id: sans(12.5, w), color: c, ..Default::default() };
        job.append("Panda is working in ", 0.0, f(t.text2, 400));
        job.append(&title, 0.0, f(t.text, 620));
        job.wrap = TextWrapping { max_width: (go.left() - 7.0 - tx).max(1.0), max_rows: 1, break_anywhere: true, overflow_character: Some('…') };
        put(&bp, pos2(tx, cy), Align2::LEFT_CENTER, ui.fonts_mut(|fo| fo.layout_job(job)));
        if gresp.clicked() {
            if let Some(r) = &st.run {
                let thread = r.thread;
                st.design(design).current = Some(thread);
                st.list = false;
            }
        }
        top += 40.0 - 2.0 + 8.0;
    }

    // The textarea: padding 6px 10px inside the card's padding 12px 10px 10px.
    let ta_h = textarea_height(ui, &st.text, rect.width());
    let ta = Rect::from_min_size(pos2(rect.left() + 1.0 + 10.0, top), vec2(rect.width() - 2.0 - 20.0, ta_h));
    let inner = Rect::from_min_max(pos2(ta.left() + 10.0, ta.top() + 6.0), pos2(ta.right() - 10.0, ta.bottom() - 6.0));
    if card_resp.hovered() && ui.ctx().pointer_hover_pos().is_some_and(|q| ta.contains(q)) {
        ui.ctx().set_cursor_icon(CursorIcon::Text);
    }
    if st.text.is_empty() {
        // ::placeholder: color-mix(muted 32%, text-2).
        put(&p, pos2(inner.left(), inner.top() + TA_LINE / 2.0), Align2::LEFT_CENTER, galley(ui, placeholder, sans(TA_FONT, 400), mix(t.muted, 0.32, t.text2)));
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
        // Past max-height the textarea scrolls.
        egui::ScrollArea::vertical().id_salt("composer-scroll").max_height(inner.height()).auto_shrink([false, false]).stick_to_bottom(true).show(&mut tui, |ui| {
            ui.add(edit);
        });
    } else {
        tui.put(inner, edit);
    }

    // The row (gap 2, margin-top 12): attach, select … model picker, context meter, send.
    // .attach, .send, .select: background and color .2s --ease, transform .25s --spring.
    let cy = ta.bottom() + 12.0 + 18.0;
    let left = rect.left() + 1.0 + 10.0;
    let right = rect.right() - 1.0 - 10.0;
    let attach_c = pos2(left + 18.0, cy);
    let aresp = ui.interact(Rect::from_center_size(attach_c, vec2(36.0, 36.0)), id.with("attach"), if steering { Sense::hover() } else { Sense::click() });
    let aresp = aresp.on_hover_text(if steering { "Attachments can be sent once Panda finishes" } else { "Attach images, CAD models (STEP, IGES, 3MF, STL, OBJ, FreeCAD…), DXF, SVG or PDFs" });
    let abg = tc(ui, aresp.id.with("bg"), if aresp.hovered() && !steering { t.bg3 } else { alpha(t.bg3, 0.0) }, 0.2, EASE);
    // :disabled: opacity .35 (not transitioned).
    let mut ap = p.clone();
    ap.multiply_opacity(if steering { 0.35 } else { 1.0 });
    ap.circle_filled(attach_c, 18.0, abg);
    icons::paint(&ap, icon(icons::PLUS).stroke(1.8), attach_c, 22.0, t.text);
    if aresp.hovered() && !steering {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    let mut notes = vec![];
    if aresp.clicked() {
        notes.push("Attaching files isn't wired up yet: this build shows dummy data.".to_string());
    }
    if let Some(born) = appear(&mut st.seen_c, "select".into(), can_select, now) {
        // .select: pop .3s --spring as it appears.
        let sc = pos2(attach_c.x + 18.0 + 2.0 + 18.0, cy);
        let sresp = widgets::click_area(ui, Rect::from_center_size(sc, vec2(36.0, 36.0)), "composer-select")
            .on_hover_text(if st.picking { "Stop selecting (Esc)" } else { "Select a face or edge on the model" });
        let bg = tc(ui, sresp.id.with("bg"), if st.picking { t.accent } else if sresp.hovered() { t.bg3 } else { alpha(t.bg3, 0.0) }, 0.2, EASE);
        let fg = tc(ui, sresp.id.with("fg"), if st.picking { t.on_accent } else { t.text }, 0.2, EASE);
        let (op, s, dy) = pop(played(ui.ctx(), born, 0.3, SPRING));
        let mut sp = p.clone();
        sp.multiply_opacity(op);
        let m = mark(ui);
        sp.circle_filled(sc, 18.0, bg);
        icons::paint(&sp, icon(icons::MOUSE_POINTER2).stroke(1.9), sc, 18.0, fg);
        transform_since(ui, m, sc, s, vec2(0.0, dy));
        if sresp.clicked() {
            st.picking = !st.picking;
        }
        if st.picking && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            st.picking = false;
        }
    }

    // Send, or Stop (and Steer) while Panda works here.
    let send_c = pos2(right - 18.0, cy);
    let send_r = Rect::from_center_size(send_c, vec2(36.0, 36.0));
    let can_send = !st.text.trim().is_empty() && elsewhere.is_none();
    if let Some(born) = appear(&mut st.seen_c, "stop".into(), steering, now) {
        // .send.stop: pop .3s --spring; bg-3, line-2 on hover; :active scale .92.
        let resp = widgets::click_area(ui, send_r, "composer-stop").on_hover_text("Stop");
        let bg = tc(ui, resp.id.with("bg"), if resp.hovered() { t.line2 } else { t.bg3 }, 0.2, EASE);
        let press = tween(ui.ctx(), resp.id.with("press"), if resp.is_pointer_button_down_on() { 0.92 } else { 1.0 }, 0.25, 0.0, SPRING);
        let (op, s, dy) = pop(played(ui.ctx(), born, 0.3, SPRING));
        let mut sp = p.clone();
        sp.multiply_opacity(op);
        let m = mark(ui);
        sp.circle_filled(send_c, 18.0, bg);
        icons::paint(&sp, icon(icons::SQUARE).filled(), send_c, 13.0, t.text);
        // Both transforms run at once: the keyframes win (CSS animations
        // override transitions) until the pop ends.
        let s = if s != 1.0 || dy != 0.0 { s } else { press };
        transform_since(ui, m, send_c, s, vec2(0.0, dy));
        if resp.clicked() {
            st.stop(now);
        }
    } else {
        let resp = ui.interact(send_r, id.with("send"), if can_send { Sense::click() } else { Sense::hover() });
        let resp = resp.on_hover_text(if elsewhere.is_some() { "Panda is working in another chat" } else { "Send" });
        let bg = tc(ui, id.with("send-bg"), if !can_send { t.bg3 } else if resp.hovered() { t.accent_hover } else { t.accent }, 0.2, EASE);
        let fg = tc(ui, id.with("send-fg"), if can_send { t.on_accent } else { t.muted }, 0.2, EASE);
        let press = tween(ui.ctx(), id.with("send-press"), if resp.is_pointer_button_down_on() && can_send { 0.92 } else { 1.0 }, 0.25, 0.0, SPRING);
        let m = mark(ui);
        p.circle_filled(send_c, 18.0, bg);
        icons::paint(&p, icons::ARROW_UP, send_c, 20.0, fg);
        transform_since(ui, m, send_c, press, egui::Vec2::ZERO);
        if can_send && resp.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        send |= resp.clicked();
    }
    // Send and Steer keep margin-left 6 on top of the row gap 2.
    let mut x_right = right - 36.0 - 6.0 - 2.0;
    if let Some(born) = appear(&mut st.seen_c, "steer".into(), steering && can_send, now) {
        // .steer: pop .3s --spring; background .2s --ease; :active scale .95 (.25s --spring).
        let font = sans(13.5, 640);
        let w = 12.0 + 15.0 + 6.0 + widgets::text_width(ui, "Steer", font.clone()) + 15.0;
        let r = Rect::from_min_size(pos2(x_right - w, cy - 18.0), vec2(w, 36.0));
        let resp = widgets::click_area(ui, r, "composer-steer").on_hover_text("Send now: Panda reads it at its next step and adjusts (Enter)");
        let bg = tc(ui, resp.id.with("bg"), if resp.hovered() { t.accent_hover } else { t.accent }, 0.2, EASE);
        let press = tween(ui.ctx(), resp.id.with("press"), if resp.is_pointer_button_down_on() { 0.95 } else { 1.0 }, 0.25, 0.0, SPRING);
        let (op, s, dy) = pop(played(ui.ctx(), born, 0.3, SPRING));
        let s = if s != 1.0 || dy != 0.0 { s } else { press };
        let mut sp = p.clone();
        sp.multiply_opacity(op);
        let m = mark(ui);
        sp.rect_filled(r, cr(18.0), bg);
        icons::paint(&sp, icon(icons::CORNER_DOWN_RIGHT).stroke(2.2), pos2(r.left() + 12.0 + 7.5, cy), 15.0, t.on_accent);
        put(&sp, pos2(r.left() + 12.0 + 15.0 + 6.0, cy), Align2::LEFT_CENTER, galley(ui, "Steer", font, t.on_accent));
        transform_since(ui, m, r.center(), s, vec2(0.0, dy));
        send |= resp.clicked();
        x_right = r.left() - 6.0 - 2.0;
    }

    // Context meter: a 22px ring, track plus a fill whose hue follows the share.
    let meter_c = pos2(x_right - 18.0, cy);
    let window = MODELS[st.model].window;
    let used: f32 = context_parts(st, design, current).iter().sum();
    let share = (used / window).min(1.0);
    let mr = Rect::from_center_size(meter_c, vec2(36.0, 36.0));
    let mresp = widgets::click_area(ui, mr, "context-meter").on_hover_text(format!("Context: {} used ({} of {} tokens)", pct(used, window), compact(used), compact(window)));
    // .meter: background .2s --ease on hover and while open.
    let mbg = tc(ui, mresp.id.with("bg"), if mresp.hovered() || st.context.is_some() { t.bg3 } else { alpha(t.bg3, 0.0) }, 0.2, EASE);
    p.circle_filled(meter_c, 18.0, mbg);
    let s = 22.0 / 24.0;
    arc(&p, meter_c, 9.0 * s, 3.0 * s, 0.0, TAU, mix(t.text, 0.14, Color32::TRANSPARENT), false);
    // .fill: stroke-dashoffset and stroke .5s --ease.
    let shown = tween(ui.ctx(), id.with("share"), share, 0.5, 0.0, EASE);
    let fill = tc(ui, id.with("fill"), fill_color(share), 0.5, EASE);
    if used > 0.0 {
        arc(&p, meter_c, 9.0 * s, 3.0 * s, 0.0, (TAU * shown).max(0.001), fill, true);
    }
    if mresp.clicked() {
        st.context = if st.context.is_some() { None } else { Some(now) };
        st.picker = None;
    }

    // Model picker trigger: "Auto Medium". background .15s --ease on hover.
    let nf = sans(13.5, 460);
    let ng = galley(ui, MODELS[st.model].label, nf.clone(), t.text);
    let eg = galley(ui, EFFORTS[st.effort].0, nf, t.muted);
    let tw = 11.0 + ng.size().x + 5.0 + eg.size().x + 11.0;
    let trig = Rect::from_min_size(pos2(mr.left() - 2.0 - tw, cy - 18.0), vec2(tw, 36.0));
    let tresp = widgets::click_area(ui, trig, "model-picker").on_hover_text("Model and effort for the next message");
    let th = tb(ui, tresp.id.with("hover"), tresp.hovered(), 0.15, EASE);
    p.rect_filled(trig, cr(18.0), alpha(t.bg2, th));
    let nr = put(&p, pos2(trig.left() + 11.0, cy), Align2::LEFT_CENTER, ng);
    put(&p, pos2(nr.right() + 5.0, cy), Align2::LEFT_CENTER, eg);
    if tresp.clicked() {
        st.picker = if st.picker.is_some() { None } else { Some(Picker { opened: now, effort: false }) };
        st.context = None;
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
                        icons::paint(&p, icons::CHECK, pos2(rr.right() - 12.0 - 8.0, cy), 16.0, t.accent);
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
                icons::paint(&p, icons::CHEVRON_RIGHT, pos2(rr.right() - 12.0 - 7.5, cy), 15.0, t.muted);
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
                icons::paint(&p, icons::CHEVRON_LEFT, pos2(rr.left() + 12.0 + 7.5, cy), 15.0, t.text);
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
                        icons::paint(&p, icons::CHECK, pos2(rr.right() - 12.0 - 8.0, cy), 16.0, t.accent);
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
        icons::paint(&p, icons::INFO, pos2(fr.left() + 16.0 + 7.0, y + 1.0 + 12.0 + 2.0 + 7.0), 14.0, t.text2);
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
