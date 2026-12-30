//! Independent pieces of work on all cores, with results in input order (so a parallel
//! run gives exactly what a sequential one does). `PLOCEUS_THREADS=1` runs everything on the
//! calling thread.
//!
//! The threads are started once and kept. A [`map`] puts its items up for them and works
//! through them itself; a thread that waits for the last of its items meanwhile helps with
//! work made by those items, and with nothing else, so what a build waits for is never held
//! up by something unrelated. An item runs with the caller's settings (its time budget, the
//! flags the kernel keeps per thread: [`Settings`]) wherever it runs.

use std::any::Any;
use std::cell::Cell;
use std::mem::MaybeUninit;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock};

thread_local! {
    /// `with_threads` on this thread: overrides `PLOCEUS_THREADS` for the work it runs.
    static LOCAL: Cell<Option<usize>> = const { Cell::new(None) };
    /// The job whose item this thread is running.
    static INSIDE: Cell<*const Job> = const { Cell::new(std::ptr::null()) };
    /// This thread is doing spare work ([`offer`]).
    static SPARE: Cell<bool> = const { Cell::new(false) };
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

/// What an item reads of the thread that asked for it.
struct Settings {
    threads: Option<usize>,
    budget: Option<Arc<crate::budget::State>>,
    cold: bool,
    blends: crate::settings::fit::Flags,
    ends: bool,
    runs_out: bool,
    cut_off: bool,
    cut_offs: crate::settings::cuts::CutOffs,
    chords: bool,
    carries: crate::settings::carry::How,
    depth: u32,
    spare: bool,
}

impl Settings {
    fn here() -> Settings {
        Settings {
            threads: LOCAL.with(Cell::get),
            budget: crate::budget::current(),
            cold: crate::pair_cache::is_cold(),
            blends: crate::settings::fit::flags(),
            ends: crate::settings::ends::on(),
            runs_out: crate::settings::cuts::runs_out(),
            cut_off: crate::settings::cuts::leaves_cut_off(),
            cut_offs: crate::settings::cuts::cut_offs(),
            chords: crate::uvpoly::chords(),
            carries: crate::settings::carry::how(),
            depth: crate::capture::depth(),
            spare: SPARE.with(Cell::get),
        }
    }
    fn set(self) -> Settings {
        let was = Settings::here();
        LOCAL.with(|l| l.set(self.threads));
        crate::budget::set(self.budget);
        crate::pair_cache::set_cold(self.cold);
        crate::settings::fit::set_flags(self.blends);
        crate::settings::ends::set(self.ends);
        crate::settings::cuts::set_runs_out(self.runs_out);
        crate::settings::cuts::set_leaves_cut_off(self.cut_off);
        crate::settings::cuts::set_cut_offs(self.cut_offs);
        crate::uvpoly::set_chords(self.chords);
        crate::settings::carry::set(self.carries);
        crate::capture::set_depth(self.depth);
        SPARE.with(|s| s.set(self.spare));
        was
    }
    fn again(&self) -> Settings {
        Settings { threads: self.threads, budget: self.budget.clone(), cold: self.cold, blends: self.blends, ends: self.ends, runs_out: self.runs_out, cut_off: self.cut_off, cut_offs: self.cut_offs.clone(), chords: self.chords, carries: self.carries, depth: self.depth, spare: self.spare }
    }
}

/// Items put up for the threads. It stands on its owner's stack: the owner takes it off the
/// board and waits for every thread inside before it goes on.
struct Job {
    run: unsafe fn(*const (), usize),
    data: *const (),
    len: usize,
    next: AtomicUsize,
    /// Threads working on it besides its owner, and the most there may be.
    inside: AtomicUsize,
    most: usize,
    /// The job whose item made this one.
    parent: *const Job,
    settings: Settings,
    failed: Mutex<Option<Box<dyn Any + Send>>>,
}

impl Job {
    /// Whether `of` is this job's maker, or its maker's, and so on.
    ///
    /// # Safety
    /// The job is on the board: its owner, and so every owner above it, is still waiting.
    unsafe fn is_under(&self, of: *const Job) -> bool {
        let mut at = self.parent;
        while !at.is_null() {
            if std::ptr::eq(at, of) {
                return true;
            }
            at = unsafe { (*at).parent };
        }
        false
    }
    /// Takes items until none are left.
    fn work(&self) {
        let was = INSIDE.with(|i| i.replace(self));
        let done = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            loop {
                // Many items: a few at a time, fewer as they run out.
                let left = self.len.saturating_sub(self.next.load(Ordering::Relaxed));
                let take = (left / (4 * (self.most + 1))).max(1);
                let from = self.next.fetch_add(take, Ordering::Relaxed);
                if from >= self.len {
                    break;
                }
                for i in from..(from + take).min(self.len) {
                    // SAFETY: each index is taken once, and `data` outlives the job.
                    unsafe { (self.run)(self.data, i) };
                }
            }
        }));
        INSIDE.with(|i| i.set(was));
        if let Err(e) = done {
            self.next.store(self.len, Ordering::Relaxed);
            self.failed.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert(e);
        }
    }
}

