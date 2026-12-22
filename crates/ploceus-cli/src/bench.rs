//! `ploceus bench`: a build-time budget for every corpus design, and a check that none has got
//! more than 20% slower.
//!
//! The corpus is every design under `examples/` (not files in `parts/` folders or
//! `params.weave`) and the edit-task starts in `agent-eval/refs/`. Each design is built by a
//! fresh `ploceus build` process, single-threaded (`PLOCEUS_THREADS=1`) and without the rebuild
//! cache: what a cold build costs. It is timed in CPU time (user + system, from
//! `getrusage`), which other programs competing for the processor hardly change; where that
//! is not available, on the wall clock.
//!
//! Machine noise is handled three ways:
//! - **Calibration.** A fixed CPU workload (no Ploceus code in it) is timed many times through
//!   the session, and a design's cost is its time divided by the fastest of those: a faster
//!   or slower machine moves both alike. The budget file keeps costs, not milliseconds.
//! - **Minimum of several runs.** Noise only ever adds time, so the fastest of a few runs is
//!   the closest to the true cost.
//! - **One core.** On a processor with fast and slow cores (Intel's P and E cores, Arm's
//!   big.LITTLE) the calibration and a build can land on different kinds of core and differ
//!   by a third whatever the code does. On Linux the bench pins itself, its calibration and
//!   every build it starts to one of the fastest cores (`PLOCEUS_BENCH_CPU=n` picks core n,
//!   `PLOCEUS_BENCH_CPU=any` leaves the scheduler free).
//! - **A second look.** A design over budget is measured again with more runs (and a fresh
//!   calibration) before it counts, and differences under 3 ms are ignored.
//!
//! The budget is in `crates/ploceus-cli/bench/budget.tsv`; `ploceus bench --update` re-records it
//! (after a change that is meant to be slower, or to lock in a speed-up).

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};
use std::time::{Duration, Instant};

/// More than this much slower than its budget is a regression.
pub const LIMIT: f64 = 1.20;
/// Differences smaller than this are noise whatever the ratio (ms).
pub const SLACK_MS: f64 = 3.0;

pub const BUDGET_FILE: &str = "crates/ploceus-cli/bench/budget.tsv";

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

