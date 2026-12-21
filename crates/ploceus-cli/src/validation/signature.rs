//! Failure records and their signatures: one shape for every refusal and failure the fuzz
//! runner, the corpus, the parameter sweep and captured agent attempts find, so they can be
//! kept (deduplicated) and grouped into families (`ploceus cluster`).
//!
//! A record is one tab-separated line: source, id, status, op, stage, surfaces, class, count,
//! message, repro. Its signature is (op, stage, surfaces, class): the operation that refused
//! or failed (`Union`, `fillet`), the stage it failed at (`contact`, `face rebuild`, or an
//! error code with its stage for a design), the kinds of surface involved (`cyl+plane|spline`)
//! and the geometry class (a fuzz family, or for a design the error code).
//!
//! Standard library only: the kernel's `fuzz_nightly` example includes this file by path.

#![allow(dead_code)]

use std::collections::BTreeMap;
use std::path::Path;

/// The first line of a record file.
pub const HEADER: &str = "# ploceus failure records v1: source\tid\tstatus\top\tstage\tsurfaces\tclass\tcount\tmessage\trepro";

#[derive(Clone, Debug, PartialEq)]
pub struct Record {
    /// Where it was found: `fuzz`, `corpus`, `sweep`, `attempt`.
    pub source: String,
    /// The case: `loft 0x1234 17`, a design name with the params a sweep set.
    pub id: String,
    /// `refused`, `failed`, `crashed`, `hung`, `invalid`, `unexplained`, `timeout`, ...
    pub status: String,
    pub op: String,
    pub stage: String,
    pub surfaces: String,
    pub class: String,
    /// How many cases this record stands for (records merged by signature add up).
    pub count: usize,
    /// The message, on one line.
    pub message: String,
    /// How to reproduce it (a command or a file).
    pub repro: String,
}

fn field(s: &str) -> String {
    let t: String = s.chars().map(|c| if c == '\t' || c == '\n' || c == '\r' { ' ' } else { c }).collect();
    let t = t.trim();
    if t.is_empty() { "-".into() } else if t.chars().count() > 600 { t.chars().take(597).collect::<String>() + "..." } else { t.to_string() }
}

impl Record {
    /// (op, stage, surfaces, class).
    pub fn signature(&self) -> String {
        format!("{} | {} | {} | {}", self.op, self.stage, self.surfaces, self.class)
    }

    /// A refusal (precise, with a reason) as opposed to a failure.
    pub fn is_refusal(&self) -> bool {
        self.status == "refused"
    }

    /// The key records are deduplicated by: refusals by signature alone (a long run keeps one
    /// of each kind, with a count); every failure is kept by its case too.
    pub fn dedup_key(&self) -> String {
        if self.is_refusal() { format!("refused | {}", self.signature()) } else { format!("{} | {} | {}", self.status, self.signature(), self.id) }
    }

    pub fn line(&self) -> String {
        [&self.source, &self.id, &self.status, &self.op, &self.stage, &self.surfaces, &self.class, &self.count.to_string(), &self.message, &self.repro].iter().map(|f| field(f)).collect::<Vec<_>>().join("\t")
    }

    pub fn parse(line: &str) -> Option<Record> {
        if line.starts_with('#') || line.trim().is_empty() {
            return None;
        }
        let f: Vec<&str> = line.splitn(10, '\t').collect();
        if f.len() < 10 {
            return None;
        }
        Some(Record {
            source: f[0].into(),
            id: f[1].into(),
            status: f[2].into(),
            op: f[3].into(),
            stage: f[4].into(),
            surfaces: f[5].into(),
            class: f[6].into(),
            count: f[7].parse().ok()?,
            message: f[8].into(),
            repro: f[9].into(),
        })
    }
}

/// The records of a file's text (other lines skipped).
pub fn parse_all(text: &str) -> Vec<Record> {
    text.lines().filter_map(Record::parse).collect()
}