#[derive(Clone, Copy)]
struct OnBoard(*const Job);
// SAFETY: jobs are reached through the board only while their owners wait (see `Job`).
unsafe impl Send for OnBoard {}

/// A piece of spare work.
pub type Spare = Box<dyn FnOnce() + Send>;

struct Source {
    next: Box<dyn Fn() -> Option<Spare> + Send + Sync>,
    stop: Arc<AtomicBool>,
}

/// Spare work on offer until this is dropped: see [`offer`].
pub struct Offer(Arc<Source>);

/// Offers work that is worth doing early if a thread has nothing else to do: `next` gives a
/// thread the next piece of it, if there is one now. What it is worth must be in what it
/// remembers (results kept by content): nobody waits for it or sees its answer, and a piece
/// may be cut short at any point once the offer is gone, as when a time budget runs out.
/// `None` with one thread.
pub fn offer(next: impl Fn() -> Option<Spare> + Send + Sync + 'static) -> Option<Offer> {
    let n = threads();
    if n <= 1 || SPARE.with(Cell::get) || crate::capture::on() {
        return None;
    }
    let s = Arc::new(Source { next: Box::new(next), stop: Arc::new(AtomicBool::new(false)) });
    let mut b = POOL.lock();
    POOL.hire(&mut b, n - 1);
    b.spare.push(s.clone());
    drop(b);
    POOL.wake_all();
    Some(Offer(s))
}

impl Drop for Offer {
    fn drop(&mut self) {
        self.0.stop.store(true, Ordering::Relaxed);
        POOL.lock().spare.retain(|s| !Arc::ptr_eq(s, &self.0));
    }
}

/// Whether this thread is doing spare work.
pub fn is_spare() -> bool {
    SPARE.with(Cell::get)
}

#[derive(Default)]
struct Board {
    jobs: Vec<OnBoard>,
    workers: usize,
    spare: Vec<Arc<Source>>,
}

struct Pool {
    board: Mutex<Board>,
    /// Counts what happened (a job put up, a job's last thread gone): what a waiting thread
    /// watches for a moment before it goes to sleep.
    news: AtomicUsize,
    idle: Condvar,
    sleeping: AtomicUsize,
    owners: Condvar,
    waiting: AtomicUsize,
}

static POOL: Pool = Pool {
    board: Mutex::new(Board { jobs: Vec::new(), workers: 0, spare: Vec::new() }),
    news: AtomicUsize::new(0),
    idle: Condvar::new(),
    sleeping: AtomicUsize::new(0),
    owners: Condvar::new(),
    waiting: AtomicUsize::new(0),
};

/// How often a thread with nothing to do looks again before it sleeps (some 20 µs).
const LOOKS: usize = 600;

