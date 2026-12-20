//! `panda sweep-all`: every corpus design with ranged params (`param p = 2.4 in 1.6..5`)
//! built across those ranges, and each result counted: valid, refused (each refusal printed
//! with its code and fix), failed or out of time.
//!
//!     panda sweep-all [--root dir] [--jobs n] [--only text] [--sample] [--max n] [--record] [--baseline]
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

use super::history::{self, Tally};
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

pub fn run(args: &[String]) -> ExitCode {
    let root = PathBuf::from(flag(args, "--root").unwrap_or("."));
    let has = |a: &str| args.iter().any(|x| x == a);
    let entries = manifest::parse(&std::fs::read_to_string(root.join(manifest::FILE)).unwrap_or_default());
    let sample_names: Vec<String> = std::fs::read_to_string(root.join("corpus/ci_sample.txt")).unwrap_or_default().lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')).map(str::to_string).collect();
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
    eprintln!("panda sweep-all: {} designs with ranged params ({no_ranges} without), {} builds, {n_jobs} at a time", designs.len(), jobs.len());
    let quiet = has("--quiet");
    let results: Vec<(Outcome, f64)> = pool::map(
        &jobs,
        n_jobs,
        |j| {
            let (_, path, _, budget) = &designs[j.design];
            // A sample may cost more than the default build; four budgets, at least 30 s.
            let cap = Duration::from_secs_f64((budget * 4.0 / 1e3).max(30.0));
            pool::build(&exe, path, &j.sample, true, cap)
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
    let _ = writeln!(o, "panda sweep-all ({scope}): {} designs, {}", designs.len(), tally.summary());
    let _ = writeln!(o, "  refused% {:.2}  failed% {:.2}  timeout% {:.2}  (target: at least {MIN_VALID_PCT}% valid, no failures)", tally.refused_pct(), tally.failed_pct(), tally.timeout_pct());
    print!("{o}");
    if has("--record") {
        let r = history::Record { date: history::today(), commit: history::commit(&root), runner: "sweep".into(), scope: scope.into(), tally };
        if let Err(e) = history::append(&root.join(history::FILE), &r) {
            eprintln!("cannot record in {}: {e}", history::FILE);
        } else {
            println!("recorded in {}", history::FILE);
        }
    }
    let baseline_ok = !has("--baseline") || super::against_baseline(&root, "sweep", scope, &tally);
    if !baseline_ok || (tally.total > 0 && (tally.valid_pct() < MIN_VALID_PCT || tally.failed > 0)) { ExitCode::FAILURE } else { ExitCode::SUCCESS }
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
}
