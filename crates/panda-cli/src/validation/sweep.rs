//! `panda sweep-all`: every corpus design with ranged params (`param p = 2.4 in 1.6..5`)
//! built across those ranges, and each result counted: valid, refused (each refusal printed
//! with its code and fix), failed or out of time.
//!
//!     panda sweep-all [--root dir] [--jobs n] [--only text] [--sample] [--max n] [--record] [--baseline]
//!                     [--fixes] [--results file] [--record-points]
//!
//! Samples per design: each param alone at its low end, its high end and halfway from the
//! default to each end (the others at their defaults), then all low, all high, and three
//! mixed points spread over the box (fixed per design, so a run repeats exactly). A param
//! whose default and ends are whole numbers (a count) only takes whole values. At most
//! `--max` samples per design (default 40). Only designs whose manifest line expects `valid`
//! are swept: the default build is known good, so whatever goes wrong comes from the change.
//!
//! Exit status 1 when fewer than 99% of the builds are valid, or any build failed (an
//! unexplained refusal, an invalid solid or mesh, a crash).
//!
//! Previously supported points, deterministically: `corpus/sweep_points.tsv` records, for each
//! design swept with `--record-points`, how many points it had and every point that was not
//! valid then. A point of a recorded design that is not listed built valid when it was
//! recorded: if it now refuses or fails, it is listed as REGRESSED and the run fails, whatever
//! the refusal rate does (the 2-point allowance is only for the statistical baseline). A
//! listed point that now builds valid is listed as fixed (`--record-points` again). Out of
//! time is load-dependent and never counted as a regression here.
//!
//! Every build is written to `target/validation/sweep-<scope>.tsv` (`--results file`) for
//! `panda dashboard` and `panda cluster`; `--fixes` tries each refusal's fix lines.

use super::history::Tally;
use super::manifest::{self, Ranged};
use super::outcome::{Outcome, Status};
use super::{flag, pool};
use std::fmt::Write as _;
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Duration;

/// The share of sweep builds that must be valid.
pub const MIN_VALID_PCT: f64 = 99.0;

/// One point to build: each param's value.
pub type Sample = Vec<(String, f64)>;

fn whole(r: &Ranged) -> bool {
    [r.value, r.lo, r.hi].iter().all(|v| v.fract() == 0.0)
}

fn snap(r: &Ranged, v: f64) -> f64 {
    let v = v.clamp(r.lo, r.hi);
    if whole(r) { v.round() } else { (v * 1e4).round() / 1e4 }
}

/// A small fixed generator (xorshift), seeded by the design's name.
fn rng(seed: &str) -> impl FnMut() -> f64 {
    let mut x = seed.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3)) | 1;
    move || {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        (x >> 11) as f64 / (1u64 << 53) as f64
    }
}

/// The points to build for a design's ranged params (none at the defaults themselves).
pub fn samples(name: &str, ps: &[Ranged], max: usize) -> Vec<Sample> {
    let mut out: Vec<Sample> = Vec::new();
    let push = |s: Sample, out: &mut Vec<Sample>| {
        let at_default = s.iter().all(|(n, v)| ps.iter().any(|p| p.name == *n && p.value == *v));
        if !at_default && !out.contains(&s) {
            out.push(s);
        }
    };
    let base: Sample = ps.iter().map(|p| (p.name.clone(), p.value)).collect();
    for (k, p) in ps.iter().enumerate() {
        for v in [p.lo, (p.lo + p.value) / 2.0, (p.value + p.hi) / 2.0, p.hi] {
            let mut s = base.clone();
            s[k].1 = snap(p, v);
            push(s, &mut out);
        }
    }
    if ps.len() > 1 {
        push(ps.iter().map(|p| (p.name.clone(), p.lo)).collect(), &mut out);
        push(ps.iter().map(|p| (p.name.clone(), p.hi)).collect(), &mut out);
        let mut r = rng(name);
        for _ in 0..3 {
            push(ps.iter().map(|p| (p.name.clone(), snap(p, p.lo + r() * (p.hi - p.lo)))).collect(), &mut out);
        }
    }
    if out.len() > max {
        // Keep the spread: every k-th, the ends of each param first.
        let step = out.len() as f64 / max as f64;
        out = (0..max).map(|i| out[(i as f64 * step) as usize].clone()).collect();
    }
    out
}

