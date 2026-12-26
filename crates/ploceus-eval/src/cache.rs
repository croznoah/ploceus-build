//! The rebuild cache: what the steps of earlier builds in this process made, so an edit works
//! out again only what it reaches.
//!
//! A step is one feature line, one check, or a part from the standard library. It is kept by
//! a key of what it starts from (its own text, the part as built up to it, the printer, the
//! design's folder) with the notes of everything it looked up on the way and what that gave
//! (`reads`). A later build takes it when the key is the same and every lookup would give the
//! same again. So a line that reads nothing an edit changed is not built again wherever it
//! stands in the file, and when a line that was built again makes exactly the part it made
//! before, the lines after it are taken from here too.
//!
//! Problems are kept with their place counted from the step's first character, so they are
//! told at the right line when the text above has moved. A step with a problem anywhere else
//! is only used again while the whole text is the same.
//!
//! Later in a build, results about whole bodies (is it valid, where is it thin, do two
//! overlap) are kept the same way by the bodies' exact content ([`memo`]).
//!
//! The cache lives as long as the process: the app and `ploceus mcp` keep it between builds, and
//! `ploceus build` hands its work to a helper process that stays (`warm` in ploceus-cli).

use crate::reads::{Dep, Fp};
use crate::{CheckReport, Ev, Model, PartModel};
use ploceus_lang::Span;
use ploceus_lang::ast::Part;
use ploceus_lang::diag::Diag;
use std::collections::HashMap;
use std::hash::{BuildHasher, Hasher, RandomState};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, LazyLock, Mutex};

pub(crate) use crate::reads::Key;

struct Both(std::hash::DefaultHasher, std::hash::DefaultHasher);

impl Both {
    fn new() -> Both {
        static SEEDS: LazyLock<(RandomState, RandomState)> = LazyLock::new(|| (RandomState::new(), RandomState::new()));
        Both(SEEDS.0.build_hasher(), SEEDS.1.build_hasher())
    }
    fn write(&mut self, b: &[u8]) {
        self.0.write(b);
        self.1.write(b);
        self.0.write_usize(b.len());
        self.1.write_usize(b.len());
    }
}

thread_local! {
    /// `uncached` on this thread.
    static UNCACHED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Runs `f` with the rebuild cache neither read nor written by the builds it starts on this
/// thread: what checks that a rebuild gives what a fresh build does.
pub fn uncached<R>(f: impl FnOnce() -> R) -> R {
    let was = UNCACHED.with(|c| c.replace(true));
    let r = f();
    UNCACHED.with(|c| c.set(was));
    r
}

thread_local! {
    /// Parts built (not taken from the cache) by the last build on this thread.
    static BUILT: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
}

pub(crate) fn built_clear() {
    BUILT.with(|b| b.borrow_mut().clear());
}

pub(crate) fn built(name: &str) {
    BUILT.with(|b| b.borrow_mut().push(name.to_string()));
}

/// The parts the last build on this thread built (the others came from the rebuild cache).
pub fn last_built() -> Vec<String> {
    BUILT.with(|b| b.borrow().clone())
}

pub(crate) fn set_built(names: Vec<String>) {
    BUILT.with(|b| *b.borrow_mut() = names);
}

/// With `PLOCEUS_CACHE_TRACE` set, say on stderr which parts were built and which came from
/// the cache.
pub(crate) fn trace(what: &str) {
    static ON: LazyLock<bool> = LazyLock::new(|| std::env::var_os("PLOCEUS_CACHE_TRACE").is_some());
    if *ON {
        eprintln!("[cache] {what}");
    }
}

/// Folders with more files than this are not listed (and their designs not cached).
const MAX_FILES: usize = 500;

/// The key of the whole design: all its text and everything it reads (the files it uses and
/// includes, and the folders of the files it includes).
pub(crate) fn design_key(src: &str, dir: Option<&std::path::Path>, sources: &crate::files::Sources, dirs: &[std::path::PathBuf]) -> Option<Key> {
    let mut texts = vec![src];
    texts.extend(sources.files.iter().map(|f| f.text.as_str()));
    let mut h = Fp::new("whole design");
    h.key(surroundings(&texts, dir)?).key(text_key(src, sources));
    let mut files = Both::new();
    for d in dirs {
        if !listing(&mut files, Some(d)) {
            return None;
        }
    }
    h.key((files.0.finish(), files.1.finish()));
    Some(h.end())
}

/// What the line at `at` says: its text (in a file whose spans start at `base`), and in a file
/// with `for` round lines also what it was read as: the text alone is the same for each number.
pub(crate) fn written<'a>(text: &'a str, base: u32, at: Span, read: &dyn std::fmt::Debug) -> std::borrow::Cow<'a, str> {
    let own = text.get(at.start.saturating_sub(base) as usize..at.end.saturating_sub(base) as usize).unwrap_or(text);
    if !text.lines().any(|l| l.trim_start().starts_with("for ")) {
        return own.into();
    }
    let (read, mut out) = (format!("{read:?}"), String::from(own));
    out.push('\n');
    // (Without its places: they move when a line above is changed.)
    let mut rest = read.as_str();
    while let Some(k) = rest.find("Span {") {
        out.push_str(&rest[..k]);
        rest = rest[k..].find('}').map_or("", |e| &rest[k + e + 1..]);
    }
    out.push_str(rest);
    out.into()
}

