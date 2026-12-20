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
use panda_geom::Curve;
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
    if off() {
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
    if off() {
        return;
    }
    let mut t = TABLE.lock().unwrap();
    if t.len() >= MAX {
        t.clear();
    }
    t.insert((a, b), pieces.clone());
}

/// `PANDA_NO_PAIR_CACHE` turns the cache off (to compare against).
fn off() -> bool {
    static OFF: LazyLock<bool> = LazyLock::new(|| std::env::var_os("PANDA_NO_PAIR_CACHE").is_some());
    *OFF
}

/// (pairs answered from the cache, pairs marched) so far in this process.
pub fn stats() -> (usize, usize) {
    (HITS.load(Ordering::Relaxed), MISSES.load(Ordering::Relaxed))
}
