//! `ploceus corpus`: build every corpus design in parallel and report what each came to
//! against what its manifest line expects (valid, within its time budget; or a known failure
//! kept on record with its codes).
//!
//!     ploceus corpus [--root dir] [--jobs n] [--only text|CODE|status] [--sample] [--no-mesh] [--cap s]
//!                  [--record] [--baseline] [--update] [--discover] [--quiet] [--codes [--build]]
//!                  [--fixes] [--results file]
//!
//! - `--codes`: which designs come to which codes, from the manifest (nothing built); with
//!   `--build`, as they build now (after the usual report).
//! - `--only E0520` (a code) or `--only invalid` (a status): the designs the manifest expects
//!   to come to it.
//!
//! - `--sample`: only the designs listed in `corpus/ci_sample.txt` (what the test runs).
//! - `--record`: append the counts to `corpus/history.tsv` (scope `full` or `sample`); a run
//!   that refuses or fails more than 2 points over the last line is not recorded without
//!   `--accept-rise`, and `--baseline` judges against the line before this run.
//! - `--baseline`: fail when refused% or failed% rose more than 2 points over the latest
//!   line recorded there for the same scope.
//! - `--update`: rewrite each line's expect, budget and params from this run (after a fix,
//!   or for new designs). `--discover`: first add designs found on disk that have no line.
//!   A refusal keeps the kind its line recorded (must-refuse or known-unsupported); a new one
//!   is known-unsupported when its code is a kernel limit, else must-refuse. Review new lines.
//! - `--fixes`: try each refused design's fix lines (`ploceus classify --verify-fixes`).
//! - Every build is written to `target/validation/corpus-<scope>.tsv` (`--results file`), which
//!   `ploceus dashboard` and `ploceus cluster` read.
//!
//! Every manifest line records one of four outcomes (see [`Expected`]). A design recorded
//! valid that does not build valid was supported before: it fails the run whatever the
//! refusal rate does.
//!
//! Exit status 1 when a design expected valid is not, is over its budget, or a known
//! failure got worse (another status or other codes).

use super::history::Tally;
use super::manifest::{self, Entry};
use super::outcome::{Outcome, Status};
use super::{flag, pool};
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Duration;

/// Heavy designs must still build in this long (ms): past it, a design is listed as heavy.
pub const HEAVY_MS: f64 = 3000.0;

/// The budget a design gets from a measured build time: twice it plus 100 ms (room for a
/// loaded machine), rounded up to 100 ms, at least 1 s.
pub fn budget_for(ms: f64) -> f64 {
    (((2.0 * ms + 100.0) / 100.0).ceil() * 100.0).max(1000.0)
}

/// What a run of one design says against its line.
#[derive(Clone, Debug, PartialEq)]
pub enum Verdict {
    /// As expected (valid within budget, or the same known failure).
    Ok,
    /// Expected valid and it is, but slower than its budget.
    OverBudget,
    /// Expected valid (previously supported), and it is not.
    Broke,
    /// Known-unsupported or a known defect that now builds valid: update the manifest.
    Fixed,
    /// Must refuse (what it asks for would break the solid model, or is wrong), and it built.
    BuiltWhatMustRefuse,
    /// A known failure that changed (another status or other codes).
    Changed,
}

/// What a manifest line records a design to come to: one of four, as
/// `valid` (must succeed), `refuse:E0514` (must refuse: what it asks for is wrong or would
/// break the solid model), `unsupported:E0904` (valid geometry not built yet) or
/// `defect:invalid` (a wrong result or an internal failure, with its status and codes).
/// The older `refused:E…` reads as unsupported and a bare failure status as a defect.
#[derive(Clone, Debug, PartialEq)]
pub enum Expected {
    Succeed,
    Refuse(String),
    Unsupported(String),
    /// The outcome word it comes to (`invalid`, `unexplained:E0520`).
    Defect(String),
    /// Not built yet (`--discover`).
    New,
}

impl Expected {
    pub fn parse(e: &str) -> Expected {
        let (kind, rest) = e.split_once(':').unwrap_or((e, ""));
        match kind {
            "valid" => Expected::Succeed,
            "new" => Expected::New,
            "refuse" => Expected::Refuse(rest.into()),
            "unsupported" | "refused" => Expected::Unsupported(rest.into()),
            "defect" => Expected::Defect(rest.into()),
            _ => Expected::Defect(e.into()),
        }
    }

