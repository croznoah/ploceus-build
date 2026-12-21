//! The rebuild cache: parts built earlier in this process, kept by a key of everything their
//! result can depend on, so an edit rebuilds only the part it touches and the parts after it.
//!
//! A part sees the lines above it (parameters, `let`s, earlier parts it refers to), the
//! design's components and `use`d files wherever they are written, and files in the design's
//! folder (`import("….step")`, fonts). The key is a hash of the file's text up to the end of
//! the part, the text of every component, sketch and `use` line, and the name, size and time of
//! every other file in the folder. Text up to the end of the part also keeps the cached
//! problems' line numbers right. The cache lives as long as the process: the app and
//! `ploceus mcp` keep it between builds; a single `ploceus build` starts empty.

use crate::{Model, PartModel};
use ploceus_lang::ast::{File, Item};
use ploceus_lang::diag::Diag;
use std::collections::HashMap;
use std::hash::{BuildHasher, Hasher, RandomState};
use std::sync::{LazyLock, Mutex};

pub(crate) type Key = (u64, u64);

/// A part's key, and one per feature line: the part as built up to that line.
#[derive(Clone)]
pub(crate) struct PartKeys {
    pub whole: Key,
    pub features: Vec<Key>,
}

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

/// The keys of every part item, in file order.
pub(crate) fn part_keys(src: &str, file: &File, dir: Option<&std::path::Path>) -> Vec<Option<PartKeys>> {
    part_keys_at(src, 0, file, dir, &[])
}

/// The keys of the parts of a file whose spans start at `base` (a file the design includes),
/// with `extra`: what else they depend on (the values the `include` line gives, their names).
pub(crate) fn part_keys_at(src: &str, base: u32, file: &File, dir: Option<&std::path::Path>, extra: &[u8]) -> Vec<Option<PartKeys>> {
    let n = file.items.iter().filter(|i| matches!(i, Item::Part(_))).count();
    let Some(mut common) = common(src, base, file, dir) else { return vec![None; n] };
    if !extra.is_empty() {
        common.write(b"extra");
        common.write(extra);
    }
    let upto = |tag: &[u8], end: u32| {
        let mut h = Both(common.0.clone(), common.1.clone());
        h.write(tag);
        h.write(src.get(..end.saturating_sub(base) as usize).unwrap_or(src).as_bytes());
        (h.0.finish(), h.1.finish())
    };
    file.items
        .iter()
        .filter_map(|i| match i {
            Item::Part(p) => Some(p),
            _ => None,
        })
        .map(|p| Some(PartKeys { whole: upto(b"part", p.span.end), features: p.features.iter().map(|f| upto(b"feature", f.span.end)).collect() }))
        .collect()
}

/// The key of the whole design: all its text and everything it reads (the files it uses and
/// includes, and the folders of the files it includes).
pub(crate) fn design_key(src: &str, file: &File, dir: Option<&std::path::Path>, sources: &crate::files::Sources, dirs: &[std::path::PathBuf]) -> Option<Key> {
    let mut h = common(src, 0, file, dir)?;
    h.write(b"whole design");
    h.write(src.as_bytes());
    for f in &sources.files {
        h.write(f.path.as_bytes());
        h.write(f.text.as_bytes());
    }
    for d in dirs {
        if !listing(&mut h, Some(d)) {
            return None;
        }
    }
    Some((h.0.finish(), h.1.finish()))
}

/// A key and the keys of what it depends on besides (parts of other files that it names).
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

/// What every part may read besides the lines above it: components, sketches, `use`d files
/// and the other files in the design's folder. `None`: not cached.
fn common(src: &str, base: u32, file: &File, dir: Option<&std::path::Path>) -> Option<Both> {
    if std::env::var_os("PLOCEUS_NO_CACHE").is_some() {
        return None;
    }
    let text = |i: &Item| {
        let sp = i.span();
        src.get(sp.start.saturating_sub(base) as usize..sp.end.saturating_sub(base) as usize).unwrap_or("")
    };
    let mut common = Both::new();
    for it in &file.items {
        match it {
            // Parts are known by name before any is built (a part may name a later one).
            Item::Part(p) => common.write(p.name.name.as_bytes()),
            Item::Component(_) | Item::Sketch { .. } => common.write(text(it).as_bytes()),
            // The printer: lettering is checked against its nozzle and layer as it is built.
            Item::Settings { kind, .. } if kind.name == "printer" => common.write(text(it).as_bytes()),
            Item::Use { path, .. } => {
                common.write(text(it).as_bytes());
                let p = dir.map(|d| d.join(path)).unwrap_or_else(|| path.into());
                used_shape(&p, &mut common, 0);
            }
            _ => {}
        }
    }
    if !listing(&mut common, dir) {
        return None;
    }
    Some(common)
}

