//! Hang protection: a time budget for kernel operations.
//!
//! A caller runs an operation inside [`within`]; the kernel's long loops (marching, boolean
//! face pairs and face rebuilding, blend passes, offset rounds) call [`over`] as they go and
//! stop early once the budget is spent. `within` then reports the stop, with the stage that
//! noticed it, and the caller turns the operation's result into a refusal that says so,
//! instead of the build spinning. Worker threads started by [`crate::par::map`] share the
//! budget of the thread that started them.
//!
//! Outside `within` there is no budget: [`over`] is always false, so tests and tools that
//! call the kernel directly behave as before.

use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// The budget a [`within`] scope runs under, shared by every thread working for it.
#[derive(Debug)]
pub struct State {
    deadline: Instant,
    limit: Duration,
    tripped: AtomicBool,
    stage: Mutex<Option<&'static str>>,
    steps: AtomicU64,
    /// Set from outside when nobody wants the result any more ([`crate::par::offer`]).
    stop: Option<Arc<AtomicBool>>,
}

thread_local! {
    static CURRENT: RefCell<Option<Arc<State>>> = const { RefCell::new(None) };
}

/// Why an operation stopped: it ran out of time while in `stage`.
#[derive(Clone, Debug, PartialEq)]
pub struct Stop {
    pub limit: Duration,
    pub stage: &'static str,
    pub elapsed: Duration,
}

impl Stop {
    /// A refusal that says what ran out of time and what to change.
    pub fn error(&self, what: &str) -> crate::KernelError {
        crate::KernelError::new(format!(
            "{what} stopped after {} (its time budget is {}) while {}: it was not finished",
            span(self.elapsed),
            span(self.limit),
            self.stage
        )).stage(crate::Stage::Budget).kind(crate::FaultKind::Budget)
        .num("elapsed s", self.elapsed.as_secs_f64())
        .num("budget s", self.limit.as_secs_f64())
        .consequence(format!("stopped while {}", self.stage))
        .hint("simplify what this line works on (fewer edges or copies, a larger size where faces nearly touch), split it into several lines, or raise the budget with PLOCEUS_FEATURE_BUDGET_S")
    }
}

/// A duration in words: whole milliseconds under a second, else seconds ("40 ms", "60 s",
/// "1.5 s").
pub fn span(d: Duration) -> String {
    let s = d.as_secs_f64();
    if s < 1.0 {
        format!("{:.0} ms", s * 1e3)
    } else if (s - s.round()).abs() < 0.05 {
        format!("{:.0} s", s)
    } else {
        format!("{s:.1} s")
    }
}

/// Run `f` with at most `limit` to spend. Returns its result and, if the budget ran out while
/// it ran, why. A scope inside another keeps the earlier of the two deadlines.
pub fn within<R>(limit: Duration, f: impl FnOnce() -> R) -> (R, Option<Stop>) {
    let start = Instant::now();
    let outer = current();
    let deadline = match &outer {
        Some(o) => o.deadline.min(start + limit),
        None => start + limit,
    };
    let limit = deadline.saturating_duration_since(start);
    let stop = outer.as_ref().and_then(|o| o.stop.clone());
    let state = Arc::new(State { deadline, limit, tripped: AtomicBool::new(false), stage: Mutex::new(None), steps: AtomicU64::new(0), stop });
    let _guard = Enter::new(Some(state.clone()));
    let r = f();
    let stop = state.tripped.load(Ordering::Relaxed).then(|| Stop {
        limit,
        stage: state.stage.lock().ok().and_then(|s| *s).unwrap_or("working"),
        elapsed: start.elapsed(),
    });
    // A nested scope that ran out spends the outer one too (they share the deadline).
    if stop.is_some()
        && let Some(o) = &outer
        && Instant::now() >= o.deadline
    {
        o.trip("working");
    }
    (r, stop)
}

/// The budget of this thread, to hand to worker threads ([`Enter`]).
pub fn current() -> Option<Arc<State>> {
    CURRENT.with(|c| c.borrow().clone())
}

/// Puts a budget on this thread (a worker's: see [`crate::par`]).
pub(crate) fn set(s: Option<Arc<State>>) {
    CURRENT.with(|c| *c.borrow_mut() = s);
}

/// Puts a budget on this thread until dropped (and restores the one before).
pub struct Enter {
    prev: Option<Arc<State>>,
}

impl Enter {
    pub fn new(s: Option<Arc<State>>) -> Enter {
        Enter { prev: CURRENT.with(|c| c.replace(s)) }
    }
}

impl Drop for Enter {
    fn drop(&mut self) {
        let prev = self.prev.take();
        CURRENT.with(|c| *c.borrow_mut() = prev);
    }
}

