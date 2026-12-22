//! Where a build's time went: `PLOCEUS_TIMES=1 ploceus build F.weave` prints every phase,
//! feature and check that took a millisecond or more, slowest first, on stderr.
//!
//! Wall-clock time on the thread that ran it. Off (one flag read) unless asked for.

use std::sync::{LazyLock, Mutex};
use std::time::Instant;

static ON: LazyLock<bool> = LazyLock::new(|| std::env::var_os("PLOCEUS_TIMES").is_some_and(|v| v != "0"));
static ROWS: Mutex<Vec<(String, f64)>> = Mutex::new(Vec::new());

thread_local! {
    static LAST: std::cell::Cell<Option<Instant>> = const { std::cell::Cell::new(None) };
}

fn add(name: String, from: Instant) {
    ROWS.lock().unwrap().push((name, from.elapsed().as_secs_f64() * 1e3));
}

/// Runs `f`, counted under `name`.
pub fn timed<R>(name: impl FnOnce() -> String, f: impl FnOnce() -> R) -> R {
    if !*ON || crate::par::is_spare() {
        return f();
    }
    let start = Instant::now();
    let r = f();
    add(name(), start);
    r
}

/// Ends a phase: the time since this thread's last `lap` is counted under `name` (the first
/// call, with an empty name, only starts the clock).
pub fn lap(name: &str) {
    if !*ON || crate::par::is_spare() {
        return;
    }
    let now = Instant::now();
    if let Some(from) = LAST.with(|l| l.replace(Some(now))).filter(|_| !name.is_empty()) {
        add(name.to_string(), from);
    }
}

/// What was counted so far (name, ms), forgotten here.
pub fn take() -> Vec<(String, f64)> {
    std::mem::take(&mut *ROWS.lock().unwrap())
}

/// Prints what was counted so far, and forgets it.
pub fn report() {
    if !*ON {
        return;
    }
    let mut rows = take();
    rows.sort_by(|a, b| b.1.total_cmp(&a.1));
    eprintln!("times (ms; phases contain their features and checks):");
    for (name, ms) in rows.iter().filter(|r| r.1 >= 1.0) {
        eprintln!("{ms:9.1}  {name}");
    }
}