/// What a part may read from a `use`d file besides values: its components and the files it
/// uses in turn. Its params and lets are not hashed here: a part is keyed by the values of
/// the names it reads (`values_key`), so a change to one shared size rebuilds only the parts
/// that read it.
fn used_shape(path: &std::path::Path, h: &mut Both, depth: u32) {
    let Ok(src) = std::fs::read_to_string(path) else {
        h.write(b"missing");
        return;
    };
    if depth > 16 {
        h.write(src.as_bytes());
        return;
    }
    let (file, diags) = ploceus_lang::parser::parse(&src);
    if !diags.is_empty() {
        h.write(src.as_bytes());
        return;
    }
    let dir = path.parent();
    for it in &file.items {
        let sp = it.span();
        let t = src.get(sp.start as usize..sp.end as usize).unwrap_or("");
        match it {
            Item::Param(_) | Item::Let { .. } => {}
            Item::Use { path: q, .. } => {
                h.write(t.as_bytes());
                let q = dir.map(|d| d.join(q)).unwrap_or_else(|| q.into());
                used_shape(&q, h, depth + 1);
            }
            _ => h.write(t.as_bytes()),
        }
    }
}

/// The values of the names a part reads (those defined in the scope it is built in), as one
/// key to mix into its keys.
pub(crate) fn values_key(names: &[String], vars: &HashMap<String, crate::value::Value>) -> Key {
    let mut h = Both::new();
    for n in names {
        if let Some(v) = vars.get(n) {
            h.write(n.as_bytes());
            h.write(format!("{v:?}").as_bytes());
        }
    }
    (h.0.finish(), h.1.finish())
}

/// The name, size and time of every file in the folder but the design files (those are
/// covered by their text). False: too many to list.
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

thread_local! {
    /// The spans of the file whose parts are being built: (base, length). Problems are kept
    /// with spans from its start, so a part of an included file is taken from the cache
    /// wherever the other files put that file's spans.
    static REGION: std::cell::Cell<(u32, u32)> = const { std::cell::Cell::new((0, u32::MAX)) };
}

/// Build the parts of the file at `base` (of `len` bytes) from now on; returns the previous.
pub(crate) fn set_region(r: (u32, u32)) -> (u32, u32) {
    REGION.with(|c| c.replace(r))
}

/// Problems as kept: spans in the file being built counted from its start (and marked so).
fn keep(diags: &[Diag]) -> Vec<(Diag, bool)> {
    let (base, len) = REGION.with(|c| c.get());
    diags
        .iter()
        .map(|d| {
            let inside = d.span.start >= base && d.span.start <= base.saturating_add(len);
            let mut d = d.clone();
            if inside && base > 0 {
                d.span.start -= base;
                d.span.end = d.span.end.saturating_sub(base);
            }
            (d, inside)
        })
        .collect()
}

fn restore(kept: &[(Diag, bool)]) -> Vec<Diag> {
    let base = REGION.with(|c| c.get()).0;
    kept.iter()
        .map(|(d, inside)| {
            let mut d = d.clone();
            if *inside && base > 0 {
                d.span.start += base;
                d.span.end += base;
            }
            d
        })
        .collect()
}

static CACHE: LazyLock<Mutex<HashMap<Key, (PartModel, Vec<(Diag, bool)>)>>> = LazyLock::new(|| Mutex::new(HashMap::new()));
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
    if crate::validate::timed_out() {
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

/// Parts kept; past this the cache starts again (a design has a few dozen parts at most).
const MAX_PARTS: usize = 256;

static FEATURES: LazyLock<Mutex<HashMap<Key, (PartModel, Vec<(Diag, bool)>)>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

/// Parts kept as they were after a feature line; past this the table starts again (each holds
/// a body, so fewer than whole parts).
const MAX_FEATURES: usize = 96;

/// The part as built up to a feature line, and the problems found in it so far.
pub(crate) fn get_feature(k: Key) -> Option<(PartModel, Vec<Diag>)> {
    FEATURES.lock().ok()?.get(&k).map(|(pm, d)| (pm.clone(), restore(d)))
}

pub(crate) fn put_feature(k: Key, pm: &PartModel, diags: &[Diag]) {
    // A line refused for running out of time is not remembered: the next build tries again.
    if crate::validate::timed_out() {
        return;
    }
    if let Ok(mut c) = FEATURES.lock() {
        if c.len() >= MAX_FEATURES {
            c.clear();
        }
        c.insert(k, (pm.clone(), keep(diags)));
    }
}

pub(crate) fn get(k: Key) -> Option<(PartModel, Vec<Diag>)> {
    CACHE.lock().ok()?.get(&k).map(|(pm, d)| (pm.clone(), restore(d)))
}

pub(crate) fn put(k: Key, pm: &PartModel, diags: &[Diag]) {
    // A line refused for running out of time is not remembered: the next build tries again.
    if crate::validate::timed_out() {
        return;
    }
    if let Ok(mut c) = CACHE.lock() {
        if c.len() >= MAX_PARTS {
            c.clear();
        }
        c.insert(k, (pm.clone(), keep(diags)));
    }
}