/// Only the params that differ from the defaults, for printing.
fn label(s: &Sample, ps: &[Ranged]) -> String {
    let d: Vec<String> = s.iter().filter(|(n, v)| ps.iter().any(|p| p.name == *n && p.value != *v)).map(|(n, v)| format!("{n}={v}")).collect();
    d.join(" ")
}

struct Job {
    design: usize,
    sample: Sample,
}

/// The file of points recorded per design (see the module docs).
pub const POINTS: &str = "corpus/sweep_points.tsv";

/// A point's key: every param with its value, in the design's order.
pub fn point_key(s: &Sample) -> String {
    s.iter().map(|(n, v)| format!("{n}={v}")).collect::<Vec<_>>().join(" ")
}

/// The record: per design, how many points it had and the points that were not valid (key to
/// what they came to).
#[derive(Default, Debug, PartialEq)]
pub struct Points {
    pub designs: std::collections::BTreeMap<String, (usize, std::collections::BTreeMap<String, String>)>,
}

impl Points {
    pub fn parse(text: &str) -> Points {
        let mut p = Points::default();
        for l in text.lines().filter(|l| !l.starts_with('#') && !l.trim().is_empty()) {
            let f: Vec<&str> = l.split('\t').collect();
            if f.len() < 3 {
                continue;
            }
            let e = p.designs.entry(f[0].to_string()).or_default();
            if f[1] == "*" {
                e.0 = f[2].parse().unwrap_or(0);
            } else {
                e.1.insert(f[1].to_string(), f[2].to_string());
            }
        }
        p
    }

    pub fn format(&self) -> String {
        let mut s = String::from("# Sweep points per design (`panda sweep-all --record-points`): `design\t*\tpoints`, then each point that was not valid (`design\tparams\toutcome`). Every other point built valid and must stay so.\n");
        for (d, (n, bad)) in &self.designs {
            s += &format!("{d}\t*\t{n}\n");
            for (k, v) in bad {
                s += &format!("{d}\t{k}\t{v}\n");
            }
        }
        s
    }

    /// What this point was recorded as: `Some("valid")` for a point of a recorded design not
    /// listed, its outcome when listed, `None` when its design was never recorded.
    pub fn was(&self, design: &str, key: &str) -> Option<&str> {
        let (_, bad) = self.designs.get(design)?;
        Some(bad.get(key).map_or("valid", String::as_str))
    }
}