/// The verdict for a design whose cost is `now` against its budgeted `cost` (both in
/// calibration units; `calib_ms` turns them into milliseconds for the noise floor), and the
/// ratio of the two.
pub fn judge(cost: f64, now: f64, calib_ms: f64) -> (Verdict, f64) {
    let ratio = now / cost.max(1e-9);
    let v = if ratio > LIMIT && (now - cost * LIMIT) * calib_ms > SLACK_MS {
        Verdict::Regressed
    } else if ratio < 1.0 / LIMIT && (cost - now) * calib_ms > SLACK_MS {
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
    s += "# Build-time budget per corpus design (`ploceus bench`; re-record with `ploceus bench --update`).\n";
    s += "# cost = cold single-threaded `ploceus build` CPU time / calibration workload time; a design\n";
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

/// CPU time (user + system) used so far by this thread (`children: false`) or by
/// the child processes this process has waited for (`children: true`), in ms; `None` where it
/// cannot be read.
#[cfg(unix)]
pub fn cpu_ms(children: bool) -> Option<f64> {
    if !children && !cfg!(target_os = "linux") {
        let mut t = libc::timespec { tv_sec: 0, tv_nsec: 0 };
        // SAFETY: writes one timespec into memory we own.
        let ok = unsafe { libc::clock_gettime(libc::CLOCK_THREAD_CPUTIME_ID, &mut t) } == 0;
        return ok.then(|| t.tv_sec as f64 * 1e3 + t.tv_nsec as f64 * 1e-6);
    }
    #[repr(C)]
    struct Timeval {
        sec: i64,
        usec: i64,
    }
    #[repr(C)]
    struct Rusage {
        utime: Timeval,
        stime: Timeval,
        rest: [i64; 32],
    }
    unsafe extern "C" {
        fn getrusage(who: i32, usage: *mut Rusage) -> i32;
    }
    let mut r = Rusage { utime: Timeval { sec: 0, usec: 0 }, stime: Timeval { sec: 0, usec: 0 }, rest: [0; 32] };
    // RUSAGE_CHILDREN = -1, RUSAGE_THREAD = 1 (Linux).
    // SAFETY: getrusage writes one `struct rusage` (two timevals then longs, smaller than
    // `Rusage`) into memory we own.
    let ok = unsafe { getrusage(if children { -1 } else { 1 }, &mut r) } == 0;
    let ms = |t: &Timeval| t.sec as f64 * 1e3 + t.usec as f64 * 1e-3;
    ok.then(|| ms(&r.utime) + ms(&r.stime))
}

#[cfg(not(unix))]
pub fn cpu_ms(_children: bool) -> Option<f64> {
    None
}

/// Pin this process (and so the builds it starts) to one core: `PLOCEUS_BENCH_CPU`, else one of
/// the cores it may run on with the highest top clock (the first such). Returns the core, or
/// `None` where it cannot pin (not Linux, or the call failed).
#[cfg(target_os = "linux")]
pub fn pin_one_core() -> Option<usize> {
    // cpu_set_t: 1024 bits.
    type CpuSet = [u64; 16];
    unsafe extern "C" {
        fn sched_getaffinity(pid: i32, size: usize, mask: *mut CpuSet) -> i32;
        fn sched_setaffinity(pid: i32, size: usize, mask: *const CpuSet) -> i32;
    }
    let want = std::env::var("PLOCEUS_BENCH_CPU").ok();
    if want.as_deref() == Some("any") {
        return None;
    }
    let mut allowed: CpuSet = [0; 16];
    // SAFETY: the kernel writes at most `size` bytes of mask into memory we own.
    if unsafe { sched_getaffinity(0, std::mem::size_of::<CpuSet>(), &mut allowed) } != 0 {
        return None;
    }
    let cpus: Vec<usize> = (0..1024).filter(|&c| allowed[c / 64] >> (c % 64) & 1 == 1).collect();
    let top = |c: usize| std::fs::read_to_string(format!("/sys/devices/system/cpu/cpu{c}/cpufreq/cpuinfo_max_freq")).ok().and_then(|t| t.trim().parse::<u64>().ok()).unwrap_or(0);
    let cpu = match want.and_then(|w| w.parse::<usize>().ok()) {
        Some(c) if cpus.contains(&c) => c,
        _ => {
            let best = cpus.iter().map(|&c| top(c)).max()?;
            *cpus.iter().find(|&&c| top(c) == best)?
        }
    };
    let mut one: CpuSet = [0; 16];
    one[cpu / 64] |= 1 << (cpu % 64);
    // SAFETY: reads `size` bytes of a mask we own.
    (unsafe { sched_setaffinity(0, std::mem::size_of::<CpuSet>(), &one) } == 0).then_some(cpu)
}

#[cfg(not(target_os = "linux"))]
pub fn pin_one_core() -> Option<usize> {
    None
}

/// A fixed CPU workload with no Ploceus code in it: floating point, branches and memory, about
/// 8 ms on a desktop. Returns its time in ms (the fastest of `runs`).
pub fn calibrate(runs: usize) -> f64 {
    // An Apple processor's slow cores take twice as long: ask for a fast one.
    // SAFETY: sets this thread's own priority class.
    #[cfg(target_os = "macos")]
    // It also speeds up only once it is busy: keep it so for a moment before timing it.
    unsafe {
        libc::pthread_set_qos_class_self_np(libc::qos_class_t::QOS_CLASS_USER_INTERACTIVE, 0);
        let (t, mut x) = (Instant::now(), 1.0f64);
        while t.elapsed().as_millis() < 80 {
            x = std::hint::black_box(x * 1.000001);
        }
    }
    let mut best = f64::INFINITY;
    for _ in 0..runs.max(1) {
        let t = Instant::now();
        let c0 = cpu_ms(false);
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
        let ms = match (c0, cpu_ms(false)) {
            (Some(a), Some(b)) if b > a => b - a,
            _ => t.elapsed().as_secs_f64() * 1e3,
        };
        best = best.min(ms);
    }
    best
}

/// The fastest of `runs` cold builds of `design` (ms), or why it could not be built.
/// Between runs the calibration is timed again (`calibs`), so the machine's best speed is
/// known from samples spread over the whole session.
fn measure(exe: &Path, root: &Path, design: &str, runs: usize, calibs: &mut Vec<f64>) -> Result<f64, String> {
    let path = root.join(design);
    let dir = path.parent().unwrap_or(root).to_path_buf();
    let file = path.file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default();
    let mut best = f64::INFINITY;
    for _ in 0..runs.max(1) {
        let t = Instant::now();
        let c0 = cpu_ms(true);
        let st = Command::new(exe)
            .arg("build")
            .arg(&file)
            .current_dir(&dir)
            .env("PLOCEUS_THREADS", "1")
            .env("PLOCEUS_NO_CACHE", "1")
            // The build alone: trying the digest's fix lines is a separate step with its own
            // time budget (`ploceus_eval::fixes`), run only when a problem offers code.
            .env("PLOCEUS_FIX_BUDGET_MS", "0")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map_err(|e| format!("cannot run {}: {e}", exe.display()))?;
        let ms = match (c0, cpu_ms(true)) {
            (Some(a), Some(b)) if b > a => b - a,
            _ => t.elapsed().as_secs_f64() * 1e3,
        };
        // 0: built; 1: built with errors or failing checks (still a full build to time).
        if !matches!(st.code(), Some(0 | 1)) {
            return Err(format!("`ploceus build {design}` failed ({st})"));
        }
        best = best.min(ms);
        calibs.push(calibrate(1));
    }
    Ok(best)
}

fn fastest(v: &[f64]) -> f64 {
    v.iter().cloned().fold(f64::INFINITY, f64::min)
}

/// How many runs a design that takes `ms` gets on the first look: about 0.4 s of runs, 2 to 4
/// (one over budget gets more, see `run`).
fn runs_for(ms: f64) -> usize {
    ((400.0 / ms.max(1.0)).ceil() as usize).clamp(2, 4)
}

/// The slowest feature lines of a design, built in this process (for the report).
fn slowest(root: &Path, design: &str) -> String {
    let path = root.join(design);
    let Ok(src) = std::fs::read_to_string(&path) else { return String::new() };
    let m = ploceus_eval::evaluate_in(&src, path.parent());
    let mut fs: Vec<(String, f64)> = m.parts.iter().flat_map(|p| p.features.iter().map(move |f| (format!("{}.{}", p.name, f.name), f.ms))).collect();
    fs.sort_by(|a, b| b.1.total_cmp(&a.1));
    let top: Vec<String> = fs.iter().take(3).map(|(n, ms)| format!("{n} {ms:.0} ms")).collect();
    format!("slowest lines: {}; checks and digest {:.0} ms", top.join(", "), (m.elapsed_ms - fs.iter().map(|f| f.1).sum::<f64>()).max(0.0))
}

fn find_root(start: &Path) -> Option<PathBuf> {
    start.ancestors().find(|d| d.join(BUDGET_FILE).exists() || (d.join("Cargo.lock").exists() && d.join("examples").is_dir())).map(Path::to_path_buf)
}

/// `ploceus bench [--update] [--profile] [--root dir] [--budget file] [--only text] [--ploceus exe]`.
pub fn run(args: &[String]) -> ExitCode {
    let opt = |f: &str| args.iter().position(|a| a == f).and_then(|i| args.get(i + 1)).cloned();
    let flag = |f: &str| args.iter().any(|a| a == f);
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let Some(root) = opt("--root").map(PathBuf::from).or_else(|| find_root(&cwd)) else {
        eprintln!("ploceus bench: cannot find the repository (run it inside the repo, or pass --root dir)");
        return ExitCode::from(2);
    };
    let budget_path = opt("--budget").map(PathBuf::from).unwrap_or_else(|| root.join(BUDGET_FILE));
    let exe = match opt("--ploceus").map(PathBuf::from).or_else(|| std::env::current_exe().ok()) {
        Some(e) => e,
        None => {
            eprintln!("ploceus bench: cannot find the ploceus executable");
            return ExitCode::from(2);
        }
    };
    let update = flag("--update");
    let profile = flag("--profile");
    let only = opt("--only");
    let budget = std::fs::read_to_string(&budget_path).map(|t| parse_budget(&t)).unwrap_or_default();
    if budget.is_empty() && !update {
        eprintln!("ploceus bench: no budget in {} (record one with `ploceus bench --update`)", budget_path.display());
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
    if !update {
        println!("{:<48} {:>9} {:>9} {:>7}  verdict", "design", "ms", "budget", "ratio");
    }
    // Calibration and builds on one core, so both run at the same speed.
    let core = pin_one_core();
    // Calibration first, over many runs: its fastest is the machine's speed.
    calibs.push(calibrate(12));
    let mut measured: Vec<(String, f64)> = Vec::new();
    for d in &designs {
        if !root.join(d).exists() {
            println!("{d:<48} (in the budget, but the file is gone)");
            continue;
        }
        let probe = match measure(&exe, &root, d, 1, &mut calibs) {
            Ok(ms) => ms,
            Err(e) => {
                println!("{d:<48} {e}");
                broken.push(d.clone());
                continue;
            }
        };
        let mut runs = runs_for(probe) - 1;
        if update {
            // Recording: more runs, so the budget is the true cost and not a noisy one.
            runs += 3;
        }
        let ms = probe.min(measure(&exe, &root, d, runs, &mut calibs).unwrap_or(probe));
        measured.push((d.clone(), ms));
        if update {
            println!("{d:<48} {ms:>7.1}ms");
        }
    }
    if update {
        let calib = fastest(&calibs);
        recorded = measured.iter().map(|(d, ms)| Budget { design: d.clone(), cost: ms / calib, ms: *ms }).collect();
    } else {
        // Verdicts against the session's fastest calibration; a design over budget is
        // measured again (twice at most, with more runs) before it counts.
        for (d, ms) in &mut measured {
            let Some(b) = budget.iter().find(|b| &b.design == d) else {
                println!("{d:<48} {:>7.1}ms {:>9} {:>7}  no budget (record it with `ploceus bench --update`)", *ms, "", "");
                missing.push(d.clone());
                continue;
            };
            let mut calib = fastest(&calibs);
            let (mut verdict, mut ratio) = judge(b.cost, *ms / calib, calib);
            for round in 0..2 {
                if verdict != Verdict::Regressed {
                    break;
                }
                std::thread::sleep(Duration::from_millis(300 * (round + 1)));
                calibs.push(calibrate(3));
                *ms = ms.min(measure(&exe, &root, d, 5, &mut calibs).unwrap_or(*ms));
                calib = fastest(&calibs);
                (verdict, ratio) = judge(b.cost, *ms / calib, calib);
            }
            let budget_ms = b.cost * calib;
            let word = match verdict {
                Verdict::Within => "ok",
                Verdict::Faster => "faster (tighten with --update)",
                Verdict::Regressed => "REGRESSED",
            };
            println!("{d:<48} {:>7.1}ms {budget_ms:>7.1}ms {ratio:>6.2}x  {word}", *ms);
            if verdict == Verdict::Regressed || profile {
                println!("    {}", slowest(&root, d));
            }
            match verdict {
                Verdict::Regressed => regressed.push(format!("{d} ({ratio:.2}x its budget: {:.0} ms against {budget_ms:.0} ms)", *ms)),
                Verdict::Faster => faster.push(d.clone()),
                Verdict::Within => {}
            }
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
            eprintln!("ploceus bench: cannot write {}: {e}", budget_path.display());
            return ExitCode::from(2);
        }
        println!("recorded {} budgets in {} ({:.1} s)", recorded.len(), budget_path.display(), started.elapsed().as_secs_f64());
        return ExitCode::SUCCESS;
    }
    println!(
        "{} designs in {:.1} s (calibration {calib:.1} ms{}): {} regressed, {} faster, {} without a budget, {} failed to build",
        designs.len(),
        started.elapsed().as_secs_f64(),
        core.map(|c| format!(", on core {c}")).unwrap_or_default(),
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
        // Budget: 10 calibration units (200 ms with a 20 ms calibration).
        assert_eq!(judge(10.0, 10.0, 20.0).0, Verdict::Within);
        assert_eq!(judge(10.0, 11.9, 20.0).0, Verdict::Within);
        assert_eq!(judge(10.0, 12.5, 20.0), (Verdict::Regressed, 1.25));
        assert_eq!(judge(10.0, 7.5, 20.0).0, Verdict::Faster);
        // Tiny designs: 2 ms more is noise even at 2x.
        assert_eq!(judge(0.1, 0.2, 20.0).0, Verdict::Within);
    }

    #[test]
    fn budget_file_round_trips() {
        let b = vec![Budget { design: "examples/a.weave".into(), cost: 4.25, ms: 85.0 }, Budget { design: "examples/designs/b.weave".into(), cost: 0.5, ms: 10.0 }];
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
