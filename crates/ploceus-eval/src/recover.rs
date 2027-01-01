//! Recovery when an edit breaks features after it.
//!
//! The build already keeps going past a failed feature: what uses it is skipped, everything else
//! is built. This module says what a failure took with it, in one place (the chain of skipped
//! features, parts and checks under the error that caused them), and, given the last version of
//! the design that built cleanly, finds the smallest change back that builds: which of the edits
//! since then broke it, and for a number, the value nearest the new one that still builds.

use crate::{Model, Status};
use ploceus_lang::ast::{ExprKind, File, Item};
use ploceus_lang::diag::{Diag, Severity};
use ploceus_lang::units::trim;
use std::path::Path;
use std::time::{Duration, Instant};

/// What one failed feature took with it.
#[derive(Clone, Debug, PartialEq)]
pub struct Chain {
    /// The feature that failed, `part.feature`.
    pub failed: String,
    /// Each feature skipped because of it, `part.feature`, with the one it uses directly.
    pub skipped: Vec<(String, String)>,
    /// `check` lines that could not be measured because of it.
    pub checks: Vec<String>,
}

/// `part.feature` of a dependency named from inside `part` (`nuts`, or `box.nuts.top`).
fn qualify(part: &str, dep: &str, parts: &[&str]) -> String {
    let mut segs = dep.split('.');
    let first = segs.next().unwrap_or(dep);
    let first = first.split('[').next().unwrap_or(first);
    if parts.contains(&first)
        && let Some(f) = segs.next()
    {
        return format!("{first}.{}", f.split('[').next().unwrap_or(f));
    }
    format!("{part}.{first}")
}

/// Every failed feature with what it took with it (features, parts' features, checks), in the
/// order the features are written.
pub fn chains(m: &Model) -> Vec<Chain> {
    let names: Vec<&str> = m.parts.iter().map(|p| p.name.as_str()).collect();
    // Each skipped feature and the feature it uses.
    let mut parent: Vec<(String, String)> = Vec::new();
    let mut roots: Vec<String> = Vec::new();
    for p in &m.parts {
        for f in &p.features {
            let me = format!("{}.{}", p.name, f.name);
            match &f.status {
                Status::Failed => roots.push(me),
                Status::Skipped(dep) => parent.push((me, qualify(&p.name, dep, &names))),
                _ => {}
            }
        }
    }
    let root_of = |start: &str| -> Option<String> {
        let mut cur = start.to_string();
        for _ in 0..=parent.len() {
            if roots.contains(&cur) {
                return Some(cur);
            }
            cur = parent.iter().find(|(c, _)| *c == cur)?.1.clone();
        }
        None
    };
    let mut out: Vec<Chain> = roots.iter().map(|r| Chain { failed: r.clone(), skipped: Vec::new(), checks: Vec::new() }).collect();
    for (me, dep) in &parent {
        if let Some(r) = root_of(dep)
            && let Some(c) = out.iter_mut().find(|c| c.failed == r)
        {
            c.skipped.push((me.clone(), dep.clone()));
        }
    }
    for c in m.checks.iter().filter(|c| c.pass.is_none()) {
        // `depends on `box.nuts`, which failed`, or `` `lid` did not build `` (its first failure).
        let whole = c.detail.strip_prefix('`').and_then(|r| r.split_once("` did not build")).map(|x| x.0);
        let first_of = |part: &str| roots.iter().chain(parent.iter().map(|x| &x.0)).find(|r| r.split('.').next() == Some(part)).and_then(|r| root_of(r));
        if let Some(r) = whole.and_then(first_of)
            && let Some(ch) = out.iter_mut().find(|ch| ch.failed == r)
        {
            ch.checks.push(c.text.clone());
            continue;
        }
        let Some(dep) = c.detail.strip_prefix("depends on `").and_then(|r| r.split('`').next()) else { continue };
        // Checks name features through their part (`box.nuts`).
        if !dep.contains('.') {
            continue;
        }
        let dep = qualify("", dep, &names);
        if let Some(r) = root_of(&dep)
            && let Some(ch) = out.iter_mut().find(|ch| ch.failed == r)
        {
            ch.checks.push(c.text.clone());
        }
    }
    out
}

