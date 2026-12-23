//! Where a build's time went: `PLOCEUS_TIMES=1 ploceus build F.weave` prints every phase,
//! feature and check that took a millisecond or more, slowest first, on stderr.
//!
//! Wall-clock time on the thread that ran it. Off (one flag read) unless asked for.
//!
//! [`follow`] also keeps what is running now, on every thread, for a command that has to say
//! what it was doing when its time runs out ([`running`]).

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{LazyLock, Mutex};
use std::time::Instant;

static ON: LazyLock<bool> = LazyLock::new(|| std::env::var_os("PLOCEUS_TIMES").is_some_and(|v| v != "0"));
static ROWS: Mutex<Vec<(String, f64)>> = Mutex::new(Vec::new());

/// Whether what runs is followed, and what runs now: a number for each, its name, since when.
static FOLLOWED: AtomicBool = AtomicBool::new(false);
static NEXT: AtomicU64 = AtomicU64::new(0);
static RUNNING: Mutex<Vec<(u64, String, Instant)>> = Mutex::new(Vec::new());
/// The last phase that ended.
static PHASE: Mutex<Option<String>> = Mutex::new(None);

/// From now on keep what is running, for [`running`].
pub fn follow() {
    FOLLOWED.store(true, Ordering::Relaxed);
}

pub fn followed() -> bool {
    FOLLOWED.load(Ordering::Relaxed)
}

/// Something that runs until this is dropped.
pub struct Doing(Option<u64>);

impl Drop for Doing {
    fn drop(&mut self) {
        if let Some(n) = self.0 {
            RUNNING.lock().unwrap_or_else(|e| e.into_inner()).retain(|r| r.0 != n);
        }
    }
}

/// Say what runs from here on, until the result is dropped (nothing unless followed).
pub fn doing(name: impl FnOnce() -> String) -> Doing {
    if !followed() {
        return Doing(None);
    }
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    RUNNING.lock().unwrap_or_else(|e| e.into_inner()).push((n, name(), Instant::now()));
    Doing(Some(n))
}

/// What runs now (its name and for how many ms), the longest first, and the last phase ended.
pub fn running() -> (Vec<(String, f64)>, Option<String>) {
    let mut rows: Vec<(String, f64)> = RUNNING.lock().unwrap_or_else(|e| e.into_inner()).iter().map(|r| (r.1.clone(), r.2.elapsed().as_secs_f64() * 1e3)).collect();
    rows.sort_by(|a, b| b.1.total_cmp(&a.1));
    (rows, PHASE.lock().unwrap_or_else(|e| e.into_inner()).clone())
}

thread_local! {
    static LAST: std::cell::Cell<Option<Instant>> = const { std::cell::Cell::new(None) };
}

fn add(name: String, from: Instant) {
    ROWS.lock().unwrap().push((name, from.elapsed().as_secs_f64() * 1e3));
}

/// Runs `f`, counted under `name`.
pub fn timed<R>(name: impl FnOnce() -> String, f: impl FnOnce() -> R) -> R {
    let count = (*ON || followed()) && !crate::par::is_spare();
    if !count && !followed() {
        return f();
    }
    let name = name();
    let _doing = doing(|| name.clone());
    let start = Instant::now();
    let r = f();
    if count {
        add(name, start);
    }
    r
}

/// Ends a phase: the time since this thread's last `lap` is counted under `name` (the first
/// call, with an empty name, only starts the clock).
pub fn lap(name: &str) {
    if !(*ON || followed()) || crate::par::is_spare() {
        return;
    }
    if followed() {
        *PHASE.lock().unwrap_or_else(|e| e.into_inner()) = (!name.is_empty()).then(|| name.to_string());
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
