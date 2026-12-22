//! Intersection curves of face pairs, kept across booleans and rebuilds.
//!
//! A boolean intersects every pair of faces whose boxes meet. Pairs with a closed form are
//! quick; the others are marched along their intersection (Newton-corrected, then fitted),
//! which is most of a boolean's time on spline faces. An edit usually leaves most faces
//! exactly as they were, and a feature that blends or cuts tries several close variants of
//! one boolean (a fillet over several edge sets, a recovery chain): the same pairs come back.
//!
//! The pieces of a pair's intersection lying on both faces depend only on the two faces'
//! content: surface, sense and trimming loops, which `memo::face_key` fingerprints (two
//! independently keyed 64-bit hashes). So they are kept by the two keys, in the order the
//! boolean meets them (a face of the first body, then one of the second). Only results are
//! kept, never refusals (a refusal names its faces, and is cheap to meet again). The cached
//! curves are exactly the ones marching would give, so a boolean answers the same with or
//! without them.

use crate::memo::FaceKey;
use ploceus_geom::Curve;
use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{LazyLock, Mutex};

/// Pairs kept at most; the table starts over past this.
const MAX: usize = 8192;

type Pieces = Vec<(Curve, f64, f64)>;

static TABLE: LazyLock<Mutex<HashMap<(FaceKey, FaceKey), Pieces>>> = LazyLock::new(|| Mutex::new(HashMap::new()));
static HITS: AtomicUsize = AtomicUsize::new(0);
static MISSES: AtomicUsize = AtomicUsize::new(0);

pub(crate) fn get(a: FaceKey, b: FaceKey) -> Option<Pieces> {
    if off() || is_cold() {
        return None;
    }
    let got = TABLE.lock().unwrap().get(&(a, b)).cloned();
    if got.is_some() {
        HITS.fetch_add(1, Ordering::Relaxed);
    } else {
        MISSES.fetch_add(1, Ordering::Relaxed);
    }
    got
}

pub(crate) fn put(a: FaceKey, b: FaceKey, pieces: &Pieces) {
    if off() || is_cold() {
        return;
    }
    let mut t = TABLE.lock().unwrap();
    if t.len() >= MAX {
        t.clear();
    }
    t.insert((a, b), pieces.clone());
}

/// `PLOCEUS_NO_PAIR_CACHE` turns the cache off (to compare against).
fn off() -> bool {
    static OFF: LazyLock<bool> = LazyLock::new(|| std::env::var_os("PLOCEUS_NO_PAIR_CACHE").is_some());
    *OFF
}

/// (pairs answered from the cache, pairs marched) so far in this process.
pub fn stats() -> (usize, usize) {
    (HITS.load(Ordering::Relaxed), MISSES.load(Ordering::Relaxed))
}

thread_local! {
    static COLD: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Runs `f` as if every result cache were empty: the pair cache, the face integrals
/// (`memo`), the face pieces' interior points (`uvpoly`), the sections' samples
/// (`intersect`) and the modelled threads (`thread_memo`) are neither read nor written by
/// the work it does on this thread (and the `par::map` workers it starts). Each cache claims
/// to give exactly what working it out again gives; the metamorphic fuzz checks that claim by
/// comparing a cold run with a warm one.
pub fn cold<R>(f: impl FnOnce() -> R) -> R {
    let was = COLD.with(|c| c.replace(true));
    struct Back(bool);
    impl Drop for Back {
        fn drop(&mut self) {
            COLD.with(|c| c.set(self.0));
        }
    }
    let _back = Back(was);
    f()
}

/// Whether this thread is working as if every result cache were empty (`cold`).
pub fn is_cold() -> bool {
    COLD.with(std::cell::Cell::get)
}

pub(crate) fn set_cold(on: bool) {
    COLD.with(|c| c.set(on));
}
