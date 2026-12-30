//! Simulation results remembered by exactly what they read.
//!
//! A design is built again after every edit (and several times over in one build, when it is
//! checked with other sizes or a fix is tried), and most edits leave a given part, what it
//! rests on and the settings of its simulation as they were. A run depends on nothing else, so
//! its result is kept by a 128-bit fingerprint of all of it, bit for bit.

use ploceus_geom::Vec3;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, LazyLock, Mutex, OnceLock};

/// Two independent 64-bit hashes made in one pass, a word at a time. Nobody chooses designs to
/// collide.
#[derive(Clone, Copy)]
pub struct Key(u64, u64);

impl Key {
    /// `kind` keeps the results of different simulations apart.
    pub fn new(kind: u64) -> Key {
        let mut k = Key(0x243f_6a88_85a3_08d3, 0x1319_8a2e_0370_7344);
        k.word(kind);
        k
    }
    pub fn word(&mut self, x: u64) {
        let mix = |a: u64, k: u64| {
            let m = a as u128 * k as u128;
            (m as u64) ^ (m >> 64) as u64
        };
        self.0 = mix(self.0 ^ x, 0x9e37_79b9_7f4a_7c15).wrapping_add(0xa409_3822_299f_31d1);
        self.1 = mix(self.1.rotate_left(29) ^ x, 0xd6e8_feb8_6659_fd93).wrapping_add(0x082e_fa98_ec4e_6c89);
    }
    pub fn num(&mut self, x: f64) {
        self.word(x.to_bits());
    }
    pub fn point(&mut self, p: Vec3) {
        for x in [p.x, p.y, p.z] {
            self.num(x);
        }
    }
    pub fn text(&mut self, s: &str) {
        self.word(s.len() as u64);
        for c in s.as_bytes().chunks(8) {
            let mut w = [0u8; 8];
            w[..c.len()].copy_from_slice(c);
            self.word(u64::from_le_bytes(w));
        }
    }
    pub fn bits(&self) -> (u64, u64) {
        (self.0, self.1)
    }
    pub fn mesh(&mut self, positions: &[Vec3], triangles: &[[u32; 3]]) {
        self.word(positions.len() as u64);
        positions.iter().for_each(|p| self.point(*p));
        self.word(triangles.len() as u64);
        for t in triangles {
            self.word(t[0] as u64 | (t[1] as u64) << 32);
            self.word(t[2] as u64);
        }
    }
}

/// A table of results, emptied when it grows past `max` entries, or past [`ROOM`] where they say how large
/// they are.
pub struct Kept<V> {
    table: LazyLock<Mutex<HashMap<(u64, u64), Arc<V>>>>,
    max: usize,
    bytes: Option<fn(&V) -> usize>,
    doing: ploceus_kernel::par::Doing,
    /// What came out short lately, and when: see [`Kept::get_or_failed`].
    short: LazyLock<Mutex<HashMap<(u64, u64), (std::time::Instant, Arc<V>)>>>,
}

/// Bytes one table of large results holds, but for the last it was given.
const ROOM: usize = 400 << 20;

impl<V> Kept<V> {
    /// Of results that may each be large, as those with a mesh in them.
    pub const fn large(max: usize, bytes: fn(&V) -> usize) -> Kept<V> {
        let mut k = Kept::new(max);
        k.bytes = Some(bytes);
        k
    }
    pub const fn new(max: usize) -> Kept<V> {
        Kept { table: LazyLock::new(|| Mutex::new(HashMap::new())), max, bytes: None, doing: ploceus_kernel::par::Doing::new(), short: LazyLock::new(|| Mutex::new(HashMap::new())) }
    }

    /// As [`Kept::get`], but one that is not to be kept is not made again for half a minute either:
    /// a build asks for the same answer several times over, and one that ran out of time would
    /// take all of that time each time.
    pub fn get_or_failed(&self, key: Key, make: impl FnOnce() -> V, whole: impl Fn(&V) -> bool) -> Arc<V>
    where
        V: Clone,
    {
        if ploceus_kernel::pair_cache::is_cold() {
            return Arc::new(make());
        }
        let k = (key.0, key.1);
        let lately = || {
            let mut s = self.short.lock().unwrap();
            s.retain(|_, v| v.0.elapsed().as_secs() < 30);
            s.get(&k).map(|v| v.1.clone())
        };
        if let Some(v) = lately() {
            return v;
        }
        self.get(key, || {
            // (Another may have made it, in vain, while this one waited for it.)
            if let Some(v) = lately() {
                return (*v).clone();
            }
            let v = make();
            if !whole(&v) {
                self.short.lock().unwrap().insert(k, (std::time::Instant::now(), Arc::new(v.clone())));
            }
            v
        }, &whole)
    }

    /// The result kept for `key`, if there is one.
    pub fn has(&self, key: &Key) -> Option<Arc<V>> {
        if ploceus_kernel::pair_cache::is_cold() { None } else { self.table.lock().unwrap().get(&(key.0, key.1)).cloned() }
    }

    /// The result kept for `key`, or `make()`: then kept if `whole` says it is one to keep (not
    /// one a time budget cut short). `pair_cache::cold` neither reads nor writes the table.
    pub fn get(&self, key: Key, make: impl FnOnce() -> V, whole: impl FnOnce(&V) -> bool) -> Arc<V> {
        if ploceus_kernel::pair_cache::is_cold() {
            return Arc::new(make());
        }
        let key = (key.0, key.1);
        self.doing.once(key, || self.table.lock().unwrap().get(&key).cloned(), || {
            let v = Arc::new(make());
            if whole(&v) && !ploceus_kernel::budget::spent() {
                let mut t = self.table.lock().unwrap();
                if t.len() >= self.max || self.bytes.is_some_and(|b| t.values().map(|v| b(v)).sum::<usize>() + b(&v) > ROOM) {
                    t.clear();
                }
                t.insert(key, v.clone());
            }
            v
        })
    }
}

