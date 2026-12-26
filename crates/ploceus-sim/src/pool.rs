//! Independent pieces of a solver's work shared out over threads the program lends (`lend`).
//! Results come in the order of the pieces, so they are the same with threads or without.

use std::sync::{Mutex, OnceLock};

/// Calls its second argument with each of `0..n`, on whatever threads it has.
pub type Run = fn(n: usize, piece: &(dyn Fn(usize) + Sync));

/// Does its third argument, or, while another thread is at the same (by the key), helps that one
/// until the second says that the result is there.
pub type Once = fn(key: [u64; 2], there: &dyn Fn() -> bool, make: &mut dyn FnMut());

static RUN: OnceLock<(Run, Once)> = OnceLock::new();

/// Gives the solvers threads to work on (the first call counts).
pub fn lend(run: Run, once: Once) {
    let _ = RUN.set((run, once));
}

/// `find()`, or `make()` when it has nothing, which leaves its result where `find` finds it. Two
/// threads that need the same at once do not both make it. The result must follow from `key`.
pub(crate) fn once<R>(key: [u64; 2], find: impl Fn() -> Option<R>, make: impl FnOnce() -> R) -> R {
    let Some((_, once)) = RUN.get() else { return find().unwrap_or_else(make) };
    let (out, mut make) = (std::cell::RefCell::new(None), Some(make));
    let there = || {
        let found = find();
        let is = found.is_some();
        if is {
            out.replace(found);
        }
        is
    };
    once(key, &there, &mut || {
        if let Some(make) = make.take() {
            out.replace(Some(make()));
        }
    });
    out.into_inner().expect("found or made")
}

/// Does `f`, with no other thread at such work meanwhile: large meshes take gigabytes each, and one
/// at a time is no slower, as each has all the threads. (Nothing in `f` may wait for a [`once`]
/// begun outside it.)
pub(crate) fn alone<R>(f: impl FnOnce() -> R) -> R {
    once([u64::from_le_bytes(*b"one larg"), u64::from_le_bytes(*b"e solve\0")], || None, f)
}

/// How many processors there are of the fastest kind (all, where they are alike or nobody can say).
pub(crate) fn strong() -> usize {
    static MANY: OnceLock<usize> = OnceLock::new();
    *MANY.get_or_init(|| {
        let all = std::thread::available_parallelism().map_or(1, |n| n.get());
        #[cfg(target_os = "macos")]
        {
            let (mut n, mut size) = (0i32, size_of::<i32>());
            // Safety: the name ends in a nought, and the answer has room for what it is said to have.
            let ok = unsafe { libc::sysctlbyname(c"hw.perflevel0.logicalcpu".as_ptr(), (&raw mut n).cast(), &mut size, std::ptr::null_mut(), 0) };
            if ok == 0 && n > 0 {
                return all.min(n as usize);
            }
        }
        all
    })
}

/// `(0..n).map(f).collect()`.
pub fn map<R: Send>(n: usize, f: impl Fn(usize) -> R + Sync) -> Vec<R> {
    let Some((run, _)) = RUN.get().filter(|_| n > 1) else { return (0..n).map(f).collect() };
    let out: Vec<Mutex<Option<R>>> = (0..n).map(|_| Mutex::new(None)).collect();
    run(n, &|i| *out[i].lock().unwrap() = Some(f(i)));
    out.into_iter().map(|r| r.into_inner().unwrap().expect("each piece is run")).collect()
}

/// As [`map`], for many small pieces: `few` of them at a time.
pub(crate) fn runs<R: Send>(n: usize, few: usize, f: impl Fn(usize) -> R + Sync) -> Vec<R> {
    let out = map(n.div_ceil(few), |k| (k * few..n.min((k + 1) * few)).map(&f).collect::<Vec<R>>());
    out.into_iter().flatten().collect()
}