/// The key of all the design's text: its own and that of the files it uses and includes.
pub(crate) fn text_key(src: &str, sources: &crate::files::Sources) -> Key {
    let mut h = Fp::new("text");
    h.str(src);
    for f in &sources.files {
        h.str(&f.path).str(&f.text).int(f.base as usize);
    }
    h.end()
}

/// A key and what else it depends on.
pub(crate) fn mix(k: Key, with: &[Key], tag: &[u8]) -> Key {
    if with.is_empty() && tag.is_empty() {
        return k;
    }
    let mut h = Both::new();
    h.write(&k.0.to_le_bytes());
    h.write(&k.1.to_le_bytes());
    h.write(tag);
    for w in with {
        h.write(&w.0.to_le_bytes());
        h.write(&w.1.to_le_bytes());
    }
    (h.0.finish(), h.1.finish())
}

/// What is written beside a design and never read by one: pictures, exports, notes. Left out of
/// `listing`, or every `build --look` would leave a new file there and so forget every step.
const NEVER_READ: &[&str] = &["png", "jpg", "jpeg", "svg", "pdf", "stl", "3mf", "obj", "gcode", "txt", "md", "log", "json", "html"];

/// The name, size and time of every file in the folder but the design files (those are
/// covered by their text) and those no design reads. False: too many to list.
fn listing(common: &mut Both, dir: Option<&std::path::Path>) -> bool {
    if let Some(d) = dir {
        let d = if d.as_os_str().is_empty() { std::path::Path::new(".") } else { d };
        let Ok(rd) = std::fs::read_dir(d) else { return false };
        let mut files: Vec<(String, u64, u128)> = Vec::new();
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            // The design files themselves are covered by their text (and `use` lines).
            if name.ends_with(".weave") || name.starts_with('.') {
                continue;
            }
            if name.rsplit_once('.').is_some_and(|(_, x)| NEVER_READ.contains(&x.to_ascii_lowercase().as_str())) {
                continue;
            }
            let Ok(m) = e.metadata() else { continue };
            // Folders of part files: their files are covered by their text.
            if m.is_dir() {
                continue;
            }
            let t = m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_nanos());
            files.push((name, m.len(), t));
            if files.len() > MAX_FILES {
                return false;
            }
        }
        files.sort();
        for (name, len, t) in files {
            common.write(name.as_bytes());
            common.write(&len.to_le_bytes());
            common.write(&t.to_le_bytes());
        }
    }
    true
}

static MODELS: LazyLock<Mutex<Vec<(Key, Model)>>> = LazyLock::new(|| Mutex::new(Vec::new()));

/// Whole designs kept, most recent last (the agent and the app go back and forth between a
/// few versions).
const MAX_MODELS: usize = 8;

pub(crate) fn get_model(k: Key) -> Option<Model> {
    let m = MODELS.lock().ok()?;
    m.iter().rev().find(|(mk, _)| *mk == k).map(|(_, m)| m.clone())
}

pub(crate) fn put_model(k: Key, model: &Model) {
    // A line refused for running out of time is not remembered: the next build tries again.
    // (Nor is a check that did.)
    let late = |c: &CheckReport| c.pass.is_none() && (c.detail.contains("did not finish within its budget") || c.detail.contains("simulation budget was used"));
    // (Nor a design with checks not run: they may have been by then.)
    if crate::validate::timed_out() || model.checks.iter().any(|c| late(c) || c.waits()) {
        return;
    }
    if let Ok(mut m) = MODELS.lock() {
        m.retain(|(mk, _)| *mk != k);
        if m.len() >= MAX_MODELS {
            m.remove(0);
        }
        m.push((k, model.clone()));
    }
}