/// The line under an error saying what it took with it, or nothing.
pub(crate) fn downstream_line(m: &Model, d: &Diag) -> String {
    if d.severity != Severity::Error {
        return String::new();
    }
    let Some(path) = &d.path else { return String::new() };
    let Some(c) = chains(m).into_iter().find(|c| c.failed == *path) else { return String::new() };
    if c.skipped.is_empty() && c.checks.is_empty() {
        return String::new();
    }
    let mut what: Vec<String> = Vec::new();
    if !c.skipped.is_empty() {
        let shown: Vec<String> = c
            .skipped
            .iter()
            .take(8)
            .map(|(f, dep)| if *dep == c.failed { format!("`{f}`") } else { format!("`{f}` (uses `{dep}`)") })
            .collect();
        let more = if c.skipped.len() > 8 { format!(" and {} more", c.skipped.len() - 8) } else { String::new() };
        what.push(format!("skipped {}{more}", shown.join(", ")));
    }
    if !c.checks.is_empty() {
        what.push(format!("{} check{} not run ({})", c.checks.len(), if c.checks.len() == 1 { "" } else { "s" }, c.checks.iter().map(|t| format!("`{t}`")).collect::<Vec<_>>().join(", ")));
    }
    format!("   = downstream: {}; everything else was built, so fixing this line is the whole fix for them\n", what.join("; "))
}

/// The line under a problem that may only be there because a feature before it failed: a screw
/// "7 mm too long" where the hole it goes into was not cut.
pub(crate) fn upstream_line(m: &Model, d: &Diag) -> String {
    // What is wrong with the words themselves (a size nobody makes, no depth given) is wrong
    // whatever was built before it.
    if d.severity == Severity::Error && (d.code.starts_with("E03") && d.code != "E0311" || d.code.starts_with("E01") || d.code == "E0507") {
        return String::new();
    }
    // A face name its feature never has (E0641): the feature itself was built. A line that says no
    // place (W0513) says none whatever failed. A screw put in from the wrong end (W0584) is.
    if matches!(d.code, "E0641" | "W0513" | "W0584") {
        return String::new();
    }
    let own = d.path.as_deref().unwrap_or("");
    let failed = chains(m).into_iter().map(|c| c.failed).find(|f| {
        let Some((part, _)) = f.split_once('.') else { return false };
        let names = own == part || own.strip_prefix(part).is_some_and(|r| r.starts_with('.')) || d.message.contains(&format!("`{part}`")) || d.message.contains(&format!("`{part}."));
        // (What is said of a feature is its own fault unless it stands after the failure; what is
        // said of the whole part, a thin wall, may come from any of its features.)
        let whole = d.severity == Severity::Warning && !own.contains('.');
        // (A round or a chamfer that is missing puts no two parts into each other.)
        let blend = m.diags.iter().any(|x| x.severity == Severity::Error && x.path.as_deref() == Some(f) && matches!(x.code, "E0520" | "E0904" | "E0597" | "E0598" | "E0700") && (x.message.contains("fillet") || x.message.contains("chamfer")));
        if blend && matches!(d.code, "W0520" | "W0530" | "W0570" | "W0577" | "W0513" | "W0518" | "W0511") {
            return false;
        }
        let after = m.diags.iter().any(|x| x.severity == Severity::Error && x.path.as_deref() == Some(f) && (whole || x.span.start < d.span.start));
        *f != own && names && after
    });
    failed.map_or(String::new(), |f| format!("   = may only come from `{f}` failing: fix that first, then look at this again\n"))
}

/// One difference between the last version that built and this one.
#[derive(Clone, Debug)]
enum Change {
    /// A number given to a `param` or `let`: its name, the old and new values, and where the
    /// number is written in the new text.
    /// `range`: the `param`'s declared range, if any.
    Number { name: String, old: f64, new: f64, at: (usize, usize), range: Option<(f64, f64)> },
    /// A feature line whose text changed: `part.feature`, its old text, where it is now, and its line.
    Line { name: String, old: String, at: (usize, usize), line: usize },
}

fn numeric(e: &ploceus_lang::ast::Expr) -> Option<f64> {
    match &e.kind {
        ExprKind::Num { value, .. } => Some(*value),
        ExprKind::Neg(x) => numeric(x).map(|v| -v),
        _ => None,
    }
}

