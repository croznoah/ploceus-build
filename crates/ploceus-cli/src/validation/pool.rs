//! Builds in child processes, many at once, each with a time cap.

use super::outcome::{Outcome, Status, one_line};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

/// One build of `design` (with `--set` values) in a fresh `ploceus classify` process: one
/// thread (`PLOCEUS_THREADS=1`, so many run side by side), no rebuild history and no
/// simulation cache on disk (every run is cold and repeats exactly). Stopped after
/// `cap`. Returns the outcome and the wall time (ms).
pub fn build(exe: &Path, design: &Path, sets: &[(String, f64)], meshes: bool, cap: Duration) -> (Outcome, f64) {
    build_with(exe, design, sets, meshes, cap, &[])
}

/// As `build`, with more `ploceus classify` options (`--verify-fixes`).
pub fn build_with(exe: &Path, design: &Path, sets: &[(String, f64)], meshes: bool, cap: Duration, extra: &[&str]) -> (Outcome, f64) {
    let (o, wall, _) = build_full(exe, design, sets, meshes, cap, extra);
    (o, wall)
}

/// As `build`, with more `ploceus classify` arguments (`--parts`, `--after <file>`,
/// `--verify-fixes`); also returns the child's whole output.
pub fn build_full<S: AsRef<std::ffi::OsStr>>(exe: &Path, design: &Path, sets: &[(String, f64)], meshes: bool, cap: Duration, extra: &[S]) -> (Outcome, f64, String) {
    let mut cmd = Command::new(exe);
    cmd.arg("classify").arg(design).args(extra);
    for (n, v) in sets {
        cmd.arg("--set").arg(format!("{n}={v}"));
    }
    if !meshes {
        cmd.arg("--no-mesh");
    }
    cmd.env("PLOCEUS_THREADS", "1").env("PLOCEUS_NO_HISTORY", "1").env("PLOCEUS_SIM_CACHE", "off").env_remove("RUST_BACKTRACE").env(super::outcome::CAP_ENV, format!("{:.1}", cap.as_secs_f64() + 5.0)).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let t0 = Instant::now();
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => return (Outcome::new(Status::Crashed, format!("cannot start {}: {e}", exe.display())), 0.0, String::new()),
    };
    // Drain both pipes on their own threads so a chatty child never blocks on a full pipe.
    let mut so = child.stdout.take().unwrap();
    let mut se = child.stderr.take().unwrap();
    let ro = std::thread::spawn(move || {
        let mut s = String::new();
        let _ = std::io::Read::read_to_string(&mut so, &mut s);
        s
    });
    let re = std::thread::spawn(move || {
        let mut s = String::new();
        let _ = std::io::Read::read_to_string(&mut se, &mut s);
        s
    });
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break Some(s),
            Ok(None) if t0.elapsed() > cap => {
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(5)),
            Err(_) => break None,
        }
    };
    let wall = t0.elapsed().as_secs_f64() * 1e3;
    let (out, err) = (ro.join().unwrap_or_default(), re.join().unwrap_or_default());
    let Some(status) = status else {
        let mut o = Outcome::new(Status::Timeout, format!("still building after {:.0} s: stopped", cap.as_secs_f64()));
        o.ms = wall;
        return (o, wall, out);
    };
    match Outcome::parse(&out) {
        Some(o) => (o, wall, out),
        None => {
            let why = err.lines().find(|l| l.contains("panicked")).map(str::to_string).unwrap_or_else(|| err.lines().last().unwrap_or("").to_string());
            let mut o = Outcome::new(Status::Crashed, one_line(&format!("exit {status}: {why}")));
            o.ms = wall;
            (o, wall, out)
        }
    }
}

/// `f` over `items` on `jobs` threads, results in order. `note` is called after each item
/// with how many are done (for progress lines).
pub fn map<T: Sync, R: Send>(items: &[T], jobs: usize, f: impl Fn(&T) -> R + Sync, note: impl Fn(usize, &T, &R) + Sync) -> Vec<R> {
    let next = AtomicUsize::new(0);
    let done = AtomicUsize::new(0);
    let out: Mutex<Vec<Option<R>>> = Mutex::new((0..items.len()).map(|_| None).collect());
    std::thread::scope(|s| {
        for _ in 0..jobs.max(1) {
            s.spawn(|| {
                loop {
                    let k = next.fetch_add(1, Ordering::Relaxed);
                    let Some(it) = items.get(k) else { break };
                    let r = f(it);
                    let n = done.fetch_add(1, Ordering::Relaxed) + 1;
                    note(n, it, &r);
                    out.lock().unwrap()[k] = Some(r);
                }
            });
        }
    });
    out.into_inner().unwrap().into_iter().map(|r| r.expect("every item ran")).collect()
}

/// Worker count: `--jobs n`, else the cores less one (at least 1).
pub fn jobs(args: &[String]) -> usize {
    super::flag(args, "--jobs").and_then(|s| s.parse().ok()).unwrap_or_else(|| std::thread::available_parallelism().map_or(2, |n| n.get().saturating_sub(1).max(1)))
}

/// The `ploceus` executable to start builds with: this one. On Linux `/proc/self/exe`, which
/// stays this very binary when `cargo build` replaces the file mid-run (every build of a run
/// is by the same code).
pub fn exe() -> std::path::PathBuf {
    let own = std::path::Path::new("/proc/self/exe");
    if own.exists() {
        return own.to_path_buf();
    }
    std::env::current_exe().unwrap_or_else(|_| "ploceus".into())
}