impl State {
    fn trip(&self, stage: &'static str) {
        if !self.tripped.swap(true, Ordering::Relaxed)
            && let Ok(mut s) = self.stage.lock()
        {
            *s = Some(stage);
        }
    }
    /// A budget of no time limit (a day) that ends when `stop` is set.
    pub(crate) fn until(stop: Arc<AtomicBool>) -> State {
        let limit = Duration::from_secs(86_400);
        State { deadline: Instant::now() + limit, limit, tripped: AtomicBool::new(false), stage: Mutex::new(None), steps: AtomicU64::new(0), stop: Some(stop) }
    }
    fn stopped(&self) -> bool {
        self.stop.as_ref().is_some_and(|s| s.load(Ordering::Relaxed))
    }
    fn check(&self, stage: &'static str) -> bool {
        if self.tripped.load(Ordering::Relaxed) {
            return true;
        }
        if self.stopped() {
            self.trip(stage);
            return true;
        }
        // The clock is read every 16 steps: cheap enough for inner loops.
        let n = self.steps.fetch_add(1, Ordering::Relaxed);
        if n % 16 == 0 && Instant::now() >= self.deadline {
            self.trip(stage);
            return true;
        }
        false
    }
}

/// True once the current budget is spent (always false outside [`within`]). Long loops call
/// it with what they are doing and stop when it says so; the first stage to notice is the
/// one reported.
pub fn over(stage: &'static str) -> bool {
    CURRENT.with(|c| c.borrow().as_ref().is_some_and(|s| s.check(stage)))
}

/// `Err` once the budget is spent: for operations that return `Result<_, KernelError>`.
pub fn guard(stage: &'static str) -> Result<(), crate::KernelError> {
    if over(stage) {
        let (limit, elapsed) = CURRENT.with(|c| {
            c.borrow().as_ref().map_or((Duration::ZERO, Duration::ZERO), |s| (s.limit, s.limit + Instant::now().saturating_duration_since(s.deadline)))
        });
        return Err(Stop { limit, stage, elapsed }.error("the operation"));
    }
    Ok(())
}

/// Whether the current budget has run out, without counting a step.
pub fn spent() -> bool {
    CURRENT.with(|c| c.borrow().as_ref().is_some_and(|s| s.tripped.load(Ordering::Relaxed) || s.stopped()))
}

thread_local! {
    static FEATURE_LIMIT: std::cell::Cell<Option<Duration>> = const { std::cell::Cell::new(None) };
}

/// Run `f` with feature lines on this thread budgeted `limit` (overrides the environment; for
/// tools and tests that want a tighter or looser budget).
pub fn with_feature_limit<R>(limit: Duration, f: impl FnOnce() -> R) -> R {
    let prev = FEATURE_LIMIT.with(|c| c.replace(Some(limit)));
    struct Restore(Option<Duration>);
    impl Drop for Restore {
        fn drop(&mut self) {
            FEATURE_LIMIT.with(|c| c.set(self.0));
        }
    }
    let _r = Restore(prev);
    f()
}

/// The time budget for one feature line: set by [`with_feature_limit`], else
/// `PLOCEUS_FEATURE_BUDGET_S` seconds (fractions allowed), else ten minutes: only what hangs is to
/// end by it.
pub fn feature_limit() -> Duration {
    if let Some(d) = FEATURE_LIMIT.with(|c| c.get()) {
        return d;
    }
    std::env::var("PLOCEUS_FEATURE_BUDGET_S")
        .ok()
        .and_then(|s| s.trim().parse::<f64>().ok())
        .filter(|s| s.is_finite() && *s > 0.0)
        .map_or(Duration::from_secs(600), Duration::from_secs_f64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_budget_never_stops() {
        assert!(!over("x"));
        assert!(guard("x").is_ok());
    }

    #[test]
    fn a_spinning_loop_stops_with_its_stage() {
        let t = Instant::now();
        let (n, stop) = within(Duration::from_millis(30), || {
            let mut n = 0u64;
            while !over("spinning in a test") {
                n += 1;
            }
            n
        });
        assert!(n > 0);
        let stop = stop.expect("stopped");
        assert_eq!(stop.stage, "spinning in a test");
        assert!(t.elapsed() < Duration::from_millis(500));
        let e = stop.error("the test");
        assert!(e.message.contains("time budget") && e.message.contains("spinning in a test"), "{e}");
        assert!(!over("x"), "the budget ends with its scope");
    }

    #[test]
    fn inner_scope_keeps_the_earlier_deadline_and_workers_share_it() {
        let (_, stop) = within(Duration::from_millis(20), || {
            let (_, inner) = within(Duration::from_secs(100), || {
                let items: Vec<u32> = (0..4).collect();
                crate::par::map(&items, |_| while !over("worker") {});
            });
            assert!(inner.is_some());
        });
        assert!(stop.is_some());
    }

    #[test]
    fn spans_read_in_ms_or_s() {
        assert_eq!(span(Duration::from_millis(2)), "2 ms");
        assert_eq!(span(Duration::from_secs(60)), "60 s");
        assert_eq!(span(Duration::from_millis(1500)), "1.5 s");
    }

    #[test]
    fn a_quick_operation_is_not_stopped() {
        let (v, stop) = within(Duration::from_secs(5), || 2 + 2);
        assert_eq!(v, 4);
        assert!(stop.is_none());
    }
}
