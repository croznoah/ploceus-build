//! `panda bench`: a build-time budget for every corpus design, and a check that none has got
//! more than 20% slower.
//!
//! The corpus is every design under `examples/` (not files in `parts/` folders or
//! `params.panda`) and the edit-task starts in `agent-eval/refs/`. Each design is built by a
//! fresh `panda build` process, single-threaded (`PANDA_THREADS=1`) and without the rebuild
//! cache, and timed on the wall clock: what a cold build costs.
//!
//! Machine noise is handled three ways:
//! - **Calibration.** Just before each design a fixed CPU workload (no Panda code in it) is
//!   timed, and a design's cost is its time divided by that: a faster or slower machine, or a
//!   CPU that has throttled, moves both alike. The budget file keeps costs, not milliseconds.
//! - **Minimum of several runs.** Noise only ever adds time, so the fastest of a few runs is
//!   the closest to the true cost.
//! - **A second look.** A design over budget is measured again with more runs (and a fresh
//!   calibration) before it counts, and differences under 3 ms are ignored.
//!
//! The budget is in `crates/panda-cli/bench/budget.tsv`; `panda bench --update` re-records it
//! (after a change that is meant to be slower, or to lock in a speed-up).

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};
use std::time::{Duration, Instant};

/// More than this much slower than its budget is a regression.
pub const LIMIT: f64 = 1.20;
/// Differences smaller than this are noise whatever the ratio (ms).
pub const SLACK_MS: f64 = 3.0;

pub const BUDGET_FILE: &str = "crates/panda-cli/bench/budget.tsv";

#[derive(Clone, Debug, PartialEq)]
pub struct Budget {
    /// Path from the repository root, with `/`.
    pub design: String,
    /// Build time over calibration time.
    pub cost: f64,
    /// The build time when it was recorded (for reading only).
    pub ms: f64,
}

/// What one design measured now against its budget.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Verdict {
    Within,
    /// Faster than its budget by more than the limit: `--update` would tighten it.
    Faster,
    Regressed,
}

/// The verdict for a design that took `ms` now, with the calibration at `calib_ms`, against
/// its budgeted `cost`.
pub fn judge(cost: f64, ms: f64, calib_ms: f64) -> (Verdict, f64) {
    let expected = cost * calib_ms;
    let ratio = ms / expected.max(1e-9);
    let v = if ratio > LIMIT && ms - expected * LIMIT > SLACK_MS {
        Verdict::Regressed
    } else if ratio < 1.0 / LIMIT && expected - ms > SLACK_MS {
        Verdict::Faster
    } else {
        Verdict::Within
    };
    (v, ratio)
}

pub fn parse_budget(text: &str) -> Vec<Budget> {
    text.lines()
        .filter(|l| !l.trim().is_empty() && !l.starts_with('#'))
        .filter_map(|l| {
            let mut it = l.split('\t');
            let design = it.next()?.trim().to_string();
            let cost = it.next()?.trim().parse().ok()?;
            let ms = it.next().and_then(|s| s.trim().parse().ok()).unwrap_or(0.0);
            Some(Budget { design, cost, ms })
        })
        .collect()
}

pub fn format_budget(b: &[Budget], calib_ms: f64) -> String {
    let mut s = String::new();
    s += "# Build-time budget per corpus design (`panda bench`; re-record with `panda bench --update`).\n";
    s += "# cost = cold single-threaded `panda build` wall time / calibration workload time; a design\n";
    s += &format!("# more than {:.0}% over its cost fails. ms = build time when recorded (calibration {calib_ms:.1} ms).\n", (LIMIT - 1.0) * 100.0);
    s += "# design\tcost\tms\n";
    for x in b {
        let _ = writeln!(s, "{}\t{:.4}\t{:.1}", x.design, x.cost, x.ms);
    }
    s
}

/// The corpus: designs under `examples/` and `agent-eval/refs/`, sorted.
pub fn corpus(root: &Path) -> Vec<String> {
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
            } else if name.ends_with(".panda") && name != "params.panda" {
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
            if p.extension().is_some_and(|x| x == "panda")
                && let Ok(rel) = p.strip_prefix(root)
            {
                out.push(rel.to_string_lossy().replace('\\', "/"));
            }
        }
    }
    out.sort();
    out
}

/// A fixed CPU workload with no Panda code in it: floating point, branches and memory, about
/// 20 ms on a desktop. Returns its time in ms (the fastest of `runs`).
pub fn calibrate(runs: usize) -> f64 {
    let mut best = f64::INFINITY;
    for _ in 0..runs.max(1) {
        let t = Instant::now();
        let mut x = 0x9e37_79b9_7f4a_7c15u64;
        let mut v: Vec<f64> = Vec::with_capacity(200_000);
        for _ in 0..200_000 {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            v.push((x >> 11) as f64 / (1u64 << 53) as f64);
        }
        let mut acc = 0.0f64;
        for (i, a) in v.iter().enumerate() {
            let s = (a * 6.0).sin() * (1.0 + a).sqrt();
            acc += if i % 3 == 0 { s } else { -s * 0.5 };
        }
        v.sort_by(|a, b| a.total_cmp(b));
        let mut m: std::collections::HashMap<u64, f64> = std::collections::HashMap::with_capacity(50_000);
        for (i, a) in v.iter().enumerate().step_by(4) {
            *m.entry((a * 1e6) as u64 % 40_000).or_default() += i as f64;
        }
        std::hint::black_box((acc, m.len(), v[v.len() / 2]));
        best = best.min(t.elapsed().as_secs_f64() * 1e3);
    }
    best
}

