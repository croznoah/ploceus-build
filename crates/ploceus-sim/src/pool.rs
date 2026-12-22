//! Independent pieces of a solver's work shared out over threads the program lends (`lend`).
//! Results come in the order of the pieces, so they are the same with threads or without.

use std::sync::{Mutex, OnceLock};

/// Calls its second argument with each of `0..n`, on whatever threads it has.
pub type Run = fn(n: usize, piece: &(dyn Fn(usize) + Sync));

static RUN: OnceLock<Run> = OnceLock::new();

/// Gives the solvers threads to work on (the first call counts).
pub fn lend(run: Run) {
    let _ = RUN.set(run);
}

/// `(0..n).map(f).collect()`.
pub(crate) fn map<R: Send>(n: usize, f: impl Fn(usize) -> R + Sync) -> Vec<R> {
    let Some(run) = RUN.get().filter(|_| n > 1) else { return (0..n).map(f).collect() };
    let out: Vec<Mutex<Option<R>>> = (0..n).map(|_| Mutex::new(None)).collect();
    run(n, &|i| *out[i].lock().unwrap() = Some(f(i)));
    out.into_iter().map(|r| r.into_inner().unwrap().expect("each piece is run")).collect()
}