// ---------------------------------------------------------------------------------------
// Steps

/// Whether results are kept and used at all on this thread.
pub(crate) fn on() -> bool {
    std::env::var_os("PLOCEUS_NO_CACHE").is_none() && !UNCACHED.with(|c| c.get()) && !ploceus_kernel::pair_cache::is_cold()
}

/// `uncached` as it is on this thread, to hand on to a worker.
pub(crate) fn is_uncached() -> bool {
    UNCACHED.with(|c| c.get())
}

pub(crate) fn set_uncached(on: bool) {
    UNCACHED.with(|c| c.set(on));
}

/// What a step made.
pub(crate) enum Made {
    /// The part as it is after the step, and where in the part's lines each of its mechanisms
    /// was written: the line, and the span from that line's start.
    Part(PartModel, Vec<(usize, Span)>),
    Check(CheckReport),
}

/// A step as kept.
pub(crate) struct Step {
    /// What it looked up and what that gave.
    read: Vec<(Dep, Key)>,
    pub made: Made,
    /// Its problems; `true`: placed from the step's first character.
    diags: Vec<(Diag, bool)>,
    /// The key of the part it left.
    pub after: Key,
    bytes: usize,
    used: AtomicU64,
}

impl Step {
    /// Its problems, for the step standing at `at` now.
    pub fn diags(&self, at: Span) -> impl Iterator<Item = Diag> + '_ {
        self.diags.iter().map(move |(d, inside)| {
            let mut d = d.clone();
            if *inside {
                d.span.start += at.start;
                d.span.end += at.start;
            }
            d
        })
    }
    /// The part it left, its mechanisms placed in the lines of `p` as they are now.
    pub fn part(&self, p: &Part) -> Option<PartModel> {
        let Made::Part(pm, at) = &self.made else { return None };
        let mut pm = pm.clone();
        for (m, (line, sp)) in pm.mechs.iter_mut().zip(at) {
            let from = p.features.get(*line)?.span.start;
            m.span = Span { start: from + sp.start, end: from + sp.end };
        }
        Some(pm)
    }
}

/// Where each of the part's mechanisms was written, from the start of its line (`None`: one is
/// not from these lines). Two parts that differ in this alone are different steps' ends.
pub(crate) fn mech_lines(pm: &PartModel, p: &Part) -> Option<Vec<(usize, Span)>> {
    pm.mechs
        .iter()
        .map(|m| {
            let k = p.features.iter().position(|f| m.span.start >= f.span.start && m.span.end <= f.span.end)?;
            let from = p.features[k].span.start;
            Some((k, Span { start: m.span.start - from, end: m.span.end - from }))
        })
        .collect()
}

#[derive(Default)]
struct Steps {
    by: HashMap<Key, Vec<Arc<Step>>>,
    bytes: usize,
}

static STEPS: LazyLock<Mutex<Steps>> = LazyLock::new(Default::default);
static CLOCK: AtomicU64 = AtomicU64::new(0);

/// Kept at most, about (each feature line holds a body): past it, those not used for longest go.
const MOST: usize = 384 << 20;
/// Steps kept with one key (they start the same and differ in what they looked up).
const ALIKE: usize = 8;

/// The step kept under `k` whose every lookup would give now what it gave then.
pub(crate) fn find(k: Key, ev: &Ev) -> Option<Arc<Step>> {
    let kept = STEPS.lock().ok()?.by.get(&k)?.clone();
    let s = kept.into_iter().rev().find(|s| s.read.iter().all(|(d, was)| ev.now(d) == *was))?;
    s.used.store(CLOCK.fetch_add(1, Ordering::Relaxed), Ordering::Relaxed);
    // A step around this one reads what this one read.
    if ev.reads.on() {
        s.read.iter().for_each(|(d, _)| ev.reads.note(|| d.clone()));
    }
    Some(s)
}