/// The fastest of `runs` cold builds of `design` (ms), or why it could not be built.
fn time_build(exe: &Path, root: &Path, design: &str, runs: usize) -> Result<f64, String> {
    let path = root.join(design);
    let dir = path.parent().unwrap_or(root).to_path_buf();
    let file = path.file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default();
    let mut best = f64::INFINITY;
    for _ in 0..runs.max(1) {
        let t = Instant::now();
        let st = Command::new(exe)
            .arg("build")
            .arg(&file)
            .current_dir(&dir)
            .env("PANDA_THREADS", "1")
            .env("PANDA_NO_CACHE", "1")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map_err(|e| format!("cannot run {}: {e}", exe.display()))?;
        let ms = t.elapsed().as_secs_f64() * 1e3;
        // 0: built; 1: built with errors or failing checks (still a full build to time).
        if !matches!(st.code(), Some(0 | 1)) {
            return Err(format!("`panda build {design}` failed ({st})"));
        }
        best = best.min(ms);
    }
    Ok(best)
}

/// How many runs a design that takes `ms` gets on the first look: about 0.6 s of runs, 2 to 5.
fn runs_for(ms: f64) -> usize {
    ((600.0 / ms.max(1.0)).ceil() as usize).clamp(2, 5)
}

/// The slowest feature lines of a design, built in this process (for the report).
fn slowest(root: &Path, design: &str) -> String {
    let path = root.join(design);
    let Ok(src) = std::fs::read_to_string(&path) else { return String::new() };
    let m = panda_eval::evaluate_in(&src, path.parent());
    let mut fs: Vec<(String, f64)> = m.parts.iter().flat_map(|p| p.features.iter().map(move |f| (format!("{}.{}", p.name, f.name), f.ms))).collect();
    fs.sort_by(|a, b| b.1.total_cmp(&a.1));
    let top: Vec<String> = fs.iter().take(3).map(|(n, ms)| format!("{n} {ms:.0} ms")).collect();
    format!("slowest lines: {}; checks and digest {:.0} ms", top.join(", "), (m.elapsed_ms - fs.iter().map(|f| f.1).sum::<f64>()).max(0.0))
}

fn find_root(start: &Path) -> Option<PathBuf> {
    start.ancestors().find(|d| d.join(BUDGET_FILE).exists() || (d.join("Cargo.lock").exists() && d.join("examples").is_dir())).map(Path::to_path_buf)
}

