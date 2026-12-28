//! The simulations under way, for who shows them as they run: those of this process ([`now`]), and
//! those of a command the app started ([`tell`] notes them in a folder, [`read`] reads them there).

use std::cell::RefCell;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, Once};
use std::time::{Duration, Instant};

/// One that is being solved now.
#[derive(Clone, Debug, PartialEq)]
pub struct Sim {
    pub part: String,
    /// The measure it is for: `safety_factor`, `cooling_time`.
    pub what: String,
    /// Its load case, where there is one.
    pub case: String,
    /// How long it has been worked on, without what it waited for others.
    pub secs: f64,
}

/// A check a run is to solve.
#[derive(Clone, Debug, PartialEq)]
pub struct Asked {
    /// The run it is of.
    pub lot: u64,
    pub text: String,
    /// Once it is solved: whether it passed (none: no answer could be had), and what was found.
    pub answer: Option<(Option<bool>, String)>,
}

/// What runs, and how the checks asked for did so far.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Now {
    pub sims: Vec<Sim>,
    pub checks: Vec<Asked>,
}

struct Entry {
    n: u64,
    sim: Sim,
    /// Since when it is worked on (none: it waits for what another thread is at), and for how long before.
    since: Option<Instant>,
    before: Duration,
}

impl Entry {
    fn worked(&self) -> Duration {
        self.before + self.since.map_or(Duration::ZERO, |s| s.elapsed())
    }
}

static NEXT: AtomicU64 = AtomicU64::new(1);
static NOW: Mutex<Vec<Entry>> = Mutex::new(Vec::new());
/// The checks of the last run, and when it was over.
static LOT: Mutex<(Vec<Asked>, Option<Instant>)> = Mutex::new((Vec::new(), None));
/// Its last answers are told for so long after, for who looks now and then.
const LINGERS: Duration = Duration::from_secs(3);

thread_local! {
    /// Those this thread is in, the innermost last, and whether each waits.
    static MINE: RefCell<Vec<(u64, bool)>> = const { RefCell::new(Vec::new()) };
}

fn asked() -> MutexGuard<'static, (Vec<Asked>, Option<Instant>)> {
    LOT.lock().unwrap_or_else(|e| e.into_inner())
}

fn all() -> MutexGuard<'static, Vec<Entry>> {
    NOW.lock().unwrap_or_else(|e| e.into_inner())
}

/// Large solves are made one at a time, and one that several checks need is made once: whoever
/// waits for that is not running.
fn waits(on: bool) {
    let Some(n) = MINE.with_borrow_mut(|m| m.last_mut().map(|l| { l.1 = on; l.0 })) else { return };
    if let Some(e) = all().iter_mut().find(|e| e.n == n) {
        e.before = e.worked();
        e.since = (!on).then(Instant::now);
    }
}

/// It runs until this is dropped.
pub(crate) struct Running(Option<u64>);

impl Drop for Running {
    fn drop(&mut self) {
        if let Some(n) = self.0 {
            all().retain(|e| e.n != n);
            MINE.with_borrow_mut(|m| m.retain(|l| l.0 != n));
        }
    }
}

pub(crate) fn start(part: &str, what: &str, case: &str) -> Running {
    static HEARS: Once = Once::new();
    HEARS.call_once(|| ploceus_kernel::par::on_wait(waits));
    // (What a check solves on its way is that check. While it waits, its thread helps with others.)
    if MINE.with_borrow(|m| m.last().is_some_and(|l| !l.1)) {
        return Running(None);
    }
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    let sim = Sim { part: part.into(), what: what.into(), case: case.into(), secs: 0.0 };
    all().push(Entry { n, sim, since: Some(Instant::now()), before: Duration::ZERO });
    MINE.with_borrow_mut(|m| m.push((n, false)));
    Running(Some(n))
}

/// The checks a run is to solve, until this is dropped.
pub struct Lot(());

impl Drop for Lot {
    fn drop(&mut self) {
        asked().1 = Some(Instant::now());
    }
}

/// These checks (their text) are solved now.
pub fn lot(checks: impl IntoIterator<Item = String>) -> Lot {
    let lot = (std::process::id() as u64) << 32 | NEXT.fetch_add(1, Ordering::Relaxed);
    *asked() = (checks.into_iter().map(|text| Asked { lot, text, answer: None }).collect(), None);
    Lot(())
}

