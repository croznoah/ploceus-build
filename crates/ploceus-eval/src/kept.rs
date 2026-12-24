//! Simulation results remembered by exactly what they read.
//!
//! A design is built again after every edit (and several times over in one build, when it is
//! checked with other sizes or a fix is tried), and most edits leave a given part, what it
//! rests on and the settings of its simulation as they were. A run depends on nothing else, so
//! its result is kept by a 128-bit fingerprint of all of it, bit for bit.

use ploceus_geom::Vec3;
use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex};

/// Two independent 64-bit hashes made in one pass, a word at a time. Nobody chooses designs to
/// collide.
#[derive(Clone, Copy)]
pub(crate) struct Key(u64, u64);

impl Key {
    /// `kind` keeps the results of different simulations apart.
    pub(crate) fn new(kind: u64) -> Key {
        let mut k = Key(0x243f_6a88_85a3_08d3, 0x1319_8a2e_0370_7344);
        k.word(kind);
        k
    }
    pub(crate) fn word(&mut self, x: u64) {
        let mix = |a: u64, k: u64| {
            let m = a as u128 * k as u128;
            (m as u64) ^ (m >> 64) as u64
        };
        self.0 = mix(self.0 ^ x, 0x9e37_79b9_7f4a_7c15).wrapping_add(0xa409_3822_299f_31d1);
        self.1 = mix(self.1.rotate_left(29) ^ x, 0xd6e8_feb8_6659_fd93).wrapping_add(0x082e_fa98_ec4e_6c89);
    }
    pub(crate) fn num(&mut self, x: f64) {
        self.word(x.to_bits());
    }
    pub(crate) fn point(&mut self, p: Vec3) {
        for x in [p.x, p.y, p.z] {
            self.num(x);
        }
    }
    pub(crate) fn text(&mut self, s: &str) {
        self.word(s.len() as u64);
        for c in s.as_bytes().chunks(8) {
            let mut w = [0u8; 8];
            w[..c.len()].copy_from_slice(c);
            self.word(u64::from_le_bytes(w));
        }
    }
    pub(crate) fn bits(&self) -> (u64, u64) {
        (self.0, self.1)
    }
    pub(crate) fn mesh(&mut self, positions: &[Vec3], triangles: &[[u32; 3]]) {
        self.word(positions.len() as u64);
        positions.iter().for_each(|p| self.point(*p));
        self.word(triangles.len() as u64);
        for t in triangles {
            self.word(t[0] as u64 | (t[1] as u64) << 32);
            self.word(t[2] as u64);
        }
    }
}

/// How often it was asked to try again what ran out of time.
static TRIES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Forget what ran out of time: asked for next, it is solved again at once.
pub(crate) fn again() {
    TRIES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
}

/// A table of results, emptied when it grows past `max` entries.
pub(crate) struct Kept<V> {
    table: LazyLock<Mutex<HashMap<(u64, u64), Arc<V>>>>,
    max: usize,
    doing: ploceus_kernel::par::Doing,
    /// What came out short lately, and when: see [`Kept::get_or_failed`].
    short: LazyLock<Mutex<HashMap<(u64, u64), (std::time::Instant, u64, Arc<V>)>>>,
}

impl<V> Kept<V> {
    pub(crate) const fn new(max: usize) -> Kept<V> {
        Kept { table: LazyLock::new(|| Mutex::new(HashMap::new())), max, doing: ploceus_kernel::par::Doing::new(), short: LazyLock::new(|| Mutex::new(HashMap::new())) }
    }

    /// As [`Kept::get`], but one that is not to be kept is not made again for half a minute either:
    /// a build asks for the same answer several times over, and one that ran out of time would
    /// take all of that time each time.
    pub(crate) fn get_or_failed(&self, key: Key, make: impl FnOnce() -> V, whole: impl Fn(&V) -> bool) -> Arc<V>
    where
        V: Clone,
    {
        if ploceus_kernel::pair_cache::is_cold() {
            return Arc::new(make());
        }
        let k = (key.0, key.1);
        let tries = TRIES.load(std::sync::atomic::Ordering::Relaxed);
        let lately = || {
            let mut s = self.short.lock().unwrap();
            s.retain(|_, v| v.0.elapsed().as_secs() < 30 && v.1 == tries);
            s.get(&k).map(|v| v.2.clone())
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
                self.short.lock().unwrap().insert(k, (std::time::Instant::now(), tries, Arc::new(v.clone())));
            }
            v
        }, &whole)
    }

    /// The result kept for `key`, or `make()`: then kept if `whole` says it is one to keep (not
    /// one a time budget cut short). `pair_cache::cold` neither reads nor writes the table.
    pub(crate) fn get(&self, key: Key, make: impl FnOnce() -> V, whole: impl FnOnce(&V) -> bool) -> Arc<V> {
        if ploceus_kernel::pair_cache::is_cold() {
            return Arc::new(make());
        }
        let key = (key.0, key.1);
        self.doing.once(key, || self.table.lock().unwrap().get(&key).cloned(), || {
            let v = Arc::new(make());
            if whole(&v) && !ploceus_kernel::budget::spent() {
                let mut t = self.table.lock().unwrap();
                if t.len() >= self.max {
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
pub(crate) fn answered<T>(about: &str, ask: impl FnOnce() -> Result<T, String>, parts: impl Fn(&T) -> (f64, &str), again: impl FnOnce(f64, String) -> T) -> Result<T, String> {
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
pub(crate) fn about(what: &str) {
    ASKING.with_borrow_mut(|a| {
        if let Some(a) = a {
            a.about.text(what);
        }
    });
}

/// Called by a study that is about to solve what `key` stands for: the "error" to leave with when
/// this was answered before.
pub(crate) fn told(key: &Key) -> Result<(), String> {
    if ploceus_kernel::pair_cache::is_cold() {
        return Ok(());
    }
    let Some(dir) = crate::sim::fea::cache_dir() else { return Ok(()) };
    ASKING.with_borrow_mut(|a| {
        let Some(a) = a else { return Ok(()) };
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

/// Whether an "error" is a kept answer on its way out.
pub(crate) fn is_told(e: &str) -> bool {
    e.starts_with(TOLD)
}

/// The answer being made is not one to keep (its time ran out part way).
pub(crate) fn passing() {
    ASKING.with_borrow_mut(|a| {
        if let Some(a) = a {
            a.file = None;
        }
    });
}

/// This build of the program: its size, and when it was made.
fn program() -> u64 {
    static IT: LazyLock<u64> = LazyLock::new(|| {
        let mut k = Key::new(1);
        if let Some(m) = std::env::current_exe().ok().and_then(|p| std::fs::metadata(p).ok()) {
            k.word(m.len());
            k.word(m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_nanos() as u64));
        }
        k.0 ^ k.1
    });
    *IT
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_ran_out_of_time_is_made_again_when_asked() {
        let kept: Kept<Option<u8>> = Kept::new(4);
        let mut key = Key::new(1);
        key.word(7);
        let ask = |v: Option<u8>| *kept.get_or_failed(key, || v, |r| r.is_some());
        assert_eq!((ask(None), ask(Some(1))), (None, None));
        again();
        assert_eq!((ask(Some(2)), ask(Some(3))), (Some(2), Some(2)));
    }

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
