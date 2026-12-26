//! What a build knew when its time ran out. A command that watches its limits (the CLI does,
//! when it has one) follows the build ([`ploceus_kernel::times::follow`]); the build then keeps
//! what it has so far as it goes, and [`report`] tells it: what was running, what took long,
//! what was not looked at, and the digest of the part that was done.
//!
//! Nothing here changes a build: it only copies what is there.

use crate::{DigestOpts, Ev, Model};
use ploceus_kernel::times;
use ploceus_lang::ast::Item;
use std::sync::Mutex;
use std::time::{Duration, Instant};

struct Kept {
    model: Model,
    /// The build itself is over: what runs now are trials of its fixes.
    whole: bool,
    at: Instant,
    took: Duration,
}

static KEPT: Mutex<Option<Kept>> = Mutex::new(None);
/// Lines a long command (a sweep) has found so far.
static SAID: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// The phases after the parts, by the name `lap` gives each at its end, in order.
const PHASES: [(&str, &str); 21] = [
    ("phase: parts and checks", "the parts and their checks"),
    ("phase: validate", "whether the solids are valid"),
    ("phase: overlaps", "parts that overlap"),
    ("phase: motion", "what moving parts run into"),
    ("phase: loops", "closed loops of joints"),
    ("phase: locked", "what holds the moving parts"),
    ("phase: loads", "the loads"),
    ("phase: snap facts", "snap hooks"),
    ("phase: thin walls", "thin walls"),
    ("phase: use notes", "water and tipping over"),
    ("phase: screw paths", "the way in for a screwdriver"),
    ("phase: openings and lift out", "blocked openings"),
    ("phase: looks, table", "how it stands on the table"),
    ("phase: settle", "parts let go"),
    ("phase: hardware", "hardware"),
    ("phase: sharp edges, gaps", "gaps between parts"),
    ("phase: hollows, sockets", "hollows"),
    ("phase: printing", "how each part prints"),
    ("phase: simulations", "strength"),
    ("phase: physics", "heat, water and movement"),
    ("phase: facing", "which way faces point"),
];

/// Who is shown the shapes of the build this thread makes, as soon as they are there.
type Shown = Box<dyn FnOnce(Model)>;