impl Lot {
    /// All are solved: how they came out. (One that is said as it was written, not as it was
    /// worked out, is known by its words only now.)
    pub fn solved<'a>(self, checks: impl IntoIterator<Item = (&'a str, Option<bool>, &'a str)>) {
        checks.into_iter().for_each(|(text, pass, found)| answer(text, pass, found));
    }
}

pub(crate) fn answered(r: &crate::CheckReport) {
    answer(&r.text, r.pass, &r.detail);
}

fn answer(text: &str, pass: Option<bool>, found: &str) {
    let mut lot = asked();
    if lot.1.is_none() {
        // (The first answer is the design's own: its variants are asked the same after it.)
        lot.0.iter_mut().filter(|c| c.text == text && c.answer.is_none()).for_each(|c| c.answer = Some((pass, found.to_string())));
    }
}

/// What this process solves: in the order it was begun. (One that several threads are at counts once.)
pub fn now() -> Now {
    let mut sims: Vec<Sim> = Vec::new();
    for e in all().iter().filter(|e| e.since.is_some()) {
        let s = &e.sim;
        if !sims.iter().any(|o| (&o.part, &o.what, &o.case) == (&s.part, &s.what, &s.case)) {
            sims.push(Sim { secs: e.worked().as_secs_f64(), ..s.clone() });
        }
    }
    let lot = asked();
    let checks = if lot.1.is_some_and(|over| over.elapsed() > LINGERS) { Vec::new() } else { lot.0.clone() };
    Now { sims, checks }
}

/// How often they are noted, and how old a note may be: one that is older was left by a command
/// that was killed.
const OFTEN: Duration = Duration::from_millis(300);
const STALE: Duration = Duration::from_secs(4);

/// Notes them in a folder until this is dropped.
pub struct Telling(Arc<AtomicBool>, Option<std::thread::JoinHandle<()>>);

impl Drop for Telling {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
        if let Some(t) = self.1.take() {
            t.thread().unpark();
            let _ = t.join();
        }
    }
}

/// Note this process's simulations in `dir` from now on. (Nothing goes wrong where it can't.)
pub fn tell(dir: &Path) -> Telling {
    let over = Arc::new(AtomicBool::new(false));
    let (file, stop) = (dir.join(format!("{}.sims", std::process::id())), over.clone());
    let thread = std::thread::Builder::new().name("running".into()).spawn(move || {
        while !stop.load(Ordering::Relaxed) {
            note(&file, &now());
            std::thread::park_timeout(OFTEN);
        }
        // (The last answers stay for who reads them, until they are old.)
        note(&file, &now());
    });
    Telling(over, thread.ok())
}

/// A line for each check: `check`, its run, how it did (`+` passed, `-` failed, `?` no answer, `.`
/// still to come), its text and what was found. Then one for each simulation.
fn note(file: &Path, n: &Now) {
    if n.sims.is_empty() && n.checks.is_empty() {
        let _ = std::fs::remove_file(file);
        return;
    }
    let flat = |s: &str| s.replace(['\t', '\n', '\r'], " ");
    let mut text = String::new();
    for c in &n.checks {
        let (how, found) = match &c.answer {
            None => ('.', ""),
            Some((pass, found)) => (match pass { Some(true) => '+', Some(false) => '-', None => '?' }, found.as_str()),
        };
        text += &format!("check\t{}\t{how}\t{}\t{}\n", c.lot, flat(&c.text), flat(found));
    }
    for s in &n.sims {
        text += &format!("sim\t{:.1}\t{}\t{}\t{}\n", s.secs, flat(&s.part), flat(&s.what), flat(&s.case));
    }
    // (Whole or not at all: it is read at any moment.)
    let part = file.with_extension("part");
    let _ = std::fs::write(&part, text).and_then(|_| std::fs::rename(&part, file));
}