/// Records merged by their dedup key, in first-seen order: the first is kept as the
/// representative and the counts add up.
pub fn dedup(records: impl IntoIterator<Item = Record>) -> Vec<Record> {
    let mut order: Vec<String> = Vec::new();
    let mut by: BTreeMap<String, Record> = BTreeMap::new();
    for r in records {
        let k = r.dedup_key();
        match by.get_mut(&k) {
            Some(have) => have.count += r.count,
            None => {
                order.push(k.clone());
                by.insert(k, r);
            }
        }
    }
    order.into_iter().map(|k| by.remove(&k).unwrap()).collect()
}

/// Adds `new` to the records already in `path` (deduplicated), and writes the file back.
/// Returns how many records the file holds and how many of them are new.
pub fn merge_into(path: &Path, new: Vec<Record>) -> std::io::Result<(usize, usize)> {
    let old = parse_all(&std::fs::read_to_string(path).unwrap_or_default());
    let keys: std::collections::HashSet<String> = old.iter().map(Record::dedup_key).collect();
    let new = dedup(new);
    let fresh = new.iter().filter(|r| !keys.contains(&r.dedup_key())).count();
    let all = dedup(old.into_iter().chain(new));
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir)?;
    }
    let mut text = format!("{HEADER}\n");
    for r in &all {
        text.push_str(&r.line());
        text.push('\n');
    }
    std::fs::write(path, text)?;
    Ok((all.len(), fresh))
}

/// A message without its numbers, coordinates and face names, so the same failure at another
/// place or size reads the same: "could not rebuild face <face>: edges cross without a shared
/// vertex near".
pub fn kind(message: &str) -> String {
    let m = message.split(" (fix:").next().unwrap_or("").split("; fix:").next().unwrap_or("");
    let mut out = String::new();
    let mut depth = 0i32;
    for c in m.chars() {
        match c {
            '(' | '{' | '[' => depth += 1,
            ')' | '}' | ']' => depth = (depth - 1).max(0),
            _ if depth > 0 => {}
            _ => out.push(c),
        }
    }
    let words: Vec<String> = out
        .split_whitespace()
        .map(|w| {
            let core = w.trim_matches(|c: char| !c.is_alphanumeric() && c != '`' && c != '_');
            let punct: String = w.chars().rev().take_while(|c| matches!(c, ':' | ',' | ';')).collect();
            if core.chars().any(|c| c.is_ascii_digit()) {
                format!("#{punct}")
            } else if core.contains('.') && core.split('.').all(|p| !p.is_empty()) {
                format!("<face>{punct}")
            } else {
                w.to_string()
            }
        })
        .collect();
    let mut s = words.join(" ");
    while s.contains("# #") {
        s = s.replace("# #", "#");
    }
    let s = s.trim_end_matches([' ', ':', ',', ';', '#']).to_string();
    s.chars().take(140).collect()
}

/// The stage a kernel message says it failed at, in a word or two.
/// Only what went wrong is read, not the fix after it (a fix that says "change" or "round" is
/// no hang or blend), and single words match whole words ("around" is not "round").
pub fn stage(message: &str) -> &'static str {
    let what = message.split("; fix:").next().unwrap_or("").split(" (fix:").next().unwrap_or("");
    let m = what.to_ascii_lowercase();
    let words: Vec<&str> = m.split(|c: char| !c.is_ascii_alphanumeric()).filter(|w| !w.is_empty()).collect();
    let has = |k: &str| if k.contains(' ') || k.contains('!') { m.contains(k) } else { words.iter().any(|w| *w == k || (w.starts_with(k) && matches!(&w[k.len()..], "s" | "ed" | "ing" | "es"))) };
    if has("panicked") {
        "panic"
    } else if has("still running") || has("hung") || has("budget") {
        "time"
    } else if has("vs analytic") || (has("union") && has(" != ")) || (has("subtract") && has(" != ")) {
        "volume identity"
    } else if has("zero thickness") {
        "thickness"
    } else if has("touch") || has("tangent") {
        "contact"
    } else if has("rebuild face") || has("edges cross") {
        "face rebuild"
    } else if has("does not lie on") || has("pcurve") || has("stray") {
        "pcurve"
    } else if has("coedges") || has("invalid") || has("closed solid") {
        "validation"
    } else if has("mesh") || has("watertight") || has("pass through each other") {
        "mesh"
    } else if has("cannot intersect") || has("intersection") || has("marched") {
        "intersection"
    } else if has("empty") {
        "empty"
    } else if has("fillet") || has("round") || has("chamfer") || has("blend") || has("step where") {
        "blend"
    } else if has("offset") || has("shell") || has("wall") {
        "offset"
    } else {
        "other"
    }
}

