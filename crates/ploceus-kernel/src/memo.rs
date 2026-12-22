//! Results about one face remembered by the face's exact content.
//!
//! Features rebuild the body, but a boolean or a blend leaves most faces as they were, and
//! the evaluator measures and boxes the whole body after every feature. A face's integrals
//! and box depend only on its surface, sense and trimming loops, so they are kept in
//! process-wide tables keyed by a 128-bit fingerprint of exactly those values.

use crate::topo::{Body, FaceId};
use ploceus_geom::Fingerprint;
use std::collections::HashMap;
use std::hash::Hasher;
use std::sync::{LazyLock, Mutex};

/// Two independently keyed hashes of a face: its surface and sense, and per coedge of each
/// loop (in order) the parameter range, the pcurve and the edge's curve.
pub(crate) type FaceKey = (u64, u64);

/// Two independent 64-bit hashes made in one pass, a word at a time (a multiply each): a key
/// is made for every face of every operation, and nobody chooses faces to collide.
pub(crate) struct Both(u64, u64);

impl Both {
    fn word(&mut self, x: u64) {
        let mix = |a: u64, k: u64| {
            let m = a as u128 * k as u128;
            (m as u64) ^ (m >> 64) as u64
        };
        self.0 = mix(self.0 ^ x, 0x9e37_79b9_7f4a_7c15).wrapping_add(0xa409_3822_299f_31d1);
        self.1 = mix(self.1.rotate_left(29) ^ x, 0xd6e8_feb8_6659_fd93).wrapping_add(0x082e_fa98_ec4e_6c89);
    }
}

impl Hasher for Both {
    fn write(&mut self, bytes: &[u8]) {
        for c in bytes.chunks(8) {
            let mut w = [0u8; 8];
            w[..c.len()].copy_from_slice(c);
            self.word(u64::from_le_bytes(w));
        }
        self.word(bytes.len() as u64);
    }
    fn write_u64(&mut self, x: u64) {
        self.word(x);
    }
    fn write_usize(&mut self, x: usize) {
        self.word(x as u64);
    }
    fn write_u8(&mut self, x: u8) {
        self.word(x as u64);
    }
    fn write_u32(&mut self, x: u32) {
        self.word(x as u64);
    }
    fn finish(&self) -> u64 {
        self.0
    }
}

/// A key for whatever `put` feeds to the hasher.
pub(crate) fn key_of(put: impl FnOnce(&mut Both)) -> FaceKey {
    let mut h = Both(0x4528_21e6_38d0_1377, 0x1319_8a2e_0370_7344);
    put(&mut h);
    (h.0, h.1)
}

pub(crate) fn face_key(b: &Body, f: FaceId) -> FaceKey {
    let mut h = Both(0x243f_6a88_85a3_08d3, 0x1319_8a2e_0370_7344);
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
    (h.0, h.1)
}

/// A key for a stretch of a curve.
pub(crate) fn curve_key(c: &ploceus_geom::Curve, t0: f64, t1: f64) -> FaceKey {
    let mut h = Both(0xc0ac_29b7_c97c_50dd, 0x3f84_d5b5_b547_0917);
    c.fingerprint(&mut h);
    t0.fingerprint(&mut h);
    t1.fingerprint(&mut h);
    (h.0, h.1)
}

/// A key for a whole body, exactly as it is stored (geometry, and which faces, edges and
/// vertices meet, by number; not tags), and `with`.
pub(crate) fn body_key(b: &Body, with: &[u64]) -> FaceKey {
    // Every mesh resolution starts from the very same prefix. Save that
    // state before folding in the parameters, preserving even the key bits.
    let stamps = b.geometry_stamps();
    let kept = *b.boxed.1.lock().unwrap();
    let (a, c) = if crate::pair_cache::is_cold() {
        geometry_key(b)
    } else if let Some((_, k)) = kept.filter(|(of, _)| *of == stamps) {
        k
    } else {
        let k = geometry_key(b);
        *b.boxed.1.lock().unwrap() = Some((stamps, k));
        k
    };
    let mut h = Both(a, c);
    for &x in with {
        h.write_u64(x);
    }
    (h.0, h.1)
}

fn geometry_key(b: &Body) -> FaceKey {
    let mut h = Both(0x4528_21e6_38d0_1377, 0xbe54_66cf_34e9_0c6c);
    for f in 0..b.faces.len() {
        let k = face_key(b, FaceId(f as u32));
        h.write_u64(k.0);
        h.write_u64(k.1);
    }
    for f in &b.faces {
        h.write_usize(f.shell.ix());
        for &l in &f.loops {
            for &c in &b.loops[l.ix()].coedges {
                h.write_u32(b.coedges[c.ix()].edge.0);
                h.write_u8(b.coedges[c.ix()].forward as u8);
            }
        }
    }
    for e in &b.edges {
        h.write_u32(e.start.0);
        h.write_u32(e.end.0);
        for x in [e.t0, e.t1, e.tol] {
            x.fingerprint(&mut h);
        }
    }
    for v in &b.vertices {
        for x in [v.point.x, v.point.y, v.point.z, v.tol] {
            x.fingerprint(&mut h);
        }
    }
    (h.0, h.1)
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
        // (Not what a time budget may have cut short.)
        let keep = !crate::budget::spent();
        let mut t = self.table.lock().unwrap();
        for (&i, v) in missing.iter().zip(made) {
            if keep {
                if t.len() >= self.max {
                    t.clear();
                }
                t.insert(keys[i], v.clone());
            }
            out[i] = Some(v);
        }
        out.into_iter().map(|v| v.expect("every face measured")).collect()
    }

    /// The remembered value for face `f` of `b`, or `make()` (then remembered).
    pub(crate) fn get(&self, b: &Body, f: FaceId, make: impl FnOnce() -> V) -> V {
        self.get_at(face_key(b, f), make)
    }

    /// Return a remembered value if already present, without computing or inserting.
    pub(crate) fn peek(&self, key: FaceKey) -> Option<V> {
        if crate::pair_cache::is_cold() {
            return None;
        }
        self.table.lock().unwrap().get(&key).cloned()
    }

    /// Return a remembered value for face `f` of `b` if already present.
    pub(crate) fn peek_face(&self, b: &Body, f: FaceId) -> Option<V> {
        self.peek(face_key(b, f))
    }

    /// The same, for a face whose key is already known.
    pub(crate) fn get_at(&self, key: FaceKey, make: impl FnOnce() -> V) -> V {
        if crate::pair_cache::is_cold() {
            return make();
        }
        if let Some(v) = self.table.lock().unwrap().get(&key) {
            return v.clone();
        }
        let v = make();
        if crate::budget::spent() {
            return v;
        }
        let mut t = self.table.lock().unwrap();
        if t.len() >= self.max {
            t.clear();
        }
        t.insert(key, v.clone());
        v
    }
}