    /// The outcome word ([`expect_of`]) a design recorded so comes to.
    pub fn outcome(&self) -> String {
        match self {
            Expected::Succeed => "valid".into(),
            Expected::New => "new".into(),
            Expected::Refuse(c) | Expected::Unsupported(c) if c.is_empty() => "refused".into(),
            Expected::Refuse(c) | Expected::Unsupported(c) => format!("refused:{c}"),
            Expected::Defect(d) => d.clone(),
        }
    }

    pub fn word(&self) -> &'static str {
        match self {
            Expected::Succeed => "must-succeed",
            Expected::Refuse(_) => "must-refuse",
            Expected::Unsupported(_) => "known-unsupported",
            Expected::Defect(_) => "known-defect",
            Expected::New => "new",
        }
    }

    /// The manifest's word for a design that came to `o`, keeping the kind recorded before
    /// (`was`) for a refusal with the same codes: a refusal with other codes (or a new one) is
    /// unsupported when its codes say the kernel could not build it
    /// ([`ploceus_eval::codes::kernel_limit`]), else must-refuse.
    pub fn recording(o: &Outcome, was: &Expected) -> String {
        let codes = o.codes.join("+");
        match o.status {
            Status::Valid => "valid".into(),
            Status::Refused => match was {
                Expected::Refuse(c) if *c == codes => format!("refuse:{codes}"),
                Expected::Unsupported(c) if *c == codes => format!("unsupported:{codes}"),
                _ if o.codes.iter().any(|c| ploceus_eval::codes::kernel_limit(c)) => format!("unsupported:{codes}"),
                _ => format!("refuse:{codes}"),
            },
            _ => format!("defect:{}", expect_of(o)),
        }
    }
}

/// What a build came to, as one word with its codes: `valid`, `refused:E0904+E0520`,
/// `invalid`, `unexplained:E0520`.
pub fn expect_of(o: &Outcome) -> String {
    match o.status {
        Status::Valid => "valid".into(),
        s if o.codes.is_empty() => s.word().into(),
        s => format!("{}:{}", s.word(), o.codes.join("+")),
    }
}

pub fn verdict(e: &Entry, o: &Outcome) -> Verdict {
    let x = Expected::parse(&e.expect);
    match x {
        Expected::Succeed | Expected::New if o.status != Status::Valid => Verdict::Broke,
        Expected::Succeed | Expected::New if o.ms > e.budget_ms => Verdict::OverBudget,
        Expected::Succeed | Expected::New => Verdict::Ok,
        Expected::Refuse(_) if o.status == Status::Valid => Verdict::BuiltWhatMustRefuse,
        _ if o.status == Status::Valid => Verdict::Fixed,
        _ if expect_of(o) == x.outcome() => Verdict::Ok,
        _ => Verdict::Changed,
    }
}

/// Designs under `examples/` and `agent-eval/refs/`, sorted.
fn shown(root: &Path) -> Vec<String> {
    let mut out = Vec::new();
    fn walk(dir: &Path, root: &Path, out: &mut Vec<String>) {
        let Ok(rd) = std::fs::read_dir(dir) else { return };
        for e in rd.flatten() {
            let p = e.path();
            let name = e.file_name().to_string_lossy().into_owned();
            if p.is_dir() {
                if name != "parts" && name != "lib" {
                    walk(&p, root, out);
                }
            } else if name.ends_with(".weave") && name != "params.weave" {
                // A multi-file design is built from its assembly file: one that includes or uses others.
                if let Ok(rel) = p.strip_prefix(root) {
                    out.push(rel.to_string_lossy().replace('\\', "/"));
                }
            }
        }
    }
    walk(&root.join("examples"), root, &mut out);
    let refs = root.join("agent-eval/refs");
    if let Ok(rd) = std::fs::read_dir(&refs) {
        for e in rd.flatten() {
            let p = e.path();
            if p.extension().is_some_and(|x| x == "weave")
                && let Ok(rel) = p.strip_prefix(root)
            {
                out.push(rel.to_string_lossy().replace('\\', "/"));
            }
        }
    }
    out.sort();
    out
}