/// The operation a design's error points at: the word after `=` on the feature's line
/// (`r = fillet body.top.edges 2` gives `fillet`), from `path` (`part.feature`) and the
/// design's source. `-` when it cannot be found.
pub fn feature_op(source: &str, path: &str) -> String {
    let feature = path.rsplit('.').next().unwrap_or(path).trim();
    if feature.is_empty() {
        return "-".into();
    }
    for l in source.lines() {
        let t = l.trim_start();
        if let Some(rest) = t.strip_prefix(feature)
            && let Some(rhs) = rest.trim_start().strip_prefix('=')
        {
            let w: String = rhs.trim_start().chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect();
            if !w.is_empty() {
                return w;
            }
        }
    }
    "-".into()
}

/// A record for a design's build (`detail` as `ploceus classify` gives it: `E0520 part.feature:
/// message; fix: ...`), its operation found in `source` when given.
pub fn design_record(source_kind: &str, id: &str, status: &str, codes: &[String], detail: &str, design_source: Option<&str>, repro: &str) -> Record {
    let (code, rest) = match detail.split_once(' ') {
        Some((c, r)) if c.len() == 5 && c.starts_with(['E', 'W']) && c[1..].bytes().all(|b| b.is_ascii_digit()) => (c.to_string(), r),
        _ => (codes.first().cloned().unwrap_or_else(|| "-".into()), detail),
    };
    let (path, message) = match rest.split_once(": ") {
        Some((p, m)) if !p.contains(' ') => (p, m),
        _ => ("", rest),
    };
    let op = design_source.map_or_else(|| "-".to_string(), |s| feature_op(s, path));
    Record {
        source: source_kind.into(),
        id: id.into(),
        status: status.into(),
        op,
        stage: format!("{code} {}", stage(message)),
        surfaces: "-".into(),
        class: code,
        count: 1,
        message: detail.into(),
        repro: repro.into(),
    }
}

/// Families: records grouped by signature, largest first, each with its count, how many
/// distinct cases and sources, and one representative.
pub struct Family<'a> {
    pub signature: String,
    pub count: usize,
    pub refusals: usize,
    pub failures: usize,
    pub sources: Vec<String>,
    pub kinds: Vec<String>,
    pub representative: &'a Record,
}

pub fn families(records: &[Record]) -> Vec<Family<'_>> {
    let mut by: BTreeMap<String, Vec<&Record>> = BTreeMap::new();
    for r in records {
        by.entry(r.signature()).or_default().push(r);
    }
    let mut out: Vec<Family> = by
        .into_iter()
        .map(|(signature, rs)| {
            let count = rs.iter().map(|r| r.count).sum();
            let refusals = rs.iter().filter(|r| r.is_refusal()).map(|r| r.count).sum();
            let mut sources: Vec<String> = rs.iter().map(|r| r.source.clone()).collect();
            sources.sort();
            sources.dedup();
            let mut kinds: Vec<String> = rs.iter().map(|r| kind(&r.message)).collect();
            kinds.sort();
            kinds.dedup();
            // A failure stands for the family before a refusal: it is the worse news.
            let representative = rs.iter().find(|r| !r.is_refusal()).copied().unwrap_or(rs[0]);
            Family { signature, count, refusals, failures: count - refusals, sources, kinds, representative }
        })
        .collect();
    out.sort_by(|a, b| b.failures.cmp(&a.failures).then(b.count.cmp(&a.count)).then(a.signature.cmp(&b.signature)));
    out
}
