//! Results about one face remembered by the face's exact content.
//!
//! Features rebuild the body, but a boolean or a blend leaves most faces as they were, and
//! the evaluator measures and boxes the whole body after every feature. A face's integrals
//! and box depend only on its surface, sense and trimming loops, so they are kept in
//! process-wide tables keyed by a 128-bit fingerprint of exactly those values.

use crate::topo::{Body, FaceId};
use ploceus_geom::Fingerprint;
use std::collections::HashMap;
use std::hash::{BuildHasher, Hasher, RandomState};
use std::sync::{LazyLock, Mutex};

/// Two independently keyed hashes of a face: its surface and sense, and per coedge of each
/// loop (in order) the parameter range, the pcurve and the edge's curve.
pub(crate) type FaceKey = (u64, u64);

pub(crate) fn face_key(b: &Body, f: FaceId) -> FaceKey {
    static KEYS: LazyLock<(RandomState, RandomState)> = LazyLock::new(|| (RandomState::new(), RandomState::new()));
    struct Both<A, B>(A, B);
    impl<A: Hasher, B: Hasher> Hasher for Both<A, B> {
        fn write(&mut self, bytes: &[u8]) {
            self.0.write(bytes);
            self.1.write(bytes);
        }
        fn finish(&self) -> u64 {
            self.0.finish()
        }
    }
    let mut h = Both(KEYS.0.build_hasher(), KEYS.1.build_hasher());
    let face = &b.faces[f.ix()];
    b.surface_of(f).fingerprint(&mut h);
    face.sense.fingerprint(&mut h);
    h.write_usize(face.loops.len());
    for &l in &face.loops {
        let cs = &b.loops[l.ix()].coedges;
        h.write_usize(cs.len());
        for &c in cs {
            let (t0, t1) = b.coedge_range(c);
            t0.fingerprint(&mut h);
            t1.fingerprint(&mut h);
            b.coedges[c.ix()].pcurve.fingerprint(&mut h);
            b.edges[b.coedges[c.ix()].edge.ix()].curve.fingerprint(&mut h);
        }
    }
    (h.0.finish(), h.1.finish())
}

/// A table of per-face results, emptied when it grows past `max` entries.
pub(crate) struct FaceMemo<V> {
    table: LazyLock<Mutex<HashMap<FaceKey, V>>>,
    max: usize,
}

impl<V: Clone> FaceMemo<V> {
    pub(crate) const fn new(max: usize) -> FaceMemo<V> {
        FaceMemo { table: LazyLock::new(|| Mutex::new(HashMap::new())), max }
    }

    /// The values for all faces of `b`, in order: remembered ones looked up, the others
    /// made (on several threads when there are several) and remembered.
    pub(crate) fn get_all(&self, b: &Body, make: impl Fn(FaceId) -> V + Sync) -> Vec<V>
    where
        V: Send + Sync,
    {
        if crate::pair_cache::is_cold() {
            return crate::par::map(&(0..b.faces.len()).collect::<Vec<_>>(), |&i| make(FaceId(i as u32)));
        }
        let keys: Vec<FaceKey> = (0..b.faces.len()).map(|i| face_key(b, FaceId(i as u32))).collect();
        let mut out: Vec<Option<V>> = {
            let t = self.table.lock().unwrap();
            keys.iter().map(|k| t.get(k).cloned()).collect()
        };
        let missing: Vec<usize> = (0..keys.len()).filter(|&i| out[i].is_none()).collect();
        let made = crate::par::map(&missing, |&i| make(FaceId(i as u32)));
        let mut t = self.table.lock().unwrap();
        for (&i, v) in missing.iter().zip(made) {
            if t.len() >= self.max {
                t.clear();
            }
            t.insert(keys[i], v.clone());
            out[i] = Some(v);
        }
        out.into_iter().map(|v| v.expect("every face measured")).collect()
    }

    /// The remembered value for face `f` of `b`, or `make()` (then remembered).
    pub(crate) fn get(&self, b: &Body, f: FaceId, make: impl FnOnce() -> V) -> V {
        if crate::pair_cache::is_cold() {
            return make();
        }
        let key = face_key(b, f);
        if let Some(v) = self.table.lock().unwrap().get(&key) {
            return v.clone();
        }
        let v = make();
        let mut t = self.table.lock().unwrap();
        if t.len() >= self.max {
            t.clear();
        }
        t.insert(key, v.clone());
        v
    }
}