/// The number at the start of `text[at]` (where a value is written), its sign included, as a
/// byte range: splicing another number there replaces the whole value (`-5` → `3`, not `-3`).
fn number_span(src: &str, at: (usize, usize)) -> (usize, usize) {
    let t = &src[at.0..at.1];
    let lead = t.len() - t.trim_start().len();
    let body = t[lead..].trim_start_matches(['-', ' ']);
    let sign = t.len() - lead - body.len();
    let len = body.find(|c: char| !(c.is_ascii_digit() || c == '.')).unwrap_or(body.len());
    (at.0 + lead, at.0 + lead + sign + len)
}

fn changes(good: &str, gf: &File, now: &str, nf: &File) -> Vec<Change> {
    let values = |f: &File| -> Vec<(String, ploceus_lang::ast::Expr, Option<(f64, f64)>)> {
        f.items
            .iter()
            .filter_map(|i| match i {
                Item::Param(p) => Some((p.name.name.clone(), p.value.clone(), p.range.as_ref().and_then(|(a, b)| Some((numeric(a)?, numeric(b)?))))),
                Item::Let { name, value, .. } => Some((name.name.clone(), value.clone(), None)),
                _ => None,
            })
            .collect()
    };
    let lines = |f: &File, src: &str| -> Vec<(String, String, (usize, usize))> {
        f.items
            .iter()
            .filter_map(|i| if let Item::Part(p) = i { Some(p) } else { None })
            .flat_map(|p| p.features.iter().map(move |ft| (format!("{}.{}", p.name.name, ft.name.name), (ft.span.start as usize, ft.span.end as usize))))
            .map(|(n, (a, b))| (n, src.get(a..b).unwrap_or("").to_string(), (a, b)))
            .collect()
    };
    let mut out = Vec::new();
    let old_values = values(gf);
    for (name, e, range) in values(nf) {
        let Some((_, oe, _)) = old_values.iter().find(|(n, ..)| *n == name) else { continue };
        match (numeric(oe), numeric(&e)) {
            (Some(o), Some(v)) if o != v => {
                let at = number_span(now, (e.span.start as usize, e.span.end as usize));
                out.push(Change::Number { name, old: o, new: v, at, range });
            }
            _ => {}
        }
    }
    let old_lines = lines(gf, good);
    for (name, text, at) in lines(nf, now) {
        if let Some((_, old, _)) = old_lines.iter().find(|(n, ..)| *n == name)
            && *old != text
        {
            let line = now[..at.0].matches('\n').count() + 1;
            out.push(Change::Line { name, old: old.clone(), at, line });
        }
    }
    out
}

fn splice(src: &str, at: (usize, usize), with: &str) -> String {
    format!("{}{with}{}", &src[..at.0], &src[at.1..])
}

fn number(v: f64) -> String {
    trim((v * 1e6).round() / 1e6)
}

/// The errors of a version of the design (none: it builds).
fn errors(src: &str, dir: Option<&Path>) -> usize {
    crate::evaluate_in(src, dir).errors()
}

/// Given the last version of this design that built with no errors (`good`), find the smallest
/// change back from `src` that builds: which edit broke it and, for a number, the value nearest
/// the new one that still builds. Builds the candidates (cached parts make each fast) until
/// `budget` runs out, and says so if it stopped early. `None`: nothing to say (it builds, or
/// nothing in this file changed).
pub fn recover(model: &Model, src: &str, dir: Option<&Path>, good: &str, budget: Duration) -> Option<crate::Note> {
    recovery(model, src, dir, good, budget).map(|t| crate::Note::new("N0501", t))
}