impl Pool {
    fn lock(&self) -> std::sync::MutexGuard<'_, Board> {
        self.board.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Joins the first job put up that has items left and room (`under`: of those made by
    /// that job's items).
    fn join(&self, under: Option<*const Job>) -> Option<OnBoard> {
        let b = self.lock();
        let open = |j: &&OnBoard, spare: bool| {
            // SAFETY: on the board, under its lock.
            let job = unsafe { &*j.0 };
            job.settings.spare == spare && job.next.load(Ordering::Relaxed) < job.len && job.inside.load(Ordering::Relaxed) < job.most && under.is_none_or(|u| unsafe { job.is_under(u) })
        };
        // (What somebody waits for first.)
        let j = *b.jobs.iter().find(|j| open(j, false)).or_else(|| b.jobs.iter().find(|j| open(j, true)))?;
        // SAFETY: as above; counted inside, it stays until `help` leaves it.
        unsafe { (*j.0).inside.fetch_add(1, Ordering::Relaxed) };
        Some(j)
    }

    /// Works on a job joined.
    fn help(&self, j: OnBoard) {
        // SAFETY: joined, so its owner waits for this thread to leave.
        let job = unsafe { &*j.0 };
        let was = job.settings.again().set();
        job.work();
        was.set();
        // The owner may go on (and the job be gone) from here.
        if job.inside.fetch_sub(1, Ordering::Release) == 1 {
            self.tell();
        }
    }

    /// Looks for news since `seen` for a moment.
    fn watch(&self, seen: usize) -> bool {
        for _ in 0..LOOKS {
            if self.news.load(Ordering::SeqCst) != seen {
                return true;
            }
            std::hint::spin_loop();
        }
        false
    }

    fn worker(&self) {
        loop {
            let seen = self.news.load(Ordering::SeqCst);
            if let Some(j) = self.join(None) {
                // One woken wakes the next while there is more to do.
                if self.sleeping.load(Ordering::SeqCst) > 0 && unsafe { (*j.0).next.load(Ordering::Relaxed) + 1 < (*j.0).len } {
                    self.idle.notify_one();
                }
                self.help(j);
                continue;
            }
            if self.spare_work() || self.watch(seen) {
                continue;
            }
            let b = self.lock();
            self.sleeping.fetch_add(1, Ordering::SeqCst);
            if self.news.load(Ordering::SeqCst) == seen {
                drop(self.idle.wait(b).unwrap_or_else(|e| e.into_inner()));
            }
            self.sleeping.fetch_sub(1, Ordering::SeqCst);
        }
    }

    /// Does one piece of spare work, if any is on offer.
    fn spare_work(&self) -> bool {
        let from: Vec<Arc<Source>> = self.lock().spare.clone();
        let Some((s, piece)) = from.iter().find_map(|s| (s.next)().map(|p| (s, p))) else { return false };
        let spare = Settings { budget: Some(Arc::new(crate::budget::State::until(s.stop.clone()))), spare: true, ..Settings::here() };
        let was = spare.set();
        // (What it panics over, the build will meet itself.)
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(piece));
        was.set();
        true
    }

    fn wake_all(&self) {
        self.news.fetch_add(1, Ordering::SeqCst);
        if self.sleeping.load(Ordering::SeqCst) > 0 {
            let _b = self.lock();
            self.idle.notify_all();
        }
    }

    /// Sees to it that there are `n` threads.
    fn hire(&self, b: &mut Board, n: usize) {
        while b.workers < n {
            b.workers += 1;
            let made = std::thread::Builder::new().name("ploceus".into()).stack_size(16 << 20).spawn(|| POOL.worker());
            if made.is_err() {
                break;
            }
        }
    }

    fn put_up(&self, job: &Job) {
        let mut b = self.lock();
        self.hire(&mut b, job.most);
        b.jobs.push(OnBoard(job));
        // (Under the lock: a thread about to sleep has looked at the news under it.)
        self.news.fetch_add(1, Ordering::SeqCst);
        drop(b);
        if self.sleeping.load(Ordering::SeqCst) > 0 {
            self.idle.notify_one();
        }
        if self.waiting.load(Ordering::SeqCst) > 0 {
            self.owners.notify_all();
        }
    }

    /// Takes the job off the board and waits until no thread is inside, helping with what its
    /// items made meanwhile.
    fn finish(&self, job: &Job) {
        self.lock().jobs.retain(|j| !std::ptr::eq(j.0, job));
        self.wait(job, || job.inside.load(Ordering::Acquire) == 0);
    }