pub fn run(args: &[String]) -> ExitCode {
    let root = PathBuf::from(flag(args, "--root").unwrap_or("."));
    let has = |a: &str| args.iter().any(|x| x == a);
    let entries = manifest::parse(&std::fs::read_to_string(root.join(manifest::FILE)).unwrap_or_default());
    let sample_names = super::sample_names(&root, true);
    let max: usize = flag(args, "--max").and_then(|s| s.parse().ok()).unwrap_or(40);
    let mut designs: Vec<(String, PathBuf, Vec<Ranged>, f64)> = Vec::new();
    let mut no_ranges = 0usize;
    for e in &entries {
        if e.expect != "valid" || (has("--sample") && !sample_names.contains(&e.name)) || flag(args, "--only").is_some_and(|o| !e.path.contains(o) && !e.name.contains(o)) {
            continue;
        }
        let path = root.join(&e.path);
        let ps = std::fs::read_to_string(&path).map(|s| manifest::ranged(&s)).unwrap_or_default();
        if ps.is_empty() {
            no_ranges += 1;
            continue;
        }
        designs.push((e.name.clone(), path, ps, e.budget_ms));
    }
    let mut jobs: Vec<Job> = Vec::new();
    for (k, (name, _, ps, _)) in designs.iter().enumerate() {
        for s in samples(name, ps, max) {
            jobs.push(Job { design: k, sample: s });
        }
    }
    let exe = pool::exe();
    let n_jobs = pool::jobs(args);
    let extra: Vec<&str> = if has("--fixes") { vec!["--verify-fixes"] } else { Vec::new() };
    eprintln!("panda sweep-all: {} designs with ranged params ({no_ranges} without), {} builds, {n_jobs} at a time", designs.len(), jobs.len());
    let quiet = has("--quiet");
    let results: Vec<(Outcome, f64)> = pool::map(
        &jobs,
        n_jobs,
        |j| {
            let (_, path, _, budget) = &designs[j.design];
            // A sample may cost more than the default build; four budgets, at least 30 s.
            let cap = Duration::from_secs_f64((budget * 4.0 / 1e3).max(30.0));
            pool::build_with(&exe, path, &j.sample, true, cap, &extra)
        },
        |n, _, _| {
            if !quiet && n % 200 == 0 {
                eprintln!("  {n}/{} built", jobs.len());
            }
        },
    );
    let mut o = String::new();
    let mut tally = Tally::default();
    let mut detail = String::new();
    let _ = writeln!(o, "{:40} {:>5} {:>8} {:>8} {:>8} {:>8} {:>9} {:>9}", "design", "runs", "valid%", "refused%", "failed%", "timeout%", "median ms", "max ms");
    for (k, (name, _, ps, _)) in designs.iter().enumerate() {
        let mine: Vec<(&Job, &(Outcome, f64))> = jobs.iter().zip(&results).filter(|(j, _)| j.design == k).collect();
        let mut t = Tally::default();
        let mut ms: Vec<f64> = Vec::new();
        for (j, (r, _)) in &mine {
            t.total += 1;
            ms.push(r.ms);
            match r.status {
                Status::Valid => t.valid += 1,
                Status::Refused => {
                    t.refused += 1;
                    let _ = writeln!(detail, "refused  {name} [{}]: {}", label(&j.sample, ps), r.detail);
                }
                Status::Timeout => {
                    t.timeout += 1;
                    let _ = writeln!(detail, "TIMEOUT  {name} [{}]: {}", label(&j.sample, ps), r.detail);
                }
                s => {
                    t.failed += 1;
                    let _ = writeln!(detail, "FAILED   {name} [{}]: {} {}", label(&j.sample, ps), s.word(), r.detail);
                }
            }
        }
        ms.sort_by(f64::total_cmp);
        let _ = writeln!(o, "{:40} {:>5} {:>7.1}% {:>7.1}% {:>7.1}% {:>7.1}% {:>9.0} {:>9.0}", name, t.total, t.valid_pct(), t.refused_pct(), t.failed_pct(), t.timeout_pct(), ms.get(ms.len() / 2).copied().unwrap_or(0.0), ms.last().copied().unwrap_or(0.0));
        tally.total += t.total;
        tally.valid += t.valid;
        tally.refused += t.refused;
        tally.failed += t.failed;
        tally.timeout += t.timeout;
    }
    o += &detail;
    let scope = if has("--sample") { "sample" } else { "full" };
    // Previously supported points that no longer build: deterministic, apart from the rates.
    let ppath = root.join(POINTS);
    let mut points = Points::parse(&std::fs::read_to_string(&ppath).unwrap_or_default());
    let mut regressed = 0usize;
    for (j, (r, _)) in jobs.iter().zip(&results) {
        let name = &designs[j.design].0;
        let key = point_key(&j.sample);
        match points.was(name, &key) {
            Some("valid") if r.status != Status::Valid && r.status != Status::Timeout => {
                regressed += 1;
                let _ = writeln!(o, "REGRESSED {name} [{key}]: built valid when recorded, now {}", super::corpus::expect_of(r));
            }
            Some(was) if was != "valid" && r.status == Status::Valid => {
                let _ = writeln!(o, "fixed    {name} [{key}]: was {was}, now valid (--record-points)");
            }
            _ => {}
        }
    }
    if regressed > 0 {
        let _ = writeln!(o, "{regressed} previously supported points refuse or fail now (see {POINTS})");
    }
    if has("--record-points") {
        for (k, (name, _, _, _)) in designs.iter().enumerate() {
            let mine: Vec<(&Job, &(Outcome, f64))> = jobs.iter().zip(&results).filter(|(j, _)| j.design == k).collect();
            let bad = mine.iter().filter(|(_, (r, _))| r.status != Status::Valid).map(|(j, (r, _))| (point_key(&j.sample), super::corpus::expect_of(r))).collect();
            points.designs.insert(name.clone(), (mine.len(), bad));
        }
        match std::fs::write(&ppath, points.format()) {
            Ok(()) => {
                let _ = writeln!(o, "recorded the points of {} designs in {POINTS}", designs.len());
            }
            Err(e) => eprintln!("cannot write {}: {e}", ppath.display()),
        }
    }
    let rows: Vec<super::results::Row> = jobs
        .iter()
        .zip(&results)
        .map(|(j, (r, _))| {
            let (name, path, ps, _) = &designs[j.design];
            let rel = path.strip_prefix(&root).unwrap_or(path).to_string_lossy().into_owned();
            super::results::Row { runner: "sweep".into(), name: name.clone(), path: rel, sample: label(&j.sample, ps), expect: points.was(name, &point_key(&j.sample)).unwrap_or("new").into(), outcome: r.clone() }
        })
        .collect();
    let rpath = super::results::path_for(&root, args, "sweep", scope);
    if let Err(e) = super::results::write(&rpath, &rows) {
        eprintln!("cannot write {}: {e}", rpath.display());
    }
    let _ = writeln!(o, "panda sweep-all ({scope}): {} designs, {}", designs.len(), tally.summary());
    let _ = writeln!(o, "  refused% {:.2}  failed% {:.2}  timeout% {:.2}  (target: at least {MIN_VALID_PCT}% valid, no failures)", tally.refused_pct(), tally.failed_pct(), tally.timeout_pct());
    print!("{o}");
    let baseline_ok = super::baseline_and_record(&root, args, "sweep", scope, &tally);
    if !baseline_ok || regressed > 0 || (tally.total > 0 && (tally.valid_pct() < MIN_VALID_PCT || tally.failed > 0)) { ExitCode::FAILURE } else { ExitCode::SUCCESS }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(name: &str, value: f64, lo: f64, hi: f64) -> Ranged {
        Ranged { name: name.into(), value, lo, hi }
    }

    #[test]
    fn samples_cover_the_ends_and_never_the_default() {
        let ps = [p("w", 50.0, 40.0, 80.0), p("wall", 2.4, 1.6, 5.0)];
        let s = samples("d", &ps, 40);
        // 4 + 4 one at a time, all low, all high, 3 mixed.
        assert_eq!(s.len(), 13, "{s:?}");
        assert!(s.contains(&vec![("w".into(), 40.0), ("wall".into(), 2.4)]));
        assert!(s.contains(&vec![("w".into(), 50.0), ("wall".into(), 5.0)]));
        assert!(s.contains(&vec![("w".into(), 80.0), ("wall".into(), 5.0)]));
        assert!(!s.contains(&vec![("w".into(), 50.0), ("wall".into(), 2.4)]));
        for x in &s {
            assert_eq!(x[0].1.fract(), 0.0, "w is a whole-number param: {x:?}");
            assert!((1.6..=5.0).contains(&x[1].1));
        }
        // The same design gives the same points.
        assert_eq!(s, samples("d", &ps, 40));
        assert_eq!(samples("d", &ps, 5).len(), 5);
    }

    #[test]
    fn recorded_points_read_back_and_say_what_each_was() {
        let mut p = Points::default();
        let mut bad = std::collections::BTreeMap::new();
        bad.insert("w=40 wall=1.6".to_string(), "refused:E0520".to_string());
        p.designs.insert("new/hook".into(), (13, bad));
        let back = Points::parse(&p.format());
        assert_eq!(back, p);
        assert_eq!(back.was("new/hook", "w=40 wall=1.6"), Some("refused:E0520"));
        assert_eq!(back.was("new/hook", "w=80 wall=5"), Some("valid"));
        assert_eq!(back.was("new/other", "w=80"), None);
        assert_eq!(point_key(&vec![("w".into(), 40.0), ("wall".into(), 1.6)]), "w=40 wall=1.6");
    }
}