/// Keep a step: what it made and its problems, from the text at `at`, having read `read`.
pub(crate) fn keep(k: Key, ev: &Ev, mut read: Vec<Dep>, made: Made, diags: &[Diag], at: Span, after: Key) {
    // A line refused for running out of time is not remembered: the next build tries again.
    if crate::validate::timed_out() {
        return;
    }
    let diags: Vec<(Diag, bool)> = diags
        .iter()
        .map(|d| {
            let inside = d.span.start >= at.start && d.span.end <= at.end;
            let mut d = d.clone();
            if inside {
                d.span.start -= at.start;
                d.span.end -= at.start;
            }
            (d, inside)
        })
        .collect();
    if diags.iter().any(|d| !d.1) {
        read.push(Dep::Text);
    }
    let bytes = 512 + match &made {
        Made::Part(pm, _) => part_bytes(pm),
        Made::Check(_) => 0,
    };
    let read = read.into_iter().map(|d| (ev.now(&d), d)).map(|(k, d)| (d, k)).collect();
    let step = Arc::new(Step { read, made, diags, after, bytes, used: AtomicU64::new(CLOCK.fetch_add(1, Ordering::Relaxed)) });
    let Ok(mut t) = STEPS.lock() else { return };
    let t = &mut *t;
    let alike = t.by.entry(k).or_default();
    if let Some(i) = alike.iter().position(|s| s.read == step.read) {
        t.bytes -= alike.remove(i).bytes;
    }
    if alike.len() >= ALIKE {
        t.bytes -= alike.remove(0).bytes;
    }
    alike.push(step);
    t.bytes += bytes;
    if t.bytes > MOST {
        let mut ages: Vec<(u64, usize)> = t.by.values().flatten().map(|s| (s.used.load(Ordering::Relaxed), s.bytes)).collect();
        ages.sort_unstable();
        let mut over = t.bytes - MOST / 4 * 3;
        let mut until = 0;
        for (age, b) in ages {
            if over == 0 {
                break;
            }
            over = over.saturating_sub(b);
            until = age;
        }
        t.by.retain(|_, v| {
            v.retain(|s| s.used.load(Ordering::Relaxed) > until);
            !v.is_empty()
        });
        t.bytes = t.by.values().flatten().map(|s| s.bytes).sum();
    }
}

/// About how much memory a part takes.
fn part_bytes(pm: &PartModel) -> usize {
    use std::mem::size_of_val as of;
    let body = pm.body.as_ref().map_or(0, |b| {
        let splines: usize = b.surfaces.iter().map(|s| if matches!(s, ploceus_geom::Surface::Spline(_)) { 20_000 } else { 0 }).sum::<usize>()
            + b.edges.iter().map(|e| if matches!(e.curve, ploceus_geom::Curve::Line { .. } | ploceus_geom::Curve::Circle { .. }) { 0 } else { 2_000 }).sum::<usize>();
        of(&b.surfaces[..]) + of(&b.vertices[..]) + of(&b.edges[..]) + of(&b.coedges[..]) + of(&b.loops[..]) + of(&b.faces[..]) + 100 * b.faces.len() + splines
    });
    body + pm.feats.iter().flat_map(|f| &f.instances).map(|i| of(i) + i.faces.len() * 300).sum::<usize>() + 200 * pm.features.len()
}

/// What every step of a file may read that no lookup notes: the printer and the files beside the
/// design. `None`: nothing is kept (caching is off, or the folder has too many files).
pub(crate) fn surroundings(texts: &[&str], dir: Option<&std::path::Path>) -> Option<Key> {
    if !on() {
        return None;
    }
    let mut files = Both::new();
    if !listing(&mut files, dir) {
        return None;
    }
    // Files named in the design that are not in its folder (`import("parts/clip.step")`). Not
    // the design files it uses and includes: what a step takes from those it has looked up.
    for t in texts {
        let pieces: Vec<&str> = t.split('"').collect();
        for (i, name) in pieces.iter().enumerate().filter(|(_, n)| !n.is_empty() && n.len() < 300 && !n.contains('\n')) {
            if name.ends_with(".weave") && i > 0 && ["use", "include"].contains(&pieces[i - 1].trim_end().rsplit(char::is_whitespace).next().unwrap_or("")) {
                continue;
            }
            let p = dir.map(|d| d.join(name)).unwrap_or_else(|| name.into());
            if let Ok(m) = std::fs::metadata(&p)
                && m.is_file()
            {
                files.write(name.as_bytes());
                files.write(&m.len().to_le_bytes());
                files.write(&m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_nanos()).to_le_bytes());
            }
        }
    }
    let printer = crate::printer::Printer { span: None, ..crate::printer::current() };
    Some(Fp::new("surroundings").debug(&dir).debug(&printer).key((files.0.finish(), files.1.finish())).end())
}