    /// Waits until `done`, helping with what was made under `job` (looked at only as an
    /// address) meanwhile.
    fn wait(&self, job: *const Job, done: impl Fn() -> bool) {
        loop {
            let seen = self.news.load(Ordering::SeqCst);
            if done() {
                return;
            }
            if let Some(j) = self.join(Some(job)) {
                self.help(j);
                continue;
            }
            if self.watch(seen) {
                continue;
            }
            let b = self.lock();
            self.waiting.fetch_add(1, Ordering::SeqCst);
            if self.news.load(Ordering::SeqCst) == seen && !done() {
                // (A time budget may run out with no news.)
                drop(self.owners.wait_timeout(b, std::time::Duration::from_millis(50)).unwrap_or_else(|e| e.into_inner()));
            }
            self.waiting.fetch_sub(1, Ordering::SeqCst);
        }
    }

    /// Something waited for is there.
    fn tell(&self) {
        self.news.fetch_add(1, Ordering::SeqCst);
        if self.waiting.load(Ordering::SeqCst) > 0 {
            let _b = self.lock();
            self.owners.notify_all();
        }
    }
}

/// Results being worked out, by what they are of: a thread that needs one another thread is
/// at waits for it, helping, instead of working it out twice.
pub struct Doing(Mutex<Vec<((u64, u64), Arc<Slot>)>>);

struct Slot {
    done: AtomicBool,
    by: std::thread::ThreadId,
    /// Where the job that stands for this work is: what it puts up is under it.
    mark: usize,
}

static WAITS: std::sync::OnceLock<fn(bool)> = std::sync::OnceLock::new();

/// Tells `f`, on the thread it is about, that it begins to wait for what another is at (`true`),
/// and that it has it (the first call counts).
pub fn on_wait(f: fn(bool)) {
    let _ = WAITS.set(f);
}

struct Waits;
impl Waits {
    fn begin() -> Waits {
        if let Some(f) = WAITS.get() {
            f(true);
        }
        Waits
    }
}
impl Drop for Waits {
    fn drop(&mut self) {
        if let Some(f) = WAITS.get() {
            f(false);
        }
    }
}

impl Default for Doing {
    fn default() -> Doing {
        Doing::new()
    }
}

impl Doing {
    pub const fn new() -> Doing {
        Doing(Mutex::new(Vec::new()))
    }

    /// `find()`, or `make()` when it has nothing: `make` leaves its result where `find` finds
    /// it (unless it was cut short). The result must follow from `key` alone.
    pub fn once<R>(&self, key: (u64, u64), find: impl Fn() -> Option<R>, make: impl FnOnce() -> R) -> R {
        // Most requests on an incremental build are hits. They need neither a
        // slot in the waiting list nor a snapshot of the calling thread.
        if let Some(r) = find() {
            return r;
        }
        let me = std::thread::current().id();
        // Stands for the work: never on the board, never run.
        let mark = Job {
            run: |_, _| {},
            data: std::ptr::null(),
            len: 0,
            next: AtomicUsize::new(0),
            inside: AtomicUsize::new(0),
            most: 0,
            parent: INSIDE.with(Cell::get),
            settings: Settings::here(),
            failed: Mutex::new(None),
        };
        let slot = Arc::new(Slot { done: AtomicBool::new(false), by: me, mark: std::ptr::from_ref(&mark) as usize });
        loop {
            let other = {
                let mut t = self.0.lock().unwrap_or_else(|e| e.into_inner());
                match t.iter().find(|(k, _)| *k == key) {
                    Some((_, s)) => Some(s.clone()),
                    None => {
                        t.push((key, slot.clone()));
                        None
                    }
                }
            };
            let Some(other) = other else { break };
            let out_of_time = std::cell::Cell::new(false);
            if other.by != me {
                let _waits = Waits::begin();
                POOL.wait(other.mark as *const Job, || {
                    out_of_time.set(crate::budget::over("waiting for a result"));
                    other.done.load(Ordering::Acquire) || out_of_time.get()
                });
            }
            if other.by == me || out_of_time.get() {
                return make();
            }
            if let Some(r) = find() {
                return r;
            }
        }
        struct Leave<'a>(&'a Doing, Arc<Slot>, *const Job);
        impl Drop for Leave<'_> {
            fn drop(&mut self) {
                INSIDE.with(|i| i.set(self.2));
                self.0.0.lock().unwrap_or_else(|e| e.into_inner()).retain(|(_, s)| !Arc::ptr_eq(s, &self.1));
                self.1.done.store(true, Ordering::Release);
                POOL.tell();
            }
        }
        let _leave = Leave(self, slot, INSIDE.with(|i| i.replace(&mark)));
        // (It may have been finished between the look and the entry.)
        find().unwrap_or_else(make)
    }
}

