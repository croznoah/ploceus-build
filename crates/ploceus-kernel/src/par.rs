//! Independent pieces of work on all cores, with results in input order (so a parallel
//! run gives exactly what a sequential one does). `PLOCEUS_THREADS=1` runs everything on the
//! calling thread.

use std::cell::Cell;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicUsize, Ordering};

thread_local! {
    /// `with_threads` on this thread: overrides `PLOCEUS_THREADS` for the work it runs.
    static LOCAL: Cell<Option<usize>> = const { Cell::new(None) };
}

/// Runs `f` with `n` worker threads for every `map` it makes on this thread (1: all on this
/// thread), whatever `PLOCEUS_THREADS` says. The metamorphic fuzz uses it to check that a
/// result does not depend on how many threads built it.
pub fn with_threads<R>(n: usize, f: impl FnOnce() -> R) -> R {
    let was = LOCAL.with(|l| l.replace(Some(n.max(1))));
    struct Back(Option<usize>);
    impl Drop for Back {
        fn drop(&mut self) {
            LOCAL.with(|l| l.set(self.0));
        }
    }
    let _back = Back(was);
    f()
}

/// Worker threads to use: `with_threads` on this thread, else `PLOCEUS_THREADS`, else the
/// machine's cores (at most 8).
pub fn threads() -> usize {
    if let Some(n) = LOCAL.with(Cell::get) {
        return n;
    }
    static N: OnceLock<usize> = OnceLock::new();
    *N.get_or_init(|| {
        std::env::var("PLOCEUS_THREADS")
            .ok()
            .and_then(|s| s.parse().ok())
            .unwrap_or_else(|| std::thread::available_parallelism().map_or(1, |n| n.get()).min(8))
            .max(1)
    })
}

/// `items.iter().map(f).collect()`, the items shared out among threads as they finish.
pub fn map<T: Sync, R: Send>(items: &[T], f: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let n = threads().min(items.len());
    if n <= 1 {
        return items.iter().map(f).collect();
    }
    let next = AtomicUsize::new(0);
    // Workers spend the caller's time budget (hang protection).
    let budget = crate::budget::current();
    // A map inside a worker shares its caller's threads instead of starting as many again.
    let each = (threads() / n).max(1);
    // So do `pair_cache::cold` (each worker reads its own thread's flag).
    let cold = crate::pair_cache::is_cold();
    let mut parts: Vec<Vec<(usize, R)>> = std::thread::scope(|s| {
        let workers: Vec<_> = (0..n)
            .map(|_| {
                s.spawn(|| {
                    LOCAL.with(|l| l.set(Some(each)));
                    let _budget = crate::budget::Enter::new(budget.clone());
                    crate::pair_cache::set_cold(cold);
                    let mut out = Vec::new();
                    loop {
                        let i = next.fetch_add(1, Ordering::Relaxed);
                        if i >= items.len() {
                            break;
                        }
                        out.push((i, f(&items[i])));
                    }
                    out
                })
            })
            .collect();
        workers.into_iter().map(|w| w.join().unwrap_or_else(|e| std::panic::resume_unwind(e))).collect()
    });
    let mut slots: Vec<Option<R>> = (0..items.len()).map(|_| None).collect();
    for (i, r) in parts.drain(..).flatten() {
        slots[i] = Some(r);
    }
    slots.into_iter().map(|r| r.expect("every item mapped")).collect()
}