/// Designs on disk: the examples and the edit-task starts, the second set of references, and every design under `corpus/`.
pub fn discover(root: &Path) -> Vec<String> {
    let mut out = shown(root);
    let refs2 = root.join("agent-eval/refs2");
    if let Ok(rd) = std::fs::read_dir(&refs2) {
        for e in rd.flatten() {
            let d = e.path().join("design.weave");
            if d.exists() {
                out.push(format!("agent-eval/refs2/{}/design.weave", e.file_name().to_string_lossy()));
            }
        }
    }
    fn walk(dir: &Path, root: &Path, out: &mut Vec<String>) {
        let Ok(rd) = std::fs::read_dir(dir) else { return };
        let mut items: Vec<_> = rd.flatten().map(|e| e.path()).collect();
        items.sort();
        // A multi-file design: its folder has params.weave or parts/; its other files are not designs.
        let multi = items.iter().any(|p| p.file_name().is_some_and(|n| n == "params.weave" || n == "parts" || n == "lib"));
        // There, `design.weave` is the design when it is present (the others are its pieces).
        let only_design = multi && items.iter().any(|p| p.file_name().is_some_and(|n| n == "design.weave"));
        for p in items {
            let name = p.file_name().unwrap().to_string_lossy().into_owned();
            if p.is_dir() {
                // A multi-file design's folders are its own pieces (or its author's scratch).
                if !multi && name != "tools" {
                    walk(&p, root, out);
                }
            } else if name.ends_with(".weave") && name != "params.weave" && (!only_design || name == "design.weave") {
                if let Ok(rel) = p.strip_prefix(root) {
                    out.push(rel.to_string_lossy().replace('\\', "/"));
                }
            }
        }
    }
    walk(&root.join("corpus"), root, &mut out);
    out.sort();
    out.dedup();
    out
}

/// A short name for a design path.
pub fn name_of(path: &str) -> String {
    let p = path.strip_suffix(".weave").unwrap_or(path);
    let p = p.strip_prefix("corpus/").or_else(|| p.strip_prefix("agent-eval/")).unwrap_or(p);
    // (An example keeps it: `pcb_enclosure/design.weave` is beside `pcb_enclosure.weave`.)
    if p.starts_with("examples/") { p.to_string() } else { p.strip_suffix("/design").unwrap_or(p).to_string() }
}

pub fn source_of(path: &str) -> String {
    if path.starts_with("examples/") {
        "example".into()
    } else if path.starts_with("agent-eval/refs") {
        "agent-eval reference".into()
    } else if path.starts_with("corpus/physical/") {
        "physical test coupon".into()
    } else if path.starts_with("corpus/new/") {
        "written for the corpus".into()
    } else {
        "corpus".into()
    }
}

/// `--only <text>`: designs whose path or name contains it; a code (`E0520`) or a status
/// (`invalid`, `timeout`) picks the designs the manifest expects to come to it.
fn only(e: &Entry, o: &str) -> bool {
    let code = o.len() == 5 && o.starts_with(['E', 'W']) && o[1..].bytes().all(|b| b.is_ascii_digit());
    let recorded = Expected::parse(&e.expect).outcome();
    if code {
        return recorded.split([':', '+']).any(|c| c == o);
    }
    if Status::parse(o).is_some_and(|s| s != Status::Valid) {
        return recorded.split(':').next() == Some(o);
    }
    e.path.contains(o) || e.name.contains(o)
}