fn recovery(model: &Model, src: &str, dir: Option<&Path>, good: &str, budget: Duration) -> Option<String> {
    if model.errors() == 0 || good == src {
        return None;
    }
    let t0 = Instant::now();
    let (gf, gd) = ploceus_lang::parser::parse(good);
    let (nf, nd) = ploceus_lang::parser::parse(src);
    if !gd.is_empty() || !nd.is_empty() {
        return None;
    }
    let all = changes(good, &gf, src, &nf);
    if all.is_empty() {
        return None;
    }
    let broken: Vec<String> = model.diags.iter().filter(|d| d.severity == Severity::Error).filter_map(|d| d.path.clone()).take(3).map(|p| format!("`{p}`")).collect();
    let broken = if broken.is_empty() { "the build".to_string() } else { broken.join(", ") };
    let mut tried = 0;
    // Stop before a trial build would run past the budget (judged by the slowest so far).
    let slowest = std::cell::Cell::new(Duration::ZERO);
    let errors = |s: &str| {
        let t = Instant::now();
        let n = errors(s, dir);
        slowest.set(slowest.get().max(t.elapsed()));
        n
    };
    let out_of_time = |tried: usize| tried > 0 && t0.elapsed() + slowest.get() > budget;
    for c in &all {
        if out_of_time(tried) {
            break;
        }
        match c {
            Change::Number { name, old, new, at, range } => {
                // Within the param's declared range (a value outside it never builds): the end
                // of the range nearest the new value, when that builds, is the answer, found in
                // one trial build.
                let target = match range {
                    Some((lo, hi)) if lo <= hi => new.clamp(*lo, *hi),
                    _ => *new,
                };
                if target != *new && target != *old && !out_of_time(tried) {
                    tried += 1;
                    if errors(&splice(src, *at, &number(target))) == 0 {
                        let (lo, hi) = range.unwrap();
                        return Some(format!(
                            "recovery: {broken} broke when `{name}` went from {} to {}, outside its range {}..{}; {name} = {} builds (the nearest to {} that does; it was {})",
                            number(*old),
                            number(*new),
                            number(lo),
                            number(hi),
                            number(target),
                            number(*new),
                            number(*old)
                        ));
                    }
                }
                if out_of_time(tried) {
                    break;
                }
                tried += 1;
                if errors(&splice(src, *at, &number(*old))) != 0 {
                    continue;
                }
                // Undoing this number alone builds: find the value nearest the new one that
                // still builds, on a 0.1 grid between them (bisection, while time allows).
                let step = 0.1_f64.copysign(target - old);
                let n = ((target - old) / step).round() as i64;
                let (mut lo, mut hi) = (0_i64, n);
                while hi - lo > 1 && !out_of_time(tried) {
                    let mid = (lo + hi) / 2;
                    tried += 1;
                    if errors(&splice(src, *at, &number(old + step * mid as f64))) == 0 {
                        lo = mid;
                    } else {
                        hi = mid;
                    }
                }
                let near = old + step * lo as f64;
                let exact = hi - lo <= 1;
                // Only the values actually built are claimed: `near` builds, one step on fails.
                let bound = if lo == 0 || !exact {
                    format!("set it back to {}", number(*old))
                } else {
                    format!("{name} = {} builds (the nearest to {} that does, to 0.1), or set it back to {}", number(near), number(*new), number(*old))
                };
                return Some(format!("recovery: {broken} broke when `{name}` went from {} to {}; {bound}. With that number as it was, everything builds", number(*old), number(*new)));
            }
            Change::Line { name, old, at, line } => {
                tried += 1;
                if errors(&splice(src, *at, old)) != 0 {
                    continue;
                }
                let new = &src[at.0..at.1];
                let short = |t: &str| {
                    let t = t.split_whitespace().collect::<Vec<_>>().join(" ");
                    if t.chars().count() > 90 { format!("{}…", t.chars().take(89).collect::<String>()) } else { t }
                };
                let fixes = if broken.contains(&format!("`{name}`")) {
                    "change that line again".to_string()
                } else {
                    format!("keep it and change {broken} to suit it, or change that line again")
                };
                return Some(format!(
                    "recovery: {broken} broke with your edit to `{name}` (line {line}): it built as `{}`, and fails as `{}`; with that one line as it was, everything builds. To keep the edit, {fixes}",
                    short(old),
                    short(new)
                ));
            }
        }
    }
    let stopped = if out_of_time(tried) && tried < all.len() { format!(" (stopped after {tried} trial builds: time budget)") } else { String::new() };
    Some(format!(
        "recovery: {} change{} since the last build that worked, and undoing any one alone does not make it build{stopped}; fix the error as its line says",
        all.len(),
        if all.len() == 1 { "" } else { "s" }
    ))
}