thread_local! {
    static SHAPES: std::cell::RefCell<Option<Shown>> = const { std::cell::RefCell::new(None) };
    /// This thread builds the shapes alone.
    static ONLY: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Build a design as [`crate::evaluate_in`] does, and hand over its parts once every one is built,
/// before the checks and all that is looked at after (`shapes`; not called where the design is
/// known already). The model it gets has no answers, and may not have all its problems yet.
pub fn evaluate_showing(src: &str, dir: Option<&std::path::Path>, shapes: impl FnOnce(Model) + 'static) -> Model {
    SHAPES.with(|s| *s.borrow_mut() = Some(Box::new(shapes)));
    let model = crate::evaluate_in(src, dir);
    SHAPES.with(|s| s.borrow_mut().take());
    model
}

/// The parts of a design, and nothing asked of them: for one that is still being written.
pub fn shapes(src: &str, dir: Option<&std::path::Path>) -> Model {
    struct Back;
    impl Drop for Back {
        fn drop(&mut self) {
            ONLY.with(|o| o.set(false));
        }
    }
    let _back = Back;
    ONLY.with(|o| o.set(true));
    crate::evaluate_in(src, dir)
}

/// Whether [`shapes`] is what is wanted.
pub(crate) fn only_shapes() -> bool {
    ONLY.with(|o| o.get())
}

/// Every part is built: show them, if somebody waits for that.
pub(crate) fn shaped(ev: &Ev, model: &Model) {
    if ev.sim_variant {
        return;
    }
    if let Some(show) = SHAPES.with(|s| s.borrow_mut().take()) {
        let mut m = model.clone();
        m.parts = ev.parts.to_vec();
        m.part_files = Vec::new();
        m.diags = ev.diags.clone();
        show(m);
    }
}

/// Keep what the build has so far. At a phase's end always; in between (`often`) only when the
/// copies stay a small part of the time.
pub(crate) fn keep(ev: &Ev, model: &Model, often: bool) {
    if !times::followed() || ploceus_kernel::par::is_spare() || ev.sim_variant {
        return;
    }
    let mut kept = KEPT.lock().unwrap_or_else(|e| e.into_inner());
    if kept.as_ref().is_some_and(|k| k.whole || (often && k.at.elapsed() < k.took * 200)) {
        return;
    }
    let t = Instant::now();
    let mut m = model.clone();
    m.parts = ev.parts.to_vec();
    m.part_files = Vec::new();
    m.diags = ev.diags.clone();
    *kept = Some(Kept { model: m, whole: false, at: Instant::now(), took: t.elapsed() });
}

/// A check answered after the build: known from here on, whatever stops the ones after it.
pub(crate) fn answered(text: &str, r: &crate::CheckReport) {
    if !times::followed() || ploceus_kernel::par::is_spare() {
        return;
    }
    if let Some(k) = KEPT.lock().unwrap_or_else(|e| e.into_inner()).as_mut()
        && let Some(c) = k.model.checks.iter_mut().find(|c| c.text == text && c.detail == crate::physics::DEFERRED)
    {
        *c = r.clone();
    }
}

/// The build is over: its model is what is known from here on.
pub(crate) fn finished(model: &Model) {
    if times::followed() && !ploceus_kernel::par::is_spare() {
        *KEPT.lock().unwrap_or_else(|e| e.into_inner()) = Some(Kept { model: model.clone(), whole: true, at: Instant::now(), took: Duration::ZERO });
    }
}

/// A line a long command found, told if it does not get to its end.
pub fn said(line: &str) {
    if times::followed() {
        SAID.lock().unwrap_or_else(|e| e.into_inner()).push(line.to_string());
    }
}

fn secs(ms: f64) -> String {
    format!("{} s", ploceus_lang::units::trim((ms / 100.0).round() / 10.0))
}

/// One line of a list: at most this many characters of each entry.
fn short(s: &str) -> String {
    let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if s.chars().count() > 110 { format!("{}...", s.chars().take(107).collect::<String>()) } else { s }
}

/// What to tell when a command is stopped before its end. `why`: what stopped it, in words
/// ("after 83 s of processor time: the limit here is 90 s"). `design`: the design it builds,
/// its name and how much to tell, for a command that prints a digest. The second text is that
/// digest, worked out when asked for: it takes longer than the first, which says the rest.
pub fn report(why: &str, design: Option<(&str, &str, &DigestOpts)>) -> (String, impl FnOnce() -> String) {
    let (running, phase) = times::running();
    let done = times::take();
    let kept = KEPT.lock().unwrap_or_else(|e| e.into_inner()).take();
    let said = std::mem::take(&mut *SAID.lock().unwrap_or_else(|e| e.into_inner()));
    let whole = kept.as_ref().is_some_and(|k| k.whole);
    let mut o = format!("NOT FINISHED: stopped {why}. ");
    o += if design.is_some() { "Below is what was known by then; what is missing was not looked at\n" } else { "What it found by then is below\n" };

    // What ran: what each thread was in, or the phase.
    let at = phase.as_ref().and_then(|p| PHASES.iter().position(|x| x.0 == p)).map_or(0, |k| k + 1);
    let mut now: Vec<String> = Vec::new();
    for (n, ms) in &running {
        let n = format!("{} ({} so far)", short(n), secs(*ms));
        if now.len() < 4 && !now.contains(&n) {
            now.push(n);
        }
    }
    if now.is_empty() && !whole && let Some(p) = PHASES.get(at) {
        now.push(p.1.to_string());
    }
    if !now.is_empty() {
        o += &format!("running when it stopped: {}\n", now.join("; "));
    }
    // The same line built for several parts (four wheels) counts once, with all its time.
    let mut sums: Vec<(String, f64, usize)> = Vec::new();
    for (n, ms) in done.iter().filter(|d| !d.0.starts_with("phase: parts")) {
        match sums.iter_mut().find(|s| s.0 == *n) {
            Some(s) => (s.1, s.2) = (s.1 + ms, s.2 + 1),
            None => sums.push((n.clone(), *ms, 1)),
        }
    }
    sums.sort_by(|a, b| b.1.total_cmp(&a.1));
    let slow: Vec<String> = sums.iter().filter(|d| d.1 >= 500.0).take(5).map(|(n, ms, k)| format!("{} ({}{})", short(n.strip_prefix("phase: ").unwrap_or(n)), secs(*ms), if *k > 1 { format!(" in {k} goes") } else { String::new() })).collect();
    if !slow.is_empty() {
        o += &format!("took longest before that: {}\n", slow.join("; "));
    }
    if let Some((src, _, _)) = design {
        if whole {
            o += "the build itself was done: only trying out the fixes it suggests was not\n";
        } else {
            let (file, _) = ploceus_lang::parser::parse(src);
            let checks: Vec<&str> = file.items.iter().filter_map(|i| if let Item::Check { expr, .. } | Item::Require { expr, .. } = i { src.get(expr.span.start as usize..expr.span.end as usize) } else { None }).collect();
            let run = kept.as_ref().map_or(0, |k| k.model.checks.len());
            let mut not: Vec<String> = Vec::new();
            if at == 0 && run < checks.len() {
                let left: Vec<String> = checks[run..].iter().take(4).map(|c| format!("`{}`", short(c))).collect();
                let more = checks.len() - run - left.len();
                not.push(format!("{} of {} checks ({}{})", checks.len() - run, checks.len(), left.join(", "), if more > 0 { format!(" and {more} more") } else { String::new() }));
            }
            if at <= 1 {
                not.push("everything looked at once the parts are built (overlaps, motion, printing, strength)".into());
            } else {
                not.extend(PHASES.iter().skip(at).map(|p| p.1.to_string()));
            }
            o += &format!("not looked at, or not to the end: {}\n", not.join(", "));
        }
        o += "to get further: run the same build again first, as every simulation that finished is kept and the rest goes on from there. When the same line stops it twice, make what was slow simpler, or take that line out while you work on the rest and build with it once at the end\n";
    }
    o += "\n";
    for l in &said {
        o += &format!("{l}\n");
    }
    (o, move || so_far(kept.as_ref(), design))
}

/// The digest of what was done.
fn so_far(kept: Option<&Kept>, design: Option<(&str, &str, &DigestOpts)>) -> String {
    let mut o = String::new();
    if let (Some(k), Some((src, name, opts))) = (kept, design) {
        // The digest's own first and last lines count problems as of a whole build.
        for l in crate::digest_with(&k.model, src, name, opts).lines() {
            let l = match (k.whole, l.strip_prefix("end: "), l.strip_prefix("built in ").and_then(|r| r.split_once(", "))) {
                (false, Some(r), _) => format!("so far: {r}"),
                (false, _, Some((_, r))) => format!("so far: {r}"),
                _ => l.replace(crate::physics::DEFERRED, "(not simulated: the build was stopped first)"),
            };
            o += &l;
            o.push('\n');
        }
    }
    o
}