/// Designs by the code (or, with none, the status) they come to, most common first.
/// `full`: every design (by its file), not the first 8 names.
pub fn codes_table(results: &[(&str, String)], what: &str, full: bool) -> String {
    let mut by: BTreeMap<String, Vec<&str>> = BTreeMap::new();
    for (name, expect) in results {
        let (status, codes) = expect.split_once(':').unwrap_or((expect.as_str(), ""));
        if status == "valid" {
            continue;
        }
        if codes.is_empty() {
            by.entry(status.to_string()).or_default().push(name);
        }
        for c in codes.split('+').filter(|c| !c.is_empty()) {
            by.entry(format!("{c} ({status})")).or_default().push(name);
        }
    }
    let mut rows: Vec<_> = by.into_iter().collect();
    rows.sort_by(|a, b| b.1.len().cmp(&a.1.len()).then(a.0.cmp(&b.0)));
    let failing = results.iter().filter(|(_, e)| e != "valid").count();
    let mut o = format!("codes {what}: {failing} not valid\n");
    for (k, names) in rows {
        let shown: Vec<&str> = names.iter().take(if full { usize::MAX } else { 8 }).copied().collect();
        let more = if names.len() > shown.len() { format!(" (+{} more: --only {} lists them)", names.len() - 8, k.split(' ').next().unwrap_or("")) } else { String::new() };
        let _ = writeln!(o, "  {k:22} x{:<4} {}{more}", names.len(), shown.join(", "));
    }
    o
}

/// The group a source is counted in: agent runs together, the rest by their own name.
fn group_of(source: &str) -> String {
    if source.starts_with("agent-eval/runs/") { "agent runs".into() } else { source.to_string() }
}

fn sample(root: &Path) -> Vec<String> {
    super::sample_names(root, false)
}