/// Runs `run(i)` for every `i` below `len`, on this thread and up to `most` others.
fn share(len: usize, most: usize, run: &(impl Fn(usize) + Sync)) {
    unsafe fn call<F: Fn(usize)>(f: *const (), i: usize) {
        // SAFETY: `f` is the `run` below, which outlives the job.
        unsafe { (*f.cast::<F>())(i) }
    }
    fn caller<F: Fn(usize)>(_: &F) -> unsafe fn(*const (), usize) {
        call::<F>
    }
    let job = Job {
        run: caller(run),
        data: std::ptr::from_ref(run).cast(),
        len,
        next: AtomicUsize::new(0),
        inside: AtomicUsize::new(0),
        most,
        parent: INSIDE.with(Cell::get),
        settings: Settings::here(),
        failed: Mutex::new(None),
    };
    POOL.put_up(&job);
    job.work();
    POOL.finish(&job);
    if let Some(e) = job.failed.into_inner().unwrap_or_else(|e| e.into_inner()) {
        std::panic::resume_unwind(e);
    }
}

/// `items.iter().map(f).collect()`, the items shared out among threads as they finish.
pub fn map<T: Sync, R: Send>(items: &[T], f: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let n = threads().min(items.len());
    if n <= 1 {
        return items.iter().map(f).collect();
    }
    struct Slots<R>(Vec<std::cell::UnsafeCell<MaybeUninit<R>>>);
    // SAFETY: each slot is written once, by the thread that took its index, and read when all
    // are done.
    unsafe impl<R: Send> Sync for Slots<R> {}
    let slots = Slots((0..items.len()).map(|_| std::cell::UnsafeCell::new(MaybeUninit::uninit())).collect());
    share(items.len(), n - 1, &|i| {
        let slots = &slots;
        let r = f(&items[i]);
        // SAFETY: as above.
        unsafe { (*slots.0[i].get()).write(r) };
    });
    // SAFETY: `share` ran every index (or panicked, and we are not here).
    slots.0.into_iter().map(|r| unsafe { r.into_inner().assume_init() }).collect()
}

/// `items.iter().map(f).collect()`, the items shared out: the first item's error, in their
/// order, if any has one (those after it are left out where they had not begun).
pub fn try_map<T: Sync, R: Send, E: Send>(items: &[T], f: impl Fn(&T) -> Result<R, E> + Sync) -> Result<Vec<R>, E> {
    if threads().min(items.len()) <= 1 {
        return items.iter().map(f).collect();
    }
    let failed = AtomicUsize::new(usize::MAX);
    let at: Vec<usize> = (0..items.len()).collect();
    map(&at, |&i| {
        if failed.load(Ordering::Relaxed) < i {
            return None;
        }
        let r = f(&items[i]);
        if r.is_err() {
            failed.fetch_min(i, Ordering::Relaxed);
        }
        Some(r)
    })
    .into_iter()
    .map_while(|r| r)
    .collect()
}

/// `f` of each of `0..n`, in order, on all cores, `run` of them to a core at a time.
pub fn each<R: Send>(run: usize, n: usize, f: impl Fn(usize) -> R + Sync) -> Vec<R> {
    let runs: Vec<usize> = (0..n.div_ceil(run)).collect();
    map(&runs, |&k| (k * run..n.min((k + 1) * run)).map(&f).collect::<Vec<R>>()).into_iter().flatten().collect()
}