/// What a check made of a study, kept on disk for the next command: solving it takes seconds, and
/// every `build` and `render` is a new process. The check says what it asks ([`answered`]); the
/// study, once it knows everything it is about to read, looks whether that was answered before
/// ([`told`]). Only the same program answers: another build of it may solve or say it otherwise.
struct Asking {
    about: Key,
    /// The study's own key, once it came to it.
    file: Option<std::path::PathBuf>,
}

thread_local! {
    static ASKING: std::cell::RefCell<Option<Asking>> = const { std::cell::RefCell::new(None) };
}

/// Begins the "error" that carries a kept answer out of a study.
const TOLD: &str = "\u{1}told ";

/// `ask()`'s answer (a number and what is said of it), or the one kept from an earlier command.
/// `about`: all that goes into the answer besides what the study reads.
pub fn answered<T>(about: &str, ask: impl FnOnce() -> Result<T, String>, parts: impl Fn(&T) -> (f64, &str), again: impl FnOnce(f64, String) -> T) -> Result<T, String> {
    let mut k = Key::new(0x7374_7564);
    k.word(program());
    k.text(about);
    // (Waiting for another thread's solve may run other checks on this one.)
    let before = ASKING.replace(Some(Asking { about: k, file: None }));
    let r = ask();
    let file = ASKING.replace(before).and_then(|a| a.file);
    match r {
        Err(e) => match e.strip_prefix(TOLD).and_then(read) {
            Some((x, said)) => Ok(again(x, said)),
            None => Err(e),
        },
        Ok(t) => {
            if let Some(f) = file {
                let (x, said) = parts(&t);
                // (Whole or not at all: another command may be reading it.)
                let part = f.with_extension(format!("part{}", std::process::id()));
                let _ = f.parent().map(std::fs::create_dir_all);
                if std::fs::write(&part, format!("{:016x} {said}", x.to_bits())).is_ok() {
                    let _ = std::fs::rename(&part, &f);
                }
            }
            Ok(t)
        }
    }
}

fn read(s: &str) -> Option<(f64, String)> {
    let (bits, said) = s.split_once(' ')?;
    Some((f64::from_bits(u64::from_str_radix(bits, 16).ok()?), said.to_string()))
}

/// More that goes into the answer being asked for.
pub fn about(what: &str) {
    ASKING.with_borrow_mut(|a| {
        if let Some(a) = a {
            a.about.text(what);
        }
    });
}

/// Called by a study that is about to solve what `key` stands for: the "error" to leave with when
/// this was answered before.
pub fn told(key: &Key) -> Result<(), String> {
    if ploceus_kernel::pair_cache::is_cold() {
        return Ok(());
    }
    let Some(dir) = cache_dir() else { return Ok(()) };
    ASKING.with_borrow_mut(|a| {
        // (The first says it all: what follows is the same on a finer mesh.)
        let Some(a) = a.as_mut().filter(|a| a.file.is_none()) else { return Ok(()) };
        let mut k = a.about;
        k.word(key.0);
        k.word(key.1);
        let f = dir.join(format!("{:016x}{:016x}.study", k.0, k.1));
        if let Ok(s) = std::fs::read_to_string(&f)
            && read(&s).is_some()
        {
            return Err(format!("{TOLD}{s}"));
        }
        a.file = Some(f);
        Ok(())
    })
}

/// The answer being made is not one to keep (its time ran out part way).
pub fn passing() {
    ASKING.with_borrow_mut(|a| {
        if let Some(a) = a {
            a.file = None;
        }
    });
}

/// The cache directory chosen by `set_cache_dir` (outer `None`: not chosen, use the default).
pub static DIR: Mutex<Option<Option<PathBuf>>> = Mutex::new(None);

/// Use `dir` for the on-disk cache in this process (`None`: no disk cache), instead of the
/// default; for tests.
pub fn set_cache_dir(dir: Option<PathBuf>) {
    *DIR.lock().unwrap_or_else(|e| e.into_inner()) = Some(dir);
}

pub fn cache_dir() -> Option<PathBuf> {
    if let Some(d) = DIR.lock().unwrap_or_else(|e| e.into_inner()).clone() {
        return d;
    }
    match std::env::var_os("PLOCEUS_SIM_CACHE") {
        Some(v) if v == "off" => None,
        Some(v) => Some(PathBuf::from(v)),
        None => {
            let base = std::env::var_os("XDG_CACHE_HOME").map(PathBuf::from).or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".cache")))?;
            Some(base.join("ploceus").join("sim"))
        }
    }
}

static PROGRAM: OnceLock<u64> = OnceLock::new();

/// Says what [`program`] is. `ploceus-eval` does when a build starts: were the number compiled in
/// here, every change to a crate above this one would compile this one again.
pub fn set_program(of: u64) {
    let _ = PROGRAM.set(of);
}

/// The source all answers are worked out with (the build script of `ploceus-eval`): the same in every
/// program built of it.
pub fn program() -> u64 {
    *PROGRAM.get().expect("no design was built")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn who_waited_for_what_ran_out_does_not_make_it_again() {
        static KEPT: Kept<Option<u8>> = Kept::new(4);
        static MADE: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let ask = || {
            let mut key = Key::new(1);
            key.word(8);
            KEPT.get_or_failed(key, || {
                MADE.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                std::thread::sleep(std::time::Duration::from_millis(80));
                None
            }, |r| r.is_some());
        };
        std::thread::scope(|s| (0..3).for_each(|_| { s.spawn(ask); }));
        assert_eq!(MADE.load(std::sync::atomic::Ordering::Relaxed), 1);
    }
}