pub fn run(args: &[String]) -> ExitCode {
    let root = PathBuf::from(flag(args, "--root").unwrap_or("."));
    let mpath = root.join(manifest::FILE);
    let mut entries = manifest::parse(&std::fs::read_to_string(&mpath).unwrap_or_default());
    let has = |a: &str| args.iter().any(|x| x == a);
    if has("--discover") {
        for p in discover(&root) {
            if !entries.iter().any(|e| e.path == p) {
                entries.push(Entry { name: name_of(&p), path: p.clone(), source: source_of(&p), params: "-".into(), expect: "new".into(), budget_ms: 0.0, note: String::new() });
            }
        }
        entries.sort_by(|a, b| a.path.cmp(&b.path));
    }
    if entries.is_empty() {
        eprintln!("no corpus: {} is missing or empty (run with --discover to start one)", mpath.display());
        return ExitCode::from(2);
    }
    let scope = if has("--sample") { "sample" } else { "full" };
    let picked: Vec<usize> = (0..entries.len()).filter(|&i| (!has("--sample") || sample(&root).contains(&entries[i].name)) && flag(args, "--only").is_none_or(|o| only(&entries[i], o))).collect();
    // `--codes` alone: the codes as the manifest records them, nothing built.
    if has("--codes") && !has("--build") {
        // With `--only`, every design it picks, by its file (what `ploceus explain` and `ploceus reduce` take).
        let full = flag(args, "--only").is_some();
        let recorded: Vec<(&str, String)> = picked.iter().map(|&i| (if full { entries[i].path.as_str() } else { entries[i].name.as_str() }, Expected::parse(&entries[i].expect).outcome())).collect();
        print!("{}", codes_table(&recorded, &format!("as recorded in {} ({} designs; --build to build them now)", manifest::FILE, picked.len()), full));
        return ExitCode::SUCCESS;
    }
    let meshes = !has("--no-mesh");
    let cap_s: Option<f64> = flag(args, "--cap").and_then(|s| s.parse().ok());
    let exe = pool::exe();
    let jobs = pool::jobs(args);
    let quiet = has("--quiet");
    // `--fixes`: a refused build's fix lines are tried, for the dashboard's verified workarounds.
    let extra: Vec<&str> = if has("--fixes") { vec!["--build-only", "--verify-fixes"] } else { vec!["--build-only"] };
    eprintln!("ploceus corpus: {} designs, {jobs} at a time", picked.len());
    let mut results: Vec<(Outcome, f64)> = pool::map(
        &picked,
        jobs,
        |&i| {
            let e = &entries[i];
            let cap = cap_s.unwrap_or_else(|| if e.budget_ms > 0.0 { (e.budget_ms * 4.0 / 1e3).max(30.0) } else { 120.0 });
            pool::build_with(&exe, &root.join(&e.path), &[], meshes, Duration::from_secs_f64(cap), &extra)
        },
        |n, _, _| {
            if !quiet && n % 50 == 0 {
                eprintln!("  {n}/{} built", picked.len());
            }
        },
    );
    // A second look, alone on the machine, at each design that did not come out as its line
    // expects (or, updating, that did not build valid): a line that keeps to a wall-clock
    // budget (`fillet outside`, a feature's time limit) can run out of it only because other
    // builds were sharing the processor. Such a design is counted by its quiet result and
    // listed as load-sensitive.
    let mut sensitive: Vec<usize> = Vec::new();
    let again: Vec<usize> = (0..picked.len())
        .filter(|&k| {
            let (e, r) = (&entries[picked[k]], &results[k].0);
            if e.expect == "new" || has("--update") { r.status != Status::Valid } else { verdict(e, r) != Verdict::Ok }
        })
        .collect();
    if !again.is_empty() && jobs > 1 {
        eprintln!("  {} designs again, one at a time", again.len());
    }
    for k in again.into_iter().filter(|_| jobs > 1) {
        let e = &entries[picked[k]];
        let cap = cap_s.unwrap_or_else(|| if e.budget_ms > 0.0 { (e.budget_ms * 4.0 / 1e3).max(30.0) } else { 120.0 });
        let r = pool::build_with(&exe, &root.join(&e.path), &[], meshes, Duration::from_secs_f64(cap), &extra);
        let better = if e.expect == "new" || has("--update") { r.0.status == Status::Valid } else { verdict(e, &r.0) == Verdict::Ok };
        if better {
            sensitive.push(picked[k]);
            results[k] = r;
        }
    }
    let mut o = String::new();
    let mut tally = Tally::default();
    let mut by_source: BTreeMap<String, Tally> = BTreeMap::new();
    let mut codes: BTreeMap<String, usize> = BTreeMap::new();
    let mut bad = 0usize;
    let mut lines: Vec<String> = Vec::new();
    for (&i, (out, _wall)) in picked.iter().zip(&results) {
        let e = &entries[i];
        let count = |t: &mut Tally| {
            t.total += 1;
            match out.status {
                Status::Valid => t.valid += 1,
                Status::Refused => t.refused += 1,
                Status::Timeout => t.timeout += 1,
                s => {
                    debug_assert!(s.is_failure());
                    t.failed += 1
                }
            }
        };
        count(&mut tally);
        count(by_source.entry(group_of(&e.source)).or_default());
        for c in &out.codes {
            *codes.entry(c.clone()).or_default() += 1;
        }
        let v = if e.expect == "new" { Verdict::Ok } else { verdict(e, out) };
        let what = match out.status {
            Status::Valid => format!("valid in {:.0} ms", out.ms),
            _ => format!("{} {}", expect_of(out), out.detail),
        };
        match v {
            Verdict::Ok if e.expect != "valid" && e.expect != "new" => lines.push(format!("known    {}: {} {what}", e.name, Expected::parse(&e.expect).word())),
            Verdict::Ok => {}
            Verdict::OverBudget => {
                bad += 1;
                lines.push(format!("SLOW     {}: {:.0} ms, over its {:.0} ms budget", e.name, out.ms, e.budget_ms));
            }
            Verdict::Broke => {
                bad += 1;
                lines.push(format!("BROKE    {}: {what}", e.name));
            }
            Verdict::Fixed => lines.push(format!("fixed    {}: was {}, now {what} (run --update)", e.name, e.expect)),
            Verdict::BuiltWhatMustRefuse => {
                bad += 1;
                lines.push(format!("WRONG    {}: must refuse ({}), and built valid", e.name, e.expect));
            }
            Verdict::Changed => {
                bad += 1;
                lines.push(format!("CHANGED  {}: was {}, now {what}", e.name, e.expect));
            }
        }
    }
    let _ = writeln!(o, "ploceus corpus ({scope}): {}", tally.summary());
    let _ = writeln!(o, "  refused% {:.2}  failed% {:.2}  timeout% {:.2}  (refusals are tracked beside failures)", tally.refused_pct(), tally.failed_pct(), tally.timeout_pct());
    for (s, t) in &by_source {
        let _ = writeln!(o, "  {s:24} {:5} designs  valid {:6.2}%  refused {:5.2}%  failed {:5.2}%  timeout {:5.2}%", t.total, t.valid_pct(), t.refused_pct(), t.failed_pct(), t.timeout_pct());
    }
    if !codes.is_empty() {
        let mut c: Vec<_> = codes.into_iter().collect();
        c.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        let _ = writeln!(o, "  error codes: {}", c.iter().map(|(k, n)| format!("{k} x{n}")).collect::<Vec<_>>().join(", "));
    }
    let mut times: Vec<(f64, &str)> = picked.iter().zip(&results).filter(|(_, (r, _))| r.status == Status::Valid).map(|(&i, (r, _))| (r.ms, entries[i].name.as_str())).collect();
    times.sort_by(|a, b| b.0.total_cmp(&a.0));
    let heavy: Vec<_> = times.iter().filter(|t| t.0 > HEAVY_MS).collect();
    let total_ms: f64 = times.iter().map(|t| t.0).sum();
    let _ = writeln!(o, "  build time: {:.1} s in all, median {:.0} ms; {} designs over {:.0} s (the heavy limit){}", total_ms / 1e3, times.get(times.len() / 2).map_or(0.0, |t| t.0), heavy.len(), HEAVY_MS / 1e3, if heavy.is_empty() { String::new() } else { format!(": {}", heavy.iter().map(|t| format!("{} {:.1} s", t.1, t.0 / 1e3)).collect::<Vec<_>>().join(", ")) });
    if !times.is_empty() {
        let _ = writeln!(o, "  slowest: {}", times.iter().take(8).map(|t| format!("{} {:.0} ms", t.1, t.0)).collect::<Vec<_>>().join(", "));
    }
    for &i in &sensitive {
        lines.push(format!("load-sensitive {}: as expected only when built alone (a wall-clock budget ran out while other builds shared the processor)", entries[i].name));
    }
    lines.sort();
    for l in &lines {
        let _ = writeln!(o, "{l}");
    }
    let _ = writeln!(o, "{bad} broken, slow or changed");
    if has("--codes") {
        let now: Vec<(&str, String)> = picked.iter().zip(&results).map(|(&i, (r, _))| (entries[i].name.as_str(), expect_of(r))).collect();
        o.push_str(&codes_table(&now, &format!("as built now ({} designs)", picked.len()), false));
    }
    // Every build, for `ploceus dashboard` and `ploceus cluster`.
    let rows: Vec<super::results::Row> = picked.iter().zip(&results).map(|(&i, (r, _))| super::results::Row { runner: "corpus".into(), name: entries[i].name.clone(), path: entries[i].path.clone(), sample: "-".into(), expect: entries[i].expect.clone(), outcome: r.clone() }).collect();
    let rpath = super::results::path_for(&root, args, "corpus", scope);
    match super::results::write(&rpath, &rows) {
        Ok(()) => {
            let _ = writeln!(o, "results: {} (ploceus dashboard, ploceus cluster)", rpath.display());
        }
        Err(e) => eprintln!("cannot write {}: {e}", rpath.display()),
    }
    print!("{o}");
    let baseline_ok = super::baseline_and_record(&root, args, "corpus", scope, &tally);
    if has("--update") {
        for (&i, (out, _)) in picked.iter().zip(&results) {
            let e = &mut entries[i];
            e.params = std::fs::read_to_string(root.join(&e.path)).map(|s| manifest::params_field(&manifest::ranged(&s))).unwrap_or_else(|_| "-".into());
            e.expect = Expected::recording(out, &Expected::parse(&e.expect));
            // A timeout keeps the cap it ran into as its budget.
            e.budget_ms = budget_for(out.ms);
            if out.status != Status::Valid && e.note.is_empty() {
                e.note = out.detail.chars().take(160).collect();
            } else if out.status == Status::Valid {
                e.note.clear();
            }
        }
        if let Err(e) = std::fs::write(&mpath, manifest::format(&entries)) {
            eprintln!("cannot write {}: {e}", mpath.display());
            return ExitCode::FAILURE;
        }
        println!("updated {}", manifest::FILE);
        return ExitCode::SUCCESS;
    }
    if bad > 0 || !baseline_ok { ExitCode::FAILURE } else { ExitCode::SUCCESS }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(expect: &str, budget: f64) -> Entry {
        Entry { name: "x".into(), path: "x.weave".into(), source: "s".into(), params: "-".into(), expect: expect.into(), budget_ms: budget, note: String::new() }
    }

    #[test]
    fn verdicts() {
        let valid = Outcome { ms: 300.0, ..Outcome::new(Status::Valid, "") };
        let refused = Outcome { codes: vec!["E0904".into()], ..Outcome::new(Status::Refused, "E0904 …") };
        assert_eq!(verdict(&entry("valid", 1000.0), &valid), Verdict::Ok);
        assert_eq!(verdict(&entry("valid", 200.0), &valid), Verdict::OverBudget);
        assert_eq!(verdict(&entry("valid", 1000.0), &refused), Verdict::Broke);
        assert_eq!(verdict(&entry("refused:E0904", 1000.0), &refused), Verdict::Ok);
        assert_eq!(verdict(&entry("unsupported:E0904", 1000.0), &refused), Verdict::Ok);
        assert_eq!(verdict(&entry("refuse:E0904", 1000.0), &refused), Verdict::Ok);
        assert_eq!(verdict(&entry("refused:E0520", 1000.0), &refused), Verdict::Changed);
        assert_eq!(verdict(&entry("unsupported:E0904", 1000.0), &valid), Verdict::Fixed);
        // Building what must be refused is wrong, not fixed.
        assert_eq!(verdict(&entry("refuse:E0904", 1000.0), &valid), Verdict::BuiltWhatMustRefuse);
        let invalid = Outcome::new(Status::Invalid, "broken mesh");
        assert_eq!(verdict(&entry("defect:invalid", 1000.0), &invalid), Verdict::Ok);
        assert_eq!(verdict(&entry("invalid", 1000.0), &invalid), Verdict::Ok);
        assert_eq!(verdict(&entry("defect:invalid", 1000.0), &refused), Verdict::Changed);
        assert_eq!(verdict(&entry("defect:invalid", 1000.0), &valid), Verdict::Fixed);
        // Recording keeps a refusal's kind for the same codes; other codes, or a new one, are
        // unsupported only for a kernel limit.
        assert_eq!(Expected::recording(&refused, &Expected::Refuse("E0904".into())), "refuse:E0904");
        assert_eq!(Expected::recording(&refused, &Expected::Refuse("E0514".into())), "unsupported:E0904");
        assert_eq!(Expected::recording(&refused, &Expected::New), "unsupported:E0904");
        let wrong_name = Outcome { codes: vec!["E0514".into()], ..Outcome::new(Status::Refused, "E0514 …") };
        assert_eq!(Expected::recording(&wrong_name, &Expected::New), "refuse:E0514");
        assert_eq!(Expected::recording(&invalid, &Expected::Succeed), "defect:invalid");
        assert_eq!(budget_for(10.0), 1000.0);
        assert_eq!(budget_for(1234.0), 2600.0);
    }

    #[test]
    fn codes_and_only() {
        let t = codes_table(&[("a", "refused:E0904".into()), ("b", "refused:E0904+E0520".into()), ("c", "valid".into()), ("d", "invalid".into())], "x", false);
        assert!(t.starts_with("codes x: 3 not valid\n"), "{t}");
        assert!(t.contains("E0904 (refused)        x2    a, b"), "{t}");
        assert!(t.contains("invalid") && t.contains("E0520 (refused)"), "{t}");
        let e = Entry { name: "runs/x".into(), path: "corpus/runs/x.weave".into(), source: "s".into(), params: "-".into(), expect: "refused:E0904+E0520".into(), budget_ms: 1.0, note: String::new() };
        assert!(only(&e, "E0520") && !only(&e, "E0514") && only(&e, "runs/x") && !only(&e, "invalid"));
    }

    #[test]
    fn names() {
        assert_eq!(name_of("corpus/runs/b6/h-hook.weave"), "runs/b6/h-hook");
        assert_eq!(name_of("agent-eval/refs2/dice/design.weave"), "refs2/dice");
        assert_eq!(name_of("examples/dice_tower.weave"), "examples/dice_tower");
        assert_eq!(name_of("examples/pcb_enclosure/design.weave"), "examples/pcb_enclosure/design");
    }
}