// ---------------------------------------------------------------------------------------
// Results about finished bodies

type Any = Arc<dyn std::any::Any + Send + Sync>;

/// Two halves: a result not asked for while a whole new half filled up is forgotten.
#[derive(Default)]
struct Memo {
    new: HashMap<Key, (Any, usize)>,
    old: HashMap<Key, (Any, usize)>,
    bytes: usize,
}

static MEMO: LazyLock<Mutex<Memo>> = LazyLock::new(Default::default);

/// What one half of the memo holds at most, about.
const HALF: usize = 96 << 20;

fn recall<T: Clone + 'static>(k: &Key) -> Option<T> {
    let mut m = MEMO.lock().ok()?;
    if let Some((v, _)) = m.new.get(k) {
        return v.downcast_ref::<T>().cloned();
    }
    let (v, bytes) = m.old.remove(k)?;
    let got = v.downcast_ref::<T>().cloned();
    m.bytes += bytes;
    m.new.insert(*k, (v, bytes));
    got
}

/// Whether what is under `k` is still there.
pub(crate) fn remembered<T: Clone + 'static>(k: &Key) -> bool {
    on() && recall::<T>(k).is_some()
}

fn remember<T: Clone + Send + Sync + 'static>(k: Key, v: &T, bytes: usize) {
    // (A result cut short by the clock is not one to keep.)
    if ploceus_kernel::budget::spent() {
        return;
    }
    let Ok(mut m) = MEMO.lock() else { return };
    let bytes = bytes + 128;
    if let Some((_, was)) = m.new.insert(k, (Arc::new(v.clone()), bytes)) {
        m.bytes -= was;
    }
    m.bytes += bytes;
    if m.bytes > HALF {
        m.old = std::mem::take(&mut m.new);
        m.bytes = 0;
    }
}

/// `make()`, or what it gave before under the same key. The key names the question and holds
/// everything the answer is worked out from (whole bodies by [`crate::reads::body_key`]), so
/// the answer is the same either way.
pub(crate) fn memo<T: Clone + Send + Sync + 'static>(key: impl FnOnce() -> Key, make: impl FnOnce() -> T) -> T {
    memo_if(key, |_| true, make)
}

/// [`memo`], for answers `keep` accepts (not one that depends on how far a clock let it get).
pub(crate) fn memo_if<T: Clone + Send + Sync + 'static>(key: impl FnOnce() -> Key, keep: impl FnOnce(&T) -> bool, make: impl FnOnce() -> T) -> T {
    if !on() {
        return make();
    }
    let k = key();
    DOING.once(k, || recall::<T>(&k), || {
        let v = make();
        if keep(&v) {
            remember(k, &v, std::mem::size_of::<T>() + 256);
        }
        v
    })
}

/// Answers being worked out.
static DOING: ploceus_kernel::par::Doing = ploceus_kernel::par::Doing::new();

/// `items.iter().map(make)`, each as [`memo`]: those not known yet are worked out on all cores.
pub(crate) fn memo_all<I: Sync, T: Clone + Send + Sync + 'static>(items: &[I], key: impl Fn(&I) -> Key, make: impl Fn(&I) -> T + Sync) -> Vec<T> {
    if !on() {
        let was = is_uncached();
        return ploceus_kernel::par::map(items, |i| {
            let own = is_uncached();
            set_uncached(was);
            let v = make(i);
            set_uncached(own);
            v
        });
    }
    let keys: Vec<Key> = items.iter().map(key).collect();
    let mut got: Vec<Option<T>> = keys.iter().map(recall).collect();
    let todo: Vec<usize> = (0..items.len()).filter(|&i| got[i].is_none()).collect();
    let made = ploceus_kernel::par::map(&todo, |&i| {
        DOING.once(keys[i], || recall::<T>(&keys[i]), || {
            let v = make(&items[i]);
            remember(keys[i], &v, std::mem::size_of::<T>() + 256);
            v
        })
    });
    for (&i, v) in todo.iter().zip(made) {
        got[i] = Some(v);
    }
    got.into_iter().map(|v| v.expect("every item made")).collect()
}