/// What commands noted in `dir`. (Notes that are old are cleared away.)
pub fn read(dir: &Path) -> Now {
    let mut out = Now::default();
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let age = e.metadata().and_then(|m| m.modified()).ok().map(|t| t.elapsed().unwrap_or_default());
        if e.path().extension().is_none_or(|x| x != "sims") {
            continue;
        }
        if age.is_none_or(|a| a > STALE) {
            let _ = std::fs::remove_file(e.path());
            continue;
        }
        for l in std::fs::read_to_string(e.path()).unwrap_or_default().lines() {
            let w: Vec<&str> = l.split('\t').collect();
            match w[..] {
                ["check", lot, how, text, found] => {
                    let answer = (how != ".").then(|| (match how { "+" => Some(true), "-" => Some(false), _ => None }, found.to_string()));
                    out.checks.push(Asked { lot: lot.parse().unwrap_or(0), text: text.into(), answer });
                }
                ["sim", secs, part, what, case] => out.sims.push(Sim { part: part.into(), what: what.into(), case: case.into(), secs: secs.parse().unwrap_or(0.0) }),
                _ => {}
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mine(n: Now, part: &str) -> Vec<(String, String)> {
        n.sims.into_iter().filter(|s| s.part == part).map(|s| (s.what, s.case)).collect()
    }

    #[test]
    fn what_runs_is_noted_while_it_does_and_no_longer() {
        let dir = std::env::temp_dir().join(format!("ploceus-running-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let until = |want: usize| {
            let t = Instant::now();
            while mine(read(&dir), "noted_arm").len() != want {
                assert!(t.elapsed() < Duration::from_secs(10), "{:?}", read(&dir));
                std::thread::sleep(Duration::from_millis(20));
            }
        };
        let told = tell(&dir);
        let lot = lot(["a >= 1".to_string(), "b >= 1".into(), "c >= 1".into()]);
        answered(&crate::CheckReport { text: "b >= 1".into(), pass: Some(false), detail: "b(arm) is 0.4".into(), look: None });
        let one = start("noted_arm", "safety_factor", "held");
        // (What that solves on its way is not another.)
        let _inner = start("noted_arm", "stress", "held");
        until(1);
        let how = || read(&dir).checks.into_iter().map(|c| (c.text, c.answer)).collect::<Vec<_>>();
        let failed = ("b >= 1".to_string(), Some((Some(false), "b(arm) is 0.4".to_string())));
        assert_eq!(how(), [("a >= 1".into(), None), failed.clone(), ("c >= 1".into(), None)]);
        // (A variant's own answer to the same is not the design's.)
        answered(&crate::CheckReport { text: "b >= 1".into(), pass: Some(true), detail: String::new(), look: None });
        assert_eq!(how()[1], failed);
        // The last answer comes as the command ends: it is still there to read.
        answered(&crate::CheckReport { text: "c >= 1".into(), pass: Some(true), detail: String::new(), look: None });
        drop((one, lot));
        drop(told);
        assert!(mine(read(&dir), "noted_arm").is_empty());
        assert_eq!(how(), [("a >= 1".into(), None), failed, ("c >= 1".into(), Some((Some(true), String::new())))]);
        std::fs::remove_file(dir.join(format!("{}.sims", std::process::id()))).unwrap();
        // One that was killed leaves its note: after a while nobody believes it.
        let left = dir.join("1.sims");
        std::fs::write(&left, "sim\t9.0\tnoted_arm\tstress\tmain\n").unwrap();
        assert_eq!(mine(read(&dir), "noted_arm").len(), 1);
        std::fs::File::options().write(true).open(&left).unwrap().set_modified(std::time::SystemTime::now() - 2 * STALE).unwrap();
        assert_eq!(read(&dir), Now::default());
        assert!(!left.exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Large solves are made one at a time: the second is not shown until it has its turn.
    #[test]
    fn one_that_waits_for_another_is_not_running() {
        static TURN: ploceus_kernel::par::Doing = ploceus_kernel::par::Doing::new();
        let (go, gone) = (AtomicBool::new(false), AtomicU64::new(0));
        let turn = |case: &str| {
            let _r = start("queued_arm", "safety_factor", case);
            TURN.once((7, 7), || None::<()>, || {
                gone.fetch_add(1, Ordering::SeqCst);
                while !go.load(Ordering::SeqCst) {
                    std::thread::sleep(Duration::from_millis(5));
                }
            });
        };
        let shown = || mine(now(), "queued_arm");
        let until = |ok: &dyn Fn() -> bool| {
            let t = Instant::now();
            while !ok() {
                assert!(t.elapsed() < Duration::from_secs(10), "{:?}", shown());
                std::thread::sleep(Duration::from_millis(5));
            }
        };
        std::thread::scope(|s| {
            s.spawn(|| turn("first"));
            until(&|| gone.load(Ordering::SeqCst) == 1);
            s.spawn(|| turn("second"));
            until(&|| all().iter().any(|e| e.sim.case == "second" && e.since.is_none()));
            assert_eq!(shown(), [("safety_factor".to_string(), "first".to_string())]);
            go.store(true, Ordering::SeqCst);
        });
        assert!(shown().is_empty());
    }
}