/// `panda bench [--update] [--profile] [--root dir] [--budget file] [--only text] [--panda exe]`.
pub fn run(args: &[String]) -> ExitCode {
    let opt = |f: &str| args.iter().position(|a| a == f).and_then(|i| args.get(i + 1)).cloned();
    let flag = |f: &str| args.iter().any(|a| a == f);
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let Some(root) = opt("--root").map(PathBuf::from).or_else(|| find_root(&cwd)) else {
        eprintln!("panda bench: cannot find the repository (run it inside the repo, or pass --root dir)");
        return ExitCode::from(2);
    };
    let budget_path = opt("--budget").map(PathBuf::from).unwrap_or_else(|| root.join(BUDGET_FILE));
    let exe = match opt("--panda").map(PathBuf::from).or_else(|| std::env::current_exe().ok()) {
        Some(e) => e,
        None => {
            eprintln!("panda bench: cannot find the panda executable");
            return ExitCode::from(2);
        }
    };
    let update = flag("--update");
    let profile = flag("--profile");
    let only = opt("--only");
    let budget = std::fs::read_to_string(&budget_path).map(|t| parse_budget(&t)).unwrap_or_default();
    if budget.is_empty() && !update {
        eprintln!("panda bench: no budget in {} (record one with `panda bench --update`)", budget_path.display());
        return ExitCode::from(2);
    }
    let mut designs = corpus(&root);
    for b in &budget {
        if !designs.contains(&b.design) {
            designs.push(b.design.clone());
        }
    }
    if let Some(o) = &only {
        designs.retain(|d| d.contains(o.as_str()));
    }
    let started = Instant::now();
    let mut recorded: Vec<Budget> = Vec::new();
    let mut calibs: Vec<f64> = Vec::new();
    let (mut regressed, mut faster, mut missing, mut broken) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    println!("{:<48} {:>9} {:>9} {:>7}  verdict", "design", "ms", "budget", "ratio");
    for d in &designs {
        if !root.join(d).exists() {
            println!("{d:<48} (in the budget, but the file is gone)");
            continue;
        }
        let calib = calibrate(3);
        calibs.push(calib);
        let probe = match time_build(&exe, &root, d, 1) {
            Ok(ms) => ms,
            Err(e) => {
                println!("{d:<48} {e}");
                broken.push(d.clone());
                continue;
            }
        };
        let mut ms = probe.min(time_build(&exe, &root, d, runs_for(probe) - 1).unwrap_or(probe));
        let known = budget.iter().find(|b| &b.design == d);
        if update {
            // Recording: more runs, so the budget is the true cost and not a noisy one.
            ms = ms.min(time_build(&exe, &root, d, 3).unwrap_or(ms));
            let calib = calib.min(calibrate(3));
            recorded.push(Budget { design: d.clone(), cost: ms / calib, ms });
            println!("{d:<48} {ms:>7.1}ms {:>9} {:>7}  recorded (cost {:.3})", "", "", ms / calib);
            continue;
        }
        let Some(b) = known else {
            println!("{d:<48} {ms:>7.1}ms {:>9} {:>7}  no budget (record it with `panda bench --update`)", "", "");
            missing.push(d.clone());
            continue;
        };
        let (mut verdict, mut ratio) = judge(b.cost, ms, calib);
        let mut calib_used = calib;
        if verdict == Verdict::Regressed {
            // A second look: more runs, a fresh calibration either side.
            std::thread::sleep(Duration::from_millis(200));
            let c = calibrate(5);
            let again = time_build(&exe, &root, d, 5).unwrap_or(ms);
            let c = c.min(calibrate(5));
            ms = ms.min(again);
            calib_used = c.max(calib);
            (verdict, ratio) = judge(b.cost, ms, calib_used);
        }
        let budget_ms = b.cost * calib_used;
        let word = match verdict {
            Verdict::Within => "ok",
            Verdict::Faster => "faster (tighten with --update)",
            Verdict::Regressed => "REGRESSED",
        };
        println!("{d:<48} {ms:>7.1}ms {budget_ms:>7.1}ms {ratio:>6.2}x  {word}");
        if verdict == Verdict::Regressed || profile {
            println!("    {}", slowest(&root, d));
        }
        match verdict {
            Verdict::Regressed => regressed.push(format!("{d} ({ratio:.2}x its budget: {ms:.0} ms against {budget_ms:.0} ms)")),
            Verdict::Faster => faster.push(d.clone()),
            Verdict::Within => {}
        }
    }
    let calib = calibs.iter().cloned().fold(f64::INFINITY, f64::min);
    if update {
        // Keep budgets of designs not measured this time (`--only`).
        for b in &budget {
            if !recorded.iter().any(|r| r.design == b.design) && root.join(&b.design).exists() {
                recorded.push(b.clone());
            }
        }
        recorded.sort_by(|a, b| a.design.cmp(&b.design));
        if let Some(dir) = budget_path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Err(e) = std::fs::write(&budget_path, format_budget(&recorded, calib)) {
            eprintln!("panda bench: cannot write {}: {e}", budget_path.display());
            return ExitCode::from(2);
        }
        println!("recorded {} budgets in {} ({:.1} s)", recorded.len(), budget_path.display(), started.elapsed().as_secs_f64());
        return ExitCode::SUCCESS;
    }
    println!(
        "{} designs in {:.1} s (calibration {calib:.1} ms): {} regressed, {} faster, {} without a budget, {} failed to build",
        designs.len(),
        started.elapsed().as_secs_f64(),
        regressed.len(),
        faster.len(),
        missing.len(),
        broken.len()
    );
    for r in &regressed {
        println!("REGRESSED: {r}");
    }
    if regressed.is_empty() && broken.is_empty() { ExitCode::SUCCESS } else { ExitCode::FAILURE }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn judging_allows_noise_and_catches_a_real_slowdown() {
        // Budget: 10 calibration units; the calibration now takes 20 ms, so 200 ms expected.
        assert_eq!(judge(10.0, 200.0, 20.0).0, Verdict::Within);
        assert_eq!(judge(10.0, 239.0, 20.0).0, Verdict::Within);
        assert_eq!(judge(10.0, 250.0, 20.0).0, Verdict::Regressed);
        assert_eq!(judge(10.0, 150.0, 20.0).0, Verdict::Faster);
        // A machine twice as slow: the calibration doubles too.
        assert_eq!(judge(10.0, 420.0, 40.0).0, Verdict::Within);
        // Tiny designs: 2 ms more is noise even at 2x.
        assert_eq!(judge(0.1, 4.0, 20.0).0, Verdict::Within);
    }

    #[test]
    fn budget_file_round_trips() {
        let b = vec![Budget { design: "examples/a.panda".into(), cost: 4.25, ms: 85.0 }, Budget { design: "examples/designs/b.panda".into(), cost: 0.5, ms: 10.0 }];
        let text = format_budget(&b, 20.0);
        assert_eq!(parse_budget(&text), b);
    }

    #[test]
    fn calibration_is_steady() {
        let (a, b) = (calibrate(3), calibrate(3));
        assert!(a > 0.0 && b > 0.0);
        assert!((a / b - 1.0).abs() < 0.5, "{a} {b}");
    }
}