/// Both answers, `b` worked out by another thread meanwhile if one is free.
pub fn both<A: Send, B: Send>(a: impl FnOnce() -> A + Send, b: impl FnOnce() -> B + Send) -> (A, B) {
    enum Side<A, B> {
        A(A),
        B(B),
    }
    let (a, b) = (Mutex::new(Some(a)), Mutex::new(Some(b)));
    let take = |m: &Mutex<Option<_>>| m.lock().unwrap_or_else(|e| e.into_inner()).take();
    let take_b = |m: &Mutex<Option<_>>| m.lock().unwrap_or_else(|e| e.into_inner()).take();
    let mut r = map(&[false, true], |second| if *second { Side::B(take_b(&b).expect("run once")()) } else { Side::A(take(&a).expect("run once")()) }).into_iter();
    match (r.next(), r.next()) {
        (Some(Side::A(a)), Some(Side::B(b))) => (a, b),
        _ => unreachable!("both sides ran"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn results_come_in_order_however_deep_the_maps() {
        let ns: Vec<u64> = (0..200).collect();
        let sum = |k: u64| -> u64 { with_threads(4, || map(&ns, |n| map(&[1u64, 2, 3], |m| n * m * k).iter().sum::<u64>())).iter().sum() };
        for k in 0..50 {
            assert_eq!(sum(k), k * 6 * (199 * 200 / 2));
        }
        assert_eq!(with_threads(4, || map(&ns, |n| n * 2)), ns.iter().map(|n| n * 2).collect::<Vec<_>>());
    }

    #[test]
    fn many_to_a_job_come_in_order() {
        for (run, n) in [(1, 0), (1, 7), (8, 64), (8, 65), (100, 7)] {
            assert_eq!(with_threads(4, || each(run, n, |i| 3 * i)), (0..n).map(|i| 3 * i).collect::<Vec<_>>());
        }
    }

    #[test]
    fn many_threads_ask_at_once() {
        std::thread::scope(|s| {
            for t in 0..6u64 {
                s.spawn(move || {
                    let ns: Vec<u64> = (0..64).collect();
                    for _ in 0..200 {
                        let r = with_threads(4, || map(&ns, |n| map(&ns[..(*n as usize % 5)], |m| m + t).len() as u64 + n * t));
                        assert!(r.iter().enumerate().all(|(i, v)| *v == i as u64 % 5 + i as u64 * t));
                    }
                });
            }
        });
    }

    #[test]
    fn a_panic_in_an_item_is_the_callers() {
        let ns: Vec<u32> = (0..100).collect();
        for _ in 0..20 {
            let r = std::panic::catch_unwind(|| with_threads(4, || map(&ns, |n| if *n == 40 { panic!("item forty") } else { *n })));
            assert_eq!(*r.unwrap_err().downcast_ref::<&str>().unwrap(), "item forty");
        }
        assert_eq!(with_threads(4, || map(&ns, |n| n + 1)).len(), 100);
    }

    #[test]
    fn the_first_error_is_the_one_told() {
        let ns: Vec<u32> = (0..100).collect();
        for _ in 0..50 {
            assert_eq!(with_threads(4, || try_map(&ns, |n| if *n % 30 == 29 { Err(*n) } else { Ok(*n) })), Err(29));
            assert_eq!(with_threads(4, || try_map(&ns, |n| Ok::<_, ()>(*n))), Ok(ns.clone()));
        }
        assert_eq!(with_threads(4, || both(|| 1, || "b")), (1, "b"));
    }

    #[test]
    fn items_run_with_the_callers_settings() {
        let ns: Vec<u32> = (0..64).collect();
        let cold = with_threads(4, || crate::pair_cache::cold(|| map(&ns, |_| crate::pair_cache::is_cold())));
        assert!(cold.iter().all(|c| *c));
        assert!(with_threads(4, || map(&ns, |_| crate::pair_cache::is_cold())).iter().all(|c| !*c));
        assert!(!crate::pair_cache::is_cold());
    }
}
